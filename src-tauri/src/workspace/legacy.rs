#![allow(dead_code)]
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use plan_core::{
    storage::{
        preview_markdown, AgentContextRequest, ChangeSet, MarkdownPreview, PutDocument,
        PutRelation, Store, TaskListRequest,
    },
    Access, Error,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{Manager, State};
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct WorkspaceState(Arc<Mutex<HashMap<String, Store>>>);

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    DevelopmentProject,
    Projects {
        vault: String,
    },
    Create {
        vault: String,
        project_id: String,
        name: String,
        allow_cloud: bool,
    },
    Open {
        vault: String,
        project_id: String,
    },
    OpenRepository {
        repository: String,
    },
    Close {
        session: String,
    },
    Overview {
        session: String,
    },
    List {
        session: String,
        offset: usize,
        limit: usize,
    },
    Get {
        session: String,
        document_id: String,
        revision: Option<i64>,
    },
    Search {
        session: String,
        query: String,
    },
    Save {
        session: String,
        change: PutDocument,
    },
    History {
        session: String,
        document_id: String,
        offset: usize,
    },
    Diff {
        session: String,
        document_id: String,
        before: i64,
        after: i64,
    },
    PreviewImport {
        session: String,
        path: String,
    },
    Import {
        session: String,
        path: String,
        expected_hash: String,
        expected_revision: i64,
        #[serde(default)]
        confirm_replace: bool,
    },
    Relations {
        session: String,
    },
    RelationHistory {
        session: String,
        relation_id: String,
    },
    SaveRelation {
        session: String,
        change: PutRelation,
    },
    Bind {
        session: String,
        repository: String,
        replace_existing: bool,
    },
    Audit {
        session: String,
    },
    Backup {
        session: String,
        output: String,
    },
    Restore {
        snapshot: String,
        project_id: String,
        output: String,
    },
    Events {
        session: String,
        before_sequence: i64,
    },
    AgentSessions {
        session: String,
        before: Option<i64>,
        limit: usize,
    },
    AgentOperations {
        session: String,
        agent_session: String,
        before: Option<i64>,
        kind: Option<String>,
        failures_only: bool,
        limit: usize,
    },
    TaskList {
        session: String,
        filter: TaskListRequest,
    },
    TaskGet {
        session: String,
        task_id: String,
        revision: Option<i64>,
    },
    AgentContext {
        session: String,
        context: AgentContextRequest,
    },
    ApplyChanges {
        session: String,
        changeset: ChangeSet,
    },
    HandoffGet {
        session: String,
        handoff_id: Option<String>,
    },
    AgentInstructions {
        session: String,
    },
    AnnotationList {
        session: String,
        filter: plan_core::storage::AnnotationListRequest,
    },
    AnnotationGet {
        session: String,
        thread_id: String,
        after_revision: i64,
        limit: usize,
    },
    ProposalList {
        session: String,
        filter: plan_core::storage::ProposalListRequest,
    },
    ProposalGet {
        session: String,
        proposal_id: String,
        document_id: Option<String>,
    },
    HandoffList {
        session: String,
        before_sequence: Option<i64>,
        limit: usize,
    },
    ConfigureModel {
        session: String,
        change: plan_core::storage::ConfigureModel,
    },
    IndexStatus {
        session: String,
    },
    IndexRebuild {
        session: String,
    },
    IndexRun {
        session: String,
        max_documents: usize,
        retry_failed: bool,
    },
    Retrieve {
        session: String,
        query: plan_core::storage::RetrievalRequest,
    },
    RetrievalPurpose {
        session: String,
        document_id: String,
    },
    SetRetrievalPurpose {
        session: String,
        change: plan_core::storage::SetRetrievalPurpose,
    },
    KnowledgeChunk {
        session: String,
        document_id: String,
        revision: i64,
        chunk_id: String,
    },
    Graph {
        session: String,
        query: plan_core::storage::GraphRequest,
    },
}

impl WorkspaceState {
    fn store(&self, session: &str) -> plan_core::Result<Store> {
        self.0
            .lock()
            .map_err(|_| Error::Integrity("session lock poisoned".into()))?
            .get(session)
            .cloned()
            .ok_or(Error::ScopeDenied)
    }

    fn register(&self, store: Store) -> plan_core::Result<Value> {
        let session = Uuid::new_v4().to_string();
        let project = store.bootstrap()?;
        let mut sessions = self
            .0
            .lock()
            .map_err(|_| Error::Integrity("session lock poisoned".into()))?;
        if sessions.len() >= 8 {
            return Err(Error::InvalidInput(
                "close an existing project before opening more".into(),
            ));
        }
        sessions.insert(session.clone(), store);
        Ok(json!({"session":session,"project":project}))
    }

