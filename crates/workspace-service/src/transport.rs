use crate::{protocol::*, Service};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub fn write_credential(path: &Path, credential: &Credential) -> ServiceResult<()> {
    let bytes = serde_json::to_vec(credential)?;
    #[cfg(windows)]
    let bytes = crate::windows::protect(&bytes)?;
    #[cfg(not(windows))]
    return Err(ServiceError::new(
        "UNSUPPORTED_PLATFORM",
        "credential storage requires Windows",
    ));
    #[cfg(windows)]
    {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(())
    }
}
pub fn read_credential(path: &Path) -> ServiceResult<Credential> {
    if fs::metadata(path)?.len() > 16384 {
        return Err(ServiceError::new(
            "INVALID_CREDENTIAL",
            "credential file exceeds limit",
        ));
    }
    let bytes = fs::read(path)?;
    #[cfg(windows)]
    let bytes = crate::windows::unprotect(&bytes)?;
    #[cfg(not(windows))]
    return Err(ServiceError::new(
        "UNSUPPORTED_PLATFORM",
        "credential storage requires Windows",
    ));
    #[cfg(windows)]
    {
        Ok(serde_json::from_slice(&bytes)?)
    }
}

async fn read_frame(stream: &mut (impl AsyncRead + Unpin)) -> ServiceResult<Vec<u8>> {
    let size = stream.read_u32_le().await? as usize;
    if size == 0 || size > MAX_FRAME {
        return Err(ServiceError::new(
            "FRAME_TOO_LARGE",
            "invalid IPC frame length",
        ));
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).await?;
    Ok(bytes)
}
async fn write_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    value: &impl serde::Serialize,
) -> ServiceResult<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_FRAME {
        return Err(ServiceError::new(
            "FRAME_TOO_LARGE",
            "response exceeds IPC limit",
        ));
    }
    stream.write_u32_le(bytes.len() as u32).await?;
    stream.write_all(&bytes).await?;
    stream.flush().await?;
    Ok(())
}

#[cfg(windows)]
pub async fn request(credential: &Credential, request: Value) -> ServiceResult<Value> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let exchange = async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        let mut pipe = loop {
            match ClientOptions::new().open(&credential.pipe) {
                Ok(pipe) => break pipe,
                Err(error)
                    if error.raw_os_error() == Some(231)
                        && tokio::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(Duration::from_millis(20)).await
                }
                Err(error) => {
                    return Err(ServiceError::new("SERVICE_UNAVAILABLE", error.to_string()))
                }
            }
        };
        write_frame(
            &mut pipe,
            &Envelope {
                protocol: PROTOCOL,
                principal_id: credential.principal_id.clone(),
                secret: credential.secret.clone(),
                request,
            },
        )
        .await?;
        let value: Value = serde_json::from_slice(&read_frame(&mut pipe).await?)?;
        if let Some(error) = value.get("error") {
            return Err(serde_json::from_value(error.clone())?);
        }
        Ok(value["result"].clone())
    };
    tokio::time::timeout(Duration::from_secs(60), exchange)
        .await
        .map_err(|_| {
            ServiceError::new(
                "SERVICE_TIMEOUT",
                "service response timed out; read current state before retrying",
            )
        })?
}

#[cfg(windows)]
pub async fn serve(service: Arc<Service>) -> ServiceResult<()> {
    let listener = crate::windows::create_pipe(&service.pipe, true)?;
    serve_bound(service, listener).await
}

#[cfg(windows)]
pub async fn serve_bound(
    service: Arc<Service>,
    mut listener: tokio::net::windows::named_pipe::NamedPipeServer,
) -> ServiceResult<()> {
    let mut workers = tokio::task::JoinSet::new();
    let mut maintenance_tick = tokio::time::interval(Duration::from_millis(50));
    let capacity = Arc::new(tokio::sync::Semaphore::new(64));
    loop {
        tokio::select! {
            connected=listener.connect()=>{
                connected?;
                let connection=listener;
                listener=crate::windows::create_pipe(&service.pipe,false)?;
                let Ok(permit)=capacity.clone().try_acquire_owned() else {drop(connection);continue;};
                let service=service.clone();
                workers.spawn(async move {
                    let _permit=permit;
                    let mut connection=connection;
                    let bytes=tokio::time::timeout(Duration::from_secs(10),read_frame(&mut connection)).await;
                    let result=match bytes {
                        Ok(Ok(bytes))=>match serde_json::from_slice::<Envelope>(&bytes) {
                            Ok(envelope)=>{
                                service.active.fetch_add(1,Ordering::AcqRel);
                                let owned=service.clone();
                                let result=tokio::task::spawn_blocking(move ||owned.dispatch(envelope)).await
                                    .unwrap_or_else(|_|Err(ServiceError::new("SERVICE_WORKER","request worker failed")));
                                service.active.fetch_sub(1,Ordering::AcqRel);result
                            }
                            Err(error)=>Err(error.into()),
                        },
                        Ok(Err(error))=>Err(error),
                        Err(_)=>Err(ServiceError::new("SERVICE_TIMEOUT","request frame timed out")),
                    };
                    let response=match result {Ok(value)=>json!({"result":value}),Err(error)=>json!({"error":error})};
                    let _=tokio::time::timeout(Duration::from_secs(10),write_frame(&mut connection,&response)).await;
                });
            }
            _=maintenance_tick.tick()=>{if service.is_stopping(){break;} service.kick_jobs();}
            Some(_)=workers.join_next(),if !workers.is_empty()=>{}
        }
        if service.is_stopping() {
            break;
        }
    }
    drop(listener);
    while workers.join_next().await.is_some() {}
    Ok(())
}
