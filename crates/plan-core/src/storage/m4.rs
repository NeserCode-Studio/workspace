use super::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const EDGE_LIMIT: usize = 400;
const SCAN_LIMIT: usize = 4000;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphView {
    #[default]
    Architecture,
    Tasks,
    Trace,
    Impact,
}

impl GraphView {
    fn kinds(self) -> &'static str {
        match self {
            Self::Architecture => "d.kind IN ('module')",
            Self::Tasks => "d.kind IN ('task','milestone')",
            Self::Trace => "d.kind IN ('requirement','decision','module','task','evidence')",
            Self::Impact => "1=1",
        }
    }
    fn relations(self) -> &'static str {
        match self {
            Self::Architecture | Self::Tasks => "r.kind IN ('depends_on','contains')",
            Self::Trace | Self::Impact => "1=1",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphRequest {
    #[serde(default)]
    pub view: GraphView,
    pub root: Option<String>,
    pub depth: Option<usize>,
    pub limit: Option<usize>,
    #[serde(default)]
    pub include_inactive: bool,
    pub expected_sequence: Option<i64>,
}

impl Store {
    /// A graph is a single project snapshot. Citations pin bodies; task state is a caller report.
    pub fn graph_read(&self, request: &GraphRequest) -> Result<Value> {
        let limit = request.limit.unwrap_or(80);
        let depth = request.depth.unwrap_or(2);
        if !(1..=200).contains(&limit)
            || !(1..=3).contains(&depth)
            || request
                .expected_sequence
                .is_some_and(|sequence| sequence < 0)
            || matches!(request.view, GraphView::Impact) && request.root.is_none()
        {
            return Err(Error::InvalidInput(
                "graph needs limit 1–200, depth 1–3 and a root for impact view".into(),
            ));
        }
        if let Some(root) = &request.root {
            validate_id(root)?;
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let schema: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if schema < 2 {
            return Err(Error::MigrationRequired);
        }
        let sequence = m2::sequence(&tx)?;
        if let Some(expected) = request.expected_sequence {
            if expected != sequence {
                return Err(Error::SequenceConflict {
                    expected,
                    current: sequence,
                });
            }
        }
        let filter = format!(
            "{} AND {}",
            request.view.kinds(),
            if request.include_inactive {
                "1=1"
            } else {
                ACTIVE
            }
        );
        let mut ids = BTreeSet::new();
        let mut nodes_limited = false;
        let mut scan_limited = false;
        let mut scanned = 0;
        if let Some(root) = &request.root {
            let exists: bool = tx.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM documents d WHERE d.id=?1 AND {filter})"),
                [root],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(Error::NotFound);
            }
            ids.insert(root.clone());
            let mut frontier = vec![root.clone()];
            'expand: for _ in 0..depth {
                let mut next = Vec::new();
                for id in frontier {
                    let remaining = SCAN_LIMIT - scanned;
                    let mut statement = tx.prepare(&format!("SELECT DISTINCT d.id FROM relations r JOIN documents d ON d.id=CASE WHEN r.source_id=?1 THEN r.target_id ELSE r.source_id END WHERE r.active=1 AND (r.source_id=?1 OR r.target_id=?1) AND {} AND {filter} ORDER BY d.id LIMIT ?2", request.view.relations()))?;
                    for row in statement.query_map(params![id, (remaining + 1) as i64], |r| {
                        r.get::<_, String>(0)
                    })? {
                        let id = row?;
                        if scanned == SCAN_LIMIT {
                            scan_limited = true;
                            break 'expand;
                        }
                        scanned += 1;
                        if !ids.contains(&id) {
                            if ids.len() == limit {
                                nodes_limited = true;
                                break 'expand;
                            }
                            ids.insert(id.clone());
                            next.push(id);
                        }
                    }
                }
                if next.is_empty() {
                    break;
                }
                frontier = next;
            }
        } else {
            let mut statement = tx.prepare(&format!(
                "SELECT d.id FROM documents d WHERE {filter} ORDER BY d.id LIMIT ?1"
            ))?;
            for row in statement.query_map([(limit + 1) as i64], |r| r.get::<_, String>(0))? {
                let id = row?;
                if ids.len() == limit {
                    nodes_limited = true;
                    break;
                }
                ids.insert(id);
            }
        }
        let mut nodes = Vec::new();
        for id in &ids {
            let (title,kind,status,revision,content_hash): (String,String,String,i64,String) = tx.query_row("SELECT d.title,d.kind,d.status,d.current_revision,v.content_hash FROM documents d JOIN document_revisions v ON v.document_id=d.id AND v.revision=d.current_revision WHERE d.id=?1", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
            let task = if schema >= 3 && kind == "task" {
                self.graph_task_on(&tx, id, revision)?
            } else {
                Value::Null
            };
            nodes.push(json!({"document_id":id,"title":title,"kind":kind,"status":status,"revision":revision,
                "citation":self.citation(id,revision,&content_hash),"task":task}));
        }
        let mut edges = Vec::new();
        let mut edges_limited = false;
        if !ids.is_empty() {
            let placeholders = vec!["?"; ids.len()].join(",");
            let mut statement = tx.prepare(&format!("SELECT r.id,r.source_id,r.target_id,r.kind,r.current_revision FROM relations r WHERE r.active=1 AND {} AND r.source_id IN ({placeholders}) AND r.target_id IN ({placeholders}) ORDER BY r.id LIMIT {}", request.view.relations(),EDGE_LIMIT+1))?;
            let params: Vec<_> = ids.iter().chain(ids.iter()).collect();
            for row in statement.query_map(rusqlite::params_from_iter(params), |r| Ok(json!({"relation_id":r.get::<_,String>(0)?,"source_id":r.get::<_,String>(1)?,"target_id":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,"revision":r.get::<_,i64>(4)?,"active":true})))? {
                let mut edge = row?;
                if edges.len() == EDGE_LIMIT { edges_limited = true; break; }
                edge["context"] = serde_json::to_value(self.relation_context_on(&tx,
                    edge["relation_id"].as_str().unwrap(), edge["revision"].as_i64().unwrap())?)?;
                edge["directed"] = json!(edge["kind"] != "relates_to");
                edges.push(edge);
            }
        }
        Ok(
            json!({"project_id":self.project_id,"project_sequence":sequence,"captured_at":now(),
            "view":request.view,"root":request.root,"depth":depth,"nodes":nodes,"edges":edges,
            "truncated":{"nodes":nodes_limited,"edges":edges_limited,"scan":scan_limited},
            "limits":{"nodes":limit,"edges":EDGE_LIMIT,"neighbor_scan":SCAN_LIMIT},
            "basis":"explicit_project_model","code_baseline":"unknown",
            "warnings":["Graph represents explicit project documents and relations, not an analysis of implemented code.",
            "Task states and evidence are caller reports; they do not prove execution or verification.",
            "This snapshot is pinned to its project sequence. Read node bodies at their cited revisions; refresh for current graph state."]}),
        )
    }

    fn graph_task_on(&self, connection: &Connection, id: &str, revision: i64) -> Result<Value> {
        let payload: Option<String> = connection.query_row("SELECT r.payload FROM tasks t JOIN task_revisions r ON r.task_id=t.task_id AND r.revision=t.current_revision WHERE t.task_id=?1", [id], |r|r.get(0)).optional()?;
        let Some(payload) = payload else {
            return Ok(Value::Null);
        };
        let task: TaskSnapshot = serde_json::from_str(&payload)?;
        let mut references = BTreeMap::new();
        for result in &task.results {
            if result.passed {
                references.insert(
                    (
                        result.evidence.document_id.clone(),
                        result.evidence.revision,
                    ),
                    (),
                );
            }
        }
        let evidence_limited = references.len() > 8;
        let mut evidence = Vec::new();
        for ((id, revision), ()) in references.into_iter().take(8) {
            let (current,hash): (i64,String) = connection.query_row("SELECT d.current_revision,r.content_hash FROM documents d JOIN document_revisions r ON r.document_id=d.id AND r.revision=?2 WHERE d.id=?1",params![id,revision],|r|Ok((r.get(0)?,r.get(1)?)))?;
            evidence.push(json!({"document_id":id,"revision":revision,"is_current":revision==current,"citation":self.citation(&id,revision,&hash)}));
        }
        Ok(
            json!({"revision":task.revision,"document_revision":task.document_revision,"status":task.status,
            "stale":task.document_revision!=revision,"user_reviewed":task.user_reviewed,"blocked_reason":task.blocked_reason,
            "evidence":evidence,"evidence_truncated":evidence_limited}),
        )
    }
}
