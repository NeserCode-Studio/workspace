use crate::{
    protocol::*,
    registry::{digest, fault, now, RegisteredProject},
    Service,
};
use plan_core::{storage::Store, Access};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc},
};

pub(crate) fn initialize(db: &Connection) -> ServiceResult<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS maintenance_jobs(id TEXT PRIMARY KEY,project_key TEXT NOT NULL,spec TEXT NOT NULL,baseline TEXT NOT NULL,hash TEXT NOT NULL,state TEXT NOT NULL,receipt TEXT,error TEXT,created_at INTEGER NOT NULL,updated_at INTEGER NOT NULL);
        UPDATE maintenance_jobs SET state='interrupted' WHERE state='running';
        UPDATE maintenance_jobs SET state='paused' WHERE state='queued';")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS import_sources(project_key TEXT NOT NULL,document_id TEXT NOT NULL,source_hash TEXT NOT NULL,PRIMARY KEY(project_key,document_id));")?;
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Spec {
    Audit,
    Index {
        max_documents: usize,
        retry_failed: bool,
    },
    Rebuild,
    Backup {
        output: PathBuf,
    },
    Migrate {
        output: PathBuf,
    },
    Restore {
        snapshot: PathBuf,
        output: PathBuf,
    },
    Import {
        manifest: PathBuf,
        #[serde(default)]
        choices: BTreeMap<String, String>,
    },
}
impl Spec {
    fn output(&self) -> Option<&Path> {
        match self {
            Self::Backup { output } | Self::Migrate { output } | Self::Restore { output, .. } => {
                Some(output)
            }
            _ => None,
        }
    }
    fn writes(&self) -> bool {
        !matches!(
            self,
            Self::Audit | Self::Backup { .. } | Self::Restore { .. }
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Basis {
    vault: PathBuf,
    vault_id: String,
    projects: Vec<(String, i64)>,
    #[serde(default)]
    import: Option<crate::imports::PreparedImport>,
}

impl Service {
    pub(crate) fn maintenance(&self, request: Value) -> ServiceResult<Value> {
        let action = request["action"]
            .as_str()
            .ok_or_else(|| fault("maintenance action required"))?;
        let key = request["project_key"]
            .as_str()
            .ok_or_else(|| fault("project_key required"))?;
        let project = self.project(key)?;
        let result = match action {
            "list" => {
                let db = self
                    .registry
                    .lock()
                    .map_err(|_| fault("registry unavailable"))?;
                let mut query = db.prepare("SELECT id FROM maintenance_jobs WHERE project_key=?1 ORDER BY created_at DESC,rowid DESC LIMIT 100")?;
                let ids = query
                    .query_map([key], |r| r.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                drop(query);
                drop(db);
                let mut items = ids
                    .iter()
                    .map(|id| self.job(key, id))
                    .collect::<ServiceResult<Vec<_>>>()?;
                for item in &mut items {
                    item["baseline"] = Value::Null;
                    item["receipt"] = Value::Null;
                }
                Ok(json!(items))
            }
            "get" => self.job(
                key,
                request["job_id"]
                    .as_str()
                    .ok_or_else(|| fault("job_id required"))?,
            ),
            "import_document" => {
                let job = self.job(
                    key,
                    request["job_id"]
                        .as_str()
                        .ok_or_else(|| fault("job_id required"))?,
                )?;
                let index = request["index"]
                    .as_u64()
                    .ok_or_else(|| fault("row index required"))?
                    as usize;
                job["baseline"]["import"]["rows"]
                    .as_array()
                    .and_then(|rows| rows.get(index))
                    .cloned()
                    .ok_or_else(|| fault("unknown import row"))
            }
            "prepare" => {
                let mut spec: Spec = parse(request["spec"].clone())?;
                if let Spec::Index { max_documents, .. } = spec {
                    if !(1..=16).contains(&max_documents) {
                        return Err(fault("index batch must contain 1–16 documents"));
                    }
                }
                if spec.writes() && (project.archived || self.paused.load(Ordering::Acquire)) {
                    return Err(fault("project writes are paused"));
                }
                if let Some(output) = spec.output() {
                    check_output(output, &project.vault)?;
                }
                if let Spec::Restore { snapshot, .. } = &mut spec {
                    *snapshot = snapshot.canonicalize()?;
                    if !snapshot.join("backup-manifest.json").is_file() {
                        return Err(fault("snapshot manifest missing"));
                    }
                }
                if let Spec::Import { manifest, .. } = &mut spec {
                    *manifest = manifest.canonicalize()?;
                }
                let id = uuid::Uuid::new_v4().to_string();
                let import = if let Spec::Import { manifest, choices } = &spec {
                    Some(self.prepare_import(
                        key,
                        &id,
                        manifest,
                        choices,
                        &self.store(&project, false)?,
                    )?)
                } else {
                    None
                };
                let ids = if matches!(spec, Spec::Migrate { .. }) {
                    Store::list_projects(&project.vault)?
                        .into_iter()
                        .map(|p| p.project_id)
                        .collect()
                } else {
                    vec![project.project_id.clone()]
                };
                let mut projects = Vec::new();
                for id in ids {
                    let store = Store::open(&project.vault, &id, Access::ReadOnly)?;
                    projects.push((
                        id,
                        store.bootstrap()?["project_sequence"]
                            .as_i64()
                            .ok_or_else(|| fault("project sequence missing"))?,
                    ));
                }
                let basis = Basis {
                    vault: project.vault,
                    vault_id: project.vault_id,
                    projects,
                    import,
                };
                let spec_json = serde_json::to_string(&spec)?;
                let basis_json = serde_json::to_string(&basis)?;
                let hash = digest(format!("{spec_json}\n{basis_json}").as_bytes());
                let db = self
                    .registry
                    .lock()
                    .map_err(|_| fault("registry unavailable"))?;
                db.execute("INSERT INTO maintenance_jobs VALUES(?1,?2,?3,?4,?5,'prepared',NULL,NULL,?6,?6)", params![id,key,spec_json,basis_json,hash,now()])?;
                drop(db);
                self.job(key, &id)
            }
            "start" | "cancel" => {
                let id = request["job_id"]
                    .as_str()
                    .ok_or_else(|| fault("job_id required"))?;
                let job = self.job(key, id)?;
                let db = self
                    .registry
                    .lock()
                    .map_err(|_| fault("registry unavailable"))?;
                if action == "cancel" {
                    if job["state"] == "running" {
                        return Err(fault("当前原子步骤执行中；完成后可取消后续步骤"));
                    }
                    let changed = db.execute("UPDATE maintenance_jobs SET state='cancelled',updated_at=?1 WHERE id=?2 AND state IN ('prepared','paused','interrupted','failed','queued')",params![now(),id])?;
                    if changed == 0 && job["state"] != "cancelled" {
                        return Err(fault("job already running or completed"));
                    }
                } else {
                    if request["hash"].as_str() != job["hash"].as_str() {
                        return Err(fault("reviewed job digest changed"));
                    }
                    if job["baseline"]["import"]["unresolved"] == true {
                        return Err(fault("resolve import conflicts before execution"));
                    }
                    db.execute("UPDATE maintenance_jobs SET state='queued',error=NULL,updated_at=?1 WHERE id=?2 AND state IN ('prepared','paused','interrupted','failed')",params![now(),id])?;
                }
                drop(db);
                self.job(key, id)
            }
            _ => Err(fault("unknown maintenance action")),
        };
        if action == "import_document" {
            result
        } else {
            result.map(public_job)
        }
    }

    fn job(&self, key: &str, id: &str) -> ServiceResult<Value> {
        let db = self
            .registry
            .lock()
            .map_err(|_| fault("registry unavailable"))?;
        let job = db.query_row("SELECT spec,baseline,hash,state,receipt,error,created_at,updated_at FROM maintenance_jobs WHERE id=?1 AND project_key=?2",params![id,key], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,i64>(6)?,r.get::<_,i64>(7)?))).optional()?.ok_or_else(|| fault("unknown job"))?;
        Ok(
            json!({"job_id":id,"project_key":key,"spec":serde_json::from_str::<Value>(&job.0)?,"baseline":serde_json::from_str::<Value>(&job.1)?,"hash":job.2,"state":job.3,"receipt":job.4.and_then(|v|serde_json::from_str::<Value>(&v).ok()),"error":job.5.and_then(|v|serde_json::from_str::<Value>(&v).ok()),"created_at":job.6,"updated_at":job.7}),
        )
    }

    pub(crate) fn kick_jobs(self: &Arc<Self>) {
        if self.is_stopping()
            || self.status()["state"] == "draining"
            || self.paused.load(Ordering::Acquire)
            || self.job_running.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let service = self.clone();
        tokio::task::spawn_blocking(move || {
            struct Reset<'a>(&'a std::sync::atomic::AtomicBool);
            impl Drop for Reset<'_> {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::Release);
                }
            }
            let _reset = Reset(&service.job_running);
            let _ = service.run_job();
        });
    }

    fn run_job(&self) -> ServiceResult<()> {
        let _admission = self
            .admission
            .read()
            .map_err(|_| fault("admission unavailable"))?;
        if self.is_stopping()
            || self.draining.load(Ordering::Acquire)
            || self.paused.load(Ordering::Acquire)
        {
            return Ok(());
        }
        let job = {
            let mut db = self
                .registry
                .lock()
                .map_err(|_| fault("registry unavailable"))?;
            let tx = db.transaction()?;
            let row = tx.query_row("SELECT id,project_key FROM maintenance_jobs WHERE state='queued' ORDER BY created_at,rowid LIMIT 1",[],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
            if let Some((id, _)) = &row {
                tx.execute(
                    "UPDATE maintenance_jobs SET state='running',updated_at=?1 WHERE id=?2",
                    params![now(), id],
                )?;
            }
            tx.commit()?;
            row
        };
        let Some((id, key)) = job else {
            return Ok(());
        };
        let result = (|| {
            let job = self.job(&key, &id)?;
            let spec: Spec = parse(job["spec"].clone())?;
            let basis: Basis = parse(job["baseline"].clone())?;
            let mut project = self.project(&key)?;
            let lock = self.vault_lock(&project.vault_id)?;
            // Migrations exclude all requests for this vault; other jobs use core snapshots/CAS.
            if matches!(spec, Spec::Migrate { .. }) {
                let _guard = lock.write().map_err(|_| fault("vault lock unavailable"))?;
                project = self.project(&key)?;
                self.execute_job(&id, &project, &spec, &basis)
            } else {
                let _guard = lock.read().map_err(|_| fault("vault lock unavailable"))?;
                project = self.project(&key)?;
                self.execute_job(&id, &project, &spec, &basis)
            }
        })();
        let db = self
            .registry
            .lock()
            .map_err(|_| fault("registry unavailable"))?;
        match result {
            Ok(receipt) => {
                db.execute("UPDATE maintenance_jobs SET state='succeeded',receipt=?1,error=NULL,updated_at=?2 WHERE id=?3",params![serde_json::to_string(&receipt)?,now(),id])?;
            }
            Err(error) => {
                db.execute(
                    "UPDATE maintenance_jobs SET state='failed',error=?1,updated_at=?2 WHERE id=?3",
                    params![serde_json::to_string(&error)?, now(), id],
                )?;
            }
        }
        Ok(())
    }

    fn execute_job(
        &self,
        id: &str,
        project: &RegisteredProject,
        spec: &Spec,
        basis: &Basis,
    ) -> ServiceResult<Value> {
        if spec.writes() && (project.archived || self.paused.load(Ordering::Acquire)) {
            return Err(fault("project writes are paused"));
        }
        if project.vault_id != basis.vault_id {
            return Err(fault("job vault identity changed"));
        }
        if let Spec::Migrate { output } = spec {
            if project.vault == *output && output.join("maintenance-receipt.json").is_file() {
                return read_receipt(output, id);
            }
        }
        if project.vault != basis.vault {
            return Err(fault("job source location changed; prepare again"));
        }
        let store = self.store(project, false)?;
        match spec {
            Spec::Audit => Ok(serde_json::to_value(store.audit()?)?),
            Spec::Index {
                max_documents,
                retry_failed,
            } => Ok(self
                .store(project, true)?
                .run_index(*max_documents, *retry_failed)?),
            Spec::Rebuild => Ok(self.store(project, true)?.rebuild_retrieval_index()?),
            Spec::Import { .. } => self.execute_import(
                id,
                &project.project_key,
                basis
                    .import
                    .as_ref()
                    .ok_or_else(|| fault("import plan missing"))?,
                &self.store(project, true)?,
            ),
            Spec::Backup { output } | Spec::Restore { output, .. } | Spec::Migrate { output } => {
                if output.exists() {
                    let receipt = read_receipt(output, id)?;
                    if matches!(spec, Spec::Migrate { .. }) {
                        self.commit_migration(project, basis, output)?;
                    }
                    return Ok(receipt);
                }
                check_output(output, &basis.vault)?;
                let stage = output
                    .parent()
                    .ok_or_else(|| fault("output parent required"))?
                    .join(format!(".workspace-job-{id}-{}", uuid::Uuid::new_v4()));
                self.registry.lock().map_err(|_| fault("registry unavailable"))?.execute(
                    "UPDATE maintenance_jobs SET receipt=?1,updated_at=?2 WHERE id=?3",
                    params![json!({"staging_path":stage,"output":output,"publication":"not_published"}).to_string(),now(),id])?;
                // Retain the recorded location after a crash; ordinary errors clean only this newly generated directory.
                struct StageCleanup(PathBuf);
                impl Drop for StageCleanup {
                    fn drop(&mut self) {
                        let _ = fs::remove_dir_all(&self.0);
                    }
                }
                let _cleanup = StageCleanup(stage.clone());
                let receipt = match spec {
                    Spec::Backup { .. } => store.backup(&stage)?,
                    Spec::Restore { snapshot, .. } => {
                        Store::restore(snapshot, &project.project_id, &stage)?
                    }
                    Spec::Migrate { .. } => {
                        self.check_basis(basis)?;
                        fs::create_dir(&stage)?;
                        fs::create_dir(stage.join("projects"))?;
                        fs::create_dir(stage.join("snapshots"))?;
                        for (project_id, _) in &basis.projects {
                            let source = Store::open(&basis.vault, project_id, Access::ReadOnly)?;
                            let snapshot = stage.join("snapshots").join(project_id);
                            source.backup(&snapshot)?;
                            fs::rename(
                                snapshot.join("projects").join(project_id),
                                stage.join("projects").join(project_id),
                            )?;
                        }
                        fs::copy(basis.vault.join("vault.json"), stage.join("vault.json"))?;
                        for (project_id, _) in &basis.projects {
                            let upgraded = Store::open(&stage, project_id, Access::LocalReview)?;
                            let audit = upgraded.audit()?;
                            if !audit.database_ok
                                || !audit.missing.is_empty()
                                || !audit.corrupt.is_empty()
                            {
                                return Err(fault("upgraded project integrity check failed"));
                            }
                        }
                        json!({"projects":basis.projects,"schema_version":9,"source_preserved":true})
                    }
                    _ => unreachable!(),
                };
                let receipt = json!({"job_id":id,"output":output,"result":receipt});
                fs::write(
                    stage.join("maintenance-receipt.json"),
                    serde_json::to_vec_pretty(&receipt)?,
                )?;
                if matches!(spec, Spec::Migrate { .. }) {
                    self.check_basis(basis)?;
                }
                fs::rename(&stage, output)?;
                if matches!(spec, Spec::Migrate { .. }) {
                    self.commit_migration(project, basis, output)?;
                }
                Ok(receipt)
            }
        }
    }

    fn check_basis(&self, basis: &Basis) -> ServiceResult<()> {
        let current_ids: Vec<_> = Store::list_projects(&basis.vault)?
            .into_iter()
            .map(|p| p.project_id)
            .collect();
        let mut expected: Vec<_> = basis.projects.iter().map(|(id, _)| id.clone()).collect();
        let mut current_ids = current_ids;
        current_ids.sort();
        expected.sort();
        if current_ids != expected {
            return Err(fault("vault project set changed since preview"));
        }
        for (id, sequence) in &basis.projects {
            let source = Store::open(&basis.vault, id, Access::ReadOnly)?;
            if source.vault_id() != basis.vault_id
                || source.bootstrap()?["project_sequence"] != *sequence
            {
                return Err(fault("source changed since migration preview"));
            }
        }
        Ok(())
    }

    fn commit_migration(
        &self,
        project: &RegisteredProject,
        basis: &Basis,
        output: &Path,
    ) -> ServiceResult<()> {
        self.check_basis(basis)?;
        for (id, sequence) in &basis.projects {
            let target = Store::open(output, id, Access::ReadOnly)?;
            if target.vault_id() != basis.vault_id
                || target.bootstrap()?["project_sequence"] != *sequence
            {
                return Err(fault("migration target identity or sequence differs"));
            }
        }
        let canonical = output.canonicalize()?;
        let mut db = self
            .registry
            .lock()
            .map_err(|_| fault("registry unavailable"))?;
        let tx = db.transaction()?;
        tx.execute(
            "UPDATE projects SET vault=?1 WHERE vault_id=?2 AND vault=?3",
            params![
                canonical.to_string_lossy(),
                basis.vault_id,
                project.vault.to_string_lossy()
            ],
        )?;
        self.event_on(
            &tx,
            "vault_migrated",
            &json!({"vault_id":basis.vault_id,"projects":basis.projects.len()}),
        )?;
        tx.commit()?;
        drop(db);
        self.release_read_anchors(&project.vault)?;
        Ok(())
    }
}

