use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{Emitter, Manager, State};
use workspace_service::{transport, Credential, ServiceError, ServiceResult};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub version: u32,
    pub start_service_with_app: bool,
    pub launch_at_login: bool,
    pub keep_tray: bool,
    pub restore_last_route: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: 1,
            start_service_with_app: true,
            launch_at_login: false,
            keep_tray: true,
            restore_last_route: false,
        }
    }
}

#[derive(Clone, Default)]
pub struct DesktopState(
    Arc<Mutex<Option<Arc<Controller>>>>,
    Arc<Mutex<Option<String>>>,
);

pub struct Controller {
    root: PathBuf,
    executable: PathBuf,
    preferences: Mutex<Preferences>,
    settings_error: Mutex<Option<Value>>,
    controls: tokio::sync::Mutex<()>,
    startup_error: Mutex<Option<Value>>,
    control_phase: Mutex<Option<&'static str>>,
}

fn fault(message: &str) -> ServiceError {
    ServiceError::new("DESKTOP_STATE", message)
}

impl DesktopState {
    pub fn close_guard_ready(&self) -> bool {
        self.1.lock().is_ok_and(|value| value.is_some())
    }

    pub fn set_close_guard(&self, token: String, ready: bool) {
        if let Ok(mut value) = self.1.lock() {
            if ready {
                *value = Some(token);
            } else if value.as_ref() == Some(&token) {
                *value = None;
            }
        }
    }
    pub fn initialize(&self, root: PathBuf, executable: PathBuf) -> ServiceResult<Arc<Controller>> {
        let controller = Arc::new(Controller::new(root, executable)?);
        *self
            .0
            .lock()
            .map_err(|_| fault("desktop state unavailable"))? = Some(controller.clone());
        Ok(controller)
    }
    pub fn controller(&self) -> ServiceResult<Arc<Controller>> {
        self.0
            .lock()
            .map_err(|_| fault("desktop state unavailable"))?
            .clone()
            .ok_or_else(|| fault("desktop is initializing"))
    }
}

impl Controller {
    pub fn new(root: PathBuf, executable: PathBuf) -> ServiceResult<Self> {
        let file = root.join("desktop.json");
        let loaded = (|| -> ServiceResult<Preferences> {
            if file.exists() {
                if std::fs::metadata(&file)?.len() > 16384 {
                    return Err(fault("desktop settings exceed size limit"));
                }
                let bytes = std::fs::read(file)?;
                if bytes.len() > 16384 {
                    return Err(fault("desktop settings exceed size limit"));
                }
                let value: Preferences = serde_json::from_slice(&bytes)?;
                if value.version != 1 {
                    return Err(fault("unsupported desktop settings version"));
                }
                Ok(value)
            } else {
                Ok(Preferences::default())
            }
        })();
        let (preferences, settings_error) = match loaded {
            Ok(value) => (value, None),
            Err(error) => (
                Preferences {
                    start_service_with_app: false,
                    ..Preferences::default()
                },
                Some(
                    json!({"code":"SETTINGS_RECOVERY","message":format!("桌面设置读取失败，原文件保留；本次不自动启动服务。{}", error.message)}),
                ),
            ),
        };
        Ok(Self {
            root,
            executable,
            preferences: Mutex::new(preferences),
            settings_error: Mutex::new(settings_error),
            controls: tokio::sync::Mutex::new(()),
            startup_error: Mutex::new(None),
            control_phase: Mutex::new(None),
        })
    }

    pub fn preferences(&self) -> ServiceResult<Preferences> {
        Ok(self
            .preferences
            .lock()
            .map_err(|_| fault("settings unavailable"))?
            .clone())
    }

