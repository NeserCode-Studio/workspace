use crate::{
    protocol::*,
    registry::{digest, now},
    Service,
};
use plan_core::{
    storage::{
        preview_markdown, AgentChange, ChangeSet, DocumentMutation, DocumentReference,
        HandoffChange, RelationMutation, Store, TaskChange, TaskReference,
    },
    Access, Error,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    documents: Vec<Source>,
    #[serde(default)]
    relations: Vec<RelationMutation>,
    #[serde(default)]
    tasks: Vec<TaskChange>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    document_id: String,
    path: PathBuf,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    status: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct PreparedImport {
    pub rows: Vec<Value>,
    pub batches: Vec<ChangeSet>,
    pub files: Vec<(PathBuf, String)>,
    pub unresolved: bool,
    #[serde(default)]
    pub validated: bool,
    #[serde(default)]
    pub changes: Vec<Value>,
}

impl Service {
    pub(crate) fn prepare_import(
        &self,
        key: &str,
        id: &str,
        manifest: &Path,
        choices: &BTreeMap<String, String>,
        store: &Store,
    ) -> ServiceResult<PreparedImport> {
        if fs::metadata(manifest)?.len() > 1024 * 1024 {
            return Err(fault("import manifest exceeds 1 MiB"));
        }
        let parsed: Manifest = serde_json::from_slice(&fs::read(manifest)?)?;
        if parsed.version != 1
            || parsed.documents.len() > 200
            || parsed.relations.len() + parsed.tasks.len() > 400
        {
            return Err(fault("unsupported manifest version or item count"));
        }
        let mut ids = BTreeSet::new();
        let mut rows = Vec::new();
        let mut operations = Vec::new();
        let mut files = Vec::new();
        let mut unresolved = false;
        let mut total_bytes = 0usize;
        for source in parsed.documents {
            plan_core::storage::validate_id(&source.document_id)?;
            if !ids.insert(source.document_id.clone()) {
                return Err(fault("duplicate document ID in import"));
            }
            let path = if source.path.is_absolute() {
                source.path
            } else {
                manifest
                    .parent()
                    .ok_or_else(|| fault("manifest parent missing"))?
                    .join(source.path)
            };
            let preview = preview_markdown(path)?;
            total_bytes += preview.body.len();
            if total_bytes > 16 * 1024 * 1024 {
                return Err(fault(
                    "import exceeds 16 MiB; split into explicit manifests",
                ));
            }
            let current = match store.get_document(&source.document_id, None) {
                Ok(doc) => Some(doc),
                Err(Error::NotFound) => None,
                Err(e) => return Err(e.into()),
            };
            let previous = {
                use rusqlite::OptionalExtension;
                let db = self
                    .registry
                    .lock()
                    .map_err(|_| fault("registry unavailable"))?;
                db.query_row("SELECT source_hash FROM import_sources WHERE project_key=?1 AND document_id=?2",params![key,source.document_id],|r|r.get::<_,String>(0)).optional()?
            };
            let current_hash = current
                .as_ref()
                .map(|doc| doc.citation.content_hash.as_str());
            let classification = if current.is_none() {
                "new"
            } else if current_hash == Some(preview.content_hash.as_str()) {
                "same"
            } else if previous.as_deref() == current_hash {
                "source_changed"
            } else if previous.as_deref() == Some(preview.content_hash.as_str()) {
                "library_changed"
            } else {
                "conflict"
            };
            let selected = choices.get(&source.document_id).map(String::as_str);
            if selected.is_some_and(|v| !matches!(v, "source" | "keep")) {
                return Err(fault("invalid conflict choice"));
            }
            let resolution = selected.unwrap_or(match classification {
                "new" | "source_changed" => "source",
                "same" | "library_changed" => "keep",
                _ => "unresolved",
            });
            unresolved |= resolution == "unresolved";
            let change = DocumentMutation {
                document_id: source.document_id.clone(),
                expected_revision: current.as_ref().map_or(0, |doc| doc.revision),
                title: preview.title.clone(),
                kind: source.kind.unwrap_or_else(|| {
                    current
                        .as_ref()
                        .map_or("design".into(), |doc| doc.kind.clone())
                }),
                status: source.status.unwrap_or_else(|| {
                    current
                        .as_ref()
                        .map_or("draft".into(), |doc| doc.status.clone())
                }),
                body: preview.body.clone(),
                source: Some(preview.source.clone()),
            };
            rows.push(json!({"document_id":source.document_id,"title":change.title,"source":preview.source,"source_hash":preview.content_hash,"current_revision":change.expected_revision,"state":classification,"resolution":resolution,"before":current.as_ref().map(|doc|&doc.body),"after":preview.body}));
            files.push((PathBuf::from(&preview.source), preview.content_hash));
            if resolution == "source" && classification != "same" {
                operations.push(AgentChange::Document { change });
            }
        }
        let mut targets = BTreeSet::new();
        for change in parsed.relations {
            if !targets.insert(format!("relation:{}", change.relation_id)) {
                return Err(fault("duplicate relation ID in import"));
            }
            operations.push(AgentChange::Relation { change });
        }
        for change in parsed.tasks {
            if change.status == "done" || change.results.iter().any(|result| result.passed) {
                return Err(fault(
                    "import cannot assert task acceptance; review evidence in the task page",
                ));
            }
            if !targets.insert(format!("task:{}", change.task_id)) {
                return Err(fault("duplicate task ID in import"));
            }
            operations.push(AgentChange::Task { change });
        }
        let changes = operations
            .iter()
            .filter(|op| !matches!(op, AgentChange::Document { .. }))
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()?;
        let mut batches = Vec::new();
        let mut batch = Vec::new();
        let mut bytes = 0;
        for operation in operations {
            let size = serde_json::to_vec(&operation)?.len();
            if !batch.is_empty() && (batch.len() >= 16 || bytes + size > 900_000) {
                batches.push(ChangeSet {
                    idempotency_key: format!("import-{id}-{}", batches.len()),
                    expected_sequence: None,
                    actor: "desktop-import".into(),
                    operations: std::mem::take(&mut batch),
                });
                bytes = 0;
            }
            if size > 900_000 {
                return Err(fault("single import operation exceeds batch size"));
            }
            bytes += size;
            batch.push(operation);
        }
        if !batch.is_empty() {
            batches.push(ChangeSet {
                idempotency_key: format!("import-{id}-{}", batches.len()),
                expected_sequence: None,
                actor: "desktop-import".into(),
                operations: batch,
            });
        }
        if !unresolved {
            // Validate every batch against an isolated snapshot before any live batch is admitted.
            let path = self.directory.join(format!(".import-preflight-{id}"));
            struct Cleanup(PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = fs::remove_dir_all(&self.0);
                }
            }
            let _cleanup = Cleanup(path.clone());
            store.backup(&path)?;
            let validation = Store::open(&path, store.project_id(), Access::LocalReview)?;
            for batch in &batches {
                validation.apply_changes(batch)?;
            }
        }
        Ok(PreparedImport {
            rows,
            batches,
            files,
            unresolved,
            validated: !unresolved,
            changes,
        })
    }

    pub(crate) fn execute_import(
        &self,
        id: &str,
        key: &str,
        import: &PreparedImport,
        store: &Store,
    ) -> ServiceResult<Value> {
        if import.unresolved {
            return Err(fault("resolve import conflicts before execution"));
        }
        for (path, hash) in &import.files {
            if preview_markdown(path)?.content_hash != *hash {
                return Err(fault("source changed since import preview"));
            }
        }
        let previous: Option<String> = self
            .registry
            .lock()
            .map_err(|_| fault("registry unavailable"))?
            .query_row(
                "SELECT receipt FROM maintenance_jobs WHERE id=?1",
                [id],
                |r| r.get(0),
            )?;
        let checkpoint: Value = previous
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or(json!({"completed":0,"receipts":[]}));
        let completed = checkpoint["completed"].as_u64().unwrap_or(0) as usize;
        let mut receipts = checkpoint["receipts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for (index, batch) in import.batches.iter().enumerate().skip(completed) {
            let receipt = store.apply_changes(batch)?;
            receipts.push(serde_json::to_value(receipt)?);
            let mut db = self
                .registry
                .lock()
                .map_err(|_| fault("registry unavailable"))?;
            let tx = db.transaction()?;
            for operation in &batch.operations {
                if let AgentChange::Document { change } = operation {
                    tx.execute("INSERT INTO import_sources VALUES(?1,?2,?3) ON CONFLICT(project_key,document_id) DO UPDATE SET source_hash=excluded.source_hash",params![key,change.document_id,digest(change.body.as_bytes())])?;
                }
            }
            tx.execute("UPDATE maintenance_jobs SET receipt=?1,updated_at=?2 WHERE id=?3",params![json!({"completed":index+1,"receipts":receipts,"total":import.batches.len(),"publication":"incremental"}).to_string(),now(),id])?;
            tx.commit()?;
        }
        let mut evidence = Vec::new();
        for row in &import.rows {
            if row["resolution"] == "source" || row["state"] == "same" {
                let doc =
                    store.get_document(row["document_id"].as_str().unwrap_or_default(), None)?;
                if row["source_hash"] != doc.citation.content_hash {
                    return Err(fault("import readback hash mismatch"));
                }
                if doc.kind == "evidence" {
                    evidence.push(DocumentReference {
                        document_id: doc.document_id,
                        revision: doc.revision,
                    });
                }
            }
        }
        let mut tasks = Vec::new();
        for operation in import.batches.iter().flat_map(|batch| &batch.operations) {
            match operation {
                AgentChange::Relation { change } => {
                    let actual = store.relation_history(&change.relation_id, 0, 1)?;
                    let relation = actual
                        .first()
                        .ok_or_else(|| fault("import relation missing"))?;
                    if relation.revision != change.expected_revision + 1
                        || relation.source_id != change.source_id
                        || relation.target_id != change.target_id
                        || relation.kind != change.kind
                        || relation.active != change.active
                    {
                        return Err(fault("import relation readback mismatch"));
                    }
                }
                AgentChange::Task { change } => {
                    let actual = store.task_get(&change.task_id, None)?;
                    let task = &actual["task"];
                    if task["revision"] != change.expected_revision + 1
                        || task["document_revision"] != change.document_revision
                        || task["status"] != change.status
                        || task["acceptance"] != serde_json::to_value(&change.acceptance)?
                        || task["results"] != serde_json::to_value(&change.results)?
                        || task["blocked_reason"] != serde_json::to_value(&change.blocked_reason)?
                    {
                        return Err(fault("import task readback mismatch"));
                    }
                    tasks.push(TaskReference {
                        task_id: change.task_id.clone(),
                        revision: change.expected_revision + 1,
                    });
                }
                _ => {}
            }
        }
        // Persist the exact handoff payload before publishing, so a crash can retry its key unchanged.
        let handoff: ChangeSet = if let Some(value) = checkpoint.get("handoff_change") {
            let mut change: ChangeSet = serde_json::from_value(value.clone())?;
            if store.handoff_get(Some(&format!("import-{id}")))?.is_null() {
                if let AgentChange::Handoff { change: handoff } = &mut change.operations[0] {
                    handoff.base_sequence = store.bootstrap()?["project_sequence"]
                        .as_i64()
                        .ok_or_else(|| fault("missing sequence"))?;
                }
            }
            change
        } else {
            let change = ChangeSet {
                idempotency_key: format!("import-{id}-handoff"), expected_sequence: None, actor: "desktop-import".into(),
                operations: vec![AgentChange::Handoff { change: HandoffChange {
                    handoff_id: format!("import-{id}"),
                    base_sequence: store.bootstrap()?["project_sequence"].as_i64().ok_or_else(|| fault("missing sequence"))?,
                    summary: format!("导入作业 {id} 已完成 {} 批；正文、关系和任务回读通过。完整清单与回执保存在维护作业中。", import.batches.len()),
                    tasks: tasks.into_iter().take(32).collect(), evidence: evidence.into_iter().take(64).collect(),
                    completed: vec![], remaining: vec![], blockers: vec![],
                    next_steps: vec!["按项目正常流程审阅资料与验收任务。".into()],
                    unverified: vec!["导入回读不代表人工验收或代码执行结果；引用超出上限时以作业清单为准。".into()], code_baseline: None,
                }}],
            };
            change
        };
        self.registry.lock().map_err(|_| fault("registry unavailable"))?.execute(
            "UPDATE maintenance_jobs SET receipt=?1,updated_at=?2 WHERE id=?3",
            params![json!({"completed":import.batches.len(),"receipts":receipts,"handoff_change":handoff}).to_string(), now(), id])?;
        let handoff_receipt = store.apply_changes(&handoff)?;
        Ok(
            json!({"completed":import.batches.len(),"total":import.batches.len(),"receipts":receipts,"publication":"incremental","readback_verified":true,"handoff":handoff_receipt,"handoff_change":handoff}),
        )
    }
}
fn fault(message: &str) -> ServiceError {
    ServiceError::new("IMPORT_PLAN", message)
}
