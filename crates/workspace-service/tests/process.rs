#![cfg(windows)]
use serde_json::{json, Value};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};
use workspace_service::{transport, Credential};

struct Fixture {
    root: PathBuf,
    child: Option<Child>,
    manager: Credential,
    pipe: String,
}
impl Fixture {
    async fn new() -> Self {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.agent/tmp/service-tests");
        fs::create_dir_all(&base).unwrap();
        let root = base
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        let pipe = format!(r"\\.\pipe\workspace-test-{}", uuid::Uuid::new_v4());
        let state = root.join("state");
        let result = Command::new(env!("CARGO_BIN_EXE_workspace-service"))
            .args(["init", "--state"])
            .arg(&state)
            .args(["--pipe", &pipe])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let manager = transport::read_credential(&state.join("desktop.credential")).unwrap();
        let mut f = Self {
            root,
            child: None,
            manager,
            pipe,
        };
        f.start().await;
        f
    }
    async fn start(&mut self) {
        self.child = Some(
            Command::new(env!("CARGO_BIN_EXE_workspace-service"))
                .args(["serve", "--state"])
                .arg(self.root.join("state"))
                .args(["--pipe", &self.pipe])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        for _ in 0..100 {
            if transport::request(&self.manager, json!({"op":"status"}))
                .await
                .is_ok()
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("service did not start");
    }
    async fn call(&self, request: Value) -> Value {
        transport::request(&self.manager, request).await.unwrap()
    }
    async fn project(&self, id: &str) -> String {
        self.call(json!({"op":"create_project","vault":self.root.join("vault"),"project_id":id,"name":id})).await["project_key"].as_str().unwrap().into()
    }
    async fn agent(&self, key: &str, ops: Vec<&str>) -> Credential {
        let result = self
            .call(json!({"op":"issue_agent","project_key":key,"operations":ops}))
            .await;
        transport::read_credential(Path::new(result["credential_path"].as_str().unwrap())).unwrap()
    }
    async fn stop(&mut self) {
        self.call(json!({"op":"stop"})).await;
        for _ in 0..100 {
            if self.child.as_mut().unwrap().try_wait().unwrap().is_some() {
                self.child = None;
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("service did not stop");
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.agent/tmp/service-tests")
            .canonicalize()
            .unwrap();
        assert!(self.root.starts_with(&base) && self.root != base);
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn document(id: &str, revision: i64, kind: &str, status: &str) -> Value {
    json!({"op":"document","change":{"document_id":id,"expected_revision":revision,"title":id,"kind":kind,"status":status,"body":format!("revision {revision}"),"source":null}})
}

#[tokio::test]
async fn installer_helper_waits_for_exit_and_preserves_state() {
    let mut f = Fixture::new().await;
    let state = f.root.join("state");
    let credential = fs::read(state.join("desktop.credential")).unwrap();
    let key = f.project("kept").await;
    workspace_service::stop_host(&state).await.unwrap();
    assert!(f.child.as_mut().unwrap().try_wait().unwrap().is_some());
    f.child = None;
    assert_eq!(
        fs::read(state.join("desktop.credential")).unwrap(),
        credential
    );
    workspace_service::stop_host(&state).await.unwrap();
    f.start().await;
    assert!(f
        .call(json!({"op":"projects"}))
        .await
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["project_key"] == key));
    f.stop().await;
}
fn prepare(project: &str, key: &str, operation: Value) -> Value {
    json!({"op":"agent","project_id":project,"command":{"method":"prepare","request":{"reason":"验证服务写入边界","changes":{"idempotency_key":key,"actor":"local_review","operations":[operation]}}}})
}

#[tokio::test]
async fn process_identity_approval_replay_revocation_stop_and_restart() {
    let mut f = Fixture::new().await;
    let key = f.project("one").await;
    let _other = f.project("two").await;
    let agent = f.agent(&key, vec!["document"]).await;
    let read = json!({"op":"agent","project_id":"one","command":{"method":"read","command":{"method":"bootstrap"}}});
    assert_eq!(
        transport::request(&agent, read.clone()).await.unwrap()["project_id"],
        "one"
    );
    assert_eq!(
        transport::request(&agent, json!({"op":"projects"}))
            .await
            .unwrap_err()
            .code,
        "MANAGEMENT_DENIED"
    );
    let mut foreign = read.clone();
    foreign["project_id"] = "two".into();
    assert_eq!(
        transport::request(&agent, foreign).await.unwrap_err().code,
        "PROJECT_SCOPE_DENIED"
    );
    let mut forged = agent.clone();
    forged.secret = "local_review".into();
    assert_eq!(
        transport::request(&forged, read.clone())
            .await
            .unwrap_err()
            .code,
        "AUTHENTICATION_FAILED"
    );

    f.call(json!({"op":"project","project_key":key,"command":{"method":"apply","changeset":{"idempotency_key":"seed","actor":"user","operations":[document("rule",0,"constraint","accepted")]}}})).await;
    let pending = transport::request(
        &agent,
        prepare(
            "one",
            "write-rule",
            document("rule", 1, "constraint", "accepted"),
        ),
    )
    .await
    .unwrap();
    let intent = pending["intent_id"].as_str().unwrap();
    assert_eq!(pending["state"], "pending");
    let execute =
        json!({"op":"agent","project_id":"one","command":{"method":"execute","intent_id":intent}});
    assert_eq!(
        transport::request(&agent, execute.clone())
            .await
            .unwrap_err()
            .code,
        "APPROVAL_REQUIRED"
    );
    f.call(json!({"op":"project","project_key":key,"command":{"method":"review_operation","intent_id":intent,"approve":true,"note":"批准固定载荷"}})).await;
    let first = transport::request(&agent, execute.clone()).await.unwrap();
    assert_eq!(transport::request(&agent, execute).await.unwrap(), first);

    f.call(json!({"op":"archive_project","project_key":key,"archived":true}))
        .await;
    assert!(transport::request(&agent, read.clone()).await.is_ok());
    assert_eq!(
        transport::request(
            &agent,
            prepare("one", "paused", document("a", 0, "design", "draft"))
        )
        .await
        .unwrap_err()
        .code,
        "WRITES_PAUSED"
    );
    f.call(json!({"op":"archive_project","project_key":key,"archived":false}))
        .await;
    f.call(json!({"op":"revoke","principal_id":agent.principal_id}))
        .await;
    assert_eq!(
        transport::request(&agent, read.clone())
            .await
            .unwrap_err()
            .code,
        "AUTHENTICATION_FAILED"
    );
    f.stop().await;
    assert_eq!(
        transport::request(&f.manager, json!({"op":"status"}))
            .await
            .unwrap_err()
            .code,
        "SERVICE_UNAVAILABLE"
    );
    f.start().await;
    assert_eq!(
        f.call(json!({"op":"projects"}))
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        transport::request(&agent, read).await.unwrap_err().code,
        "AUTHENTICATION_FAILED"
    );
    f.stop().await;
}

#[tokio::test]
async fn single_instance_and_protected_credential_storage() {
    let mut f = Fixture::new().await;
    let encrypted = fs::read(f.root.join("state/desktop.credential")).unwrap();
    assert!(!String::from_utf8_lossy(&encrypted).contains(&f.manager.secret));
    let mut duplicate = Command::new(env!("CARGO_BIN_EXE_workspace-service"))
        .args(["serve", "--state"])
        .arg(f.root.join("state"))
        .args(["--pipe", &f.pipe])
        .creation_flags(0x08000000)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if let Some(status) = duplicate.try_wait().unwrap() {
            assert!(!status.success());
            f.stop().await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = duplicate.kill();
    let _ = duplicate.wait();
    panic!("duplicate service kept running");
}

async fn wait_job(f: &Fixture, key: &str, job: &Value) -> Value {
    for _ in 0..200 {
        let value = f
            .call(
                json!({"op":"maintenance","action":"get","project_key":key,"job_id":job["job_id"]}),
            )
            .await;
        if matches!(
            value["state"].as_str(),
            Some("succeeded" | "failed" | "cancelled")
        ) {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("maintenance job did not settle");
}

#[tokio::test]
async fn import_preflight_source_drift_readback_restore_and_project_lifecycle() {
    let mut f = Fixture::new().await;
    let key = f.project("import-test").await;
    let source = f.root.join("task.md");
    fs::write(&source, "# Import task\nCheck evidence.").unwrap();
    let manifest = f.root.join("import.json");
    let mut contents = json!({"version":1,"documents":[{"document_id":"task-a","path":source,"kind":"task"}],
        "relations":[{"relation_id":"edge-a","expected_revision":0,"source_id":"task-a","target_id":"missing","kind":"relates_to","active":true}]});
    fs::write(&manifest, serde_json::to_vec(&contents).unwrap()).unwrap();
    let prepare = json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"import","manifest":manifest}});
    assert!(transport::request(&f.manager, prepare.clone())
        .await
        .is_err());
    let bootstrap = json!({"op":"project","project_key":key,"command":{"method":"read","command":{"method":"bootstrap"}}});
    assert_eq!(f.call(bootstrap.clone()).await["project_sequence"], 0);
    contents["documents"]
        .as_array_mut()
        .unwrap()
        .push(json!({"document_id":"design-a","path":source,"kind":"design"}));
    contents["relations"][0]["target_id"] = json!("design-a");
    contents["tasks"] = json!([{"task_id":"task-a","expected_revision":0,"document_revision":1,"status":"todo","acceptance":[{"id":"check","description":"User checks evidence","requires_user":true}],"results":[],"blocked_reason":null}]);
    fs::write(&manifest, serde_json::to_vec(&contents).unwrap()).unwrap();
    let job = f.call(prepare.clone()).await;
    assert_eq!(job["baseline"]["import"]["validated"], true);
    fs::write(&source, "# Changed after preview").unwrap();
    let start = json!({"op":"maintenance","action":"start","project_key":key,"job_id":job["job_id"],"hash":job["hash"]});
    f.call(start.clone()).await;
    assert_eq!(wait_job(&f, &key, &job).await["state"], "failed");
    assert_eq!(f.call(bootstrap.clone()).await["project_sequence"], 0);
    fs::write(&source, "# Import task\nCheck evidence.").unwrap();
    f.call(start).await;
    let done = wait_job(&f, &key, &job).await;
    assert_eq!(done["state"], "succeeded", "{done}");
    assert_eq!(done["receipt"]["readback_verified"], true);
    assert!(!done["receipt"]["handoff"].is_null());
    let agent = f.agent(&key, vec![]).await;
    let task = f.call(json!({"op":"project","project_key":key,"command":{"method":"read","command":{"method":"task_get","task_id":"task-a","revision":null}}})).await;
    assert_eq!(task["task"]["status"], "todo");
    assert_eq!(task["task"]["user_reviewed"], false);

    let backup = f.root.join("snapshot");
    let job = f.call(json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"backup","output":backup}})).await;
    f.call(json!({"op":"maintenance","action":"start","project_key":key,"job_id":job["job_id"],"hash":job["hash"]})).await;
    assert_eq!(wait_job(&f, &key, &job).await["state"], "succeeded");
    let restored = f.root.join("restored");
    let job = f.call(json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"restore","snapshot":backup,"output":restored}})).await;
    f.call(json!({"op":"maintenance","action":"start","project_key":key,"job_id":job["job_id"],"hash":job["hash"]})).await;
    assert_eq!(wait_job(&f, &key, &job).await["state"], "succeeded");
    assert!(restored
        .join("projects/import-test/project.sqlite")
        .is_file());

    let sequence = f.call(bootstrap.clone()).await["project_sequence"].clone();
    f.call(json!({"op":"rename_project","project_key":key,"name":"Renamed","expected_sequence":sequence})).await;
    assert!(transport::request(
        &f.manager,
        json!({"op":"rename_project","project_key":key,"name":"Stale","expected_sequence":sequence})
    )
    .await
    .is_err());
    assert_eq!(f.call(bootstrap).await["name"], "Renamed");
    f.call(json!({"op":"unregister_project","project_key":key}))
        .await;
    assert!(f
        .call(json!({"op":"projects"}))
        .await
        .as_array()
        .unwrap()
        .is_empty());
    assert!(transport::request(&agent,json!({"op":"agent","project_id":"import-test","command":{"method":"read","command":{"method":"bootstrap"}}})).await.is_err());
    let registered = f.call(json!({"op":"register_project","vault":f.root.join("vault"),"project_id":"import-test"})).await;
    assert_eq!(registered["project_key"], key);
    assert_eq!(registered["name"], "Renamed");
    f.stop().await;
}

