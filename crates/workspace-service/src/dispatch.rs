use crate::{
    protocol::*,
    registry::{fault, Principal, Service},
};
use plan_core::storage::*;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum Read {
    Bootstrap,
    List {
        offset: usize,
        limit: usize,
    },
    Get {
        document_id: String,
        revision: Option<i64>,
    },
    History {
        document_id: String,
        offset: usize,
    },
    Diff {
        document_id: String,
        before: i64,
        after: i64,
    },
    Retrieve {
        query: RetrievalRequest,
    },
    Search {
        query: String,
    },
    Relations,
    RelationHistory {
        relation_id: String,
    },
    TaskList {
        filter: TaskListRequest,
    },
    TaskGet {
        task_id: String,
        revision: Option<i64>,
    },
    Context {
        context: AgentContextRequest,
    },
    HandoffGet {
        handoff_id: Option<String>,
    },
    HandoffList {
        before_sequence: Option<i64>,
        limit: usize,
    },
    AnnotationList {
        filter: AnnotationListRequest,
    },
    AnnotationGet {
        thread_id: String,
        after_revision: i64,
        limit: usize,
    },
    ProposalList {
        filter: ProposalListRequest,
    },
    ProposalGet {
        proposal_id: String,
        document_id: Option<String>,
    },
    Guide {
        topic: String,
    },
    Instructions,
    IndexStatus,
    Chunk {
        document_id: String,
        revision: i64,
        chunk_id: String,
    },
    Graph {
        query: GraphRequest,
    },
    RetrievalPurpose {
        document_id: String,
    },
}

