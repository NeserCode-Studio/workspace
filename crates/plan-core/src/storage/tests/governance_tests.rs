use super::*;
use std::collections::BTreeMap;

fn identity(f: &Fixture) -> WriteIdentity {
    WriteIdentity::new(
        f.store.vault_id(),
        "project-one",
        "agent-one",
        1,
        &[
            "document",
            "relation",
            "task",
            "annotation",
            "proposal",
            "handoff",
        ],
    )
    .unwrap()
}

fn request(operations: Vec<AgentChange>) -> OperationRequest {
    OperationRequest {
        reason: "更新设计并保留依据".into(),
        changes: ChangeSet {
            idempotency_key: Uuid::new_v4().to_string(),
            expected_sequence: None,
            actor: "local_review".into(),
            operations,
        },
        relation_bases: BTreeMap::new(),
    }
}

fn document(id: &str, revision: i64, kind: &str, status: &str) -> AgentChange {
    AgentChange::Document {
        change: DocumentMutation {
            document_id: id.into(),
            expected_revision: revision,
            title: id.into(),
            kind: kind.into(),
            status: status.into(),
            body: format!("{id} revision {}", revision + 1),
            source: None,
        },
    }
}

fn seed(f: &Fixture, id: &str, kind: &str, accepted: bool) {
    let mut doc = f.request(id, "原始正文");
    doc.kind = kind.into();
    if accepted {
        doc.status = "accepted".into();
    }
    f.store.put_document(&doc).unwrap();
}

#[test]
fn ordinary_revision_preserves_human_review_and_preflight_publishes_nothing() {
    let f = Fixture::new();
    seed(&f, "design", "design", true);
    let id = identity(&f);
    let operation = request(vec![document("design", 1, "design", "accepted")]);
    let intent = f.store.prepare_operation(&id, &operation).unwrap();
    assert_eq!(intent.state, "prepared");
    assert_eq!(f.store.get_document("design", None).unwrap().revision, 1);
    assert!(f.store.audit().unwrap().orphan_bodies.is_empty());
    f.store.execute_operation(&id, &intent.intent_id).unwrap();
    let doc = f.store.get_document("design", None).unwrap();
    assert_eq!(doc.reviewed_revision, Some(1));
    assert_eq!(doc.review_state, "changed_since_review");
    assert_eq!(
        f.store
            .get_document("design", Some(1))
            .unwrap()
            .review_state,
        "reviewed"
    );
    let legacy = Store::open(&f.directory, "project-one", Access::DraftWrite).unwrap();
    let mut write = f.request("design", "不能绕过");
    write.expected_revision = 2;
    assert!(matches!(
        legacy.put_document(&write),
        Err(Error::ReviewRequired)
    ));
}

#[test]
fn protected_operation_requires_local_approval_and_replays_one_receipt() {
    let f = Fixture::new();
    seed(&f, "rule", "constraint", true);
    let id = identity(&f);
    let operation = request(vec![document("rule", 1, "constraint", "accepted")]);
    let intent = f.store.prepare_operation(&id, &operation).unwrap();
    assert_eq!((intent.risk, intent.state.as_str()), (3, "pending"));
    assert!(matches!(
        f.store.execute_operation(&id, &intent.intent_id),
        Err(Error::ApprovalRequired { .. })
    ));
    assert!(f.store.audit().unwrap().orphan_bodies.is_empty());
    let agent = Store::open(&f.directory, "project-one", Access::DraftWrite).unwrap();
    assert!(matches!(
        agent.review_operation(&intent.intent_id, true, "伪造批准"),
        Err(Error::ReviewRequired)
    ));
    f.store
        .review_operation(&intent.intent_id, true, "确认影响范围")
        .unwrap();
    seed(&f, "unrelated", "design", false);
    let first = f.store.execute_operation(&id, &intent.intent_id).unwrap();
    let replay = f.store.execute_operation(&id, &intent.intent_id).unwrap();
    assert_eq!(
        serde_json::to_value(first).unwrap(),
        serde_json::to_value(replay).unwrap()
    );
    assert_eq!(f.store.get_document("rule", None).unwrap().revision, 2);
    assert_eq!(
        f.store
            .get_document("rule", None)
            .unwrap()
            .reviewed_revision,
        Some(1)
    );
    assert_eq!(
        f.store.operation_detail(&intent.intent_id).unwrap()["request"]["reason"],
        operation.reason
    );
}

