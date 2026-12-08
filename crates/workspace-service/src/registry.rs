use crate::{protocol::*, ServiceResult};
use plan_core::{
    storage::{Store, WriteIdentity},
    Access,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    #[test]
    fn idle_connections_are_bounded_without_caching_identity_or_write_permission() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.agent/tmp");
        fs::create_dir_all(&base).unwrap();
        let root = base
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        let service = Service::open(root.join("state"), r"\\.\pipe\anchor-test").unwrap();
        let vault = root.join("vault");
        let mut projects = Vec::new();
        for index in 0..18 {
            let id = format!("project-{index}");
            let store = Store::create(&vault, &id, &id, false).unwrap();
            let project = RegisteredProject {
                project_key: id.clone(),
                vault_id: store.vault_id().into(),
                project_id: id.clone(),
                vault: vault.canonicalize().unwrap(),
                name: id,
                archived: false,
            };
            service.store(&project, false).unwrap();
            projects.push(project);
        }
        assert_eq!(service.read_anchors.lock().unwrap().len(), 16);
        service.store(&projects[17], false).unwrap();
        assert_eq!(service.read_anchors.lock().unwrap().len(), 16);

        let mut archived = projects[17].clone();
        archived.archived = true;
        assert_eq!(
            service.store(&archived, true).unwrap_err().code,
            "WRITES_PAUSED"
        );
        service.paused.store(true, Ordering::Release);
        assert_eq!(
            service.store(&projects[17], true).unwrap_err().code,
            "WRITES_PAUSED"
        );
        service.paused.store(false, Ordering::Release);

        let marker = vault.join("vault.json");
        let original = fs::read(&marker).unwrap();
        let mut changed: Value = serde_json::from_slice(&original).unwrap();
        changed["vault_id"] = Uuid::new_v4().to_string().into();
        fs::write(&marker, serde_json::to_vec(&changed).unwrap()).unwrap();
        assert_eq!(
            service.store(&projects[17], false).unwrap_err().code,
            "VAULT_IDENTITY_CHANGED"
        );
        fs::write(&marker, original).unwrap();
        assert_eq!(
            service
                .store(&projects[17], false)
                .unwrap()
                .bootstrap()
                .unwrap()["project_id"],
            projects[17].project_id
        );
        service.release_read_anchors(&projects[17].vault).unwrap();
        assert!(service.read_anchors.lock().unwrap().is_empty());
        drop(service);
        assert!(root.starts_with(base.canonicalize().unwrap()));
        fs::remove_dir_all(root).unwrap();
    }
}
pub(crate) fn digest(value: &[u8]) -> String {
    Sha256::digest(value)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(crate) fn fault(message: &str) -> ServiceError {
    ServiceError::new("INVALID_REQUEST", message)
}
fn lock_error() -> ServiceError {
    ServiceError::new("SERVICE_LOCK", "service state lock poisoned")
}

#[derive(Clone)]
pub(crate) struct Principal {
    pub id: String,
    pub manager: bool,
    pub project_key: Option<String>,
    pub revision: i64,
    pub operations: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RegisteredProject {
    pub project_key: String,
    pub vault_id: String,
    pub project_id: String,
    pub vault: PathBuf,
    pub name: String,
    pub archived: bool,
}

pub struct Service {
    pub(crate) directory: PathBuf,
    pub(crate) pipe: String,
    pub(crate) registry: Mutex<Connection>,
    // Admission read guards cover entire requests. Revocation takes a write guard and drains admitted work.
    pub(crate) admission: RwLock<()>,
    pub(crate) vault_locks: Mutex<HashMap<String, Arc<RwLock<()>>>>,
    pub(crate) job_running: AtomicBool,
    pub(crate) draining: AtomicBool,
    pub(crate) stopped: AtomicBool,
    pub(crate) paused: AtomicBool,
    pub(crate) active: AtomicUsize,
    started: i64,
    instance: String,
    pub(crate) activities: Mutex<HashMap<String, crate::activity::Connection>>,
    // Retain idle connections so SQLite does not reload a large WAL on every request.
    // Requests still open and validate their own Store; these handles cache no authority.
    read_anchors: Mutex<Vec<(PathBuf, Store)>>,
}

impl Service {
    /// Opt in only for desktop state stored immediately below its portable data root.
    pub fn open_portable(directory: impl AsRef<Path>, pipe: &str) -> ServiceResult<Self> {
        let service = Self::open(directory, pipe)?;
        let root = service
            .directory
            .parent()
            .ok_or_else(|| fault("missing data root"))?;
        crate::portable::relocate(
            &mut *service.registry.lock().map_err(|_| lock_error())?,
            root,
        )?;
        Ok(service)
    }

    pub fn open(directory: impl AsRef<Path>, pipe: &str) -> ServiceResult<Self> {
        if !pipe.starts_with(r"\\.\pipe\") || pipe.len() > 240 {
            return Err(fault("invalid local pipe name"));
        }
        fs::create_dir_all(directory.as_ref())?;
        let directory = directory.as_ref().canonicalize()?;
        let db = Connection::open(directory.join("service.sqlite3"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS projects(project_key TEXT PRIMARY KEY,vault_id TEXT NOT NULL,project_id TEXT NOT NULL,vault TEXT NOT NULL,name TEXT NOT NULL,archived INTEGER NOT NULL DEFAULT 0,UNIQUE(vault_id,project_id));
            CREATE TABLE IF NOT EXISTS principals(id TEXT PRIMARY KEY,secret_hash TEXT NOT NULL,manager INTEGER NOT NULL,project_key TEXT REFERENCES projects(project_key),revision INTEGER NOT NULL,operations TEXT NOT NULL,enabled INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS service_events(sequence INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL,payload TEXT NOT NULL,created_at INTEGER NOT NULL);")?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS service_settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);")?;
        let paused: bool = db
            .query_row(
                "SELECT value='true' FROM service_settings WHERE key='paused'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        crate::jobs::initialize(&db)?;
        let registered_exists = db
            .prepare("PRAGMA table_info(projects)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|name| name == "registered");
        if !registered_exists {
            db.execute_batch(
                "ALTER TABLE projects ADD COLUMN registered INTEGER NOT NULL DEFAULT 1;",
            )?;
        }
        Ok(Self {
            directory,
            pipe: pipe.into(),
            registry: Mutex::new(db),
            admission: RwLock::new(()),
            vault_locks: Mutex::new(HashMap::new()),
            job_running: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            paused: AtomicBool::new(paused),
            active: AtomicUsize::new(0),
            started: now(),
            instance: Uuid::new_v4().to_string(),
            activities: Mutex::new(HashMap::new()),
            read_anchors: Mutex::new(Vec::new()),
        })
    }

    pub fn initialize_manager(&self) -> ServiceResult<PathBuf> {
        let _guard = self.admission.write().map_err(|_| lock_error())?;
        let path = self.directory.join("desktop.credential");
        let db = self.registry.lock().map_err(|_| lock_error())?;
        let count: i64 =
            db.query_row("SELECT COUNT(*) FROM principals WHERE manager=1", [], |r| {
                r.get(0)
            })?;
        if count > 0 {
            if !path.is_file() {
                return Err(ServiceError::new(
                    "CREDENTIAL_MISSING",
                    "existing manager credential is missing; explicit recovery is required",
                ));
            }
            let credential = crate::transport::read_credential(&path)?;
            Self::authenticate_on(&db, &credential.principal_id, &credential.secret)?;
            return Ok(path);
        }
        let credential = self.insert_principal(&db, true, None, &[])?;
        if let Err(error) = crate::transport::write_credential(&path, &credential) {
            db.execute(
                "DELETE FROM principals WHERE id=?1",
                [credential.principal_id],
            )?;
            return Err(error);
        }
        Ok(path)
    }

    fn insert_principal(
        &self,
        db: &Connection,
        manager: bool,
        project: Option<&str>,
        operations: &[String],
    ) -> ServiceResult<Credential> {
        let id = Uuid::new_v4().to_string();
        let secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        db.execute(
            "INSERT INTO principals VALUES(?1,?2,?3,?4,1,?5,1)",
            params![
                id,
                digest(secret.as_bytes()),
                manager,
                project,
                serde_json::to_string(operations)?
            ],
        )?;
        Ok(Credential {
            pipe: self.pipe.clone(),
            principal_id: id,
            secret,
        })
    }

    fn authenticate_on(db: &Connection, id: &str, secret: &str) -> ServiceResult<Principal> {
        let row=db.query_row("SELECT secret_hash,manager,project_key,revision,operations,enabled FROM principals WHERE id=?1",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?,r.get::<_,bool>(5)?))).optional()?;
        let Some((hash, manager, project_key, revision, operations, enabled)) = row else {
            return Err(ServiceError::new(
                "AUTHENTICATION_FAILED",
                "invalid credential",
            ));
        };
        let supplied = digest(secret.as_bytes());
        let mismatch = hash
            .as_bytes()
            .iter()
            .zip(supplied.as_bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b));
        if !enabled || mismatch != 0 || hash.len() != supplied.len() {
            return Err(ServiceError::new(
                "AUTHENTICATION_FAILED",
                "invalid or revoked credential",
            ));
        }
        Ok(Principal {
            id: id.into(),
            manager,
            project_key,
            revision,
            operations: serde_json::from_str(&operations)?,
        })
    }

    pub fn dispatch(&self, envelope: Envelope) -> ServiceResult<Value> {
        if envelope.protocol != PROTOCOL {
            return Err(ServiceError::new(
                "PROTOCOL_MISMATCH",
                "service protocol mismatch",
            ));
        }
        if envelope.request["op"] == "status" {
            return self.dispatch_authenticated(envelope);
        }
        if self.draining.load(Ordering::Acquire) {
            let read = matches!(envelope.request["op"].as_str(), Some("project" | "agent"))
                && envelope.request["command"]["method"] == "read";
            if !read {
                return Err(ServiceError::new(
                    "SERVICE_DRAINING",
                    "service is draining; no new writes are admitted",
                ));
            }
        }
        let mutation = matches!(
            envelope.request["op"].as_str(),
            Some(
                "revoke"
                    | "archive_project"
                    | "unregister_project"
                    | "rename_project"
                    | "pause"
                    | "stop"
                    | "create_project"
                    | "register_project"
                    | "register_repository"
            )
        );
        if mutation {
            let principal = {
                let db = self.registry.lock().map_err(|_| lock_error())?;
                Self::authenticate_on(&db, &envelope.principal_id, &envelope.secret)?
            };
            if !principal.manager {
                return Err(ServiceError::new(
                    "MANAGEMENT_DENIED",
                    "desktop management identity required",
                ));
            }
            let stopping = envelope.request["op"] == "stop";
            if stopping {
                self.draining.store(true, Ordering::Release);
            }
            struct Reset<'a>(&'a AtomicBool, bool);
            impl Drop for Reset<'_> {
                fn drop(&mut self) {
                    if self.1 {
                        self.0.store(false, Ordering::Release);
                    }
                }
            }
            let _reset = Reset(&self.draining, stopping);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            let _guard = loop {
                match self.admission.try_write() {
                    Ok(guard) => break guard,
                    Err(std::sync::TryLockError::Poisoned(_)) => return Err(lock_error()),
                    Err(std::sync::TryLockError::WouldBlock) => {
                        if std::time::Instant::now() >= deadline {
                            return Err(ServiceError::new(
                                "DRAIN_TIMEOUT",
                                "操作仍在处理，服务保持运行；请等待检查点后重试",
                            ));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
            };
            self.dispatch_authenticated(envelope)
        } else {
            let _guard = self.admission.read().map_err(|_| lock_error())?;
            self.dispatch_authenticated(envelope)
        }
    }

    fn dispatch_authenticated(&self, envelope: Envelope) -> ServiceResult<Value> {
        let principal = {
            let db = self.registry.lock().map_err(|_| lock_error())?;
            Self::authenticate_on(&db, &envelope.principal_id, &envelope.secret)?
        };
        let op = envelope.request["op"]
            .as_str()
            .ok_or_else(|| fault("op is required"))?;
        if op == "status" {
            return Ok(self.status());
        }
        if self.stopped.load(Ordering::Acquire) {
            return Err(ServiceError::new("SERVICE_STOPPING", "service is draining"));
        }
        if op == "agent" {
            return self.agent(&principal, envelope.request);
        }
        if !principal.manager {
            return Err(ServiceError::new(
                "MANAGEMENT_DENIED",
                "desktop management identity required",
            ));
        }
        match op {
            "maintenance" => self.maintenance(envelope.request),
            "rename_project" => {
                let key = envelope.request["project_key"]
                    .as_str()
                    .ok_or_else(|| fault("project_key required"))?;
                let name = envelope.request["name"]
                    .as_str()
                    .ok_or_else(|| fault("name required"))?;
                let sequence = envelope.request["expected_sequence"]
                    .as_i64()
                    .ok_or_else(|| fault("expected_sequence required"))?;
                let project = self.project(key)?;
                let result = self.store(&project, true)?.rename_project(sequence, name)?;
                let db = self.registry.lock().map_err(|_| lock_error())?;
                db.execute(
                    "UPDATE projects SET name=?1 WHERE project_key=?2",
                    params![name.trim(), key],
                )?;
                Ok(result)
            }
            "unregister_project" => {
                let key = envelope.request["project_key"]
                    .as_str()
                    .ok_or_else(|| fault("project_key required"))?;
                let project = self.project(key)?;
                let mut db = self.registry.lock().map_err(|_| lock_error())?;
                let tx = db.transaction()?;
                let mut query =
                    tx.prepare("SELECT id FROM principals WHERE project_key=?1 AND manager=0")?;
                let ids = query
                    .query_map([key], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                drop(query);
                tx.execute("UPDATE principals SET enabled=0,revision=revision+1 WHERE project_key=?1 AND manager=0",[key])?;
                tx.execute(
                    "UPDATE projects SET registered=0 WHERE project_key=?1",
                    [key],
                )?;
                self.event_on(&tx, "project_unregistered", &json!({"project_key":key}))?;
                tx.commit()?;
                drop(db);
                for id in ids {
                    self.close_connections(Some(&id))?;
                }
                self.release_read_anchors(&project.vault)?;
                Ok(json!({"unregistered":true,"data_preserved":true}))
            }
            "projects" => {
                let mut projects = self.projects()?;
                for project in &mut projects {
                    // The core name is authoritative if a previous rename was interrupted between databases.
                    if let Ok(store) = self.store(project, false) {
                        if let Ok(bootstrap) = store.bootstrap() {
                            if let Some(name) = bootstrap["name"].as_str() {
                                if name != project.name {
                                    self.registry.lock().map_err(|_| lock_error())?.execute(
                                        "UPDATE projects SET name=?1 WHERE project_key=?2",
                                        params![name, project.project_key],
                                    )?;
                                    project.name = name.to_string();
                                }
                            }
                        }
                    }
                }
                projects.sort_by(|a, b| (&a.name, &a.project_key).cmp(&(&b.name, &b.project_key)));
                Ok(serde_json::to_value(projects)?)
            }
            "principals" => {
                let key = envelope.request["project_key"]
                    .as_str()
                    .ok_or_else(|| fault("project_key required"))?;
                self.project(key)?;
                let db = self.registry.lock().map_err(|_| lock_error())?;
                let mut query = db.prepare("SELECT id,revision,operations,enabled FROM principals WHERE project_key=?1 AND manager=0 ORDER BY rowid DESC LIMIT 200")?;
                let items = query
                    .query_map([key], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, bool>(3)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(json!(items.into_iter().map(|(id,revision,operations,enabled)| json!({"principal_id":id,"revision":revision,"operations":serde_json::from_str::<Value>(&operations).unwrap_or(Value::Null),"enabled":enabled})).collect::<Vec<_>>()))
            }
            "vault_projects" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    op: String,
                    vault: PathBuf,
                }
                let request: Request = parse(envelope.request)?;
                let _ = request.op;
                Ok(serde_json::to_value(Store::list_projects(request.vault)?)?)
            }
            "register_repository" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    op: String,
                    repository: PathBuf,
                }
                let request: Request = parse(envelope.request)?;
                let _ = request.op;
                let repository = request.repository.canonicalize()?;
                let store = Store::open_repository(&repository, Access::ReadOnly)?;
                let link: plan_core::storage::ProjectLink = serde_json::from_slice(&fs::read(
                    repository.join(".agent/project-link.json"),
                )?)?;
                if link.vault_id != store.vault_id() {
                    return Err(fault("repository binding changed"));
                }
                Ok(serde_json::to_value(
                    self.register_project(&link.vault_path, store.project_id())?,
                )?)
            }
            "register_project" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    op: String,
                    vault: PathBuf,
                    project_id: String,
                }
                let request: Request = parse(envelope.request)?;
                let _ = request.op;
                Ok(serde_json::to_value(
                    self.register_project(&request.vault, &request.project_id)?,
                )?)
            }
            "create_project" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    op: String,
                    vault: PathBuf,
                    project_id: String,
                    name: String,
                    #[serde(default)]
                    allow_cloud: bool,
                }
                let request: Request = parse(envelope.request)?;
                let _ = request.op;
                if self.paused.load(Ordering::Acquire) {
                    return Err(ServiceError::new(
                        "WRITES_PAUSED",
                        "service writes are paused",
                    ));
                }
                Store::create(
                    &request.vault,
                    &request.project_id,
                    &request.name,
                    request.allow_cloud,
                )?;
                Ok(serde_json::to_value(
                    self.register_project(&request.vault, &request.project_id)?,
                )?)
            }
            "issue_agent" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Request {
                    op: String,
                    project_key: String,
                    operations: Vec<String>,
                }
                let request: Request = parse(envelope.request)?;
                let _ = request.op;
                self.project(&request.project_key)?;
                if request.operations.iter().any(|op| {
                    ![
                        "document",
                        "task",
                        "relation",
                        "annotation",
                        "proposal",
                        "handoff",
                        "index",
                    ]
                    .contains(&op.as_str())
                }) {
                    return Err(fault("unknown operation category"));
                }
                let db = self.registry.lock().map_err(|_| lock_error())?;
                let credential = self.insert_principal(
                    &db,
                    false,
                    Some(&request.project_key),
                    &request.operations,
                )?;
                let path = self
                    .directory
                    .join(format!("agent-{}.credential", credential.principal_id));
                if let Err(error) = crate::transport::write_credential(&path, &credential) {
                    db.execute(
                        "DELETE FROM principals WHERE id=?1",
                        [&credential.principal_id],
                    )?;
                    return Err(error);
                }
                Ok(
                    json!({"principal_id":credential.principal_id,"credential_path":path,"project_key":request.project_key,"project_id":self.project_id_on(&db,&request.project_key)?,"operations":request.operations}),
                )
            }
            "revoke" => {
                let id = envelope.request["principal_id"]
                    .as_str()
                    .ok_or_else(|| fault("principal_id required"))?;
                let db = self.registry.lock().map_err(|_| lock_error())?;
                let changed = db.execute(
                    "UPDATE principals SET enabled=0,revision=revision+1 WHERE id=?1 AND manager=0",
                    [id],
                )?;
                self.event_on(&db, "credential_revoked", &json!({"principal_id":id}))?;
                drop(db);
                self.close_connections(Some(id))?;
                Ok(json!({"revoked":changed==1}))
            }
            "archive_project" => {
                let key = envelope.request["project_key"]
                    .as_str()
                    .ok_or_else(|| fault("project_key required"))?;
                let archived = envelope.request["archived"]
                    .as_bool()
                    .ok_or_else(|| fault("archived required"))?;
                let db = self.registry.lock().map_err(|_| lock_error())?;
                if db.execute(
                    "UPDATE projects SET archived=?1 WHERE project_key=?2",
                    params![archived, key],
                )? != 1
                {
                    return Err(fault("unknown project"));
                }
                self.event_on(
                    &db,
                    "project_lifecycle",
                    &json!({"project_key":key,"archived":archived}),
                )?;
                Ok(json!({"project_key":key,"archived":archived}))
            }
            "pause" => {
                let value = envelope.request["paused"]
                    .as_bool()
                    .ok_or_else(|| fault("paused required"))?;
                let db = self.registry.lock().map_err(|_| lock_error())?;
                db.execute("INSERT INTO service_settings VALUES('paused',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [if value { "true" } else { "false" }])?;
                self.event_on(&db, "writes_paused", &json!({"paused":value}))?;
                self.paused.store(value, Ordering::Release);
                Ok(self.status())
            }
            "stop" => {
                self.close_connections(None)?;
                self.stopped.store(true, Ordering::Release);
                Ok(self.status())
            }
            "project" => self.desktop(&principal, envelope.request),
            "events" => {
                let since = envelope.request["since"].as_i64().unwrap_or(0);
                let recent = envelope.request["recent"].as_bool().unwrap_or(false);
                let db = self.registry.lock().map_err(|_| lock_error())?;
                let mut query=db.prepare(if recent { "SELECT sequence,kind,payload,created_at FROM service_events WHERE sequence>?1 ORDER BY sequence DESC LIMIT 100" } else { "SELECT sequence,kind,payload,created_at FROM service_events WHERE sequence>?1 ORDER BY sequence LIMIT 100" })?;
                let items = query
                    .query_map([since], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, i64>(3)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(
                    json!({"items":items.into_iter().map(|(sequence,kind,payload,created_at)|json!({"sequence":sequence,"kind":kind,"payload":serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null),"created_at":created_at})).collect::<Vec<_>>()}),
                )
            }
            _ => Err(fault("unknown service operation")),
        }
    }

    pub fn status(&self) -> Value {
        json!({"protocol":PROTOCOL,"instance_id":self.instance,"pid":std::process::id(),"started_at":self.started,"state":if self.stopped.load(Ordering::Acquire){"stopping"}else if self.draining.load(Ordering::Acquire){"draining"}else if self.paused.load(Ordering::Acquire){"write_paused"}else{"running"},"active_requests":self.active.load(Ordering::Acquire),"maintenance_active":self.job_running.load(Ordering::Acquire)})
    }
    pub fn is_stopping(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub(crate) fn vault_lock(&self, vault: &str) -> ServiceResult<Arc<RwLock<()>>> {
        let mut locks = self.vault_locks.lock().map_err(|_| lock_error())?;
        Ok(locks
            .entry(vault.to_string())
            .or_insert_with(|| Arc::new(RwLock::new(())))
            .clone())
    }
    pub(crate) fn event_on(
        &self,
        db: &Connection,
        kind: &str,
        payload: &Value,
    ) -> ServiceResult<()> {
        db.execute(
            "INSERT INTO service_events(kind,payload,created_at) VALUES(?1,?2,?3)",
            params![kind, serde_json::to_string(payload)?, now()],
        )?;
        Ok(())
    }
    fn project_id_on(&self, db: &Connection, key: &str) -> ServiceResult<String> {
        Ok(db.query_row(
            "SELECT project_id FROM projects WHERE project_key=?1",
            [key],
            |r| r.get(0),
        )?)
    }
    pub(crate) fn register_project(
        &self,
        vault: &Path,
        project_id: &str,
    ) -> ServiceResult<RegisteredProject> {
        // Registration probes read-only first; migration is a separate, explicit maintenance operation.
        let vault = vault.canonicalize()?;
        let store = Store::open(&vault, project_id, Access::ReadOnly)?;
        let bootstrap = store.bootstrap()?;
        let vault_id = store.vault_id().to_string();
        let key = digest(format!("{vault_id}/{project_id}").as_bytes());
        let db = self.registry.lock().map_err(|_| lock_error())?;
        let old: Option<String> = db
            .query_row(
                "SELECT vault FROM projects WHERE vault_id=?1 LIMIT 1",
                [&vault_id],
                |r| r.get(0),
            )
            .optional()?;
        if old.is_some_and(|old| Path::new(&old) != vault) {
            return Err(ServiceError::new(
                "VAULT_LOCATION_CONFLICT",
                "same vault identity is already registered at another location",
            ));
        }
        db.execute("INSERT INTO projects(project_key,vault_id,project_id,vault,name) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(project_key) DO UPDATE SET name=excluded.name,registered=1",params![key,vault_id,project_id,vault.to_string_lossy(),bootstrap["name"].as_str().unwrap_or(project_id)])?;
        self.event_on(&db, "project_registered", &json!({"project_key":key}))?;
        drop(db);
        self.project(&key)
    }
    pub(crate) fn projects(&self) -> ServiceResult<Vec<RegisteredProject>> {
        let db = self.registry.lock().map_err(|_| lock_error())?;
        let mut query=db.prepare("SELECT project_key,vault_id,project_id,vault,name,archived FROM projects WHERE registered=1 ORDER BY name,project_key")?;
        let projects = query
            .query_map([], |r| {
                Ok(RegisteredProject {
                    project_key: r.get(0)?,
                    vault_id: r.get(1)?,
                    project_id: r.get(2)?,
                    vault: PathBuf::from(r.get::<_, String>(3)?),
                    name: r.get(4)?,
                    archived: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(projects)
    }
    pub(crate) fn project(&self, key: &str) -> ServiceResult<RegisteredProject> {
        self.projects()?
            .into_iter()
            .find(|p| p.project_key == key)
            .ok_or_else(|| fault("unknown registered project"))
    }
    pub(crate) fn store(&self, project: &RegisteredProject, write: bool) -> ServiceResult<Store> {
        if write && (project.archived || self.paused.load(Ordering::Acquire)) {
            return Err(ServiceError::new(
                "WRITES_PAUSED",
                "project or service writes are paused",
            ));
        }
        let read = Store::open(&project.vault, &project.project_id, Access::ReadOnly)?;
        if read.vault_id() != project.vault_id {
            return Err(ServiceError::new(
                "VAULT_IDENTITY_CHANGED",
                "registered location now contains a different vault",
            ));
        }
        {
            let path = project.vault.join("projects").join(&project.project_id);
            let mut anchors = self.read_anchors.lock().map_err(|_| lock_error())?;
            if let Some(index) = anchors.iter().position(|(key, _)| key == &path) {
                anchors.remove(index);
            }
            anchors.push((path, read.clone()));
            if anchors.len() > 16 {
                anchors.remove(0);
            }
        }
        if write {
            if read.bootstrap()?["schema_version"] != 9 {
                return Err(ServiceError::new(
                    "MIGRATION_REQUIRED",
                    "explicit migration required before writes",
                ));
            }
            Ok(Store::open(
                &project.vault,
                &project.project_id,
                Access::LocalReview,
            )?)
        } else {
            Ok(read)
        }
    }
    pub(crate) fn release_read_anchors(&self, vault: &Path) -> ServiceResult<()> {
        self.read_anchors
            .lock()
            .map_err(|_| lock_error())?
            .retain(|(path, _)| !path.starts_with(vault));
        Ok(())
    }
    pub(crate) fn identity(
        &self,
        p: &Principal,
        project: &RegisteredProject,
    ) -> ServiceResult<WriteIdentity> {
        let names: Vec<_> = p
            .operations
            .iter()
            .filter(|s| s.as_str() != "index")
            .map(String::as_str)
            .collect();
        Ok(WriteIdentity::new(
            &project.vault_id,
            &project.project_id,
            &p.id,
            p.revision,
            &names,
        )?)
    }
}