fn read(store: &Store, command: Value) -> ServiceResult<Value> {
    Ok(match parse::<Read>(command)? {
        Read::Bootstrap => store.bootstrap()?,
        Read::List { offset, limit } => serde_json::to_value(store.list_documents(offset, limit)?)?,
        Read::Get {
            document_id,
            revision,
        } => serde_json::to_value(store.get_document(&document_id, revision)?)?,
        Read::History {
            document_id,
            offset,
        } => serde_json::to_value(store.history(&document_id, offset, 100)?)?,
        Read::Diff {
            document_id,
            before,
            after,
        } => serde_json::to_value(store.revision_diff(&document_id, before, after)?)?,
        Read::Retrieve { query } => store.retrieve(&query)?,
        Read::Search { query } => serde_json::to_value(store.search(&query, 50, true)?)?,
        Read::Relations => serde_json::to_value(store.relations(true)?)?,
        Read::RelationHistory { relation_id } => {
            serde_json::to_value(store.relation_history(&relation_id, 0, 100)?)?
        }
        Read::TaskList { filter } => store.task_list(&filter)?,
        Read::TaskGet { task_id, revision } => store.task_get(&task_id, revision)?,
        Read::Context { context } => store.agent_context(&context)?,
        Read::HandoffGet { handoff_id } => store.handoff_get(handoff_id.as_deref())?,
        Read::HandoffList {
            before_sequence,
            limit,
        } => store.handoff_list(before_sequence, limit)?,
        Read::AnnotationList { filter } => store.annotation_list(&filter)?,
        Read::AnnotationGet {
            thread_id,
            after_revision,
            limit,
        } => store.annotation_get(&thread_id, after_revision, limit)?,
        Read::ProposalList { filter } => store.proposal_list(&filter)?,
        Read::ProposalGet {
            proposal_id,
            document_id,
        } => store.proposal_get(&proposal_id, document_id.as_deref())?,
        Read::Guide { topic } => store.agent_guide(&topic)?,
        Read::Instructions => store.agent_instructions(),
        Read::IndexStatus => store.index_status()?,
        Read::Chunk {
            document_id,
            revision,
            chunk_id,
        } => store.knowledge_chunk(&document_id, revision, &chunk_id)?,
        Read::Graph { query } => store.graph_read(&query)?,
        Read::RetrievalPurpose { document_id } => store.retrieval_purpose(&document_id)?,
    })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum AgentCommand {
    Connect,
    Identify {
        name: String,
        version: String,
    },
    Heartbeat,
    Disconnect,
    Read {
        command: Value,
    },
    Prepare {
        request: OperationRequest,
    },
    Execute {
        intent_id: String,
    },
    Operation {
        intent_id: String,
    },
    IndexRun {
        max_documents: usize,
        retry_failed: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentRequest {
    op: String,
    project_id: String,
    #[serde(default)]
    allowed_operations: Option<Vec<String>>,
    #[serde(default)]
    session_id: Option<String>,
    command: AgentCommand,
}

impl Service {
    pub(crate) fn agent(&self, principal: &Principal, request: Value) -> ServiceResult<Value> {
        if principal.manager {
            return Err(ServiceError::new(
                "AGENT_IDENTITY_REQUIRED",
                "management identity cannot impersonate an Agent",
            ));
        }
        let raw_command = request["command"].clone();
        let request: AgentRequest = parse(request)?;
        let _ = request.op;
        let mut restricted = principal.clone();
        if let Some(allowed) = &request.allowed_operations {
            if allowed.iter().any(|op| {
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
                return Err(fault("unknown operation category in launch restriction"));
            }
            restricted.operations.retain(|op| allowed.contains(op));
        }
        let principal = &restricted;
        let project = self.project(
            principal
                .project_key
                .as_deref()
                .ok_or_else(|| fault("credential has no project"))?,
        )?;
        if project.project_id != request.project_id {
            return Err(ServiceError::new(
                "PROJECT_SCOPE_DENIED",
                "credential is bound to another project",
            ));
        }
        let vault_lock = self.vault_lock(&project.vault_id)?;
        let _vault_guard = vault_lock
            .read()
            .map_err(|_| fault("vault lock unavailable"))?;
        let project = self.project(&project.project_key)?;
        let store = self.store(&project, false)?;
        if matches!(request.command, AgentCommand::Connect) {
            return self.begin_connection(principal, &store);
        }
        let persistent = request.session_id.is_some();
        let activity = match &request.session_id {
            Some(id) => self.connection(principal, id)?,
            None => store.begin_agent_session(
                &json!({"mode":"service_credential","allowed_operations":principal.operations}),
            )?,
        };
        match &request.command {
            AgentCommand::Identify { name, version } => {
                activity.identify(name, version)?;
                return Ok(Value::Null);
            }
            AgentCommand::Heartbeat => {
                activity.heartbeat()?;
                return Ok(Value::Null);
            }
            AgentCommand::Disconnect => {
                return self.end_connection(
                    principal,
                    request
                        .session_id
                        .as_deref()
                        .ok_or_else(|| fault("session_id required"))?,
                )
            }
            _ => {}
        }
        let method = raw_command["method"].as_str().unwrap_or("unknown");
        let result = crate::activity::recorded(&activity, method, &raw_command, || {
            match request.command {
                AgentCommand::Read { command } => {
                    let mut result = read(&store, command.clone())?;
                    if command["method"] == "bootstrap" {
                        result["operation_policy"] = json!({"source":"authenticated_service_credential","allowed_operations":principal.operations,"authorization_revision":principal.revision,"local_review":false});
                        result["project_key"] = project.project_key.into();
                    }
                    Ok(result)
                }
                AgentCommand::Prepare { request } => {
                    let store = self.store(&project, true)?;
                    Ok(serde_json::to_value(store.prepare_operation(
                        &self.identity(principal, &project)?,
                        &request,
                    )?)?)
                }
                AgentCommand::Execute { intent_id } => {
                    let store = self.store(&project, true)?;
                    Ok(serde_json::to_value(store.execute_operation(
                        &self.identity(principal, &project)?,
                        &intent_id,
                    )?)?)
                }
                AgentCommand::Operation { intent_id } => Ok(serde_json::to_value(
                    store.operation_get(&self.identity(principal, &project)?, &intent_id)?,
                )?),
                AgentCommand::IndexRun {
                    max_documents,
                    retry_failed,
                } => {
                    if !principal.operations.iter().any(|op| op == "index") {
                        return Err(ServiceError::new(
                            "OPERATION_SCOPE_DENIED",
                            "index permission required",
                        ));
                    }
                    Ok(self
                        .store(&project, true)?
                        .run_index(max_documents, retry_failed)?)
                }
                AgentCommand::Connect
                | AgentCommand::Identify { .. }
                | AgentCommand::Heartbeat
                | AgentCommand::Disconnect => unreachable!("handled connection commands"),
            }
        });
        if !persistent {
            let _ = activity.close(result.is_err());
        }
        result
    }
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
enum DesktopCommand {
    Read {
        command: Value,
    },
    Save {
        change: PutDocument,
    },
    Apply {
        changeset: ChangeSet,
    },
    SaveRelation {
        change: PutRelation,
    },
    SetRetrievalPurpose {
        change: SetRetrievalPurpose,
    },
    ConfigureModel {
        change: ConfigureModel,
    },
    IndexRun {
        max_documents: usize,
        retry_failed: bool,
    },
    IndexRebuild,
    Audit,
    Events {
        before_sequence: i64,
    },
    AgentSessions {
        before: Option<i64>,
        limit: usize,
    },
    AgentOperations {
        agent_session: String,
        before: Option<i64>,
        kind: Option<String>,
        failures_only: bool,
        limit: usize,
    },
    Operations {
        before: Option<i64>,
        limit: usize,
    },
    Operation {
        intent_id: String,
    },
    ReviewOperation {
        intent_id: String,
        approve: bool,
        note: String,
    },
    Policy,
    SetPolicy {
        expected_revision: i64,
        policy: OperationPolicy,
    },
    Protect {
        document_id: String,
        expected_revision: i64,
        enabled: bool,
        reason: String,
    },
    Bindings,
    Bind {
        repository: String,
        replace_existing: bool,
    },
    PreviewImport {
        path: String,
    },
    Import {
        path: String,
        expected_hash: String,
        expected_revision: i64,
        confirm_replace: bool,
    },
    Backup {
        output: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopRequest {
    op: String,
    project_key: String,
    command: DesktopCommand,
}

impl Service {
    pub(crate) fn desktop(&self, _principal: &Principal, request: Value) -> ServiceResult<Value> {
        let request: DesktopRequest = parse(request)?;
        let _ = request.op;
        let project = self.project(&request.project_key)?;
        let vault_lock = self.vault_lock(&project.vault_id)?;
        let _vault_guard = vault_lock
            .read()
            .map_err(|_| fault("vault lock unavailable"))?;
        let project = self.project(&request.project_key)?;
        let write = !matches!(
            &request.command,
            DesktopCommand::Read { .. }
                | DesktopCommand::Audit
                | DesktopCommand::Events { .. }
                | DesktopCommand::AgentSessions { .. }
                | DesktopCommand::AgentOperations { .. }
                | DesktopCommand::Operations { .. }
                | DesktopCommand::Operation { .. }
                | DesktopCommand::Policy
                | DesktopCommand::Bindings
                | DesktopCommand::PreviewImport { .. }
                | DesktopCommand::Backup { .. }
        );
        let local_read = matches!(
            &request.command,
            DesktopCommand::Operations { .. } | DesktopCommand::Operation { .. }
        );
        let store = self.store(&project, write)?;
        let store = if local_read {
            if store.bootstrap()?["schema_version"] != 9 {
                return Err(ServiceError::new(
                    "MIGRATION_REQUIRED",
                    "explicit migration required",
                ));
            }
            Store::open(
                &project.vault,
                &project.project_id,
                plan_core::Access::LocalReview,
            )?
        } else {
            store
        };
        Ok(match request.command {
            DesktopCommand::Read { command } => read(&store, command)?,
            DesktopCommand::Save { change } => serde_json::to_value(store.put_document(&change)?)?,
            DesktopCommand::Apply { changeset } => {
                serde_json::to_value(store.apply_changes(&changeset)?)?
            }
            DesktopCommand::SaveRelation { change } => {
                serde_json::to_value(store.put_relation(&change)?)?
            }
            DesktopCommand::SetRetrievalPurpose { change } => {
                store.set_retrieval_purpose(&change)?
            }
            DesktopCommand::ConfigureModel { change } => store.configure_model(&change)?,
            DesktopCommand::IndexRun {
                max_documents,
                retry_failed,
            } => store.run_index(max_documents, retry_failed)?,
            DesktopCommand::IndexRebuild => store.rebuild_retrieval_index()?,
            DesktopCommand::Audit => serde_json::to_value(store.audit()?)?,
            DesktopCommand::Events { before_sequence } => {
                serde_json::to_value(store.events(before_sequence, 100)?)?
            }
            DesktopCommand::AgentSessions { before, limit } => {
                store.agent_sessions(before, limit)?
            }
            DesktopCommand::AgentOperations {
                agent_session,
                before,
                kind,
                failures_only,
                limit,
            } => store.agent_operations(
                &agent_session,
                before,
                kind.as_deref(),
                failures_only,
                limit,
            )?,
            DesktopCommand::Operations { before, limit } => store.operation_list(before, limit)?,
            DesktopCommand::Operation { intent_id } => store.operation_detail(&intent_id)?,
            DesktopCommand::ReviewOperation {
                intent_id,
                approve,
                note,
            } => serde_json::to_value(store.review_operation(&intent_id, approve, &note)?)?,
            DesktopCommand::Policy => store.operation_policy()?,
            DesktopCommand::SetPolicy {
                expected_revision,
                policy,
            } => store.set_operation_policy(expected_revision, &policy)?,
            DesktopCommand::Protect {
                document_id,
                expected_revision,
                enabled,
                reason,
            } => {
                store.set_document_protection(&document_id, expected_revision, enabled, &reason)?
            }
            DesktopCommand::Bindings => serde_json::to_value(store.bindings()?)?,
            DesktopCommand::Bind {
                repository,
                replace_existing,
            } => serde_json::to_value(store.bind_repository(repository, replace_existing)?)?,
            DesktopCommand::PreviewImport { path } => {
                serde_json::to_value(store.prepare_import(path)?)?
            }
            DesktopCommand::Import {
                path,
                expected_hash,
                expected_revision,
                confirm_replace,
            } => {
                let mut preview = preview_markdown(path)?;
                if preview.content_hash != expected_hash {
                    return Err(fault("source changed since preview"));
                }
                preview.expected_revision = expected_revision;
                serde_json::to_value(store.import_markdown_reviewed(&preview, confirm_replace)?)?
            }
            DesktopCommand::Backup { output } => store.backup(output)?,
        })
    }
}
