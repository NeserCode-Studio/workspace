use super::*;

#[test]
fn retrieval_purpose_is_local_and_session_scoped() {
    let f = Fixture::new();
    let one = f.create("one");
    let two = f.create("two");
    f.state
        .store(&one)
        .unwrap()
        .put_document(&plan_core::storage::PutDocument {
            document_id: "doc".into(),
            expected_revision: 0,
            title: "资料".into(),
            kind: "design".into(),
            status: "draft".into(),
            body: "恢复规则".into(),
            source: None,
            idempotency_key: "seed".into(),
        })
        .unwrap();
    assert_eq!(
        f.call(json!({"op":"retrieval_purpose","session":one,"document_id":"doc"}))
            .unwrap()["purpose"],
        "unclassified"
    );
    let request = json!({"op":"set_retrieval_purpose","session":one,"change":{"document_id":"doc","expected_document_revision":1,"expected_revision":0,"purpose":"evaluation","idempotency_key":"purpose"}});
    assert_eq!(f.call(request.clone()).unwrap()["purpose"], "evaluation");
    assert_eq!(f.call(request.clone()).unwrap()["revision"], 1);
    let mut foreign = request;
    foreign["session"] = two.into();
    assert!(matches!(f.call(foreign), Err(Error::NotFound)));
}

#[test]
fn agent_activity_is_scoped_to_the_open_project_and_cannot_be_written_by_desktop_requests() {
    let fixture = Fixture::new();
    let session = fixture.create("one");
    let other = fixture.create("two");
    let store = fixture.state.store(&session).unwrap();
    let before = store.bootstrap().unwrap();
    let activity = store
        .begin_agent_session(&json!({"mode":"read_only","allowed_operations":[]}))
        .unwrap();
    activity.identify("Codex-test", "1").unwrap();
    let id = activity
        .start_operation("knowledge_get", "read", &json!([]))
        .unwrap();
    activity.finish_operation(id, 2, None, None).unwrap();
    let page = fixture
        .call(json!({"op":"agent_sessions","session":session,"before":null,"limit":30}))
        .unwrap();
    assert_eq!(page["items"][0]["session_id"], activity.session_id);
    let operations = fixture.call(json!({"op":"agent_operations","session":session,"agent_session":activity.session_id,"before":null,"kind":null,"failures_only":false,"limit":40})).unwrap();
    assert_eq!(operations["items"][0]["outcome"], "success");
    assert_eq!(
        fixture
            .call(json!({"op":"agent_sessions","session":other,"before":null,"limit":30}))
            .unwrap()["items"],
        json!([])
    );
    assert!(serde_json::from_value::<Request>(
        json!({"op":"agent_sessions","session":session,"before":null,"limit":30,"vault":"injected"})
    )
    .is_err());
    assert_eq!(store.bootstrap().unwrap(), before);
    activity.close(false).unwrap();
}

#[test]
fn development_project_discovers_existing_selfhost_without_opening_a_session() {
    let fixture = Fixture::new();
    assert_eq!(
        development_project(&fixture.directory).unwrap(),
        Value::Null
    );
    let directory = fixture.directory.join(".agent/selfhost");
    fs::create_dir_all(&directory).unwrap();
    let vault = directory.join("runs/example/vault");
    let store = Store::create(&vault, "selfhost", "本项目计划", false).unwrap();
    let before = store.bootstrap().unwrap();
    let manifest = directory.join("latest.json");
    fs::write(
        &manifest,
        serde_json::to_vec(&json!({"result":"passed","vault":vault,"project_id":"selfhost"}))
            .unwrap(),
    )
    .unwrap();
    let found = development_project(&fixture.directory).unwrap();
    assert_eq!(found["project_id"], "selfhost");
    assert_eq!(found["name"], "本项目计划");
    assert_eq!(found["vault"], json!(vault.canonicalize().unwrap()));
    assert_eq!(before, store.bootstrap().unwrap());
    assert!(fixture.state.0.lock().unwrap().is_empty());
    drop(store);
}

