use super::*;
use crate::workspace::{Request, WorkspaceState};
use std::{fs, thread};

#[test]
fn close_guard_unregister_does_not_disable_new_listener() {
    let state = DesktopState::default();
    assert!(!state.close_guard_ready());
    state.set_close_guard("first".into(), true);
    state.set_close_guard("next".into(), true);
    state.set_close_guard("first".into(), false);
    assert!(state.close_guard_ready());
    state.set_close_guard("next".into(), false);
    assert!(!state.close_guard_ready());
}

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let base =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.agent/tmp/desktop-service-tests");
        fs::create_dir_all(&base).unwrap();
        let root = base
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        Self { root }
    }
    fn controller(&self) -> Controller {
        Controller::new(self.root.clone(), self.root.join("unused.exe")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../.agent/tmp/desktop-service-tests")
            .canonicalize()
            .unwrap();
        assert!(self.root.starts_with(&base) && self.root != base);
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[tokio::test]
async fn settings_persist_offline_without_starting_service() {
    let f = Fixture::new();
    let controller = f.controller();
    let mut settings = controller.preferences().unwrap();
    assert!(settings.start_service_with_app);
    assert!(!settings.launch_at_login);
    settings.start_service_with_app = false;
    settings.restore_last_route = true;
    controller.save_preferences(settings).unwrap();
    let reopened = f.controller();
    assert!(!reopened.preferences().unwrap().start_service_with_app);
    assert!(reopened.preferences().unwrap().restore_last_route);
    assert!(!reopened.preferences().unwrap().launch_at_login);
    assert_eq!(reopened.status().await.unwrap()["state"], "stopped");
    assert_eq!(
        reopened
            .request(json!({"op":"projects"}))
            .await
            .unwrap_err()
            .code,
        "SERVICE_UNAVAILABLE"
    );
    assert!(!f.root.join("service").exists());
    let mut invalid = reopened.preferences().unwrap();
    invalid.version = 2;
    assert!(reopened.save_preferences(invalid).is_err());
    assert_eq!(f.controller().preferences().unwrap().version, 1);
}

#[tokio::test]
async fn corrupt_settings_leave_desktop_available_and_require_explicit_recovery() {
    let f = Fixture::new();
    let file = f.root.join("desktop.json");
    fs::write(&file, "broken settings").unwrap();
    let controller = f.controller();
    assert!(!controller.preferences().unwrap().start_service_with_app);
    assert_eq!(fs::read_to_string(&file).unwrap(), "broken settings");
    assert_eq!(
        controller.status().await.unwrap()["settings_error"]["code"],
        "SETTINGS_RECOVERY"
    );
    controller
        .save_preferences(controller.preferences().unwrap())
        .unwrap();
    assert!(controller.status().await.unwrap()["settings_error"].is_null());
    assert!(fs::read_dir(&f.root).unwrap().flatten().any(|entry| entry
        .file_name()
        .to_string_lossy()
        .starts_with("desktop-recovery-")));
}

#[tokio::test]
async fn desktop_gateway_preserves_scope_close_and_offline_boundaries() {
    let f = Fixture::new();
    let controller = f.controller();
    let root = f.root.join("service");
    let pipe = workspace_service::default_pipe(&root);
    let service = Arc::new(workspace_service::Service::open(&root, &pipe).unwrap());
    service.initialize_manager().unwrap();
    let worker = thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(transport::serve(service))
            .unwrap()
    });
    for _ in 0..100 {
        if controller.status().await.unwrap()["state"] == "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let state = WorkspaceState::default();
    let call = |value| serde_json::from_value::<Request>(value).unwrap();
    let one = state.dispatch(&controller,call(json!({"op":"create","vault":f.root.join("vault"),"project_id":"one","name":"项目一","allow_cloud":false}))).await.unwrap();
    let two = state.dispatch(&controller,call(json!({"op":"create","vault":f.root.join("vault"),"project_id":"two","name":"项目二","allow_cloud":false}))).await.unwrap();
    assert_ne!(one["project_key"], two["project_key"]);
    let write = json!({"op":"save","session":one["session"],"change":{"document_id":"doc","expected_revision":0,"title":"设计","kind":"design","status":"draft","body":"正文","source":null,"idempotency_key":"create"}});
    state.dispatch(&controller, call(write)).await.unwrap();
    assert_eq!(
        state
            .dispatch(
                &controller,
                call(json!({"op":"get","session":one["session"],"document_id":"doc"}))
            )
            .await
            .unwrap()["body"],
        "正文"
    );
    assert_eq!(
        state
            .dispatch(
                &controller,
                call(json!({"op":"get","session":two["session"],"document_id":"doc"}))
            )
            .await
            .unwrap_err()
            .code,
        "NOT_FOUND"
    );
    state
        .dispatch(
            &controller,
            call(json!({"op":"close","session":one["session"]})),
        )
        .await
        .unwrap();
    assert_eq!(controller.status().await.unwrap()["state"], "running");
    assert_eq!(
        state
            .dispatch(
                &controller,
                call(json!({"op":"list","session":one["session"],"offset":0,"limit":10}))
            )
            .await
            .unwrap_err()
            .code,
        "PROJECT_SCOPE_DENIED"
    );
    controller.control("stop").await.unwrap();
    worker.join().unwrap();
    assert_eq!(controller.status().await.unwrap()["state"], "stopped");
    assert_eq!(
        state
            .dispatch(
                &controller,
                call(json!({"op":"list","session":two["session"],"offset":0,"limit":10}))
            )
            .await
            .unwrap_err()
            .code,
        "SERVICE_UNAVAILABLE"
    );
    assert_eq!(controller.status().await.unwrap()["state"], "stopped");
}
