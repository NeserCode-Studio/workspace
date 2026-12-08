use super::*;
use serde_json::json;

fn batch(operation: serde_json::Value) -> ChangeSet {
    serde_json::from_value(json!({"actor":"test","idempotency_key":Uuid::new_v4().to_string(),"operations":[{"op":"annotation","change":operation}]})).unwrap()
}

fn create(id: &str) -> ChangeSet {
    batch(
        json!({"thread_id":id,"expected_revision":0,"action":"create","document_id":"design","document_revision":1,"quote":"原文","body":"请明确边界"}),
    )
}

fn setup() -> Fixture {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("design", "# 计划\n原文\n"))
        .unwrap();
    fixture
}

#[test]
fn rendered_selection_preserves_formatting_unicode_and_duplicate_location() {
    let fixture = setup();
    let mut doc = fixture.request("design", "同一句\n\n**同一句** 与 😀");
    doc.expected_revision = 1;
    fixture.store.put_document(&doc).unwrap();
    let selection = json!({"source_start":11,"source_end":doc.body.len(),"text_start":0,"text_end":8,"quote":"同一句 与 😀"});
    let request = batch(
        json!({"action":"create_selection","thread_id":"precise","expected_revision":0,"document_id":"design","document_revision":2,"selection":selection,"body":"这里需要明确"}),
    );
    fixture.store.apply_changes(&request).unwrap();
    let detail = fixture.store.annotation_get("precise", 0, 10).unwrap();
    assert_eq!(detail["thread"]["selection"], selection);
    assert_eq!(detail["anchor_state"], "current");
    assert_eq!(detail["thread"]["quote"], "同一句 与 😀");
    assert!(fixture.store.audit().unwrap().corrupt.is_empty());
    for (id, field, value) in [
        ("mid-character", "source_start", 1),
        ("beyond-body", "source_end", 1000),
        ("wrong-text", "text_end", 7),
    ] {
        let mut invalid = selection.clone();
        invalid[field] = json!(value);
        assert!(fixture.store.apply_changes(&batch(json!({"action":"create_selection","thread_id":id,"expected_revision":0,"document_id":"design","document_revision":2,"selection":invalid,"body":"invalid"}))).is_err());
    }
}

#[test]
fn annotation_replay_pinned_source_and_local_resolution() {
    let fixture = setup();
    let first = create("thread-a");
    let receipt = fixture.store.apply_changes(&first).unwrap();
    assert_eq!(
        serde_json::to_value(&receipt).unwrap(),
        serde_json::to_value(fixture.store.apply_changes(&first).unwrap()).unwrap()
    );
    let writer = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    writer.apply_changes(&batch(json!({"thread_id":"thread-a","expected_revision":1,"action":"reply","body":"需要说明哪种边界？","changes":[]}))).unwrap();
    let denial = writer.apply_changes(&batch(
        json!({"thread_id":"thread-a","expected_revision":2,"action":"resolve"}),
    ));
    assert!(matches!(denial, Err(Error::ReviewRequired)));
    let detail = fixture.store.annotation_get("thread-a", 0, 1).unwrap();
    assert_eq!(detail["entries"][0]["origin"], "local_review");
    assert_eq!(detail["has_more"], true);
    let detail = fixture.store.annotation_get("thread-a", 1, 1).unwrap();
    assert_eq!(detail["entries"][0]["origin"], "agent");
    assert_eq!(detail["thread"]["status"], "open");
    let mut changed = fixture.request("design", "# 新计划\n不同正文\n");
    changed.expected_revision = 1;
    fixture.store.put_document(&changed).unwrap();
    let detail = fixture.store.annotation_get("thread-a", 0, 30).unwrap();
    assert_eq!(detail["anchor_state"], "revision_changed");
    assert_eq!(detail["thread"]["quote"], "原文");
    fixture
        .store
        .apply_changes(&batch(
            json!({"thread_id":"thread-a","expected_revision":2,"action":"resolve"}),
        ))
        .unwrap();
    assert_eq!(
        fixture.store.get_document("design", None).unwrap().status,
        "draft"
    );
    assert_eq!(
        fixture.store.annotation_get("thread-a", 0, 30).unwrap()["thread"]["status"],
        "resolved"
    );
    assert!(writer.apply_changes(&batch(json!({"thread_id":"thread-a","expected_revision":3,"action":"reply","body":"不应可写","changes":[]}))).is_err());
    fixture
        .store
        .apply_changes(&batch(
            json!({"thread_id":"thread-a","expected_revision":3,"action":"reopen"}),
        ))
        .unwrap();
    drop(writer);
}