#[test]
fn approval_is_bound_to_payload_principal_policy_and_current_target() {
    let f = Fixture::new();
    seed(&f, "rule", "constraint", true);
    let id = identity(&f);
    let operation = request(vec![document("rule", 1, "constraint", "accepted")]);
    let intent = f.store.prepare_operation(&id, &operation).unwrap();
    let mut changed = operation.clone();
    changed.reason = "不同载荷".into();
    assert!(matches!(
        f.store.prepare_operation(&id, &changed),
        Err(Error::IdempotencyConflict)
    ));
    let other = WriteIdentity::new(
        f.store.vault_id(),
        "project-one",
        "agent-two",
        1,
        &["document"],
    )
    .unwrap();
    assert!(matches!(
        f.store.operation_get(&other, &intent.intent_id),
        Err(Error::ScopeDenied)
    ));
    let revoked = WriteIdentity::new(
        f.store.vault_id(),
        "project-one",
        "agent-one",
        2,
        &["document"],
    )
    .unwrap();
    assert!(matches!(
        f.store.execute_operation(&revoked, &intent.intent_id),
        Err(Error::ApprovalInvalidated)
    ));
    f.store
        .review_operation(&intent.intent_id, true, "批准")
        .unwrap();
    let mut doc = f.request("rule", "用户修改目标");
    doc.kind = "constraint".into();
    doc.expected_revision = 1;
    f.store.put_document(&doc).unwrap();
    assert!(matches!(
        f.store.execute_operation(&id, &intent.intent_id),
        Err(Error::ApprovalInvalidated)
    ));
    assert_eq!(
        f.store.operation_get(&id, &intent.intent_id).unwrap().state,
        "invalidated"
    );
    let next = f
        .store
        .prepare_operation(
            &id,
            &request(vec![document("rule", 2, "constraint", "accepted")]),
        )
        .unwrap();
    f.store
        .review_operation(&next.intent_id, true, "批准新版")
        .unwrap();
    f.store
        .set_operation_policy(1, &OperationPolicy::default())
        .unwrap();
    assert!(matches!(
        f.store.execute_operation(&id, &next.intent_id),
        Err(Error::ApprovalInvalidated)
    ));
}