    fn dispatch(&self, request: Request) -> plan_core::Result<Value> {
        match request {
            Request::AgentSessions {
                session,
                before,
                limit,
            } => self.store(&session)?.agent_sessions(before, limit),
            Request::AgentOperations {
                session,
                agent_session,
                before,
                kind,
                failures_only,
                limit,
            } => self.store(&session)?.agent_operations(
                &agent_session,
                before,
                kind.as_deref(),
                failures_only,
                limit,
            ),
            Request::DevelopmentProject => {
                #[cfg(debug_assertions)]
                {
                    development_project(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
                }
                #[cfg(not(debug_assertions))]
                {
                    Ok(Value::Null)
                }
            }
            Request::Projects { vault } => Ok(serde_json::to_value(Store::list_projects(vault)?)?),
            Request::Create {
                vault,
                project_id,
                name,
                allow_cloud,
            } => self.register(Store::create(vault, &project_id, &name, allow_cloud)?),
            Request::Open { vault, project_id } => {
                self.register(Store::open(vault, &project_id, Access::LocalReview)?)
            }
            Request::OpenRepository { repository } => {
                self.register(Store::open_repository(repository, Access::LocalReview)?)
            }
            Request::Close { session } => {
                self.0
                    .lock()
                    .map_err(|_| Error::Integrity("session lock poisoned".into()))?
                    .remove(&session);
                Ok(Value::Null)
            }
            Request::Overview { session } => {
                let store = self.store(&session)?;
                Ok(json!({"project":store.bootstrap()?,"bindings":store.bindings()?}))
            }
            Request::List {
                session,
                offset,
                limit,
            } => Ok(serde_json::to_value(
                self.store(&session)?.list_documents(offset, limit)?,
            )?),
            Request::Get {
                session,
                document_id,
                revision,
            } => Ok(serde_json::to_value(
                self.store(&session)?.get_document(&document_id, revision)?,
            )?),
            Request::Search { session, query } => Ok(serde_json::to_value(
                self.store(&session)?.search(&query, 50, true)?,
            )?),
            Request::Save { session, change } => Ok(serde_json::to_value(
                self.store(&session)?.put_document(&change)?,
            )?),
            Request::History {
                session,
                document_id,
                offset,
            } => Ok(serde_json::to_value(self.store(&session)?.history(
                &document_id,
                offset,
                100,
            )?)?),
            Request::Diff {
                session,
                document_id,
                before,
                after,
            } => Ok(serde_json::to_value(self.store(&session)?.revision_diff(
                &document_id,
                before,
                after,
            )?)?),
            Request::PreviewImport { session, path } => Ok(serde_json::to_value(
                self.store(&session)?.prepare_import(path)?,
            )?),
            Request::Import {
                session,
                path,
                expected_hash,
                expected_revision,
                confirm_replace,
            } => {
                let mut preview: MarkdownPreview = preview_markdown(path)?;
                preview.expected_revision = expected_revision;
                if preview.content_hash != expected_hash {
                    return Err(Error::Integrity(
                        "source changed since preview; preview it again".into(),
                    ));
                }
                Ok(serde_json::to_value(
                    self.store(&session)?
                        .import_markdown_reviewed(&preview, confirm_replace)?,
                )?)
            }
            Request::Relations { session } => Ok(serde_json::to_value(
                self.store(&session)?.relations(true)?,
            )?),
            Request::RelationHistory {
                session,
                relation_id,
            } => Ok(serde_json::to_value(
                self.store(&session)?
                    .relation_history(&relation_id, 0, 100)?,
            )?),
            Request::SaveRelation { session, change } => Ok(serde_json::to_value(
                self.store(&session)?.put_relation(&change)?,
            )?),
            Request::Bind {
                session,
                repository,
                replace_existing,
            } => Ok(serde_json::to_value(
                self.store(&session)?
                    .bind_repository(repository, replace_existing)?,
            )?),
            Request::Audit { session } => Ok(serde_json::to_value(self.store(&session)?.audit()?)?),
            Request::Backup { session, output } => self.store(&session)?.backup(output),
            Request::Restore {
                snapshot,
                project_id,
                output,
            } => Store::restore(snapshot, &project_id, output),
            Request::Events {
                session,
                before_sequence,
            } => Ok(serde_json::to_value(
                self.store(&session)?.events(before_sequence, 100)?,
            )?),
            Request::TaskList { session, filter } => self.store(&session)?.task_list(&filter),
            Request::TaskGet {
                session,
                task_id,
                revision,
            } => self.store(&session)?.task_get(&task_id, revision),
            Request::AgentContext { session, context } => {
                self.store(&session)?.agent_context(&context)
            }
            Request::ApplyChanges { session, changeset } => Ok(serde_json::to_value(
                self.store(&session)?.apply_changes(&changeset)?,
            )?),
            Request::HandoffGet {
                session,
                handoff_id,
            } => self.store(&session)?.handoff_get(handoff_id.as_deref()),
            Request::AgentInstructions { session } => {
                Ok(self.store(&session)?.agent_instructions())
            }
            Request::AnnotationList { session, filter } => {
                self.store(&session)?.annotation_list(&filter)
            }
            Request::AnnotationGet {
                session,
                thread_id,
                after_revision,
                limit,
            } => self
                .store(&session)?
                .annotation_get(&thread_id, after_revision, limit),
            Request::ProposalList { session, filter } => {
                self.store(&session)?.proposal_list(&filter)
            }
            Request::ProposalGet {
                session,
                proposal_id,
                document_id,
            } => self
                .store(&session)?
                .proposal_get(&proposal_id, document_id.as_deref()),
            Request::HandoffList {
                session,
                before_sequence,
                limit,
            } => self.store(&session)?.handoff_list(before_sequence, limit),
            Request::ConfigureModel { session, change } => {
                self.store(&session)?.configure_model(&change)
            }
            Request::IndexStatus { session } => self.store(&session)?.index_status(),
            Request::Graph { session, query } => self.store(&session)?.graph_read(&query),
            Request::IndexRebuild { session } => self.store(&session)?.rebuild_retrieval_index(),
            Request::IndexRun {
                session,
                max_documents,
                retry_failed,
            } => self.store(&session)?.run_index(max_documents, retry_failed),
            Request::Retrieve { session, query } => self.store(&session)?.retrieve(&query),
            Request::RetrievalPurpose {
                session,
                document_id,
            } => self.store(&session)?.retrieval_purpose(&document_id),
            Request::SetRetrievalPurpose { session, change } => {
                self.store(&session)?.set_retrieval_purpose(&change)
            }
            Request::KnowledgeChunk {
                session,
                document_id,
                revision,
                chunk_id,
            } => self
                .store(&session)?
                .knowledge_chunk(&document_id, revision, &chunk_id),
        }
    }
}

#[cfg(any(debug_assertions, test))]
fn development_project(repository: impl AsRef<std::path::Path>) -> plan_core::Result<Value> {
    #[derive(Deserialize)]
    struct Manifest {
        result: String,
        vault: std::path::PathBuf,
        project_id: String,
    }
    let repository = repository.as_ref().canonicalize()?;
    let manifest_path = repository.join(".agent/selfhost/latest.json");
    if !manifest_path.try_exists()? {
        return Ok(Value::Null);
    }
    let manifest_path = manifest_path.canonicalize()?;
    let directory = repository.join(".agent/selfhost").canonicalize()?;
    if !directory.starts_with(&repository) || !manifest_path.starts_with(&directory) {
        return Err(Error::ScopeDenied);
    }
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(manifest_path)?)?;
    if manifest.result != "passed" {
        return Ok(Value::Null);
    }
    let vault = manifest.vault.canonicalize()?;
    if !vault.starts_with(&directory) {
        return Err(Error::ScopeDenied);
    }
    let project = Store::open(&vault, &manifest.project_id, Access::ReadOnly)?.bootstrap()?;
    Ok(json!({"vault":vault,"project_id":project["project_id"],"name":project["name"]}))
}

pub fn workspace_default_vault(
    window: tauri::Window,
    app: tauri::AppHandle,
) -> Result<String, Value> {
    if window.label() != "main" {
        return Err(Error::ScopeDenied.payload());
    }
    app.path()
        .app_local_data_dir()
        .map(|path| path.join("knowledge-vault").to_string_lossy().into_owned())
        .map_err(|error| json!({"code":"PATH_ERROR","message":error.to_string()}))
}

pub async fn workspace_request(
    window: tauri::Window,
    state: State<'_, WorkspaceState>,
    request: Request,
) -> Result<Value, Value> {
    if window.label() != "main" {
        return Err(Error::ScopeDenied.payload());
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        state.dispatch(request).map_err(|error| error.payload())
    })
    .await
    .map_err(|error| json!({"code":"WORKER_ERROR","message":error.to_string()}))?
}