#[test]
fn annotation_validation_and_batch_rollback() {
    let fixture = setup();
    let invalid = batch(
        json!({"thread_id":"bad","expected_revision":0,"action":"create","document_id":"design","document_revision":1,"quote":"不存在的引用","body":"问题"}),
    );
    assert!(fixture.store.apply_changes(&invalid).is_err());
    fixture.store.apply_changes(&create("thread-a")).unwrap();
    let mut request = batch(
        json!({"thread_id":"thread-a","expected_revision":1,"action":"reply","body":"改了","changes":[{"document_id":"missing","revision":1}]}),
    );
    let mut doc = fixture.request("design", "变化");
    doc.expected_revision = 1;
    request.operations.insert(
        0,
        AgentChange::Document {
            change: DocumentMutation {
                document_id: doc.document_id,
                expected_revision: doc.expected_revision,
                title: doc.title,
                kind: doc.kind,
                status: doc.status,
                body: doc.body,
                source: None,
            },
        },
    );
    assert!(matches!(
        fixture.store.apply_changes(&request),
        Err(Error::NotFound)
    ));
    assert_eq!(
        fixture.store.get_document("design", None).unwrap().revision,
        1
    );
    assert_eq!(
        fixture.store.annotation_get("thread-a", 0, 30).unwrap()["thread"]["revision"],
        1
    );
    let readonly = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(matches!(
        readonly.apply_changes(&create("readonly")),
        Err(Error::ReadOnly)
    ));
    assert!(serde_json::from_value::<AnnotationMutation>(
        json!({"thread_id":"x","expected_revision":0,"action":"resolve","origin":"local_review"})
    )
    .is_err());
    assert!(matches!(fixture.store.apply_changes(&batch(json!({"thread_id":"thread-a","expected_revision":0,"action":"reply","body":"旧版","changes":[]}))), Err(Error::RevisionConflict{..})));
    drop(readonly);
}

