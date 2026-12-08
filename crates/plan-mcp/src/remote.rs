use super::*;
use plan_core::storage::{AgentChange, ChangeSet, HandoffChange, OperationRequest, PutDocument};
use rmcp::{
    handler::server::ServerHandler,
    service::{NotificationContext, RequestContext, RoleServer},
};
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct RemoteServer {
    credential: Credential,
    project: String,
    policy: WritePolicy,
    session_id: String,
}

fn invalid(message: &str) -> ServiceError {
    ServiceError::new("INVALID_REQUEST", message)
}
fn parsed<T: serde::de::DeserializeOwned>(value: Value) -> ServiceResult<T> {
    serde_json::from_value(value).map_err(Into::into)
}

impl RemoteServer {
    pub async fn connect(
        credential: Credential,
        project: String,
        bound: Option<WritePolicy>,
    ) -> ServiceResult<Self> {
        let bootstrap = transport::request(&credential, json!({"op":"agent","project_id":project,"command":{"method":"read","command":{"method":"bootstrap"}}})).await?;
        let granted = bootstrap["operation_policy"]["allowed_operations"]
            .as_array()
            .ok_or_else(|| invalid("service did not return operation grants"))?;
        let mut names = std::collections::BTreeSet::new();
        for value in granted {
            let op = value
                .as_str()
                .and_then(Operation::parse)
                .ok_or_else(|| invalid("unknown service operation grant"))?;
            if bound.as_ref().is_none_or(|bound| bound.allows(op)) {
                names.insert(op);
            }
        }
        let policy = WritePolicy::Scoped(names);
        let connection = transport::request(&credential, json!({"op":"agent","project_id":project,"allowed_operations":policy.metadata()["allowed_operations"],"command":{"method":"connect"}})).await?;
        let session_id = connection["session_id"]
            .as_str()
            .ok_or_else(|| invalid("service did not return a connection"))?
            .to_owned();
        Ok(Self {
            credential,
            project,
            policy,
            session_id,
        })
    }

    async fn request(&self, command: Value) -> ServiceResult<Value> {
        transport::request(&self.credential, json!({"op":"agent","project_id":self.project,"session_id":self.session_id,"allowed_operations":self.policy.metadata()["allowed_operations"],"command":command})).await
    }

    pub async fn heartbeat(&self) -> ServiceResult<Value> {
        self.request(json!({"method":"heartbeat"})).await
    }
    pub async fn disconnect(&self) -> ServiceResult<Value> {
        self.request(json!({"method":"disconnect"})).await
    }

    async fn read(&self, command: Value) -> ServiceResult<Value> {
        self.request(json!({"method":"read","command":command}))
            .await
    }

    fn metadata(&self) -> Value {
        let mut value = self.policy.metadata();
        value["source"] = "authenticated_service_credential_intersect_launch_limit".into();
        value
    }

    pub(super) fn tools(&self) -> Vec<Tool> {
        let mut tools = catalog::tools(&self.policy);
        let changeset = normalized_schema(&self.policy);
        let bases = json!({"type":"object","additionalProperties":{"type":"object","additionalProperties":false,"properties":{"source_revision":{"type":"integer","minimum":1},"target_revision":{"type":"integer","minimum":1}},"required":["source_revision","target_revision"]}});
        if let Some(apply) = tools.iter_mut().find(|tool| tool.name == "changes_apply") {
            apply.description = Some("Prepare and execute a normalized change using the independent service. Supply a reason and pinned relation_bases for evidence. High-risk changes return APPROVAL_REQUIRED with an intent_id; only the desktop user can approve. Reuse the exact idempotency key and payload after a lost response. Acceptance of tasks still requires separate human review.".into());
            let mut schema = apply.input_schema.as_ref().clone();
            schema["properties"]["changeset"] = changeset.clone();
            schema["properties"]["reason"] =
                json!({"type":"string","minLength":1,"maxLength":2048});
            schema["properties"]["relation_bases"] = bases.clone();
            if schema["properties"].get("change").is_some() {
                schema["properties"]["change"]["properties"]["status"] = json!({"enum":["draft","proposed","accepted","superseded","archived","rejected"]});
            }
            apply.input_schema = std::sync::Arc::new(schema);
        }
        if self.policy.allows_changes() {
            tools.push(tool("operation_prepare", "Freeze a normalized change with its reason, exact baselines and computed impact. Preparation does not publish changes. R3 requires desktop approval before operation_execute.", json!({"request":{"type":"object","additionalProperties":false,"properties":{"reason":{"type":"string","minLength":1,"maxLength":2048},"changes":changeset,"relation_bases":bases},"required":["reason","changes"]}}), &["project_id","request"]));
            tools.push(tool("operation_execute", "Execute an existing frozen intent after the service rechecks scope, baseline and approval. Replays return the stored receipt. Cannot approve or change a frozen payload.", json!({"intent_id":{"type":"string"}}), &["project_id","intent_id"]));
        }
        tools.push(tool("operation_get", "Read your frozen operation, impact, approval state and receipt. Does not grant approval or execute it.", json!({"intent_id":{"type":"string"}}), &["project_id","intent_id"]));
        tools
    }

