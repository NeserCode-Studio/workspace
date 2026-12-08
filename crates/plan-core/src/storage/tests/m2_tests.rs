use super::*;
use serde_json::json;

fn batch(operations: Vec<AgentChange>) -> ChangeSet {
    ChangeSet {
        idempotency_key: Uuid::new_v4().to_string(),
        expected_sequence: None,
        actor: "test-agent".into(),
        operations,
    }
}

fn document(id: &str, kind: &str) -> AgentChange {
    AgentChange::Document {
        change: DocumentMutation {
            document_id: id.into(),
            expected_revision: 0,
            title: id.into(),
            kind: kind.into(),
            status: "draft".into(),
            body: format!("# {id}\n任务说明与验收依据"),
            source: None,
        },
    }
}

fn task(id: &str) -> TaskChange {
    TaskChange {
        task_id: id.into(),
        expected_revision: 0,
        document_revision: 1,
        status: "todo".into(),
        acceptance: vec![AcceptanceItem {
            id: "check".into(),
            description: "检查通过，结果保留证据".into(),
            requires_user: false,
        }],
        results: vec![],
        blocked_reason: None,
    }
}

fn advance(store: &Store, change: &mut TaskChange, status: &str) -> Result<ChangeSetReceipt> {
    let mut next = change.clone();
    next.status = status.into();
    let receipt = store.apply_changes(&batch(vec![AgentChange::Task {
        change: next.clone(),
    }]))?;
    next.expected_revision += 1;
    *change = next;
    Ok(receipt)
}

fn handoff(store: &Store, id: &str, tasks: Vec<TaskReference>) -> HandoffChange {
    HandoffChange {
        handoff_id: id.into(),
        base_sequence: store.bootstrap().unwrap()["project_sequence"]
            .as_i64()
            .unwrap(),
        summary: "本轮工作已记录".into(),
        tasks,
        evidence: vec![],
        completed: vec!["实现".into()],
        remaining: vec!["人工复核".into()],
        blockers: vec![],
        next_steps: vec!["补齐验收".into()],
        unverified: vec!["未运行桌面程序".into()],
        code_baseline: None,
    }
}

