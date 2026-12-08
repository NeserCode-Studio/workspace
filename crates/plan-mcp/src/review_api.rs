use super::*;

pub(super) fn proposal_schema() -> Value {
    let document = json!({"type":"object","additionalProperties":false,"properties":{
        "document_id":{"type":"string"},"expected_revision":{"type":"integer","minimum":0},"title":{"type":"string","minLength":1,"maxLength":256},
        "kind":{"enum":["design","constraint","decision","requirement","module","milestone","task","evidence"]},
        "status":{"enum":["draft","proposed","accepted","superseded","archived","rejected"]},"body":{"type":"string","maxLength":262144},"source":{"type":["string","null"],"maxLength":1024}
    },"required":["document_id","expected_revision","title","kind","status","body"]});
    let relation = json!({"type":"object","additionalProperties":false,"properties":{
        "relation_id":{"type":"string"},"expected_revision":{"type":"integer","minimum":0},"source_id":{"type":"string"},"target_id":{"type":"string"},"kind":{"enum":["depends_on","contains","implements","supports","relates_to"]},"active":{"type":"boolean"}
    },"required":["relation_id","expected_revision","source_id","target_id","kind","active"]});
    json!({"type":"object","additionalProperties":false,"properties":{
        "action":{"const":"submit"},"proposal_id":{"type":"string"},"title":{"type":"string","minLength":1,"maxLength":256},"summary":{"type":"string","minLength":1,"maxLength":16384},
        "supersedes":{"type":["string","null"]},"documents":{"type":"array","maxItems":16,"items":document},"relations":{"type":"array","maxItems":16,"items":relation},
        "annotations":{"type":"array","maxItems":32,"items":{"type":"object","additionalProperties":false,"properties":{"thread_id":{"type":"string"},"revision":{"type":"integer","minimum":1}},"required":["thread_id","revision"]}}
    },"required":["action","proposal_id","title","summary","documents","relations","annotations"]})
}

