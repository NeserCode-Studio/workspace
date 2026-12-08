use super::*;

pub(super) fn tools(policy: &WritePolicy) -> Vec<Tool> {
    let mut tools = vec![
            tool("project_bootstrap", "Start here. Read the bound project, sequence, schema availability and access policy. Scope is project; no worktree overlays or code execution.", json!({}), &["project_id"]),
            tool("knowledge_get", "Read a current or explicitly cited document revision. Verifies the immutable Markdown hash.", json!({
                "document_id":{"type":"string"}, "revision":{"type":"integer", "minimum":1}
            }), &["project_id", "document_id"]),
            tool("knowledge_search", "Search current immutable chunks using CJK/identifier FTS and optional configured embedding/RRF fusion. May send query text to the user-configured provider; lexical_only=true avoids model calls. Returns citations, coverage and explicit fallback warnings. Inactive states excluded by default; include_inactive does not search older text.", json!({
                "query":{"type":"string", "maxLength":1024}, "limit":{"type":"integer", "minimum":1, "maximum":50}, "include_inactive":{"type":"boolean", "default":false},"lexical_only":{"type":"boolean","default":false},"expand_relations":{"type":"boolean","default":false},"retrieval_scope":{"type":"string","enum":["knowledge","execution","evaluation","all"],"default":"knowledge","description":"knowledge includes unclassified documents; execution adds execution records; evaluation is explicit; all includes every purpose. Exact IDs remain readable. Agents declare and maintain purpose using classified_document or retrieval_purpose changes with document permission."}
            }), &["project_id", "query"]),
            tool("context_get", "Read a consistent task/query context with ALL accepted project constraints and decisions, task dependencies, latest handoff and lexical hits. Requires task_id or query. If needs_expansion=true, fetch deferred mandatory/task references before acting. Budget uses conservative UTF-8 bytes, not a model tokenizer; metadata can exceed budget explicitly.", json!({
                "task_id":{"type":"string"},"query":{"type":"string", "maxLength":1024}, "limit":{"type":"integer", "minimum":1, "maximum":50},"token_budget":{"type":"integer","minimum":512,"maximum":64000},"lexical_only":{"type":"boolean","default":false},"retrieval_scope":{"type":"string","enum":["knowledge","execution","evaluation","all"],"default":"knowledge","description":"Filters optional recall only; mandatory constraints, task and latest handoff remain present."}
            }), &["project_id"]),
        ];
    tools.extend(m2_api::tools(policy.allows(Operation::Handoff)));
    tools.extend(m3_api::tools(policy.allows(Operation::Index)));
    tools.extend(m4_api::tools());
    tools.extend(review_api::tools());
    if policy.allows_changes() {
        tools.push(tool("changes_apply", "Use classified_document for atomic document + purpose writes; retrieval_purpose for metadata-only CAS updates (document permission). Legacy document writes preserve purpose but may require revalidation. Atomically commit one legacy change OR a changeset of up to 16 typed operations (1 MiB). proposal submit stages 1–16 document/relation changes for local user review; it does not publish candidates. Direct relations remain limited to mutable task dependencies. MCP cannot approve proposals, accept decisions, resolve/reopen annotations, change established acceptance criteria, or approve user-required checks. Read agent_guide review/closing. Reuse identical key and payload after a lost response. All batch metadata commits or none; failed batches can leave unreferenced immutable bodies for audit.", json!({
                "changeset":m2_api::changeset_schema(),
                "change":{
                    "type":"object", "additionalProperties":false,
                    "required":["document_id", "expected_revision", "title", "kind", "status", "body", "idempotency_key"],
                    "properties":{
                        "document_id":{"type":"string", "pattern":"^[A-Za-z0-9_-]{1,80}$"},
                        "expected_revision":{"type":"integer", "minimum":0},
                        "title":{"type":"string", "minLength":1, "maxLength":256},
                        "kind":{"type":"string", "enum":["design", "constraint", "decision", "requirement", "module", "milestone", "task", "evidence"]},
                        "status":{"type":"string", "enum":["draft", "proposed", "archived"]},
                        "body":{"type":"string", "maxLength":262144},
                        "source":{"type":["string", "null"], "maxLength":1024},
                        "idempotency_key":{"type":"string", "minLength":1, "maxLength":128}
                    }
                }
            }), &["project_id"]));
    }
    if let Some(tool) = tools.iter_mut().find(|tool| tool.name == "changes_apply") {
        let mut schema = tool.input_schema.as_ref().clone();
        let variants = schema["properties"]["changeset"]["properties"]["operations"]["items"]
            ["oneOf"]
            .as_array_mut()
            .expect("change operation schema");
        variants.retain(|variant| {
            let name = variant["properties"]["op"]["const"]
                .as_str()
                .unwrap_or_default();
            Operation::parse(name).is_some_and(|op| policy.allows(op))
        });
        if !policy.allows(Operation::Document) {
            schema["properties"]
                .as_object_mut()
                .expect("properties")
                .remove("change");
            schema["oneOf"] = json!([{"required":["changeset"]}]);
        }
        tool.input_schema = std::sync::Arc::new(schema);
    }
    tools
}
