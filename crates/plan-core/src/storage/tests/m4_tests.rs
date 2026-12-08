use super::*;

fn document(fixture: &Fixture, id: &str, kind: &str) {
    let mut request = fixture.request(id, &format!("# {id}\n原始正文"));
    request.kind = kind.into();
    fixture.store.put_document(&request).unwrap();
}
fn relation(fixture: &Fixture, id: &str, from: &str, to: &str, kind: &str) {
    fixture
        .store
        .put_relation(&PutRelation {
            relation_id: id.into(),
            expected_revision: 0,
            source_id: from.into(),
            target_id: to.into(),
            kind: kind.into(),
            active: true,
            idempotency_key: id.into(),
        })
        .unwrap();
}

#[test]
fn graph_snapshot_filters_and_pins_citations_across_document_and_relation_changes() {
    let fixture = Fixture::new();
    document(&fixture, "module-a", "module");
    document(&fixture, "module-b", "module");
    document(&fixture, "task", "task");
    relation(&fixture, "edge", "module-a", "module-b", "depends_on");
    let snapshot = fixture.store.graph_read(&GraphRequest::default()).unwrap();
    assert_eq!(snapshot["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(snapshot["edges"][0]["source_id"], "module-a");
    assert_eq!(snapshot["edges"][0]["target_id"], "module-b");
    let sequence = snapshot["project_sequence"].as_i64().unwrap();
    let old_hash = snapshot["nodes"][1]["citation"]["content_hash"].clone();
    let mut changed = fixture.request("module-b", "新正文");
    changed.kind = "module".into();
    changed.status = "archived".into();
    changed.expected_revision = 1;
    fixture.store.put_document(&changed).unwrap();
    let current = fixture.store.graph_read(&GraphRequest::default()).unwrap();
    assert_eq!(current["nodes"].as_array().unwrap().len(), 1);
    assert!(current["edges"].as_array().unwrap().is_empty());
    assert_eq!(snapshot["nodes"][1]["revision"], 1);
    assert_eq!(
        serde_json::to_value(
            fixture
                .store
                .get_document("module-b", Some(1))
                .unwrap()
                .citation
        )
        .unwrap()["content_hash"],
        old_hash
    );
    assert!(matches!(
        fixture.store.graph_read(&GraphRequest {
            expected_sequence: Some(sequence),
            ..Default::default()
        }),
        Err(Error::SequenceConflict { .. })
    ));
    let all = fixture
        .store
        .graph_read(&GraphRequest {
            include_inactive: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(all["nodes"].as_array().unwrap().len(), 2);
    fixture
        .store
        .put_relation(&PutRelation {
            relation_id: "edge".into(),
            expected_revision: 1,
            source_id: "module-a".into(),
            target_id: "module-b".into(),
            kind: "depends_on".into(),
            active: false,
            idempotency_key: "stop-edge".into(),
        })
        .unwrap();
    assert!(fixture
        .store
        .graph_read(&GraphRequest {
            include_inactive: true,
            ..Default::default()
        })
        .unwrap()["edges"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn impact_graph_bounds_depth_cycles_and_never_returns_dangling_edges() {
    let fixture = Fixture::new();
    for id in ["a", "b", "c", "d"] {
        document(&fixture, id, "requirement");
    }
    relation(&fixture, "ab", "a", "b", "relates_to");
    relation(&fixture, "bc", "b", "c", "relates_to");
    relation(&fixture, "ca", "c", "a", "relates_to");
    relation(&fixture, "bd", "b", "d", "relates_to");
    let request = GraphRequest {
        view: GraphView::Impact,
        root: Some("a".into()),
        depth: Some(1),
        ..Default::default()
    };
    let snapshot = fixture.store.graph_read(&request).unwrap();
    assert_eq!(snapshot["nodes"].as_array().unwrap().len(), 3);
    let deeper = fixture
        .store
        .graph_read(&GraphRequest {
            depth: Some(2),
            ..request.clone()
        })
        .unwrap();
    assert_eq!(deeper["nodes"].as_array().unwrap().len(), 4);
    let limited = fixture
        .store
        .graph_read(&GraphRequest {
            limit: Some(2),
            ..request.clone()
        })
        .unwrap();
    assert_eq!(limited["truncated"]["nodes"], true);
    assert_eq!(limited["nodes"].as_array().unwrap().len(), 2);
    let ids: HashSet<_> = limited["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["document_id"].as_str().unwrap())
        .collect();
    for edge in limited["edges"].as_array().unwrap() {
        assert!(ids.contains(edge["source_id"].as_str().unwrap()));
        assert!(ids.contains(edge["target_id"].as_str().unwrap()));
    }
    assert!(fixture
        .store
        .graph_read(&GraphRequest {
            root: None,
            ..request.clone()
        })
        .is_err());
    assert!(fixture
        .store
        .graph_read(&GraphRequest {
            depth: Some(4),
            ..request.clone()
        })
        .is_err());
    assert!(fixture
        .store
        .graph_read(&GraphRequest {
            limit: Some(201),
            ..request.clone()
        })
        .is_err());
    assert!(fixture
        .store
        .graph_read(&GraphRequest {
            root: Some("../escape".into()),
            ..request
        })
        .is_err());
}

#[test]
fn graph_task_execution_and_evidence_remain_distinct_from_document_review() {
    let fixture = Fixture::new();
    document(&fixture, "task", "task");
    document(&fixture, "evidence", "evidence");
    let mut task = TaskChange {
        task_id: "task".into(),
        expected_revision: 0,
        document_revision: 1,
        status: "todo".into(),
        acceptance: vec![AcceptanceItem {
            id: "ok".into(),
            description: "记录证据".into(),
            requires_user: false,
        }],
        results: vec![],
        blocked_reason: None,
    };
    for status in ["todo", "in_progress", "ready_for_review", "done"] {
        task.status = status.into();
        if status == "ready_for_review" {
            task.results = vec![AcceptanceResult {
                criterion_id: "ok".into(),
                passed: true,
                evidence: DocumentReference {
                    document_id: "evidence".into(),
                    revision: 1,
                },
            }];
        }
        fixture
            .store
            .apply_changes(&ChangeSet {
                idempotency_key: format!("task-{status}"),
                actor: "caller".into(),
                expected_sequence: None,
                operations: vec![AgentChange::Task {
                    change: task.clone(),
                }],
            })
            .unwrap();
        task.expected_revision += 1;
    }
    let snapshot = fixture
        .store
        .graph_read(&GraphRequest {
            view: GraphView::Tasks,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(snapshot["nodes"][0]["status"], "draft");
    assert_eq!(snapshot["nodes"][0]["task"]["status"], "done");
    assert_eq!(snapshot["nodes"][0]["task"]["stale"], false);
    assert_eq!(snapshot["nodes"][0]["task"]["evidence"][0]["revision"], 1);
    let mut changed = fixture.request("task", "任务已变更");
    changed.kind = "task".into();
    changed.expected_revision = 1;
    fixture.store.put_document(&changed).unwrap();
    let mut proof = fixture.request("evidence", "证据已变更");
    proof.kind = "evidence".into();
    proof.expected_revision = 1;
    fixture.store.put_document(&proof).unwrap();
    let snapshot = fixture
        .store
        .graph_read(&GraphRequest {
            view: GraphView::Tasks,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(snapshot["nodes"][0]["task"]["stale"], true);
    assert_eq!(
        snapshot["nodes"][0]["task"]["evidence"][0]["is_current"],
        false
    );
    assert_eq!(snapshot["nodes"][0]["revision"], 2);
}

#[test]
fn graph_supports_readonly_schema_two_and_caps_dense_relation_output() {
    let fixture = Fixture::new();
    for index in 0..21 {
        document(&fixture, &format!("n-{index:02}"), "module");
    }
    {
        let mut connection = fixture.store.connect().unwrap();
        let tx = connection.transaction().unwrap();
        for from in 0..21 {
            for to in 0..21 {
                if from != to {
                    tx.execute("INSERT INTO relations(id,source_id,target_id,kind,active,current_revision) VALUES(?1,?2,?3,'relates_to',1,1)",params![format!("e-{from}-{to}"),format!("n-{from:02}"),format!("n-{to:02}")]).unwrap();
                }
            }
        }
        tx.commit().unwrap();
    }
    let graph = fixture
        .store
        .graph_read(&GraphRequest {
            view: GraphView::Impact,
            root: Some("n-00".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(graph["edges"].as_array().unwrap().len(), 400);
    assert_eq!(graph["truncated"]["edges"], true);
    {
        let connection = fixture.store.connect().unwrap();
        connection.execute_batch(drop_m3_sql()).unwrap();
        connection.execute_batch("DROP TABLE handoffs; DROP TABLE task_revisions; DROP TABLE tasks; PRAGMA user_version=2;").unwrap();
    }
    let read = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        read.graph_read(&GraphRequest::default()).unwrap()["nodes"]
            .as_array()
            .unwrap()
            .len(),
        21
    );
    assert_eq!(read.bootstrap().unwrap()["schema_version"], 2);
}