    async fn prepare_execute(&self, request: OperationRequest) -> ServiceResult<Value> {
        self.check_changes(&request.changes)?;
        let intent = self
            .request(json!({"method":"prepare","request":request}))
            .await?;
        self.request(json!({"method":"execute","intent_id":intent["intent_id"]}))
            .await
    }

    fn check_changes(&self, changes: &ChangeSet) -> ServiceResult<()> {
        for change in &changes.operations {
            self.policy
                .require(Operation::for_change(change))
                .map_err(ServiceError::from)?;
        }
        Ok(())
    }

    pub(super) async fn dispatch(&self, name: &str, mut arguments: Value) -> ServiceResult<Value> {
        if !self.tools().iter().any(|tool| tool.name == name) {
            return Err(ServiceError::new(
                "OPERATION_SCOPE_DENIED",
                "tool unavailable for this connection",
            ));
        }
        let object = arguments
            .as_object_mut()
            .ok_or_else(|| invalid("object arguments required"))?;
        if object.remove("project_id").as_ref().and_then(Value::as_str)
            != Some(self.project.as_str())
        {
            return Err(ServiceError::new(
                "PROJECT_SCOPE_DENIED",
                "project_id must match the bound project",
            ));
        }
        let command = match name {
            "changes_apply" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Args {
                    change: Option<PutDocument>,
                    changeset: Option<ChangeSet>,
                    reason: Option<String>,
                    #[serde(default)]
                    relation_bases: BTreeMap<String, plan_core::storage::RelationBasis>,
                }
                let args: Args = parsed(arguments)?;
                let changes = match (args.change, args.changeset) {
                    (Some(change), None) => ChangeSet {
                        idempotency_key: change.idempotency_key.clone(),
                        expected_sequence: None,
                        actor: "mcp".into(),
                        operations: vec![AgentChange::Document {
                            change: plan_core::storage::DocumentMutation {
                                document_id: change.document_id,
                                expected_revision: change.expected_revision,
                                title: change.title,
                                kind: change.kind,
                                status: change.status,
                                body: change.body,
                                source: change.source,
                            },
                        }],
                    },
                    (None, Some(changes)) => changes,
                    _ => return Err(invalid("provide exactly one of change or changeset")),
                };
                return self
                    .prepare_execute(OperationRequest {
                        reason: args.reason.unwrap_or_else(|| "MCP submitted change".into()),
                        changes,
                        relation_bases: args.relation_bases,
                    })
                    .await;
            }
            "handoff_record" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Args {
                    idempotency_key: String,
                    actor: String,
                    handoff: HandoffChange,
                }
                let args: Args = parsed(arguments)?;
                return self
                    .prepare_execute(OperationRequest {
                        reason: "Record work handoff".into(),
                        relation_bases: BTreeMap::new(),
                        changes: ChangeSet {
                            idempotency_key: args.idempotency_key,
                            expected_sequence: None,
                            actor: args.actor,
                            operations: vec![AgentChange::Handoff {
                                change: args.handoff,
                            }],
                        },
                    })
                    .await;
            }
            "operation_prepare" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Args {
                    request: OperationRequest,
                }
                let args: Args = parsed(arguments)?;
                self.check_changes(&args.request.changes)?;
                return self
                    .request(json!({"method":"prepare","request":args.request}))
                    .await;
            }
            "operation_execute" | "operation_get" => {
                arguments["method"] = if name == "operation_execute" {
                    "execute"
                } else {
                    "operation"
                }
                .into();
                return self.request(arguments).await;
            }
            "index_run" => {
                arguments["method"] = "index_run".into();
                if arguments.get("max_documents").is_none() {
                    arguments["max_documents"] = 1.into();
                }
                if arguments.get("retry_failed").is_none() {
                    arguments["retry_failed"] = false.into();
                }
                return self.request(arguments).await;
            }
            "project_bootstrap" => flat("bootstrap", arguments),
            "knowledge_get" => flat("get", arguments),
            "knowledge_search" => json!({"method":"retrieve","query":arguments}),
            "context_get" => json!({"method":"context","context":arguments}),
            "task_list" => json!({"method":"task_list","filter":arguments}),
            "annotation_list" => json!({"method":"annotation_list","filter":arguments}),
            "proposal_list" => json!({"method":"proposal_list","filter":arguments}),
            "graph_read" => json!({"method":"graph","query":arguments}),
            "revision_diff" => flat("diff", arguments),
            "knowledge_chunk" => flat("chunk", arguments),
            "agent_instructions" => flat("instructions", arguments),
            "agent_guide" => {
                if arguments.get("topic").is_none() {
                    arguments["topic"] = "overview".into();
                }
                flat("guide", arguments)
            }
            "annotation_get" => {
                if arguments.get("after_revision").is_none() {
                    arguments["after_revision"] = 0.into();
                }
                if arguments.get("limit").is_none() {
                    arguments["limit"] = 50.into();
                }
                flat(name, arguments)
            }
            "handoff_list" => {
                if arguments.get("limit").is_none() {
                    arguments["limit"] = 20.into();
                }
                flat(name, arguments)
            }
            _ => flat(name, arguments),
        };
        let mut value = self.read(command).await?;
        if name == "knowledge_get" {
            value["current_retrieval_purpose"] = self
                .read(json!({"method":"retrieval_purpose","document_id":value["document_id"]}))
                .await?;
        }
        if ["project_bootstrap", "agent_instructions", "agent_guide"].contains(&name) {
            value["operation_policy"] = self.metadata();
            value["agent_activity"] = json!({"enabled":true,"storage":"service managed project sidecar","records_content":false,"changes_project_sequence":false});
            if name != "project_bootstrap" {
                let key = if name == "agent_guide" {
                    "markdown"
                } else {
                    "text"
                };
                value[key] = format!("{}\n\nAll writes use operation_prepare / operation_execute through the service. APPROVAL_REQUIRED is not success; request desktop review and poll operation_get. Current revision is not proof of human acceptance. Task human acceptance remains independent. Service authorization and live policy override legacy guide restrictions.{}", value[key].as_str().unwrap_or_default(), self.policy.guide_notice()).into();
            }
        }
        Ok(value)
    }
}

