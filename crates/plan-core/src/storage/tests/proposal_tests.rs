use super::*;
use serde_json::{json, Value};

fn batch(change: Value) -> ChangeSet {
    serde_json::from_value(json!({"idempotency_key":Uuid::new_v4().to_string(),"actor":"claims-to-be-user","operations":[{"op":"proposal","change":change}]})).unwrap()
}
fn submit(id: &str) -> ChangeSet {
    batch(
        json!({"action":"submit","proposal_id":id,"title":"统一设计","summary":"根据批注补充边界","documents":[
        {"document_id":"design","expected_revision":1,"title":"设计","kind":"design","status":"accepted","body":"新边界"},
        {"document_id":"module","expected_revision":0,"title":"模块","kind":"module","status":"accepted","body":"模块职责"}
    ],"relations":[{"relation_id":"contains-module","expected_revision":0,"source_id":"design","target_id":"module","kind":"contains","active":true}],"annotations":[]}),
    )
}
fn review(id: &str, decision: &str) -> ChangeSet {
    batch(
        json!({"action":"review","proposal_id":id,"expected_revision":1,"decision":decision,"feedback":"核对边界"}),
    )
}
fn setup() -> Fixture {
    let f = Fixture::new();
    let mut doc = f.request("design", "旧边界");
    doc.status = "accepted".into();
    f.store.put_document(&doc).unwrap();
    f
}