    pub fn save_preferences(&self, next: Preferences) -> ServiceResult<Preferences> {
        if next.version != 1 {
            return Err(fault("unsupported settings version"));
        }
        let mut current = self
            .preferences
            .lock()
            .map_err(|_| fault("settings unavailable"))?;
        std::fs::create_dir_all(&self.root)?;
        if self
            .settings_error
            .lock()
            .map_err(|_| fault("settings state unavailable"))?
            .is_some()
            && self.root.join("desktop.json").exists()
        {
            std::fs::copy(
                self.root.join("desktop.json"),
                self.root
                    .join(format!("desktop-recovery-{}.json", uuid::Uuid::new_v4())),
            )?;
        }
        let temporary = self
            .root
            .join(format!(".desktop-{}.tmp", uuid::Uuid::new_v4()));
        let bytes = serde_json::to_vec_pretty(&next)?;
        {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        if next.launch_at_login != current.launch_at_login {
            if let Err(error) = set_login_startup(next.launch_at_login, &self.executable) {
                let _ = std::fs::remove_file(&temporary);
                return Err(error);
            }
        }
        if let Err(error) = std::fs::rename(&temporary, self.root.join("desktop.json")) {
            if next.launch_at_login != current.launch_at_login {
                let _ = set_login_startup(current.launch_at_login, &self.executable);
            }
            let _ = std::fs::remove_file(&temporary);
            return Err(error.into());
        }
        *current = next.clone();
        *self
            .settings_error
            .lock()
            .map_err(|_| fault("settings state unavailable"))? = None;
        Ok(next)
    }

    fn credential(&self) -> ServiceResult<Credential> {
        transport::read_credential(&self.root.join("service/desktop.credential"))
    }

    pub async fn request(&self, request: Value) -> ServiceResult<Value> {
        if !self.root.join("service/desktop.credential").is_file() {
            return Err(ServiceError::new(
                "SERVICE_UNAVAILABLE",
                "服务未启动，请在服务页面启动",
            ));
        }
        transport::request(&self.credential()?, request).await
    }

    pub async fn status(&self) -> ServiceResult<Value> {
        let mut status = self.remote_status().await?;
        if let Some(error) = self
            .settings_error
            .lock()
            .map_err(|_| fault("settings state unavailable"))?
            .as_ref()
        {
            status["settings_error"] = error.clone();
        }
        if let Some(phase) = *self
            .control_phase
            .lock()
            .map_err(|_| fault("control state unavailable"))?
        {
            if status["state"] == "stopped" {
                status["state"] = json!(phase);
            }
        }
        if let Some(error) = self
            .startup_error
            .lock()
            .map_err(|_| fault("startup state unavailable"))?
            .as_ref()
        {
            status["startup_error"] = error.clone();
        }
        Ok(status)
    }

    async fn remote_status(&self) -> ServiceResult<Value> {
        if !self.root.join("service/desktop.credential").is_file() {
            return Ok(json!({"state":"stopped","protocol":workspace_service::PROTOCOL}));
        }
        match self.request(json!({"op":"status"})).await {
            Err(error) if error.code == "SERVICE_UNAVAILABLE" => {
                Ok(json!({"state":"stopped","protocol":workspace_service::PROTOCOL}))
            }
            Err(error) if error.code == "SERVICE_STOPPING" => {
                Ok(json!({"state":"stopping","protocol":workspace_service::PROTOCOL}))
            }
            result => result,
        }
    }

    async fn start_unlocked(&self) -> ServiceResult<Value> {
        let status = self.remote_status().await?;
        if status["state"] != "stopped" {
            return Ok(status);
        }
        let pipe = if self.root.join("service/desktop.credential").exists() {
            self.credential()?.pipe
        } else {
            workspace_service::default_pipe(&self.root.join("service"))
        };
        let mut command = std::process::Command::new(&self.executable);
        command
            .arg("--agent-service")
            .arg("--state")
            .arg(self.root.join("service"))
            .arg("--pipe")
            .arg(pipe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000 | 0x00000200);
        }
        let mut child = command.spawn()?;
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            match self.remote_status().await {
                Ok(status) if status["state"] != "stopped" => return Ok(status),
                Err(error) if error.code != "SERVICE_UNAVAILABLE" && error.code != "SERVICE_IO" => {
                    return Err(error)
                }
                _ => {}
            }
            if child.try_wait()?.is_some() {
                // A concurrent desktop may have acquired the endpoint first.
                let status = self.remote_status().await?;
                if status["state"] != "stopped" {
                    return Ok(status);
                }
                return Err(ServiceError::new(
                    "SERVICE_START_FAILED",
                    "后台进程退出；请检查程序文件和服务目录权限",
                ));
            }
        }
        Err(ServiceError::new(
            "SERVICE_START_TIMEOUT",
            "服务尚未完成启动；可重新连接查看，勿重复启动",
        ))
    }

    async fn stop_unlocked(&self) -> ServiceResult<Value> {
        let status = self.remote_status().await?;
        if status["state"] == "stopped" {
            return Ok(status);
        }
        if status["state"] != "stopping" {
            self.request(json!({"op":"stop"})).await?;
        }
        for _ in 0..300 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let status = self.remote_status().await?;
            if status["state"] == "stopped" {
                return Ok(status);
            }
        }
        Err(ServiceError::new(
            "SERVICE_STOP_TIMEOUT",
            "服务仍在排空操作，请稍后重新连接查看",
        ))
    }

    pub async fn control(&self, action: &str) -> ServiceResult<Value> {
        let _guard = self.controls.lock().await;
        *self
            .startup_error
            .lock()
            .map_err(|_| fault("startup state unavailable"))? = None;
        *self
            .control_phase
            .lock()
            .map_err(|_| fault("control state unavailable"))? = Some(if action == "stop" {
            "stopping"
        } else {
            "starting"
        });
        let result = async {
            match action {
                "start" => self.start_unlocked().await,
                "stop" => self.stop_unlocked().await,
                "restart" => {
                    self.stop_unlocked().await?;
                    self.start_unlocked().await
                }
                _ => Err(fault("unknown service action")),
            }
        }
        .await;
        *self
            .control_phase
            .lock()
            .map_err(|_| fault("control state unavailable"))? = None;
        *self
            .startup_error
            .lock()
            .map_err(|_| fault("startup state unavailable"))? =
            result.as_ref().err().map(ServiceError::value);
        result
    }
}

