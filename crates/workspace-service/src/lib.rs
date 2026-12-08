mod activity;
mod dispatch;
mod imports;
mod jobs;
mod maintenance;
mod portable;
pub mod protocol;
mod registry;
pub mod transport;
#[cfg(windows)]
pub mod windows;

pub use maintenance::stop_host;
pub use protocol::{Credential, ServiceError, ServiceResult, PROTOCOL};
pub use registry::Service;

pub fn default_pipe(directory: &std::path::Path) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(directory.to_string_lossy().to_lowercase().as_bytes());
    let suffix: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!(r"\\.\pipe\workspace-{suffix}")
}

/// Bind the single-instance endpoint before initializing credentials or project state.
#[cfg(windows)]
pub async fn run_host(directory: &std::path::Path, pipe: &str) -> ServiceResult<()> {
    let listener = windows::create_pipe(pipe, true)?;
    let service = std::sync::Arc::new(Service::open(directory, pipe)?);
    service.initialize_manager()?;
    transport::serve_bound(service, listener).await
}

#[cfg(windows)]
pub async fn run_portable_host(directory: &std::path::Path, pipe: &str) -> ServiceResult<()> {
    let listener = windows::create_pipe(pipe, true)?;
    let service = std::sync::Arc::new(Service::open_portable(directory, pipe)?);
    service.initialize_manager()?;
    transport::serve_bound(service, listener).await
}