#[test]
fn purpose_scopes_keep_current_task_and_latest_handoff_separate_from_history_hits() {
    let f = Fixture::new();
    f.store
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            AgentChange::Task {
                change: task("task-a"),
            },
        ]))
        .unwrap();
    f.store
        .set_retrieval_purpose(&SetRetrievalPurpose {
            document_id: "task-a".into(),
            expected_document_revision: 1,
            expected_revision: 0,
            purpose: "evaluation".into(),
            idempotency_key: "classify-task".into(),
        })
        .unwrap();
    let h = handoff(
        &f.store,
        "delivery",
        vec![TaskReference {
            task_id: "task-a".into(),
            revision: 1,
        }],
    );
    f.store
        .apply_changes(&batch(vec![AgentChange::Handoff { change: h }]))
        .unwrap();
    let id: String = f
        .store
        .connect()
        .unwrap()
        .query_row(
            "SELECT document_id FROM handoffs WHERE id='delivery'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    f.store
        .set_retrieval_purpose(&SetRetrievalPurpose {
            document_id: id.clone(),
            expected_document_revision: 1,
            expected_revision: 1,
            purpose: "execution_record".into(),
            idempotency_key: "classify-handoff".into(),
        })
        .unwrap();
    let hit = f
        .store
        .retrieve(&RetrievalRequest {
            query: id,
            lexical_only: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hit["hits"][0]["execution_record"]["handoff_id"], "delivery");
    assert_eq!(
        hit["hits"][0]["execution_record"]["historical_record"],
        true
    );
    for scope in [RetrievalScope::Knowledge, RetrievalScope::Evaluation] {
        let context = f
            .store
            .agent_context(&AgentContextRequest {
                task_id: Some("task-a".into()),
                lexical_only: true,
                retrieval_scope: scope,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(context["task"]["execution"]["task_id"], "task-a");
        assert_eq!(context["handoff"]["handoff"]["handoff_id"], "delivery");
    }
}

#[test]
fn agent_classification_is_atomic_versioned_and_preserves_body_on_backfill() {
    let f = Fixture::new();
    let agent = Store::open(&f.directory, "project-one", Access::DraftWrite).unwrap();
    let AgentChange::Document { mut change } = document("report", "evidence") else {
        unreachable!()
    };
    let create = batch(vec![AgentChange::ClassifiedDocument {
        change: change.clone(),
        purpose: "evaluation".into(),
        expected_purpose_revision: 0,
    }]);
    let receipt = agent.apply_changes(&create).unwrap();
    assert_eq!(
        serde_json::to_value(agent.apply_changes(&create).unwrap()).unwrap(),
        serde_json::to_value(receipt).unwrap()
    );
    assert_eq!(
        agent.retrieval_purpose("report").unwrap()["needs_review"],
        false
    );
    change.expected_revision = 1;
    change.body = "Updated experiment".into();
    let stale = batch(vec![AgentChange::ClassifiedDocument {
        change: change.clone(),
        purpose: "knowledge".into(),
        expected_purpose_revision: 0,
    }]);
    assert!(matches!(
        agent.apply_changes(&stale),
        Err(Error::RevisionConflict { .. })
    ));
    assert_eq!(agent.get_document("report", None).unwrap().revision, 1);
    agent
        .apply_changes(&batch(vec![AgentChange::Document {
            change: change.clone(),
        }]))
        .unwrap();
    assert_eq!(
        agent.retrieval_purpose("report").unwrap()["purpose"],
        "evaluation"
    );
    assert_eq!(
        agent.retrieval_purpose("report").unwrap()["needs_review"],
        true
    );
    let before = agent.get_document("report", None).unwrap();
    let classify = AgentChange::RetrievalPurpose {
        change: RetrievalPurposeChange {
            document_id: "report".into(),
            expected_document_revision: 2,
            expected_revision: 1,
            purpose: "knowledge".into(),
        },
    };
    let failed_tail = batch(vec![
        classify.clone(),
        AgentChange::RetrievalPurpose {
            change: RetrievalPurposeChange {
                document_id: "missing".into(),
                expected_document_revision: 1,
                expected_revision: 0,
                purpose: "evaluation".into(),
            },
        },
    ]);
    assert!(matches!(
        agent.apply_changes(&failed_tail),
        Err(Error::NotFound)
    ));
    assert_eq!(agent.retrieval_purpose("report").unwrap()["revision"], 1);
    let readonly = Store::open(&f.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(readonly
        .apply_changes(&batch(vec![classify.clone()]))
        .is_err());
    agent.apply_changes(&batch(vec![classify])).unwrap();
    let after = agent.get_document("report", None).unwrap();
    assert_eq!(before.revision, after.revision);
    assert_eq!(before.citation.content_hash, after.citation.content_hash);
    assert_eq!(
        agent.retrieval_purpose("report").unwrap()["needs_review"],
        false
    );
    change.expected_revision = 2;
    agent
        .apply_changes(&batch(vec![AgentChange::ClassifiedDocument {
            change,
            purpose: "evaluation".into(),
            expected_purpose_revision: 2,
        }]))
        .unwrap();
    let AgentChange::Document { change } = document("protected", "constraint") else {
        unreachable!()
    };
    assert!(matches!(
        agent.apply_changes(&batch(vec![AgentChange::ClassifiedDocument {
            change,
            purpose: "evaluation".into(),
            expected_purpose_revision: 0
        }])),
        Err(Error::ReviewRequired)
    ));
    assert!(matches!(
        agent.get_document("protected", None),
        Err(Error::NotFound)
    ));
    assert!(agent.audit().unwrap().corrupt.is_empty());
    let snapshot = f.directory.join("classification-backup");
    agent.backup(&snapshot).unwrap();
    assert!(Store::open(&snapshot, "project-one", Access::ReadOnly)
        .unwrap()
        .audit()
        .unwrap()
        .corrupt
        .is_empty());
}

#[test]
fn atomic_changeset_retry_conflict_and_failed_tail_roll_back() {
    let fixture = Fixture::new();
    let mut change = task("task-a");
    let mut request = batch(vec![
        document("task-a", "task"),
        AgentChange::Task {
            change: change.clone(),
        },
    ]);
    request.expected_sequence = Some(0);
    let first = fixture.store.apply_changes(&request).unwrap();
    assert_eq!(first.project_sequence, 1);
    assert_eq!(
        serde_json::to_value(fixture.store.apply_changes(&request).unwrap()).unwrap(),
        serde_json::to_value(&first).unwrap()
    );
    assert_eq!(
        fixture.store.get_document("task-a", None).unwrap().revision,
        1
    );
    request.actor = "different".into();
    assert!(matches!(
        fixture.store.apply_changes(&request),
        Err(Error::IdempotencyConflict)
    ));
    change.expected_revision = 0;
    change.status = "in_progress".into();
    let failed = batch(vec![
        document("rolled-back", "design"),
        AgentChange::Task { change },
    ]);
    assert!(matches!(
        fixture.store.apply_changes(&failed),
        Err(Error::RevisionConflict { .. })
    ));
    assert!(matches!(
        fixture.store.get_document("rolled-back", None),
        Err(Error::NotFound)
    ));
    assert_eq!(fixture.store.bootstrap().unwrap()["project_sequence"], 1);
    assert!(!fixture.store.audit().unwrap().orphan_bodies.is_empty());
}

#[test]
fn execution_lifecycle_needs_all_evidence_and_does_not_accept_documents() {
    let fixture = Fixture::new();
    let writer = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    let mut change = task("task-a");
    writer
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            AgentChange::Task {
                change: change.clone(),
            },
        ]))
        .unwrap();
    change.expected_revision = 1;
    assert!(matches!(
        advance(&writer, &mut change, "done"),
        Err(Error::InvalidTransition(_))
    ));
    advance(&writer, &mut change, "in_progress").unwrap();
    advance(&writer, &mut change, "ready_for_review").unwrap();
    assert!(matches!(
        advance(&writer, &mut change, "done"),
        Err(Error::InvalidTransition(_))
    ));
    writer
        .apply_changes(&batch(vec![document("evidence-a", "evidence")]))
        .unwrap();
    change.results = vec![AcceptanceResult {
        criterion_id: "check".into(),
        passed: true,
        evidence: DocumentReference {
            document_id: "evidence-a".into(),
            revision: 1,
        },
    }];
    advance(&writer, &mut change, "done").unwrap();
    assert_eq!(
        writer.task_get("task-a", None).unwrap()["task"]["status"],
        "done"
    );
    assert_eq!(
        writer.task_get("task-a", None).unwrap()["task"]["user_reviewed"],
        false
    );
    assert_eq!(writer.get_document("task-a", None).unwrap().status, "draft");
    let readonly = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(matches!(
        readonly.apply_changes(&batch(vec![document("forbidden", "task")])),
        Err(Error::ReadOnly)
    ));
    assert_eq!(
        readonly.task_get("task-a", Some(1)).unwrap()["is_current"],
        false
    );
}

#[test]
fn user_acceptance_cannot_be_removed_or_self_approved_by_mcp() {
    let fixture = Fixture::new();
    let mut change = task("task-user");
    change.acceptance[0].requires_user = true;
    fixture
        .store
        .apply_changes(&batch(vec![
            document("task-user", "task"),
            document("evidence-user", "evidence"),
            AgentChange::Task {
                change: change.clone(),
            },
        ]))
        .unwrap();
    change.expected_revision = 1;
    let writer = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    let mut bypass = change.clone();
    bypass.acceptance[0].requires_user = false;
    assert!(matches!(
        advance(&writer, &mut bypass, "in_progress"),
        Err(Error::ReviewRequired)
    ));
    advance(&writer, &mut change, "in_progress").unwrap();
    change.results = vec![AcceptanceResult {
        criterion_id: "check".into(),
        passed: true,
        evidence: DocumentReference {
            document_id: "evidence-user".into(),
            revision: 1,
        },
    }];
    advance(&writer, &mut change, "ready_for_review").unwrap();
    assert!(matches!(
        advance(&writer, &mut change, "done"),
        Err(Error::ReviewRequired)
    ));
    advance(&fixture.store, &mut change, "done").unwrap();
    assert_eq!(
        writer.task_get("task-user", None).unwrap()["task"]["user_reviewed"],
        true
    );
    assert!(matches!(
        advance(&writer, &mut change, "todo"),
        Err(Error::ReviewRequired)
    ));
}

#[test]
fn dependency_graph_blocks_execution_and_rejects_cycles_atomically() {
    let fixture = Fixture::new();
    let mut a = task("task-a");
    let mut b = task("task-b");
    let writer = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    writer
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            document("task-b", "task"),
            AgentChange::Task { change: a.clone() },
            AgentChange::Task { change: b.clone() },
        ]))
        .unwrap();
    a.expected_revision = 1;
    b.expected_revision = 1;
    let relation = RelationMutation {
        relation_id: "a-needs-b".into(),
        expected_revision: 0,
        source_id: "task-a".into(),
        target_id: "task-b".into(),
        kind: "depends_on".into(),
        active: true,
    };
    writer
        .apply_changes(&batch(vec![AgentChange::Relation { change: relation }]))
        .unwrap();
    assert!(matches!(
        advance(&writer, &mut a, "in_progress"),
        Err(Error::DependencyNotReady)
    ));
    let cycle = RelationMutation {
        relation_id: "b-needs-a".into(),
        expected_revision: 0,
        source_id: "task-b".into(),
        target_id: "task-a".into(),
        kind: "depends_on".into(),
        active: true,
    };
    assert!(writer
        .apply_changes(&batch(vec![AgentChange::Relation { change: cycle }]))
        .is_err());
    advance(&writer, &mut b, "in_progress").unwrap();
    writer
        .apply_changes(&batch(vec![document("evidence-b", "evidence")]))
        .unwrap();
    b.results = vec![AcceptanceResult {
        criterion_id: "check".into(),
        passed: true,
        evidence: DocumentReference {
            document_id: "evidence-b".into(),
            revision: 1,
        },
    }];
    advance(&writer, &mut b, "ready_for_review").unwrap();
    advance(&writer, &mut b, "done").unwrap();
    advance(&writer, &mut a, "in_progress").unwrap();
    let ready = writer.task_get("task-a", None).unwrap();
    assert_eq!(ready["dependency_ready"], true);
    let mut revised = fixture.request("task-b", "前置任务新增验收要求");
    revised.kind = "task".into();
    revised.expected_revision = 1;
    writer.put_document(&revised).unwrap();
    assert_eq!(
        writer.task_get("task-a", None).unwrap()["dependency_ready"],
        false
    );
    assert!(matches!(
        advance(&writer, &mut a, "ready_for_review"),
        Err(Error::DependencyNotReady)
    ));
}

