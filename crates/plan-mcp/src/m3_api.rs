use super::{parse, tool};
use plan_core::storage::Store;
use rmcp::model::Tool;
use serde::Deserialize;
use serde_json::{json, Value};

pub(super) fn tools(writable: bool) -> Vec<Tool> {
    let mut tools=vec![
        tool("knowledge_chunk","Read an exact immutable Markdown chunk at a cited revision. Returns heading path, byte/line range and current-revision status; verifies original body hash.",json!({"document_id":{"type":"string"},"revision":{"type":"integer","minimum":1},"chunk_id":{"type":"string","maxLength":100}}),&["project_id","document_id","revision","chunk_id"]),
        tool("index_status","Read project chunk coverage, model configuration revision, active/building generations and job counts. Configuration contains an environment variable name, never its secret value.",json!({}),&["project_id"]),
    ];
    if writable {
        tools.push(tool("index_run","Process a bounded batch of the already user-configured embedding index. May send current document chunks to that configured provider. Does not configure endpoints or enable cloud access. Returns failed/discarded counts; no background service. Can retry failed jobs when requested.",json!({"max_documents":{"type":"integer","minimum":1,"maximum":16},"retry_failed":{"type":"boolean","default":false}}),&["project_id"]));
    }
    tools
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChunkArgs {
    project_id: String,
    document_id: String,
    revision: i64,
    chunk_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    project_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunArgs {
    project_id: String,
    max_documents: Option<usize>,
    #[serde(default)]
    retry_failed: bool,
}

pub(super) fn dispatch(store: &Store, name: &str, args: Value) -> plan_core::Result<Value> {
    match name {
        "knowledge_chunk" => {
            let args: ChunkArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.knowledge_chunk(&args.document_id, args.revision, &args.chunk_id)
        }
        "index_status" => {
            let args: Scope = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.index_status()
        }
        "index_run" => {
            let args: RunArgs = parse(args)?;
            store.check_scope(&args.project_id)?;
            store.run_index(args.max_documents.unwrap_or(1), args.retry_failed)
        }
        _ => Err(plan_core::Error::InvalidInput("unknown M3 tool".into())),
    }
}
