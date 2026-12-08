use crate::desktop::{Controller, DesktopState};
use plan_core::{
    storage::{AgentContextRequest, ChangeSet, PutDocument, PutRelation, TaskListRequest},
    Error,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::State;
use workspace_service::{ServiceError, ServiceResult};

#[cfg(test)]
#[path = "workspace/legacy.rs"]
mod legacy;
#[path = "workspace/sessions.rs"]
mod sessions;

#[derive(Clone, Default)]
pub struct WorkspaceState(Arc<Mutex<ProjectSessions>>);

#[derive(Default)]
struct ProjectSessions {
    page: u64,
    entries: HashMap<String, String>,
}

#[derive(serde::Serialize, Deserialize)]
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
    async fn register(
        &self,
        controller: &Controller,
        project: Value,
        page: u64,
    ) -> ServiceResult<Value> {
        let key = project["project_key"]
            .as_str()
            .ok_or_else(|| ServiceError::new("INVALID_RESPONSE", "missing project identity"))?
            .to_owned();
        let bootstrap = controller.request(json!({"op":"project","project_key":key,"command":{"method":"read","command":{"method":"bootstrap"}}})).await?;
        let session = self.insert_session(page, key.clone())?;
        Ok(
            json!({"session":session,"project":bootstrap,"project_key":key,"vault_id":project["vault_id"],"vault":project["vault"]}),
        )
    }

    pub async fn dispatch(
        &self,
        controller: &Controller,
        request: Request,
    ) -> ServiceResult<Value> {
        let page = self.page()?;
        let mut value = serde_json::to_value(request)?;
        let op = value["op"].as_str().unwrap_or_default().to_owned();
        match op.as_str() {
            "development_project" => return Ok(Value::Null),
            "projects" => {
                return controller
                    .request(json!({"op":"vault_projects","vault":value["vault"]}))
                    .await
            }
            "create" => {
                value["op"] = "create_project".into();
                let project = controller.request(value).await?;
                return self.register(controller, project, page).await;
            }
            "open" => {
                value["op"] = "register_project".into();
                let project = controller.request(value).await?;
                return self.register(controller, project, page).await;
            }
            "open_repository" => {
                value["op"] = "register_repository".into();
                let project = controller.request(value).await?;
                return self.register(controller, project, page).await;
            }
            "restore" => {
                return Err(ServiceError::new(
                    "MAINTENANCE_REQUIRED",
                    "请通过服务维护作业预览并恢复到新位置",
                ))
            }
            _ => {}
        }
        let session = value["session"]
            .as_str()
            .ok_or_else(|| ServiceError::new("PROJECT_SCOPE_DENIED", "project session required"))?
            .to_owned();
        if op == "close" {
            self.close_session(&session)?;
            return Ok(Value::Null);
        }
        let key = self.session_key(&session)?;
        if op == "overview" {
            let project = controller.request(json!({"op":"project","project_key":key,"command":{"method":"read","command":{"method":"bootstrap"}}})).await?;
            let bindings = controller
                .request(json!({"op":"project","project_key":key,"command":{"method":"bindings"}}))
                .await?;
            return Ok(json!({"project":project,"bindings":bindings}));
        }
        let object = value.as_object_mut().expect("serialized object");
        object.remove("op");
        object.remove("session");
        let method = match op.as_str() {
            "apply_changes" => "apply",
            "agent_context" => "context",
            "agent_instructions" => "instructions",
            "knowledge_chunk" => "chunk",
            other => other,
        };
        value["method"] = method.into();
        if op == "import" && value.get("confirm_replace").is_none() {
            value["confirm_replace"] = false.into();
        }
        let reads = [
            "list",
            "get",
            "search",
            "history",
            "diff",
            "relations",
            "relation_history",
            "task_list",
            "task_get",
            "agent_context",
            "handoff_get",
            "agent_instructions",
            "annotation_list",
            "annotation_get",
            "proposal_list",
            "proposal_get",
            "handoff_list",
            "index_status",
            "retrieve",
            "retrieval_purpose",
            "knowledge_chunk",
            "graph",
        ];
        let command = if reads.contains(&op.as_str()) {
            json!({"method":"read","command":value})
        } else {
            value
        };
        controller
            .request(json!({"op":"project","project_key":key,"command":command}))
            .await
    }
}

#[tauri::command]
pub fn workspace_default_vault(
    window: tauri::Window,
    _app: tauri::AppHandle,
) -> Result<String, Value> {
    if window.label() != "main" {
        return Err(Error::ScopeDenied.payload());
    }
    std::env::current_exe()
        .and_then(|executable| crate::storage_paths::data_root(&executable))
        .map(|path| path.join("knowledge-vault").to_string_lossy().into_owned())
        .map_err(|error| json!({"code":"PATH_ERROR","message":error.to_string()}))
}

#[tauri::command]
pub async fn workspace_request(
    window: tauri::Window,
    state: State<'_, WorkspaceState>,
    desktop: State<'_, DesktopState>,
    request: Request,
) -> Result<Value, Value> {
    if window.label() != "main" {
        return Err(Error::ScopeDenied.payload());
    }
    let controller = desktop.controller().map_err(|error| error.value())?;
    state
        .dispatch(&controller, request)
        .await
        .map_err(|error| error.value())
}
