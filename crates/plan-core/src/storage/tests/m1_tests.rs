use super::*;

#[test]
fn binding_reopen_repository_move_and_explicit_rebind() {
    let fixture = Fixture::new();
    let repository = fixture.directory.join("repository");
    fs::create_dir_all(repository.join(".git/objects")).unwrap();
    fs::create_dir_all(repository.join(".git/refs")).unwrap();
    // Detached, empty Git fixture. No branches, commits or worktrees are created.
    fs::write(
        repository.join(".git/HEAD"),
        "1111111111111111111111111111111111111111\n",
    )
    .unwrap();
    fs::write(
        repository.join(".git/config"),
        "[core]\nrepositoryformatversion = 0\nbare = false\n",
    )
    .unwrap();
    assert!(matches!(
        fixture.store.bind_repository(&repository, false),
        Err(Error::InvalidInput(_))
    ));
    assert!(!repository.join(".agent").exists());
    fs::write(repository.join(".gitignore"), ".agent/\n").unwrap();
    fixture.store.bind_repository(&repository, false).unwrap();
    assert_eq!(
        Store::open_repository(&repository, Access::ReadOnly)
            .unwrap()
            .project_id(),
        "project-one"
    );
    let moved = fixture.directory.join("moved-repository");
    fs::rename(&repository, &moved).unwrap();
    fixture.store.bind_repository(&moved, false).unwrap();
    assert_eq!(
        Store::open_repository(&moved, Access::ReadOnly)
            .unwrap()
            .project_id(),
        "project-one"
    );
    let other = Store::create(&fixture.directory, "project-two", "第二个项目", false).unwrap();
    assert!(matches!(
        other.bind_repository(&moved, false),
        Err(Error::InvalidInput(_))
    ));
    other.bind_repository(&moved, true).unwrap();
    assert_eq!(
        Store::open_repository(&moved, Access::ReadOnly)
            .unwrap()
            .project_id(),
        "project-two"
    );
    let link_path = moved.join(".agent/project-link.json");
    let mut link: serde_json::Value =
        serde_json::from_slice(&fs::read(&link_path).unwrap()).unwrap();
    link["vault_id"] = "wrong-vault".into();
    fs::write(&link_path, serde_json::to_vec(&link).unwrap()).unwrap();
    assert!(matches!(
        Store::open_repository(&moved, Access::ReadOnly),
        Err(Error::ScopeDenied)
    ));
}

#[test]
fn stale_import_preview_cannot_overwrite_a_new_draft() {
    let fixture = Fixture::new();
    let source = fixture.directory.join("source.md");
    fs::write(&source, "# 原始导入\n").unwrap();
    let first = fixture
        .store
        .import_markdown(&fixture.store.prepare_import(&source).unwrap())
        .unwrap();
    fs::write(&source, "# 新的外部内容\n").unwrap();
    let preview = fixture.store.prepare_import(&source).unwrap();
    let mut change = fixture.request(&first.document_id, "预览后 Agent 更新的内容");
    change.expected_revision = 1;
    change.source = first.source;
    fixture.store.put_document(&change).unwrap();
    assert!(matches!(
        fixture.store.import_markdown(&preview),
        Err(Error::RevisionConflict {
            expected: 1,
            current: 2
        })
    ));
    assert_eq!(
        fixture
            .store
            .get_document(&first.document_id, None)
            .unwrap()
            .body,
        "预览后 Agent 更新的内容"
    );
}

#[test]
fn diffs_preserve_final_newline_and_empty_body_changes() {
    let fixture = Fixture::new();
    let mut change = fixture.request("lines", "a");
    fixture.store.put_document(&change).unwrap();
    change.expected_revision = 1;
    change.body = "a\n".into();
    change.idempotency_key = "newline".into();
    fixture.store.put_document(&change).unwrap();
    let diff = fixture.store.revision_diff("lines", 1, 2).unwrap();
    assert_eq!(diff.removed, vec!["a"]);
    assert_eq!(diff.added, vec!["a\n"]);
    change.expected_revision = 2;
    change.body = String::new();
    change.idempotency_key = "empty".into();
    fixture.store.put_document(&change).unwrap();
    let diff = fixture.store.revision_diff("lines", 2, 3).unwrap();
    assert_eq!(diff.removed, vec!["a\n"]);
    assert!(diff.added.is_empty());
}

