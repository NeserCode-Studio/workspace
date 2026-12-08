use super::{parse, review_api, tool};
use plan_core::storage::{AgentChange, ChangeSet, HandoffChange, Store, TaskListRequest};
use rmcp::model::Tool;
use serde::Deserialize;
use serde_json::{json, Value};

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}

fn id() -> Value {
    json!({"type":"string","pattern":"^[A-Za-z0-9_-]{1,80}$"})
}
fn revision(create: bool) -> Value {
    json!({"type":"integer","minimum":if create {0}else{1}})
}
fn text(max: usize) -> Value {
    json!({"type":"string","minLength":1,"maxLength":max})
}
fn reference(task: bool) -> Value {
    if task {
        object(
            json!({"task_id":id(),"revision":revision(false)}),
            &["task_id", "revision"],
        )
    } else {
        object(
            json!({"document_id":id(),"revision":revision(false)}),
            &["document_id", "revision"],
        )
    }
}
fn array(items: Value, max: usize) -> Value {
    json!({"type":"array","items":items,"maxItems":max})
}

pub(super) fn handoff_schema() -> Value {
    let items = array(text(2048), 64);
    object(
        json!({"handoff_id":id(),"base_sequence":revision(true),"summary":text(16384),
        "tasks":array(reference(true),32),"evidence":array(reference(false),64),"completed":items,
        "remaining":items,"blockers":items,"next_steps":items,"unverified":items,
        "code_baseline":{"type":["string","null"],"maxLength":512,"description":"Known commit/hash or null (unknown). Caller report, not verified by the server."}}),
        &[
            "handoff_id",
            "base_sequence",
            "summary",
            "tasks",
            "evidence",
            "completed",
            "remaining",
            "blockers",
            "next_steps",
            "unverified",
        ],
    )
}

fn operation(name: &str, change: Value) -> Value {
    object(
        json!({"op":{"const":name},"change":change}),
        &["op", "change"],
    )
}

pub(super) fn changeset_schema() -> Value {
    let document = object(
        json!({"document_id":id(),"expected_revision":revision(true),"title":text(256),
        "kind":{"enum":["design","constraint","decision","requirement","module","milestone","task","evidence"]},
        "status":{"enum":["draft","proposed","archived"]},"body":{"type":"string","maxLength":262144},
        "source":{"type":["string","null"],"maxLength":1024}}),
        &[
            "document_id",
            "expected_revision",
            "title",
            "kind",
            "status",
            "body",
        ],
    );
    let relation = object(
        json!({"relation_id":id(),"expected_revision":revision(true),"source_id":id(),"target_id":id(),
        "kind":{"const":"depends_on"},"active":{"type":"boolean"}}),
        &[
            "relation_id",
            "expected_revision",
            "source_id",
            "target_id",
            "kind",
            "active",
        ],
    );
    let acceptance = object(
        json!({"id":id(),"description":text(2048),"requires_user":{"type":"boolean"}}),
        &["id", "description", "requires_user"],
    );
    let result = object(
        json!({"criterion_id":id(),"passed":{"type":"boolean"},"evidence":reference(false)}),
        &["criterion_id", "passed", "evidence"],
    );
    let mut criteria = array(acceptance, 64);
    criteria["minItems"] = 1.into();
    let task = object(
        json!({"task_id":id(),"expected_revision":revision(true),"document_revision":revision(false),
        "status":{"enum":["todo","in_progress","blocked","ready_for_review","done","cancelled"]},
        "acceptance":criteria,"results":array(result,64),"blocked_reason":{"type":["string","null"],"maxLength":2048}}),
        &[
            "task_id",
            "expected_revision",
            "document_revision",
            "status",
            "acceptance",
            "results",
        ],
    );
    let mut classified_document = operation("classified_document", document.clone());
    classified_document["properties"]["purpose"] =
        json!({"enum":["knowledge","execution_record","evaluation"]});
    classified_document["properties"]["expected_purpose_revision"] = revision(true);
    classified_document["required"] =
        json!(["op", "change", "purpose", "expected_purpose_revision"]);
    let purpose = object(
        json!({"document_id":id(),"expected_document_revision":revision(false),
        "expected_revision":revision(true),"purpose":{"enum":["knowledge","execution_record","evaluation"]}}),
        &[
            "document_id",
            "expected_document_revision",
            "expected_revision",
            "purpose",
        ],
    );
    object(
        json!({"idempotency_key":text(128),"expected_sequence":{"type":["integer","null"],"minimum":0},"actor":text(128),
        "operations":{"type":"array","minItems":1,"maxItems":16,"items":{"oneOf":[classified_document,operation("retrieval_purpose",purpose),operation("document",document),operation("relation",relation),operation("task",task),operation("handoff",handoff_schema()),operation("annotation",review_api::annotation_schema()),operation("proposal",review_api::proposal_schema())]}}}),
        &["idempotency_key", "actor", "operations"],
    )
}