#[tokio::test]
async fn maintenance_is_frozen_incremental_recoverable_and_migrates_all_projects() {
    let mut f = Fixture::new().await;
    let key = f.project("one").await;
    let other = f.project("two").await;
    let mut sources = Vec::new();
    for index in 0..20 {
        let path = f.root.join(format!("source-{index}.md"));
        fs::write(&path, format!("# Source {index}\nOriginal body {index}")).unwrap();
        sources.push(json!({"document_id":format!("doc-{index}"),"path":path,"kind":"design"}));
    }
    let manifest = f.root.join("manifest.json");
    fs::write(
        &manifest,
        serde_json::to_vec(&json!({"version":1,"documents":sources})).unwrap(),
    )
    .unwrap();
    let import = f.call(json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"import","manifest":manifest}})).await;
    assert_eq!(import["state"], "prepared");
    assert_eq!(import["baseline"]["import"]["batch_count"], 2);
    assert!(import["baseline"]["import"]["batches"].is_null());
    let wrong = transport::request(&f.manager,json!({"op":"maintenance","action":"start","project_key":key,"job_id":import["job_id"],"hash":"wrong"})).await;
    assert!(wrong.is_err());
    f.call(json!({"op":"maintenance","action":"start","project_key":key,"job_id":import["job_id"],"hash":import["hash"]})).await;
    let completed = wait_job(&f, &key, &import).await;
    assert_eq!(completed["state"], "succeeded", "{completed}");
    assert_eq!(completed["receipt"]["completed"], 2);
    let before = f.call(json!({"op":"project","project_key":key,"command":{"method":"read","command":{"method":"bootstrap"}}})).await["project_sequence"].clone();
    f.call(json!({"op":"maintenance","action":"start","project_key":key,"job_id":import["job_id"],"hash":import["hash"]})).await;
    assert_eq!(before,f.call(json!({"op":"project","project_key":key,"command":{"method":"read","command":{"method":"bootstrap"}}})).await["project_sequence"]);

    // Re-import after both sides changed requires an explicit conflict choice.
    f.call(json!({"op":"project","project_key":key,"command":{"method":"apply","changeset":{"idempotency_key":"library-change","actor":"user","operations":[document("doc-0",1,"design","draft")]}}})).await;
    fs::write(f.root.join("source-0.md"), "# Source 0\nChanged file").unwrap();
    let conflict = f.call(json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"import","manifest":manifest}})).await;
    assert_eq!(conflict["baseline"]["import"]["unresolved"], true);
    assert!(transport::request(&f.manager,json!({"op":"maintenance","action":"start","project_key":key,"job_id":conflict["job_id"],"hash":conflict["hash"]})).await.is_err());

    let output = f.root.join("migrated");
    let migration = f.call(json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"migrate","output":output}})).await;
    assert_eq!(
        migration["baseline"]["projects"].as_array().unwrap().len(),
        2
    );
    f.call(json!({"op":"maintenance","action":"start","project_key":key,"job_id":migration["job_id"],"hash":migration["hash"]})).await;
    let migrated = wait_job(&f, &key, &migration).await;
    assert_eq!(migrated["state"], "succeeded", "{migrated}");
    let projects = f.call(json!({"op":"projects"})).await;
    assert!(projects
        .as_array()
        .unwrap()
        .iter()
        .all(|p| Path::new(p["vault"].as_str().unwrap()) == output.canonicalize().unwrap()));
    assert!(f.root.join("vault/projects/one/project.sqlite").is_file());
    assert_eq!(f.call(json!({"op":"project","project_key":other,"command":{"method":"read","command":{"method":"bootstrap"}}})).await["project_id"],"two");

    let audit = f.call(json!({"op":"maintenance","action":"prepare","project_key":key,"spec":{"kind":"audit"}})).await;
    f.call(json!({"op":"pause","paused":true})).await;
    f.call(json!({"op":"maintenance","action":"start","project_key":key,"job_id":audit["job_id"],"hash":audit["hash"]})).await;
    f.stop().await;
    f.start().await;
    assert_eq!(
        f.call(json!({"op":"status"})).await["state"],
        "write_paused"
    );
    assert_eq!(
        f.call(
            json!({"op":"maintenance","action":"get","project_key":key,"job_id":audit["job_id"]})
        )
        .await["state"],
        "paused"
    );
    f.call(json!({"op":"pause","paused":false})).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        f.call(
            json!({"op":"maintenance","action":"get","project_key":key,"job_id":audit["job_id"]})
        )
        .await["state"],
        "paused"
    );
    f.stop().await;
}