fn relation(id: &str, source: &str, target: &str) -> PutRelation {
    PutRelation {
        relation_id: id.into(),
        expected_revision: 0,
        source_id: source.into(),
        target_id: target.into(),
        kind: "depends_on".into(),
        active: true,
        idempotency_key: Uuid::new_v4().to_string(),
    }
}

#[test]
fn migrates_real_v1_preserving_revisions_events_and_vectors() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("old", "旧版正文"))
        .unwrap();
    let model = space();
    let generation = fixture.store.create_generation(&model).unwrap();
    fixture
        .store
        .put_vector(&generation, &model, "old", 1, &[1.0, 0.0, 0.0])
        .unwrap();
    // Produce a genuine old schema, not just a changed version number.
    {
        let mut connection = fixture.store.connect().unwrap();
        connection
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        let tx = connection.transaction().unwrap();
        tx.execute_batch(super::drop_m3_sql()).unwrap();
        tx.execute_batch("DROP TABLE handoffs; DROP TABLE task_revisions; DROP TABLE tasks; DROP TABLE relation_revisions; DROP TABLE relations; DROP TABLE bindings; CREATE TABLE documents_v1(id TEXT PRIMARY KEY,title TEXT NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('design','constraint','decision')),status TEXT NOT NULL,current_revision INTEGER NOT NULL); INSERT INTO documents_v1 SELECT * FROM documents; DROP TABLE documents; ALTER TABLE documents_v1 RENAME TO documents; PRAGMA user_version=1;").unwrap();
        tx.commit().unwrap();
        connection
            .pragma_update(None, "foreign_keys", true)
            .unwrap();
    }
    let read = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(read.bootstrap().unwrap()["schema_version"], 1);
    assert_eq!(read.get_document("old", Some(1)).unwrap().body, "旧版正文");
    drop(read);
    let migrated = Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(migrated.bootstrap().unwrap()["schema_version"], 9);
    assert_eq!(
        migrated.get_document("old", Some(1)).unwrap().body,
        "旧版正文"
    );
    let mut task = fixture.request("task", "验收条件");
    task.kind = "task".into();
    migrated.put_document(&task).unwrap();
    assert!(migrated.audit().unwrap().database_ok);
    assert_eq!(
        migrated
            .vector_search(&generation, &model, &[1.0, 0.0, 0.0], 5)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(migrated.events(i64::MAX, 100).unwrap().len(), 2);
}

#[test]
fn relation_revisions_cycle_rejection_idempotency_and_permissions() {
    let fixture = Fixture::new();
    for id in ["a", "b", "c"] {
        fixture
            .store
            .put_document(&fixture.request(id, id))
            .unwrap();
    }
    let first = relation("ab", "a", "b");
    let receipt = fixture.store.put_relation(&first).unwrap();
    assert_eq!(
        fixture.store.put_relation(&first).unwrap().project_sequence,
        receipt.project_sequence
    );
    let mut altered = first.clone();
    altered.active = false;
    assert!(matches!(
        fixture.store.put_relation(&altered),
        Err(Error::IdempotencyConflict)
    ));
    fixture
        .store
        .put_relation(&relation("bc", "b", "c"))
        .unwrap();
    assert!(matches!(
        fixture.store.put_relation(&relation("ca", "c", "a")),
        Err(Error::InvalidInput(_))
    ));
    assert!(matches!(
        fixture
            .store
            .put_relation(&relation("ab-duplicate", "a", "b")),
        Err(Error::InvalidInput(_))
    ));
    let draft = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    assert!(matches!(
        draft.put_relation(&relation("ac", "a", "c")),
        Err(Error::ReviewRequired)
    ));
    let mut remove = first.clone();
    remove.expected_revision = 1;
    remove.active = false;
    remove.idempotency_key = "remove".into();
    fixture.store.put_relation(&remove).unwrap();
    fixture
        .store
        .put_relation(&relation("ca", "c", "a"))
        .unwrap();
    assert_eq!(
        fixture.store.relation_history("ab", 0, 100).unwrap().len(),
        2
    );
    let mut activate = remove.clone();
    activate.expected_revision = 2;
    activate.active = true;
    activate.idempotency_key = "activate".into();
    assert!(matches!(
        fixture.store.put_relation(&activate),
        Err(Error::InvalidInput(_))
    ));
    assert_eq!(fixture.store.relations(false).unwrap().len(), 2);
    assert!(fixture.store.audit().unwrap().corrupt.is_empty());
}