#[test]
fn development_project_rejects_invalid_or_outside_manifests() {
    let fixture = Fixture::new();
    let directory = fixture.directory.join(".agent/selfhost");
    fs::create_dir_all(&directory).unwrap();
    let manifest = directory.join("latest.json");
    fs::write(&manifest, "broken json").unwrap();
    assert!(development_project(&fixture.directory).is_err());
    fs::write(
        &manifest,
        serde_json::to_vec(&json!({"result":"failed","vault":"missing","project_id":"selfhost"}))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        development_project(&fixture.directory).unwrap(),
        Value::Null
    );
    let outside = fixture.directory.join("other-vault");
    fs::create_dir(&outside).unwrap();
    fs::write(
        &manifest,
        serde_json::to_vec(&json!({"result":"passed","vault":outside,"project_id":"selfhost"}))
            .unwrap(),
    )
    .unwrap();
    assert!(matches!(
        development_project(&fixture.directory),
        Err(Error::ScopeDenied)
    ));
    fs::write(
        &manifest,
        serde_json::to_vec(
            &json!({"result":"passed","vault":directory.join("missing"),"project_id":"selfhost"}),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(development_project(&fixture.directory).is_err());
    assert!(!directory.join("missing").exists());
    assert!(fixture.state.0.lock().unwrap().is_empty());
}

#[test]
fn desktop_first_run_creates_new_vault_and_reopens_unicode_named_project() {
    let fixture = Fixture::new();
    let vault = fixture.directory.join("first-run-vault");
    assert!(!vault.exists());
    let project_id = format!("project-{}", Uuid::new_v4());
    let created = fixture.call(json!({"op":"create","vault":vault,"project_id":project_id,"name":"我的项目计划","allow_cloud":false})).unwrap();
    assert_eq!(created["project"]["name"], "我的项目计划");
    assert_eq!(created["project"]["allow_cloud"], false);
    let session = created["session"].as_str().unwrap();
    fixture
        .call(json!({"op":"close","session":session}))
        .unwrap();
    let reopened = fixture
        .call(json!({"op":"open","vault":vault,"project_id":project_id}))
        .unwrap();
    assert_eq!(reopened["project"]["project_id"], project_id);
    assert_eq!(reopened["project"]["name"], "我的项目计划");
    let second_id = format!("project-{}", Uuid::new_v4());
    fixture.call(json!({"op":"create","vault":vault,"project_id":second_id,"name":"另一个项目","allow_cloud":false})).unwrap();
    let projects = fixture
        .call(json!({"op":"projects","vault":vault}))
        .unwrap();
    assert_eq!(projects.as_array().unwrap().len(), 2);
    assert!(fixture.call(json!({"op":"create","vault":vault,"project_id":project_id,"name":"不能覆盖","allow_cloud":false})).is_err());
    assert_eq!(
        fixture
            .call(json!({"op":"overview","session":reopened["session"]}))
            .unwrap()["project"]["name"],
        "我的项目计划"
    );
}

#[test]
fn desktop_graph_session_pins_body_revision_and_rejects_sequence_drift() {
    let fixture = Fixture::new();
    let session = fixture.create("project-a");
    fixture.call(json!({"op":"save","session":session,"change":{"document_id":"module","expected_revision":0,"title":"模块","kind":"module","status":"accepted","body":"原始设计","source":null,"idempotency_key":"first"}})).unwrap();
    let snapshot = fixture
        .call(json!({"op":"graph","session":session,"query":{"view":"architecture"}}))
        .unwrap();
    assert_eq!(snapshot["nodes"][0]["revision"], 1);
    fixture.call(json!({"op":"save","session":session,"change":{"document_id":"module","expected_revision":1,"title":"模块","kind":"module","status":"draft","body":"新设计","source":null,"idempotency_key":"second"}})).unwrap();
    assert_eq!(
        fixture
            .call(json!({"op":"get","session":session,"document_id":"module","revision":1}))
            .unwrap()["body"],
        "原始设计"
    );
    assert!(matches!(fixture.call(json!({"op":"graph","session":session,"query":{"expected_sequence":snapshot["project_sequence"]}})),Err(Error::SequenceConflict{..})));
    assert!(matches!(
        fixture.call(json!({"op":"graph","session":"missing","query":{}})),
        Err(Error::ScopeDenied)
    ));
}

#[test]
fn desktop_configures_retrieval_and_rebuilds_without_network_or_window() {
    let fixture = Fixture::new();
    let session = fixture.create("project-a");
    fixture.call(json!({"op":"save","session":session,"change":{"document_id":"doc","expected_revision":0,"title":"恢复","kind":"design","status":"draft","body":"# 恢复\n备份恢复","source":null,"idempotency_key":"doc"}})).unwrap();
    let status = fixture
        .call(json!({"op":"index_status","session":session}))
        .unwrap();
    assert_eq!(status["config_revision"], 0);
    fixture.call(json!({"op":"configure_model","session":session,"change":{"expected_revision":0,"idempotency_key":"disabled","config":null}})).unwrap();
    let hits = fixture
        .call(
            json!({"op":"retrieve","session":session,"query":{"query":"恢复","lexical_only":true}}),
        )
        .unwrap();
    let chunk = &hits["hits"][0]["citation"]["chunk_id"];
    let exact=fixture.call(json!({"op":"knowledge_chunk","session":session,"document_id":"doc","revision":1,"chunk_id":chunk})).unwrap();
    assert_eq!(exact["chunk"]["text"], "# 恢复\n备份恢复");
    assert_eq!(
        fixture
            .call(json!({"op":"index_rebuild","session":session}))
            .unwrap()["lexical_uncovered"],
        0
    );
    assert!(matches!(
        fixture.call(json!({"op":"index_status","session":"other"})),
        Err(Error::ScopeDenied)
    ));
}
use std::{fs, path::PathBuf};

#[test]
fn desktop_local_review_can_finish_user_required_task_through_shared_changeset() {
    let fixture = Fixture::new();
    let session = fixture.create("one");
    let mut task = json!({"task_id":"task-a","expected_revision":0,"document_revision":1,"status":"todo",
        "acceptance":[{"id":"manual","description":"人工复核证据","requires_user":true}],"results":[]});
    fixture.call(json!({"op":"apply_changes","session":session,"changeset":{"idempotency_key":"create-task","actor":"local-review","operations":[
        {"op":"document","change":{"document_id":"task-a","expected_revision":0,"title":"人工验收任务","kind":"task","status":"accepted","body":"执行与审阅状态分开"}},
        {"op":"document","change":{"document_id":"evidence-a","expected_revision":0,"title":"人工反馈","kind":"evidence","status":"draft","body":"复核结果"}},
        {"op":"task","change":task}
    ]}})).unwrap();
    task["expected_revision"] = 1.into();
    for (index, status) in ["in_progress", "ready_for_review", "done"]
        .iter()
        .enumerate()
    {
        task["status"] = (*status).into();
        if *status == "ready_for_review" {
            task["results"] = json!([{"criterion_id":"manual","passed":true,"evidence":{"document_id":"evidence-a","revision":1}}]);
        }
        fixture.call(json!({"op":"apply_changes","session":session,"changeset":{"idempotency_key":format!("advance-{index}"),"actor":"local-review","operations":[{"op":"task","change":task}]}})).unwrap();
        task["expected_revision"] = (index as i64 + 2).into();
    }
    let result = fixture
        .call(json!({"op":"task_get","session":session,"task_id":"task-a"}))
        .unwrap();
    assert_eq!(result["task"]["user_reviewed"], true);
    assert_eq!(result["document"]["status"], "accepted");
    assert!(matches!(
        fixture.call(json!({"op":"task_get","session":"other","task_id":"task-a"})),
        Err(Error::ScopeDenied)
    ));
}

struct Fixture {
    state: WorkspaceState,
    directory: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.agent/tmp/desktop-tests");
        fs::create_dir_all(&root).unwrap();
        let directory = root
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        fs::create_dir(&directory).unwrap();
        Self {
            state: WorkspaceState::default(),
            directory,
        }
    }
    fn call(&self, request: Value) -> plan_core::Result<Value> {
        self.state.dispatch(serde_json::from_value(request)?)
    }
    fn create(&self, id: &str) -> String {
        self.call(json!({"op":"create","vault":self.directory.join("vault"),"project_id":id,"name":id,"allow_cloud":false})).unwrap()["session"].as_str().unwrap().into()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.state.0.lock().unwrap().clear();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../.agent/tmp/desktop-tests")
            .canonicalize()
            .unwrap();
        let target = self.directory.canonicalize().unwrap();
        assert!(target.starts_with(root));
        fs::remove_dir_all(target).unwrap();
    }
}

#[test]
fn desktop_dispatch_persists_isolates_sessions_and_restores_without_a_window() {
    let fixture = Fixture::new();
    let one = fixture.create("one");
    let two = fixture.create("two");
    let change = json!({"document_id":"design","expected_revision":0,"title":"项目设计","kind":"module","status":"accepted","body":"持久化架构","source":null,"idempotency_key":"save-one"});
    fixture
        .call(json!({"op":"save","session":one,"change":change}))
        .unwrap();
    assert!(matches!(
        fixture.call(json!({"op":"get","session":two,"document_id":"design","revision":null})),
        Err(Error::NotFound)
    ));
    assert_eq!(
        fixture
            .call(json!({"op":"list","session":one,"offset":0,"limit":100}))
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let backup = fixture.directory.join("backup");
    fixture
        .call(json!({"op":"backup","session":one,"output":backup}))
        .unwrap();
    let output = fixture.directory.join("restored");
    fixture
        .call(json!({"op":"restore","snapshot":backup,"project_id":"one","output":output}))
        .unwrap();
    fixture.call(json!({"op":"close","session":one})).unwrap();
    assert!(matches!(
        fixture.call(json!({"op":"list","session":one,"offset":0,"limit":100})),
        Err(Error::ScopeDenied)
    ));
    let reopened = fixture
        .call(json!({"op":"open","vault":output,"project_id":"one"}))
        .unwrap();
    let doc = fixture
        .call(json!({"op":"get","session":reopened["session"],"document_id":"design","revision":1}))
        .unwrap();
    assert_eq!(doc["body"], "持久化架构");
    assert_eq!(doc["status"], "accepted");
    assert!(serde_json::from_value::<Request>(
        json!({"op":"get","session":two,"document_id":"design","vault":"injected"})
    )
    .is_err());
}

#[test]
fn desktop_import_rejects_source_changes_between_preview_and_apply() {
    let fixture = Fixture::new();
    let session = fixture.create("one");
    let path = fixture.directory.join("input.md");
    fs::write(&path, "# 导入\n原始正文").unwrap();
    let preview = fixture
        .call(json!({"op":"preview_import","session":session,"path":path}))
        .unwrap();
    fs::write(&path, "# 导入\n文件被外部修改").unwrap();
    assert!(matches!(fixture.call(json!({"op":"import","session":session,"path":path,"expected_hash":preview["content_hash"],"expected_revision":preview["expected_revision"]})),Err(Error::Integrity(_))));
    assert_eq!(
        fixture
            .call(json!({"op":"list","session":session,"offset":0,"limit":100}))
            .unwrap(),
        json!([])
    );
}

#[test]
fn desktop_reimport_requires_confirmation_of_the_previewed_revision() {
    let fixture = Fixture::new();
    let session = fixture.create("one");
    let path = fixture.directory.join("input.md");
    fs::write(&path, "# 原始计划").unwrap();
    let preview = fixture
        .call(json!({"op":"preview_import","session":session,"path":path}))
        .unwrap();
    assert!(preview["current_document"].is_null());
    let first = fixture.call(json!({"op":"import","session":session,"path":path,"expected_hash":preview["content_hash"],"expected_revision":0})).unwrap();
    fs::write(&path, "# 外部修改").unwrap();
    let preview = fixture
        .call(json!({"op":"preview_import","session":session,"path":path}))
        .unwrap();
    assert_eq!(preview["current_document"]["body"], "# 原始计划");
    let mut change = json!({"op":"import","session":session,"path":path,"expected_hash":preview["content_hash"],"expected_revision":1});
    assert!(matches!(
        fixture.call(change.clone()),
        Err(Error::ReviewRequired)
    ));
    change["confirm_replace"] = json!(true);
    let updated = fixture.call(change.clone()).unwrap();
    assert_eq!(updated["revision"], 2);
    assert_eq!(fixture.call(change).unwrap()["revision"], 2);
    assert_eq!(fixture.call(json!({"op":"get","session":session,"document_id":first["document_id"],"revision":1})).unwrap()["body"], "# 原始计划");
}