#[test]
fn candidate_selection_annotations_are_pinned_without_creating_live_documents() {
    let f = setup();
    f.store.apply_changes(&submit("annotated")).unwrap();
    let selection =
        json!({"source_start":0,"source_end":12,"text_start":0,"text_end":4,"quote":"模块职责"});
    let note = |id: &str, proposal: &str, revision: i64| -> ChangeSet {
        serde_json::from_value(json!({"idempotency_key":Uuid::new_v4().to_string(),"actor":"user","operations":[{"op":"annotation","change":{
            "action":"create_selection","thread_id":id,"expected_revision":0,"proposal_id":proposal,"document_id":"module","document_revision":revision,"selection":selection,"body":"需要补充失败处理"
        }}]})).unwrap()
    };
    let request = note("candidate-note", "annotated", 1);
    let result = f.store.apply_changes(&request).unwrap();
    assert_eq!(
        f.store.apply_changes(&request).unwrap().project_sequence,
        result.project_sequence
    );
    assert!(matches!(
        f.store.get_document("module", None),
        Err(Error::NotFound)
    ));
    let detail = f.store.annotation_get("candidate-note", 0, 30).unwrap();
    assert_eq!(detail["anchor_state"], "candidate");
    assert_eq!(detail["thread"]["selection"], selection);
    assert_eq!(detail["source_citation"]["proposal_id"], "annotated");
    assert!(f
        .store
        .apply_changes(&note("wrong-revision", "annotated", 2))
        .is_err());
    assert!(f
        .store
        .apply_changes(&note("wrong-proposal", "missing", 1))
        .is_err());
    let notes = f
        .store
        .annotation_list(&AnnotationListRequest {
            proposal_id: Some("annotated".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(notes["items"].as_array().unwrap().len(), 1);
    let other = f
        .store
        .annotation_list(&AnnotationListRequest {
            proposal_id: Some("unrelated".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(other["items"].as_array().unwrap().is_empty());
    f.store
        .apply_changes(&review("annotated", "return"))
        .unwrap();
    assert!(f
        .store
        .apply_changes(&note("late-note", "annotated", 1))
        .is_err());
    let backup = f.directory.join("candidate-annotations-backup");
    f.store.backup(&backup).unwrap();
    let restored = Store::open(&backup, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        restored.annotation_get("candidate-note", 0, 30).unwrap()["thread"]["quote"],
        "模块职责"
    );
    assert!(restored.audit().unwrap().corrupt.is_empty());
    assert!(restored.apply_changes(&request).is_err());
}

#[test]
fn proposal_submission_is_staged_and_approval_is_atomic_and_local() {
    let f = setup();
    let agent = Store::open(&f.directory, "project-one", Access::DraftWrite).unwrap();
    let request = submit("p1");
    let receipt = agent.apply_changes(&request).unwrap();
    assert_eq!(
        agent.apply_changes(&request).unwrap().project_sequence,
        receipt.project_sequence
    );
    assert_eq!(f.store.get_document("design", None).unwrap().body, "旧边界");
    assert!(matches!(
        f.store.get_document("module", None),
        Err(Error::NotFound)
    ));
    assert!(f.store.search("模块职责", 10, false).unwrap().is_empty());
    assert!(f.store.relations(true).unwrap().is_empty());
    let detail = agent.proposal_get("p1", Some("design")).unwrap();
    assert_eq!(detail["origin"], "agent");
    assert_eq!(detail["can_approve"], true);
    assert_eq!(detail["preview"]["before"]["body"], "旧边界");
    assert_eq!(detail["preview"]["after"]["body"], "新边界");
    assert!(matches!(
        agent.apply_changes(&review("p1", "approve")),
        Err(Error::ReviewRequired)
    ));
    assert!(matches!(
        agent.apply_changes(&review("p1", "return")),
        Err(Error::ReviewRequired)
    ));
    let approve = review("p1", "approve");
    let approved = f.store.apply_changes(&approve).unwrap();
    assert_eq!(
        f.store.apply_changes(&approve).unwrap().project_sequence,
        approved.project_sequence
    );
    assert_eq!(f.store.get_document("design", None).unwrap().revision, 2);
    assert_eq!(
        f.store.get_document("module", None).unwrap().status,
        "accepted"
    );
    assert_eq!(f.store.relations(true).unwrap().len(), 1);
    assert_eq!(
        f.store.proposal_get("p1", None).unwrap()["status"],
        "approved"
    );
    assert!(f.store.audit().unwrap().corrupt.is_empty());
    drop(agent);
}

#[test]
fn stale_or_invalid_proposals_never_partially_apply() {
    let f = setup();
    f.store.apply_changes(&submit("stale")).unwrap();
    let mut edit = f.request("design", "其他修订");
    edit.expected_revision = 1;
    f.store.put_document(&edit).unwrap();
    assert_eq!(
        f.store.proposal_get("stale", None).unwrap()["can_approve"],
        false
    );
    let seq = f.store.bootstrap().unwrap()["project_sequence"].clone();
    assert!(matches!(
        f.store.apply_changes(&review("stale", "approve")),
        Err(Error::RevisionConflict { .. })
    ));
    assert_eq!(f.store.bootstrap().unwrap()["project_sequence"], seq);
    assert!(f.store.get_document("module", None).is_err());
    assert_eq!(
        f.store.proposal_get("stale", None).unwrap()["status"],
        "pending"
    );
    let mut invalid = submit("bad");
    if let AgentChange::Proposal {
        change:
            ProposalMutation::Submit {
                documents,
                relations,
                ..
            },
    } = &mut invalid.operations[0]
    {
        documents[0].expected_revision = 2;
        relations.push(RelationMutation {
            relation_id: "reverse".into(),
            expected_revision: 0,
            source_id: "module".into(),
            target_id: "design".into(),
            kind: "contains".into(),
            active: true,
        });
    }
    assert!(f.store.apply_changes(&invalid).is_err());
    assert!(f.store.proposal_get("bad", None).is_err());
    assert!(f.store.get_document("module", None).is_err());
    f.store.apply_changes(&review("stale", "return")).unwrap();
    assert_eq!(
        f.store.proposal_get("stale", None).unwrap()["feedback"],
        "核对边界"
    );
    assert!(f.store.apply_changes(&review("stale", "approve")).is_err());
    let mut replacement = submit("replacement");
    if let AgentChange::Proposal {
        change:
            ProposalMutation::Submit {
                supersedes,
                documents,
                ..
            },
    } = &mut replacement.operations[0]
    {
        *supersedes = Some("stale".into());
        documents[0].expected_revision = 2;
    }
    f.store.apply_changes(&replacement).unwrap();
    assert_eq!(
        f.store.proposal_get("replacement", None).unwrap()["supersedes"],
        "stale"
    );
}

#[test]
fn later_target_conflict_and_graph_drift_roll_back_earlier_writes() {
    let f = setup();
    f.store.apply_changes(&submit("late-conflict")).unwrap();
    let mut concurrent = f.request("module", "其他人新增的模块");
    concurrent.kind = "module".into();
    f.store.put_document(&concurrent).unwrap();
    assert!(f
        .store
        .apply_changes(&review("late-conflict", "approve"))
        .is_err());
    assert_eq!(f.store.get_document("design", None).unwrap().revision, 1);
    assert_eq!(
        f.store.get_document("module", None).unwrap().body,
        "其他人新增的模块"
    );
    assert!(f.store.relations(true).unwrap().is_empty());
    let mut next = submit("graph-drift");
    if let AgentChange::Proposal {
        change: ProposalMutation::Submit { documents, .. },
    } = &mut next.operations[0]
    {
        documents[1].expected_revision = 1;
    }
    f.store.apply_changes(&next).unwrap();
    f.store
        .put_relation(&PutRelation {
            relation_id: "reverse".into(),
            expected_revision: 0,
            source_id: "module".into(),
            target_id: "design".into(),
            kind: "contains".into(),
            active: true,
            idempotency_key: Uuid::new_v4().to_string(),
        })
        .unwrap();
    assert!(f
        .store
        .apply_changes(&review("graph-drift", "approve"))
        .is_err());
    assert_eq!(f.store.get_document("design", None).unwrap().revision, 1);
    assert_eq!(f.store.get_document("module", None).unwrap().revision, 1);
    assert_eq!(
        f.store.proposal_get("graph-drift", None).unwrap()["status"],
        "pending"
    );
    assert_eq!(f.store.relations(true).unwrap().len(), 1);
}

#[test]
fn candidate_bodies_survive_backup_and_old_schema_migrates() {
    let f = setup();
    f.store.apply_changes(&submit("backup-p")).unwrap();
    let audit = f.store.audit().unwrap();
    assert!(audit.missing.is_empty());
    assert!(audit.corrupt.is_empty());
    assert!(audit.orphan_bodies.is_empty());
    let backup = f.directory.join("snapshot");
    f.store.backup(&backup).unwrap();
    let restore = f.directory.join("restored");
    Store::restore(&backup, "project-one", &restore).unwrap();
    let restored = Store::open(&restore, "project-one", Access::LocalReview).unwrap();
    assert_eq!(
        restored.proposal_get("backup-p", Some("module")).unwrap()["preview"]["after"]["body"],
        "模块职责"
    );
    restored
        .apply_changes(&review("backup-p", "approve"))
        .unwrap();
    drop(restored);
    f.store
        .connect()
        .unwrap()
        .execute("UPDATE proposals SET payload='{}' WHERE id='backup-p'", [])
        .unwrap();
    assert!(f
        .store
        .audit()
        .unwrap()
        .corrupt
        .contains(&"proposal:backup-p".into()));
    assert!(f
        .store
        .apply_changes(&review("backup-p", "approve"))
        .is_err());
    let other = setup();
    let seq = other.store.bootstrap().unwrap()["project_sequence"].clone();
    other
        .store
        .connect()
        .unwrap()
        .execute_batch(&format!("{} DROP TABLE retrieval_purposes; DROP TABLE proposal_bodies; DROP TABLE proposals; PRAGMA user_version=5;",drop_governance_sql()))
        .unwrap();
    let old = Store::open(&other.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(matches!(
        old.proposal_list(&Default::default()),
        Err(Error::MigrationRequired)
    ));
    drop(old);
    let new = Store::open(&other.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(new.bootstrap().unwrap()["schema_version"], 9);
    assert_eq!(new.bootstrap().unwrap()["project_sequence"], seq);
    drop(new);
}

#[test]
fn proposal_paging_and_single_delivery_reuse_commit_receipts() {
    let f = setup();
    let mut request = submit("p1");
    let base = f.store.bootstrap().unwrap()["project_sequence"]
        .as_i64()
        .unwrap();
    request.operations.push(AgentChange::Handoff {
        change: HandoffChange {
            handoff_id: "delivery".into(),
            base_sequence: base,
            summary: "已提交待审方案".into(),
            tasks: vec![],
            evidence: vec![],
            completed: vec!["补充边界".into()],
            remaining: vec![],
            blockers: vec![],
            next_steps: vec!["审阅方案".into()],
            unverified: vec![],
            code_baseline: None,
        },
    });
    f.store.apply_changes(&request).unwrap();
    let delivery = f.store.handoff_get(None).unwrap();
    assert_eq!(delivery["changes"]["proposals"][0]["proposal_id"], "p1");
    assert!(delivery["changes"]["documents"]
        .as_array()
        .unwrap()
        .is_empty());
    let history = f.store.handoff_list(None, 10).unwrap();
    assert_eq!(history["items"][0]["handoff_id"], "delivery");
    f.store.apply_changes(&submit("p2")).unwrap();
    let first = f
        .store
        .proposal_list(&ProposalListRequest {
            limit: Some(1),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(first["has_more"], true);
    let second = f
        .store
        .proposal_list(&ProposalListRequest {
            limit: Some(1),
            cursor: Some(first["next_cursor"].as_str().unwrap().into()),
            ..Default::default()
        })
        .unwrap();
    assert_ne!(
        first["items"][0]["proposal_id"],
        second["items"][0]["proposal_id"]
    );
    f.store.apply_changes(&review("p1", "return")).unwrap();
    assert!(matches!(
        f.store.proposal_list(&ProposalListRequest {
            limit: Some(1),
            cursor: Some(first["next_cursor"].as_str().unwrap().into()),
            ..Default::default()
        }),
        Err(Error::SequenceConflict { .. })
    ));
}