#[test]
fn budget_defers_mandatory_bodies_but_preserves_every_citation() {
    let fixture = Fixture::new();
    for id in ["constraint-one", "constraint-two"] {
        let mut request = fixture.request(id, &"必须保留的约束".repeat(1500));
        request.kind = "constraint".into();
        request.status = "accepted".into();
        fixture.store.put_document(&request).unwrap();
    }
    let context = fixture
        .store
        .agent_context(&AgentContextRequest {
            query: Some("完全无关查询".into()),
            token_budget: Some(512),
            lexical_only: false,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(context["needs_expansion"], true);
    assert_eq!(context["mandatory"].as_array().unwrap().len(), 2);
    assert_eq!(context["citations"].as_array().unwrap().len(), 2);
    for reference in context["mandatory"].as_array().unwrap() {
        assert_eq!(reference["body_deferred"], true);
        assert!(!reference["citation"]["uri"].as_str().unwrap().is_empty());
    }
}

#[test]
fn handoff_retry_is_immutable_and_new_session_reports_drift_without_finishing_tasks() {
    let fixture = Fixture::new();
    let mut change = task("task-a");
    fixture
        .store
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            AgentChange::Task {
                change: change.clone(),
            },
        ]))
        .unwrap();
    change.expected_revision = 1;
    let handoff = handoff(
        &fixture.store,
        "session-one",
        vec![TaskReference {
            task_id: "task-a".into(),
            revision: 1,
        }],
    );
    let request = batch(vec![AgentChange::Handoff {
        change: handoff.clone(),
    }]);
    let receipt = fixture.store.apply_changes(&request).unwrap();
    assert_eq!(
        fixture
            .store
            .apply_changes(&request)
            .unwrap()
            .project_sequence,
        receipt.project_sequence
    );
    let stale_key = batch(vec![AgentChange::Handoff { change: handoff }]);
    assert!(matches!(
        fixture.store.apply_changes(&stale_key),
        Err(Error::SequenceConflict { .. })
    ));
    let latest = fixture.store.handoff_get(None).unwrap();
    assert_eq!(latest["code_baseline"], "unknown");
    assert_eq!(latest["sequence_changed"], false);
    assert_eq!(
        fixture.store.task_get("task-a", None).unwrap()["task"]["status"],
        "todo"
    );
    advance(&fixture.store, &mut change, "in_progress").unwrap();
    let reopened = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    let latest = reopened.handoff_get(None).unwrap();
    assert_eq!(latest["sequence_changed"], true);
    assert_eq!(latest["stale_references"], json!(["task-a"]));
}