pub(super) fn annotation_schema() -> Value {
    let common = json!({"thread_id":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,80}$"},"expected_revision":{"type":"integer","minimum":0}});
    let mut create = common.clone();
    create["action"] = json!({"const":"create"});
    create["document_id"] = json!({"type":"string"});
    create["document_revision"] = json!({"type":"integer","minimum":1});
    create["quote"] = json!({"type":["string","null"],"maxLength":8192});
    create["body"] = json!({"type":"string","minLength":1,"maxLength":16384});
    let mut selection = common.clone();
    selection["action"] = json!({"const":"create_selection"});
    selection["document_id"] = json!({"type":"string"});
    selection["document_revision"] = json!({"type":"integer","minimum":1});
    selection["proposal_id"] = json!({"type":["string","null"]});
    selection["body"] = create["body"].clone();
    selection["selection"] = json!({"type":"object","additionalProperties":false,"properties":{
        "source_start":{"type":"integer","minimum":0},"source_end":{"type":"integer","minimum":1},
        "text_start":{"type":"integer","minimum":0},"text_end":{"type":"integer","minimum":1},"quote":{"type":"string","minLength":1,"maxLength":8192}
    },"required":["source_start","source_end","text_start","text_end","quote"]});
    let mut reply = common;
    reply["action"] = json!({"const":"reply"});
    reply["body"] = json!({"type":"string","minLength":1,"maxLength":16384});
    reply["changes"] = json!({"type":"array","maxItems":16,"items":{"type":"object","additionalProperties":false,"properties":{"document_id":{"type":"string"},"revision":{"type":"integer","minimum":1}},"required":["document_id","revision"]}});
    json!({"oneOf":[
        {"type":"object","additionalProperties":false,"properties":selection,"required":["thread_id","expected_revision","action","document_id","document_revision","selection","body"]},
        {"type":"object","additionalProperties":false,"properties":create,"required":["thread_id","expected_revision","action","document_id","document_revision","body"]},
        {"type":"object","additionalProperties":false,"properties":reply,"required":["thread_id","expected_revision","action","body","changes"]}
    ]})
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool("agent_guide", "Read versioned workflow documentation by topic. Start with overview, then planning/review/closing/safety as needed. Documentation does not grant additional permissions.", json!({"topic":{"enum":["overview","planning","review","closing","safety"]}}), &["project_id"]),
        tool("annotation_list", "List annotation threads by document, proposal/status or incremental since_sequence. Candidate annotations carry proposal_id; selection uses UTF-8 source-block bytes and UTF-16 rendered text offsets. Cursor is bound to filters and project sequence. For incremental synchronization omit status so resolved threads are included.", json!({"document_id":{"type":"string"},"proposal_id":{"type":"string"},"status":{"enum":["open","resolved"]},"since_sequence":{"type":"integer","minimum":0},"cursor":{"type":"string","maxLength":2048},"limit":{"type":"integer","minimum":1,"maximum":100}}), &["project_id"]),
        tool("annotation_get", "Read a pinned annotation thread and discussion entries after a thread revision, ascending. Follow next_revision while has_more. revision_changed means the source changed; anchors are not relocated. Replies and linked revisions are not approvals.", json!({"thread_id":{"type":"string"},"after_revision":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":100}}), &["project_id","thread_id"]),
        tool("proposal_list", "List immutable cross-document proposals by status, snapshot-bound pagination. Pending proposals are not active plans. Requires schema 6.", json!({"status":{"enum":["pending","approved","returned"]},"cursor":{"type":"string","maxLength":2048},"limit":{"type":"integer","minimum":1,"maximum":100}}), &["project_id"]),
        tool("proposal_get", "Read proposal metadata, decision feedback and revision conflicts. Optional document_id returns only that candidate Markdown and pinned original/diff. Approval and return are local-user actions; submitting never applies the candidate.", json!({"proposal_id":{"type":"string"},"document_id":{"type":"string"}}), &["project_id","proposal_id"]),
        tool("handoff_list", "Browse immutable delivery/handoff summaries, newest first. Use handoff_get for details and same-transaction change links; do not write a duplicate summary. before_sequence continues the append-only history.", json!({"before_sequence":{"type":"integer","minimum":1},"limit":{"type":"integer","minimum":1,"maximum":100}}), &["project_id"]),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    project_id: String,
    document_id: Option<String>,
    proposal_id: Option<String>,
    status: Option<String>,
    since_sequence: Option<i64>,
    cursor: Option<String>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    project_id: String,
    thread_id: String,
    after_revision: Option<i64>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuideArgs {
    project_id: String,
    topic: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalListArgs {
    project_id: String,
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalGetArgs {
    project_id: String,
    proposal_id: String,
    document_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffListArgs {
    project_id: String,
    before_sequence: Option<i64>,
    limit: Option<usize>,
}

pub(super) fn dispatch(store: &Store, name: &str, args: Value) -> plan_core::Result<Value> {
    match name {
        "proposal_list" => {
            let args: ProposalListArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.proposal_list(&plan_core::storage::ProposalListRequest {
                status: args.status,
                cursor: args.cursor,
                limit: args.limit,
            })
        }
        "proposal_get" => {
            let args: ProposalGetArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.proposal_get(&args.proposal_id, args.document_id.as_deref())
        }
        "handoff_list" => {
            let args: HandoffListArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.handoff_list(args.before_sequence, args.limit.unwrap_or(20))
        }
        "agent_guide" => {
            let args: GuideArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.agent_guide(args.topic.as_deref().unwrap_or("overview"))
        }
        "annotation_list" => {
            let args: ListArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.annotation_list(&plan_core::storage::AnnotationListRequest {
                document_id: args.document_id,
                proposal_id: args.proposal_id,
                status: args.status,
                since_sequence: args.since_sequence,
                cursor: args.cursor,
                limit: args.limit,
            })
        }
        "annotation_get" => {
            let args: GetArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.annotation_get(
                &args.thread_id,
                args.after_revision.unwrap_or(0),
                args.limit.unwrap_or(50),
            )
        }
        _ => Err(plan_core::Error::NotFound),
    }
}