#[test]
fn opposite_relations_from_independent_handles_cannot_commit_a_cycle() {
    let fixture = Fixture::new();
    for id in ["a", "b"] {
        fixture
            .store
            .put_document(&fixture.request(id, id))
            .unwrap();
    }
    let barrier = Arc::new(Barrier::new(2));
    let workers: Vec<_> = [relation("ab", "a", "b"), relation("ba", "b", "a")]
        .into_iter()
        .map(|change| {
            let store =
                Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
            let barrier = barrier.clone();
            thread::spawn(move || {
                barrier.wait();
                store.put_relation(&change)
            })
        })
        .collect();
    let results: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
    assert_eq!(fixture.store.relations(false).unwrap().len(), 1);
}

#[test]
fn markdown_preview_duplicate_import_update_and_size_limits() {
    let fixture = Fixture::new();
    let source = fixture.directory.join("source.md");
    fs::write(&source, "\u{feff}# 项目计划\n正文一\n").unwrap();
    let preview = preview_markdown(&source).unwrap();
    let doc = fixture.store.import_markdown(&preview).unwrap();
    assert_eq!(doc.title, "项目计划");
    assert!(!doc.body.starts_with('\u{feff}'));
    assert_eq!(fixture.store.import_markdown(&preview).unwrap().revision, 1);
    fs::write(&source, "# 项目计划\n正文二\n").unwrap();
    let second = fixture
        .store
        .import_markdown_reviewed(&fixture.store.prepare_import(&source).unwrap(), true)
        .unwrap();
    assert_eq!(second.revision, 2);
    let diff = fixture.store.revision_diff(&doc.document_id, 1, 2).unwrap();
    assert_eq!(diff.common_prefix_lines, 1);
    assert_eq!(diff.removed, vec!["正文一\n"]);
    assert_eq!(diff.added, vec!["正文二\n"]);
    assert_eq!(
        fixture
            .store
            .history(&doc.document_id, 0, 100)
            .unwrap()
            .len(),
        2
    );
    let mut accept = fixture.request(&doc.document_id, &second.body);
    accept.expected_revision = 2;
    accept.status = "accepted".into();
    accept.source = second.source;
    fixture.store.put_document(&accept).unwrap();
    fs::write(&source, "# 项目计划\n不应覆盖已确认正文\n").unwrap();
    assert!(matches!(
        fixture
            .store
            .import_markdown(&fixture.store.prepare_import(&source).unwrap()),
        Err(Error::ReviewRequired)
    ));
    fs::write(&source, [0xff, 0xfe]).unwrap();
    assert!(matches!(
        preview_markdown(&source),
        Err(Error::InvalidInput(_))
    ));
    fs::write(&source, vec![b'a'; MAX_BODY_BYTES + 1]).unwrap();
    assert!(matches!(
        preview_markdown(&source),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn reimport_requires_local_confirmation_and_preserves_library_history() {
    let fixture = Fixture::new();
    let source = fixture.directory.join("plan.md");
    fs::write(&source, "# 文件计划\n最初正文").unwrap();
    let initial = fixture.store.prepare_import(&source).unwrap();
    let mut seed = fixture.request(&initial.suggested_id, &initial.body);
    seed.kind = "module".into();
    seed.source = Some(initial.source);
    fixture.store.put_document(&seed).unwrap();
    let first = fixture.store.get_document(&seed.document_id, None).unwrap();
    let mut edited = fixture.request(&first.document_id, "# 库内计划\n用户修订");
    edited.expected_revision = 1;
    edited.source = first.source.clone();
    edited.kind = "module".into();
    fixture.store.put_document(&edited).unwrap();
    fs::write(&source, "# 文件计划\n外部修订").unwrap();
    let preview = fixture.store.prepare_import(&source).unwrap();
    assert_eq!(preview.current_document.as_ref().unwrap().body, edited.body);
    assert_eq!(preview.expected_revision, 2);
    let before = fixture.store.bootstrap().unwrap();
    assert!(matches!(
        fixture.store.import_markdown(&preview),
        Err(Error::ReviewRequired)
    ));
    assert_eq!(fixture.store.bootstrap().unwrap(), before);
    let agent = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    assert!(matches!(
        agent.import_markdown_reviewed(&preview, true),
        Err(Error::ReviewRequired)
    ));
    let replaced = fixture
        .store
        .import_markdown_reviewed(&preview, true)
        .unwrap();
    assert_eq!(replaced.revision, 3);
    assert_eq!(replaced.kind, "module");
    assert_eq!(replaced.status, "draft");
    assert_eq!(
        fixture
            .store
            .get_document(&first.document_id, Some(2))
            .unwrap()
            .body,
        edited.body
    );
    assert_eq!(fixture.store.import_markdown(&preview).unwrap().revision, 3);
    fs::remove_file(&source).unwrap();
    assert_eq!(
        fixture
            .store
            .get_document(&first.document_id, None)
            .unwrap()
            .body,
        preview.body
    );
    let bootstrap = fixture.store.bootstrap().unwrap();
    assert_eq!(bootstrap["plan_authority"], "vault_revision");
    assert_eq!(bootstrap["external_files_auto_synced"], false);
    assert_eq!(
        bootstrap["capability_docs_version"],
        fixture.store.agent_guide("planning").unwrap()["version"]
    );
}

#[test]
fn reviewed_reimport_does_not_bypass_revision_conflicts_or_accepted_status() {
    let fixture = Fixture::new();
    let source = fixture.directory.join("plan.md");
    fs::write(&source, "# 原文").unwrap();
    let first = fixture
        .store
        .import_markdown(&fixture.store.prepare_import(&source).unwrap())
        .unwrap();
    fs::write(&source, "# 候选").unwrap();
    let preview = fixture.store.prepare_import(&source).unwrap();
    let mut edited = fixture.request(&first.document_id, "期间更新");
    edited.expected_revision = 1;
    edited.source = first.source;
    fixture.store.put_document(&edited).unwrap();
    assert!(matches!(
        fixture.store.import_markdown_reviewed(&preview, true),
        Err(Error::RevisionConflict {
            expected: 1,
            current: 2
        })
    ));
    edited.expected_revision = 2;
    edited.status = "accepted".into();
    edited.idempotency_key = Uuid::new_v4().to_string();
    fixture.store.put_document(&edited).unwrap();
    assert!(matches!(
        fixture
            .store
            .import_markdown_reviewed(&fixture.store.prepare_import(&source).unwrap(), true),
        Err(Error::ReviewRequired)
    ));
    assert_eq!(
        fixture
            .store
            .get_document(&edited.document_id, None)
            .unwrap()
            .body,
        "期间更新"
    );
}

#[test]
fn backup_restore_preserves_relations_history_vectors_and_rejects_tampering() {
    let fixture = Fixture::new();
    for id in ["a", "b"] {
        fixture
            .store
            .put_document(&fixture.request(id, id))
            .unwrap();
    }
    fixture
        .store
        .put_relation(&relation("ab", "a", "b"))
        .unwrap();
    let model = space();
    let generation = fixture.store.create_generation(&model).unwrap();
    fixture
        .store
        .put_vector(&generation, &model, "a", 1, &[1.0, 0.0, 0.0])
        .unwrap();
    let snapshot = fixture.directory.join("backup");
    fixture.store.backup(&snapshot).unwrap();
    let output = fixture.directory.join("restored");
    Store::restore(&snapshot, "project-one", &output).unwrap();
    let restored = Store::open(&output, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(restored.relations(false).unwrap().len(), 1);
    assert_eq!(restored.relation_history("ab", 0, 100).unwrap().len(), 1);
    assert_eq!(restored.events(i64::MAX, 100).unwrap().len(), 3);
    assert_eq!(
        restored
            .vector_search(&generation, &model, &[1.0, 0.0, 0.0], 5)
            .unwrap()
            .len(),
        1
    );
    assert!(Store::restore(&snapshot, "project-one", &output).is_err());
    fixture
        .store
        .put_document(&fixture.request("later", "不属于备份"))
        .unwrap();
    assert!(matches!(
        restored.get_document("later", None),
        Err(Error::NotFound)
    ));
    drop(restored);
    let snap = Store::open(&snapshot, "project-one", Access::ReadOnly).unwrap();
    let doc = snap.get_document("a", None).unwrap();
    fs::write(
        snap.body_path("a", &doc.citation.content_hash).unwrap(),
        "tampered",
    )
    .unwrap();
    assert!(matches!(
        Store::restore(
            &snapshot,
            "project-one",
            fixture.directory.join("bad-restore")
        ),
        Err(Error::Integrity(_))
    ));
    assert!(!fixture.directory.join("bad-restore").exists());
}