fn check_output(output: &Path, source: &Path) -> ServiceResult<()> {
    if !output.is_absolute() || output.exists() || output.file_name().is_none() {
        return Err(fault("select a new absolute output directory"));
    }
    let parent = output
        .parent()
        .ok_or_else(|| fault("output parent required"))?
        .canonicalize()?;
    if parent.starts_with(source) {
        return Err(fault("output must be outside the source vault"));
    }
    Ok(())
}
fn read_receipt(output: &Path, id: &str) -> ServiceResult<Value> {
    let receipt: Value =
        serde_json::from_slice(&fs::read(output.join("maintenance-receipt.json"))?)?;
    if receipt["job_id"] != id {
        return Err(fault("output belongs to a different job"));
    }
    Ok(receipt)
}

fn public_job(mut value: Value) -> Value {
    if let Some(items) = value.as_array_mut() {
        for item in items {
            *item = public_job(item.take());
        }
        return value;
    }
    if let Some(import) = value["baseline"]["import"].as_object_mut() {
        let batches = import
            .remove("batches")
            .and_then(|v| v.as_array().map(Vec::len))
            .unwrap_or(0);
        import.insert("batch_count".into(), json!(batches));
        import.remove("files");
        if let Some(rows) = import.get_mut("rows").and_then(Value::as_array_mut) {
            for row in rows {
                if let Some(row) = row.as_object_mut() {
                    row.remove("before");
                    row.remove("after");
                }
            }
        }
    }
    value
}
