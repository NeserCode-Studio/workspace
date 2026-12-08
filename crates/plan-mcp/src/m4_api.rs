use super::{parse, tool};
use plan_core::storage::{GraphRequest, Store};
use rmcp::model::Tool;
use serde::Deserialize;
use serde_json::{json, Value};

pub(super) fn tools() -> Vec<Tool> {
    vec![tool("graph_read", "Read a bounded, consistent graph of the explicit project model: architecture, tasks, trace or impact. Impact requires root. Citations pin document revisions; task reports are not verified code state. Directed edges retain source→target meaning (depends_on points to the prerequisite). No model/network calls or graph writes. Refresh to obtain a new snapshot.", json!({
        "view":{"type":"string","enum":["architecture","tasks","trace","impact"],"default":"architecture"},
        "root":{"type":"string"},"depth":{"type":"integer","minimum":1,"maximum":3,"default":2},
        "limit":{"type":"integer","minimum":1,"maximum":200,"default":80},
        "include_inactive":{"type":"boolean","default":false},"expected_sequence":{"type":"integer","minimum":0}
    }), &["project_id"])]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    project_id: String,
    #[serde(default)]
    view: plan_core::storage::GraphView,
    root: Option<String>,
    depth: Option<usize>,
    limit: Option<usize>,
    #[serde(default)]
    include_inactive: bool,
    expected_sequence: Option<i64>,
}

pub(super) fn dispatch(store: &Store, value: Value) -> plan_core::Result<Value> {
    let args: Args = parse(value)?;
    store.check_scope(&args.project_id)?;
    store.graph_read(&GraphRequest {
        view: args.view,
        root: args.root,
        depth: args.depth,
        limit: args.limit,
        include_inactive: args.include_inactive,
        expected_sequence: args.expected_sequence,
    })
}
