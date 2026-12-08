use crate::{transport, ServiceError, ServiceResult};
use serde_json::json;
use std::{path::Path, time::Duration};

/// Installer-only drain: no service startup, force-kill, settings or credential rewrite.
pub async fn stop_host(directory: &Path) -> ServiceResult<()> {
    tokio::time::timeout(Duration::from_secs(45), stop(directory))
        .await
        .map_err(|_| {
            ServiceError::new(
                "SERVICE_STOP_TIMEOUT",
                "Service is still draining; close Workspace and retry",
            )
        })?
}

async fn stop(directory: &Path) -> ServiceResult<()> {
    let path = directory.join("desktop.credential");
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => {
            result?;
        }
    }
    let credential = transport::read_credential(&path)?;
    let status = match transport::request(&credential, json!({"op":"status"})).await {
        Err(error) if error.code == "SERVICE_UNAVAILABLE" => return Ok(()),
        result => result?,
    };
    #[cfg(windows)]
    let process = Process::open(status["pid"].as_u64().ok_or_else(|| {
        ServiceError::new("SERVICE_STATUS", "Service did not report a process ID")
    })?)?;
    match transport::request(&credential, json!({"op":"stop"})).await {
        Err(error) if error.code == "SERVICE_UNAVAILABLE" || error.code == "SERVICE_STOPPING" => {}
        result => {
            result?;
        }
    }
    loop {
        #[cfg(windows)]
        if process.exited()? {
            return Ok(());
        }
        #[cfg(not(windows))]
        if let Err(error) = transport::request(&credential, json!({"op":"status"})).await {
            if error.code == "SERVICE_UNAVAILABLE" {
                return Ok(());
            }
            if error.code != "SERVICE_STOPPING" {
                return Err(error);
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(windows)]
struct Process(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Process {
    fn open(pid: u64) -> ServiceResult<Self> {
        use windows_sys::Win32::{
            Foundation::ERROR_INVALID_PARAMETER,
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE},
        };
        let pid = u32::try_from(pid)
            .map_err(|_| ServiceError::new("SERVICE_STATUS", "Invalid service process ID"))?;
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                return Ok(Self(handle));
            }
            return Err(error.into());
        }
        Ok(Self(handle))
    }
    fn exited(&self) -> ServiceResult<bool> {
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::WaitForSingleObject,
        };
        if self.0.is_null() {
            return Ok(true);
        }
        match unsafe { WaitForSingleObject(self.0, 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(std::io::Error::last_os_error().into()),
        }
    }
}

#[cfg(windows)]
impl Drop for Process {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn fresh_install_does_not_create_state() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.agent/tmp")
            .join(uuid::Uuid::new_v4().to_string());
        stop_host(&root).await.unwrap();
        assert!(!root.exists());
    }
}