#[cfg(windows)]
fn set_login_startup(enabled: bool, executable: &Path) -> ServiceResult<()> {
    use windows_sys::Win32::System::Registry::*;
    let key_name: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "WorkspaceDesktop\0".encode_utf16().collect();
    let mut key = std::ptr::null_mut();
    unsafe {
        let result = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key_name.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        );
        if result != 0 {
            return Err(std::io::Error::from_raw_os_error(result as i32).into());
        }
        let result = if enabled {
            let command: Vec<u16> = format!("\"{}\"\0", executable.display())
                .encode_utf16()
                .collect();
            RegSetValueExW(
                key,
                value_name.as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, value_name.as_ptr())
        };
        RegCloseKey(key);
        if result != 0 && (result != 2 || enabled) {
            return Err(std::io::Error::from_raw_os_error(result as i32).into());
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn set_login_startup(_: bool, _: &Path) -> ServiceResult<()> {
    Err(fault("Windows login startup is unavailable"))
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum DesktopRequest {
    Settings,
    SaveSettings { settings: Preferences },
    Status,
    Control { action: String },
    Service { request: Value },
    Quit,
    CloseGuard { token: String, ready: bool },
    FinishClose { quit: bool },
    TrayLayout { height: u32 },
}

#[tauri::command]
pub async fn desktop_request(
    window: tauri::Window,
    state: State<'_, DesktopState>,
    request: DesktopRequest,
) -> Result<Value, Value> {
    if !["main", "tray"].contains(&window.label()) {
        return Err(fault("window not allowed").value());
    }
    if let DesktopRequest::TrayLayout { height } = request {
        if window.label() != "tray" || !(64..=1024).contains(&height) {
            return Err(fault("invalid tray layout").value());
        }
        window
            .set_size(tauri::LogicalSize::new(280.0, f64::from(height)))
            .map_err(|error| fault(&error.to_string()).value())?;
        window
            .state::<crate::tray_position::TrayLayout>()
            .set_height(height);
        return Ok(Value::Null);
    }
    if let DesktopRequest::CloseGuard { ref token, ready } = request {
        if window.label() != "main" {
            return Err(fault("close guard requires the main window").value());
        }
        state.set_close_guard(token.clone(), ready);
        return Ok(Value::Null);
    }
    let controller = state.controller().map_err(|error| error.value())?;
    let result = match request {
        DesktopRequest::Settings => controller
            .preferences()
            .and_then(|value| serde_json::to_value(value).map_err(Into::into)),
        DesktopRequest::SaveSettings { settings } => {
            if window.label() != "main" {
                return Err(fault("settings require the main window").value());
            }
            controller
                .save_preferences(settings)
                .and_then(|value| serde_json::to_value(value).map_err(Into::into))
        }
        DesktopRequest::Status => controller.status().await,
        DesktopRequest::Control { action } => controller.control(&action).await,
        DesktopRequest::Service { request } => {
            if window.label() == "tray"
                && !(request["op"] == "pause" || request["op"] == "projects")
            {
                return Err(fault("open the main window for project management").value());
            }
            controller.request(request).await
        }
        DesktopRequest::Quit => {
            if state.close_guard_ready() {
                window
                    .app_handle()
                    .emit_to("main", "desktop-close-requested", "quit")
                    .map_err(|e| fault(&e.to_string()).value())?;
            } else {
                window.app_handle().exit(0);
            }
            Ok(Value::Null)
        }
        DesktopRequest::CloseGuard { .. } => unreachable!(),
        DesktopRequest::TrayLayout { .. } => unreachable!(),
        DesktopRequest::FinishClose { quit } => {
            if window.label() != "main" {
                return Err(fault("close confirmation requires the main window").value());
            }
            if quit || !controller.preferences().map_err(|e| e.value())?.keep_tray {
                window.app_handle().exit(0);
            } else {
                window.hide().map_err(|e| fault(&e.to_string()).value())?;
            }
            Ok(Value::Null)
        }
    };
    result.map_err(|error| error.value())
}

pub fn service_mode() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--agent-service") {
        return false;
    }
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        if args.next().as_deref() != Some("--state") {
            return Err("missing service state".into());
        }
        let root = PathBuf::from(args.next().ok_or("missing service state path")?);
        if args.next().as_deref() != Some("--pipe") {
            return Err("missing service endpoint".into());
        }
        let pipe = args.next().ok_or("missing service endpoint name")?;
        if args.next().is_some() {
            return Err("unexpected service arguments".into());
        }
        #[cfg(windows)]
        tokio::runtime::Runtime::new()?
            .block_on(workspace_service::run_portable_host(&root, &pipe))?;
        #[cfg(not(windows))]
        return Err("Windows required".into());
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("workspace service: {error}");
        std::process::exit(1);
    }
    true
}

pub fn setup(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let executable = std::env::current_exe()?;
    let controller = app
        .state::<DesktopState>()
        .initialize(crate::storage_paths::data_root(&executable)?, executable)?;
    if controller.preferences()?.start_service_with_app {
        tauri::async_runtime::spawn(async move {
            let _ = controller.control("start").await;
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