#[test]
fn task_cursor_is_invalidated_by_concurrent_changes_and_bound_to_filters() {
    let fixture = Fixture::new();
    fixture
        .store
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            document("task-b", "task"),
            AgentChange::Task {
                change: task("task-a"),
            },
            AgentChange::Task {
                change: task("task-b"),
            },
        ]))
        .unwrap();
    let first = fixture
        .store
        .task_list(&TaskListRequest {
            limit: Some(1),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(first["has_more"], true);
    let cursor = first["next_cursor"].as_str().unwrap().to_string();
    let second = fixture
        .store
        .task_list(&TaskListRequest {
            limit: Some(1),
            cursor: Some(cursor.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(second["items"][0]["task_id"], "task-b");
    assert!(matches!(
        fixture.store.task_list(&TaskListRequest {
            cursor: Some(cursor.clone()),
            status: Some("todo".into()),
            ..Default::default()
        }),
        Err(Error::InvalidInput(_))
    ));
    fixture
        .store
        .apply_changes(&batch(vec![document("changed", "design")]))
        .unwrap();
    assert!(matches!(
        fixture.store.task_list(&TaskListRequest {
            cursor: Some(cursor),
            ..Default::default()
        }),
        Err(Error::SequenceConflict { .. })
    ));
}

#[test]
fn schema_two_readonly_requires_migration_and_backup_restores_task_handoff_history() {
    let fixture = Fixture::new();
    {
        let connection = fixture.store.connect().unwrap();
        connection.execute_batch(super::drop_m3_sql()).unwrap();
        connection.execute_batch("DROP TABLE handoffs;DROP TABLE task_revisions;DROP TABLE tasks;PRAGMA user_version=2;").unwrap();
    }
    let read = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(matches!(
        read.task_list(&TaskListRequest::default()),
        Err(Error::MigrationRequired)
    ));
    drop(read);
    let migrated = Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(migrated.bootstrap().unwrap()["schema_version"], 9);
    migrated
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            AgentChange::Task {
                change: task("task-a"),
            },
        ]))
        .unwrap();
    migrated
        .apply_changes(&batch(vec![AgentChange::Handoff {
            change: handoff(
                &migrated,
                "session-one",
                vec![TaskReference {
                    task_id: "task-a".into(),
                    revision: 1,
                }],
            ),
        }]))
        .unwrap();
    let backup = fixture.directory.join("backup");
    migrated.backup(&backup).unwrap();
    let output = fixture.directory.join("restored");
    Store::restore(&backup, "project-one", &output).unwrap();
    let restored = Store::open(&output, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        restored.task_get("task-a", Some(1)).unwrap()["task"]["status"],
        "todo"
    );
    assert_eq!(
        restored.handoff_get(None).unwrap()["handoff"]["handoff_id"],
        "session-one"
    );
    assert!(restored.audit().unwrap().corrupt.is_empty());
}

#[test]
fn parallel_task_writes_have_exactly_one_revision_winner() {
    let fixture = Fixture::new();
    fixture
        .store
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            AgentChange::Task {
                change: task("task-a"),
            },
        ]))
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let store = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
            let barrier = barrier.clone();
            thread::spawn(move || {
                let mut change = task("task-a");
                change.expected_revision = 1;
                barrier.wait();
                advance(&store, &mut change, "in_progress")
            })
        })
        .collect();
    let results: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, Err(Error::RevisionConflict { .. })))
            .count(),
        1
    );
}