pub(super) fn tools(writable: bool) -> Vec<Tool> {
    let mut tools=vec![
        tool("task_list","List active task executions with status/dependency filters. Cursor is bound to the project sequence and filters; on SEQUENCE_CONFLICT restart pagination. Document review status and execution status differ. Uninitialized task documents are not execution records.",json!({
            "status":{"enum":["todo","in_progress","blocked","ready_for_review","done","cancelled"]},
            "dependency_ready":{"type":"boolean"},"cursor":{"type":"string","maxLength":1024},"limit":{"type":"integer","minimum":1,"maximum":100}}),&["project_id"]),
        tool("task_get","Read a task execution revision, its cited document and CURRENT dependency closure. Check is_current and document_is_current before resuming; historical reads do not reconstruct a historical dependency graph.",json!({"task_id":id(),"revision":revision(false)}),&["project_id","task_id"]),
        tool("revision_diff","Read two explicit document revisions and changed line blocks. Preserves final-newline differences; not a minimal edit script.",json!({"document_id":id(),"before":revision(false),"after":revision(false)}),&["project_id","document_id","before","after"]),
        tool("handoff_get","Read latest or named project-scoped handoff. sequence_changed and stale_references indicate drift. This is an actor report; re-read current task context and constraints before acting.",json!({"handoff_id":id()}),&["project_id"]),
        tool("agent_instructions","Generate reviewable project instructions for manual placement in an Agent/client configuration. Does not modify files or client settings.",json!({}),&["project_id"]),
    ];
    if writable {
        tools.push(tool("handoff_record","Record an immutable session handoff with evidence revisions, unverified work and next steps. base_sequence must equal the latest project sequence; re-read context on conflict. Identical retry key/payload returns the same receipt. Does not complete a task or confer human approval.",json!({"idempotency_key":text(128),"actor":text(128),"handoff":handoff_schema()}),&["project_id","idempotency_key","actor","handoff"]));
    }
    tools
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    project_id: String,
    status: Option<String>,
    dependency_ready: Option<bool>,
    cursor: Option<String>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskArgs {
    project_id: String,
    task_id: String,
    revision: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiffArgs {
    project_id: String,
    document_id: String,
    before: i64,
    after: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffArgs {
    project_id: String,
    handoff_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordArgs {
    project_id: String,
    idempotency_key: String,
    actor: String,
    handoff: HandoffChange,
}

pub(super) fn dispatch(store: &Store, name: &str, args: Value) -> plan_core::Result<Value> {
    match name {
        "task_list" => {
            let args: ListArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.task_list(&TaskListRequest {
                status: args.status,
                dependency_ready: args.dependency_ready,
                cursor: args.cursor,
                limit: args.limit,
            })
        }
        "task_get" => {
            let args: TaskArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.task_get(&args.task_id, args.revision)
        }
        "revision_diff" => {
            let args: DiffArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            Ok(serde_json::to_value(store.revision_diff(
                &args.document_id,
                args.before,
                args.after,
            )?)?)
        }
        "handoff_get" => {
            let args: HandoffArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.handoff_get(args.handoff_id.as_deref())
        }
        "agent_instructions" => {
            let args: super::ScopeArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            Ok(store.agent_instructions())
        }
        "handoff_record" => {
            let args: RecordArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            Ok(serde_json::to_value(store.apply_changes(&ChangeSet {
                idempotency_key: args.idempotency_key,
                expected_sequence: Some(args.handoff.base_sequence),
                actor: args.actor,
                operations: vec![AgentChange::Handoff {
                    change: args.handoff,
                }],
            })?)?)
        }
        _ => Err(plan_core::Error::InvalidInput("unknown tool".into())),
    }
}