fn flat(method: &str, mut args: Value) -> Value {
    args["method"] = method.into();
    args
}

fn normalized_schema(policy: &WritePolicy) -> Value {
    let mut schema = m2_api::changeset_schema();
    let variants = schema["properties"]["operations"]["items"]["oneOf"]
        .as_array_mut()
        .expect("change variants");
    variants.retain(|v| {
        v["properties"]["op"]["const"]
            .as_str()
            .and_then(Operation::parse)
            .is_some_and(|op| policy.allows(op))
    });
    for variant in variants {
        match variant["properties"]["op"]["const"]
            .as_str()
            .unwrap_or_default()
        {
            "document" | "classified_document" => {
                variant["properties"]["change"]["properties"]["status"] = json!({"enum":["draft","proposed","accepted","superseded","archived","rejected"]})
            }
            "relation" => {
                variant["properties"]["change"]["properties"]["kind"] = json!({"enum":["depends_on","contains","implements","supports","relates_to","constrains","supersedes"]})
            }
            _ => {}
        }
    }
    schema
}

impl ServerHandler for RemoteServer {
    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        if let Some(info) = context.peer.peer_info() {
            if self.request(json!({"method":"identify","name":info.client_info.name,"version":info.client_info.version})).await.is_err() {
                eprintln!("plan-mcp: service connection identification failed");
            }
        }
    }
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("plan-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions("Start with project_bootstrap and agent_guide. This adapter connects to the independent workspace service and never opens the Vault. All writes use frozen operation intents. High-risk writes return APPROVAL_REQUIRED; only a desktop user can approve. actor and client names confer no authority. Task acceptance is separate. On service loss report the error; never start a service or write files as fallback.")
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        self.read(json!({"method":"bootstrap"}))
            .await
            .map_err(|e| ErrorData::internal_error("service unavailable", Some(e.value())))?;
        Ok(ListToolsResult::with_all_items(self.tools()))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(match self
            .dispatch(
                &request.name,
                Value::Object(request.arguments.unwrap_or_default()),
            )
            .await
        {
            Ok(value) => CallToolResult::structured(value),
            Err(error) => CallToolResult::structured_error(error.value()),
        }
        .into())
    }
    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        self.read(json!({"method":"bootstrap"}))
            .await
            .map_err(|e| ErrorData::internal_error("service unavailable", Some(e.value())))?;
        let mut resources = vec![Resource::new(
            format!("plan://project/{}/bootstrap", self.project),
            "Project bootstrap",
        )];
        for topic in ["overview", "planning", "review", "closing", "safety"] {
            resources.push(Resource::new(
                format!("plan://project/{}/guide/{topic}", self.project),
                format!("Agent guide: {topic}"),
            ));
        }
        Ok(ListResourcesResult::with_all_items(resources))
    }
    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let root = format!("plan://project/{}/", self.project);
        let (name, args) = if request.uri == format!("{root}bootstrap") {
            ("project_bootstrap", json!({"project_id":self.project}))
        } else if let Some(topic) = request.uri.strip_prefix(&format!("{root}guide/")) {
            (
                "agent_guide",
                json!({"project_id":self.project,"topic":topic}),
            )
        } else {
            return Err(ErrorData::invalid_params("unknown project resource", None));
        };
        let value = self
            .dispatch(name, args)
            .await
            .map_err(|e| ErrorData::invalid_params("resource unavailable", Some(e.value())))?;
        let text = if name == "agent_guide" {
            value["markdown"].as_str().unwrap_or_default().to_owned()
        } else {
            value.to_string()
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(text, request.uri)]).into())
    }
}