#[test]
fn late_dependency_in_same_batch_cannot_bypass_execution_gate() {
    let fixture = Fixture::new();
    let mut a = task("task-a");
    fixture
        .store
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            document("task-b", "task"),
            AgentChange::Task { change: a.clone() },
            AgentChange::Task {
                change: task("task-b"),
            },
        ]))
        .unwrap();
    a.expected_revision = 1;
    a.status = "in_progress".into();
    let result = fixture.store.apply_changes(&batch(vec![
        AgentChange::Task { change: a },
        AgentChange::Relation {
            change: RelationMutation {
                relation_id: "late-dependency".into(),
                expected_revision: 0,
                source_id: "task-a".into(),
                target_id: "task-b".into(),
                kind: "depends_on".into(),
                active: true,
            },
        },
    ]));
    assert!(matches!(result, Err(Error::DependencyNotReady)));
    assert_eq!(
        fixture.store.task_get("task-a", None).unwrap()["task"]["status"],
        "todo"
    );
    assert!(fixture.store.relations(false).unwrap().is_empty());
}

#[test]
fn changed_task_document_resets_execution_and_audit_rejects_tampered_handoff_payload() {
    let fixture = Fixture::new();
    let mut change = task("task-a");
    fixture
        .store
        .apply_changes(&batch(vec![
            document("task-a", "task"),
            AgentChange::Task {
                change: change.clone(),
            },
        ]))
        .unwrap();
    change.expected_revision = 1;
    advance(&fixture.store, &mut change, "in_progress").unwrap();
    let mut document = fixture.request("task-a", "变更后的任务要求");
    document.kind = "task".into();
    document.expected_revision = 1;
    fixture.store.put_document(&document).unwrap();
    change.document_revision = 2;
    assert!(matches!(
        advance(&fixture.store, &mut change, "ready_for_review"),
        Err(Error::InvalidTransition(_))
    ));
    advance(&fixture.store, &mut change, "todo").unwrap();
    let record = handoff(
        &fixture.store,
        "session-one",
        vec![TaskReference {
            task_id: "task-a".into(),
            revision: change.expected_revision,
        }],
    );
    fixture
        .store
        .apply_changes(&batch(vec![AgentChange::Handoff { change: record }]))
        .unwrap();
    fixture
        .store
        .connect()
        .unwrap()
        .execute(
            "UPDATE handoffs SET payload='{}' WHERE id='session-one'",
            [],
        )
        .unwrap();
    assert!(fixture
        .store
        .audit()
        .unwrap()
        .corrupt
        .iter()
        .any(|id| id == "handoff:session-one"));
    let backup = fixture.directory.join("tampered");
    fixture.store.backup(&backup).unwrap();
    assert!(matches!(
        Store::restore(
            &backup,
            "project-one",
            fixture.directory.join("rejected-restore")
        ),
        Err(Error::Integrity(_))
    ));
}