#[test]
fn expiry_rejection_pause_and_scope_are_enforced() {
    let f = Fixture::new();
    seed(&f, "rule", "constraint", true);
    let id = identity(&f);
    let intent = f
        .store
        .prepare_operation(
            &id,
            &request(vec![document("rule", 1, "constraint", "accepted")]),
        )
        .unwrap();
    f.store
        .review_operation(&intent.intent_id, true, "批准")
        .unwrap();
    f.store
        .connect()
        .unwrap()
        .execute(
            "UPDATE operation_intents SET approved_until=0 WHERE id=?1",
            [&intent.intent_id],
        )
        .unwrap();
    assert!(matches!(
        f.store.execute_operation(&id, &intent.intent_id),
        Err(Error::ApprovalExpired)
    ));
    let next = f
        .store
        .prepare_operation(
            &id,
            &request(vec![document("rule", 1, "constraint", "accepted")]),
        )
        .unwrap();
    f.store
        .review_operation(&next.intent_id, false, "退回")
        .unwrap();
    assert!(matches!(
        f.store.execute_operation(&id, &next.intent_id),
        Err(Error::ApprovalInvalidated)
    ));
    let wrong = WriteIdentity::new(
        f.store.vault_id(),
        "other-project",
        "agent-one",
        1,
        &["document"],
    )
    .unwrap();
    assert!(matches!(
        f.store
            .prepare_operation(&wrong, &request(vec![document("x", 0, "design", "draft")])),
        Err(Error::ScopeDenied)
    ));
    let limited = WriteIdentity::new(
        f.store.vault_id(),
        "project-one",
        "agent-one",
        1,
        &["relation"],
    )
    .unwrap();
    assert!(matches!(
        f.store.prepare_operation(
            &limited,
            &request(vec![document("x", 0, "design", "draft")])
        ),
        Err(Error::OperationDenied { .. })
    ));
    f.store
        .set_operation_policy(
            1,
            &OperationPolicy {
                write_paused: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(matches!(
        f.store
            .prepare_operation(&id, &request(vec![document("x", 0, "design", "draft")])),
        Err(Error::WritesPaused)
    ));
}

#[test]
fn failed_batch_has_no_live_changes_or_staged_files() {
    let f = Fixture::new();
    let id = identity(&f);
    let operation = request(vec![
        document("new", 0, "design", "draft"),
        document("missing", 9, "design", "draft"),
    ]);
    assert!(matches!(
        f.store.prepare_operation(&id, &operation),
        Err(Error::RevisionConflict { .. })
    ));
    assert!(matches!(
        f.store.get_document("new", None),
        Err(Error::NotFound)
    ));
    assert!(f.store.audit().unwrap().orphan_bodies.is_empty());
    assert_eq!(f.store.bootstrap().unwrap()["project_sequence"], 0);
}

#[test]
fn split_batches_aggregate_by_principal_even_when_actor_changes() {
    let f = Fixture::new();
    let id = identity(&f);
    for n in 0..20 {
        seed(&f, &format!("d{n}"), "design", false);
    }
    for n in 0..5 {
        let mut op = request(vec![document(&format!("d{n}"), 1, "design", "archived")]);
        op.changes.actor = format!("actor-{n}");
        let intent = f.store.prepare_operation(&id, &op).unwrap();
        if n < 4 {
            f.store.execute_operation(&id, &intent.intent_id).unwrap();
        } else {
            assert_eq!(intent.state, "pending");
            assert!(matches!(
                f.store.execute_operation(&id, &intent.intent_id),
                Err(Error::ApprovalRequired { .. })
            ));
        }
    }
}

#[test]
fn creation_is_not_bulk_destruction_and_approved_failure_does_not_consume() {
    let f = Fixture::new();
    let id = identity(&f);
    let operation = request(
        (0..16)
            .map(|n| document(&format!("d{n}"), 0, "design", "draft"))
            .collect(),
    );
    let intent = f.store.prepare_operation(&id, &operation).unwrap();
    assert_eq!(intent.risk, 1);
    f.store.execute_operation(&id, &intent.intent_id).unwrap();
    seed(&f, "rule", "constraint", true);
    let intent = f
        .store
        .prepare_operation(
            &id,
            &request(vec![document("rule", 1, "constraint", "accepted")]),
        )
        .unwrap();
    f.store
        .review_operation(&intent.intent_id, true, "批准")
        .unwrap();
    f.store.connect().unwrap().execute_batch("CREATE TRIGGER fail_governed BEFORE INSERT ON document_revisions WHEN NEW.document_id='rule' BEGIN SELECT RAISE(ABORT,'test fault'); END;").unwrap();
    assert!(f.store.execute_operation(&id, &intent.intent_id).is_err());
    assert_eq!(
        f.store.operation_get(&id, &intent.intent_id).unwrap().state,
        "approved"
    );
    assert_eq!(f.store.get_document("rule", None).unwrap().revision, 1);
    f.store
        .connect()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_governed;")
        .unwrap();
    f.store.execute_operation(&id, &intent.intent_id).unwrap();
}

#[test]
fn relation_pins_provenance_and_reports_stale_evidence() {
    let f = Fixture::new();
    seed(&f, "evidence", "evidence", false);
    seed(&f, "target", "task", false);
    let id = identity(&f);
    let edge = RelationMutation {
        relation_id: "support".into(),
        expected_revision: 0,
        source_id: "evidence".into(),
        target_id: "target".into(),
        kind: "supports".into(),
        active: true,
    };
    let mut op = request(vec![AgentChange::Relation { change: edge }]);
    assert!(matches!(
        f.store.prepare_operation(&id, &op),
        Err(Error::InvalidInput(_))
    ));
    op.relation_bases.insert(
        "support".into(),
        RelationBasis {
            source_revision: 1,
            target_revision: 1,
        },
    );
    let intent = f.store.prepare_operation(&id, &op).unwrap();
    f.store.execute_operation(&id, &intent.intent_id).unwrap();
    let edges = f.store.relations(false).unwrap();
    let basis = edges[0].context.as_ref().unwrap();
    assert_eq!(basis.origin, "agent-one");
    assert!(!basis.stale);
    let mut update = f.request("evidence", "新证据");
    update.kind = "evidence".into();
    update.expected_revision = 1;
    f.store.put_document(&update).unwrap();
    assert!(
        f.store.relations(false).unwrap()[0]
            .context
            .as_ref()
            .unwrap()
            .stale
    );
    assert_eq!(
        f.store.relation_history("support", 0, 10).unwrap()[0]
            .context
            .as_ref()
            .unwrap()
            .source_revision,
        1
    );
}

#[test]
fn human_acceptance_cannot_be_removed_by_governed_writes() {
    let f = Fixture::new();
    seed(&f, "task", "task", false);
    let mut task = TaskChange {
        task_id: "task".into(),
        expected_revision: 0,
        document_revision: 1,
        status: "todo".into(),
        acceptance: vec![AcceptanceItem {
            id: "human".into(),
            description: "人工验收".into(),
            requires_user: true,
        }],
        results: vec![],
        blocked_reason: None,
    };
    f.store
        .apply_changes(
            &request(vec![AgentChange::Task {
                change: task.clone(),
            }])
            .changes,
        )
        .unwrap();
    task.expected_revision = 1;
    task.acceptance[0].requires_user = false;
    assert!(matches!(
        f.store.prepare_operation(
            &identity(&f),
            &request(vec![AgentChange::Task { change: task }])
        ),
        Err(Error::ReviewRequired)
    ));
    let intent = f
        .store
        .prepare_operation(
            &identity(&f),
            &request(vec![document("task", 1, "task", "draft")]),
        )
        .unwrap();
    assert_eq!(intent.state, "pending");
}

fn edge(id: &str, source: &str, target: &str, kind: &str) -> PutRelation {
    PutRelation {
        relation_id: id.into(),
        expected_revision: 0,
        source_id: source.into(),
        target_id: target.into(),
        kind: kind.into(),
        active: true,
        idempotency_key: Uuid::new_v4().to_string(),
    }
}

#[test]
fn symmetric_relations_reject_reverse_duplicates_and_identity_changes() {
    let f = Fixture::new();
    seed(&f, "a", "design", false);
    seed(&f, "b", "design", false);
    seed(&f, "c", "design", false);
    f.store
        .put_relation(&edge("ab", "a", "b", "relates_to"))
        .unwrap();
    assert!(matches!(
        f.store.put_relation(&edge("ba", "b", "a", "relates_to")),
        Err(Error::InvalidInput(_))
    ));
    let mut rewrite = edge("ab", "a", "c", "relates_to");
    rewrite.expected_revision = 1;
    assert!(matches!(
        f.store.put_relation(&rewrite),
        Err(Error::InvalidInput(_))
    ));
    assert_eq!(f.store.relation_history("ab", 0, 10).unwrap().len(), 1);
}

#[test]
fn migration_preserves_legacy_duplicates_without_inventing_review_or_evidence() {
    let f = Fixture::new();
    seed(&f, "a", "design", true);
    seed(&f, "b", "design", false);
    f.store
        .put_relation(&edge("ab", "a", "b", "relates_to"))
        .unwrap();
    {
        let db = f.store.connect().unwrap();
        db.execute_batch(drop_governance_sql()).unwrap();
        db.execute_batch("INSERT INTO relations VALUES('ba','b','a','relates_to',1,1); INSERT INTO relation_revisions VALUES('ba',1,'b','a','relates_to',1,0); PRAGMA user_version=8;").unwrap();
    }
    let migrated = Store::open(&f.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(migrated.relations(false).unwrap().len(), 2);
    assert!(migrated
        .relations(false)
        .unwrap()
        .iter()
        .all(|r| r.context.is_none()));
    assert_eq!(
        migrated.get_document("a", None).unwrap().reviewed_revision,
        None
    );
    assert_eq!(
        migrated.relation_migration_conflicts().unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(migrated.audit().unwrap().database_ok);
    let backup = f.directory.join("migrated-backup");
    migrated.backup(&backup).unwrap();
    assert_eq!(
        Store::open(&backup, "project-one", Access::ReadOnly)
            .unwrap()
            .relations(false)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn relation_type_contract_and_new_graph_drift_invalidate_intent() {
    let f = Fixture::new();
    seed(&f, "a", "design", false);
    seed(&f, "b", "design", false);
    let id = identity(&f);
    let invalid = RelationMutation {
        relation_id: "bad".into(),
        expected_revision: 0,
        source_id: "a".into(),
        target_id: "b".into(),
        kind: "constrains".into(),
        active: true,
    };
    assert!(matches!(
        f.store.prepare_operation(
            &id,
            &request(vec![AgentChange::Relation { change: invalid }])
        ),
        Err(Error::InvalidInput(_))
    ));
    let intent = f
        .store
        .prepare_operation(&id, &request(vec![document("a", 1, "design", "draft")]))
        .unwrap();
    f.store
        .put_relation(&edge("ab", "a", "b", "relates_to"))
        .unwrap();
    assert!(matches!(
        f.store.execute_operation(&id, &intent.intent_id),
        Err(Error::ApprovalInvalidated)
    ));
}

#[test]
fn ordinary_appends_do_not_become_bulk_overwrites() {
    let f = Fixture::new();
    let id = identity(&f);
    for n in 0..8 {
        seed(&f, &format!("d{n}"), "design", false);
    }
    let operations = (0..8)
        .map(|n| {
            let AgentChange::Document { mut change } =
                document(&format!("d{n}"), 1, "design", "draft")
            else {
                unreachable!()
            };
            change.body = "原始正文\n补充说明".into();
            AgentChange::Document { change }
        })
        .collect();
    let intent = f
        .store
        .prepare_operation(&id, &request(operations))
        .unwrap();
    assert_eq!(intent.risk, 1);
    assert!(intent.impact.destructive_documents.is_empty());
    f.store.execute_operation(&id, &intent.intent_id).unwrap();
}

#[test]
fn concurrent_approved_execution_commits_exactly_once() {
    let f = Fixture::new();
    seed(&f, "rule", "constraint", true);
    let id = identity(&f);
    let intent = f
        .store
        .prepare_operation(
            &id,
            &request(vec![document("rule", 1, "constraint", "accepted")]),
        )
        .unwrap();
    f.store
        .review_operation(&intent.intent_id, true, "批准")
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let store = Store::open(&f.directory, "project-one", Access::DraftWrite).unwrap();
            let id = id.clone();
            let intent_id = intent.intent_id.clone();
            let barrier = barrier.clone();
            thread::spawn(move || {
                barrier.wait();
                store.execute_operation(&id, &intent_id).unwrap()
            })
        })
        .collect();
    let receipts: Vec<_> = workers
        .into_iter()
        .map(|w| serde_json::to_value(w.join().unwrap()).unwrap())
        .collect();
    assert_eq!(receipts[0], receipts[1]);
    assert_eq!(f.store.get_document("rule", None).unwrap().revision, 2);
}