#[test]
fn annotation_cursor_ties_incremental_and_backup() {
    let fixture = setup();
    let mut request = create("thread-a");
    request.operations.extend(create("thread-b").operations);
    fixture.store.apply_changes(&request).unwrap();
    let mut query = AnnotationListRequest {
        limit: Some(1),
        ..Default::default()
    };
    let first = fixture.store.annotation_list(&query).unwrap();
    assert_eq!(first["items"][0]["thread_id"], "thread-a");
    query.cursor = first["next_cursor"].as_str().map(String::from);
    let second = fixture.store.annotation_list(&query).unwrap();
    assert_eq!(second["items"][0]["thread_id"], "thread-b");
    assert_eq!(second["has_more"], false);
    fixture
        .store
        .apply_changes(&batch(
            json!({"thread_id":"thread-a","expected_revision":1,"action":"resolve"}),
        ))
        .unwrap();
    assert!(matches!(
        fixture.store.annotation_list(&query),
        Err(Error::SequenceConflict { .. })
    ));
    let changes = fixture
        .store
        .annotation_list(&AnnotationListRequest {
            since_sequence: first["project_sequence"].as_i64(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(changes["items"].as_array().unwrap().len(), 1);
    assert_eq!(changes["items"][0]["status"], "resolved");
    let backup = fixture.directory.join("annotation-backup");
    fixture.store.backup(&backup).unwrap();
    let restored = Store::open(&backup, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        restored.annotation_get("thread-a", 0, 100).unwrap()["entries"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(restored.audit().unwrap().database_ok);
    drop(restored);
}

#[test]
fn annotation_references_new_revision_in_same_atomic_batch() {
    let fixture = setup();
    fixture.store.apply_changes(&create("thread-a")).unwrap();
    let mut request = batch(
        json!({"thread_id":"thread-a","expected_revision":1,"action":"reply","body":"补充边界","changes":[{"document_id":"design","revision":2}]}),
    );
    request.operations.insert(
        0,
        AgentChange::Document {
            change: DocumentMutation {
                document_id: "design".into(),
                expected_revision: 1,
                title: "设计".into(),
                kind: "design".into(),
                status: "draft".into(),
                body: "明确了边界".into(),
                source: None,
            },
        },
    );
    let result = fixture.store.apply_changes(&request).unwrap();
    assert_eq!(result.results.len(), 2);
    let detail = fixture.store.annotation_get("thread-a", 1, 20).unwrap();
    assert_eq!(detail["entries"][0]["changes"][0]["revision"], 2);
    assert_eq!(detail["thread"]["status"], "open");
    assert!(fixture.store.agent_guide("review").unwrap()["markdown"]
        .as_str()
        .unwrap()
        .contains("annotation_list"));
}

#[test]
fn annotation_schema_four_upgrade_and_integrity_checks() {
    let fixture = setup();
    {
        let connection = fixture.store.connect().unwrap();
        connection.execute_batch(drop_governance_sql()).unwrap();
        connection.execute_batch("DROP TABLE retrieval_purposes; DROP TABLE proposal_bodies; DROP TABLE proposals; DROP TABLE annotation_entries; DROP TABLE annotation_threads; PRAGMA user_version=4;").unwrap();
    }
    let readonly = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        readonly.bootstrap().unwrap()["annotations_available"],
        false
    );
    assert!(matches!(
        readonly.annotation_list(&Default::default()),
        Err(Error::MigrationRequired)
    ));
    drop(readonly);
    let upgraded = Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(upgraded.bootstrap().unwrap()["project_sequence"], 1);
    upgraded.apply_changes(&create("thread-a")).unwrap();
    assert!(upgraded.audit().unwrap().corrupt.is_empty());
    upgraded.connect().unwrap().execute("UPDATE annotation_entries SET changes='[{\"document_id\":\"missing\",\"revision\":1}]' WHERE thread_id='thread-a'", []).unwrap();
    assert!(upgraded
        .audit()
        .unwrap()
        .corrupt
        .contains(&"annotation:thread-a".into()));
    drop(upgraded);
}

#[test]
fn schema_seven_keeps_existing_annotation_history_and_foreign_keys() {
    let f = setup();
    f.store.apply_changes(&create("legacy-note")).unwrap();
    f.store.apply_changes(&batch(json!({"action":"reply","thread_id":"legacy-note","expected_revision":1,"body":"原来的回复","changes":[]}))).unwrap();
    let before = f.store.annotation_get("legacy-note", 0, 10).unwrap();
    f.store
        .connect()
        .unwrap()
        .execute_batch(&format!(
            "{} DROP TABLE retrieval_purposes; PRAGMA user_version=6;",
            drop_governance_sql()
        ))
        .unwrap();
    let old = Store::open(&f.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        old.annotation_get("legacy-note", 0, 10).unwrap()["entries"],
        before["entries"]
    );
    drop(old);
    let upgraded = Store::open(&f.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(upgraded.bootstrap().unwrap()["schema_version"], 9);
    assert_eq!(
        upgraded.annotation_get("legacy-note", 0, 10).unwrap()["entries"],
        before["entries"]
    );
    assert!(upgraded.audit().unwrap().corrupt.is_empty());
    let db = upgraded.connect().unwrap();
    let mut check = db.prepare("PRAGMA foreign_key_check").unwrap();
    assert!(!check.exists([]).unwrap());
}
