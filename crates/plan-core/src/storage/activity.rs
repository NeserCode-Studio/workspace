use super::*;
use serde_json::{json, Value};

const FILE: &str = "agent-activity.sqlite";
const STALE_SECONDS: i64 = 45;

#[derive(Clone, Debug)]
pub struct AgentSession {
    connection: Arc<Mutex<Connection>>,
    pub session_id: String,
}

fn lock(connection: &Mutex<Connection>) -> Result<MutexGuard<'_, Connection>> {
    connection
        .lock()
        .map_err(|_| Error::Integrity("activity lock poisoned".into()))
}

fn bounded(value: &str, length: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(length)
        .collect()
}

fn check_database(connection: &Connection, project: &str) -> Result<()> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version != 1 {
        return Err(Error::UnsupportedFormat(version));
    }
    let owner: String =
        connection.query_row("SELECT project_id FROM activity_project", [], |r| r.get(0))?;
    if owner != project {
        return Err(Error::ScopeDenied);
    }
    Ok(())
}

impl Store {
    /// Activity writes are isolated from domain permissions, revisions and sequence.
    pub fn begin_agent_session(&self, policy: &Value) -> Result<AgentSession> {
        let path = self.project.join(FILE);
        if path.exists() {
            contained(&path, &self.project)?;
        }
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(2))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == 0 {
            tx.execute_batch("CREATE TABLE activity_project(project_id TEXT NOT NULL);
                CREATE TABLE agent_sessions(
                    id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT UNIQUE NOT NULL,
                    started_at INTEGER NOT NULL, last_seen_at INTEGER NOT NULL, ended_at INTEGER,
                    state TEXT NOT NULL, client_name TEXT, client_version TEXT,
                    process_id INTEGER NOT NULL, policy TEXT NOT NULL);
                CREATE TABLE agent_operations(
                    id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL,
                    method TEXT NOT NULL, kind TEXT NOT NULL, targets TEXT NOT NULL,
                    started_at INTEGER NOT NULL, duration_ms INTEGER, outcome TEXT NOT NULL,
                    error_code TEXT, project_sequence INTEGER);
                CREATE INDEX agent_operations_session ON agent_operations(session_id,id DESC);
                CREATE INDEX agent_operations_filter ON agent_operations(session_id,kind,outcome,id DESC);
                PRAGMA user_version=1;")?;
            tx.execute(
                "INSERT INTO activity_project VALUES(?1)",
                [&self.project_id],
            )?;
        }
        check_database(&tx, &self.project_id)?;
        // Additive indexes keep format-1 readers compatible with existing activity history.
        tx.execute_batch(
            "CREATE INDEX IF NOT EXISTS agent_operations_abnormal
                ON agent_operations(session_id,id DESC,outcome)
                WHERE outcome IN ('failed','denied','running');
            CREATE INDEX IF NOT EXISTS agent_operations_abnormal_kind
                ON agent_operations(session_id,kind,id DESC,outcome)
                WHERE outcome IN ('failed','denied','running');
            CREATE INDEX IF NOT EXISTS agent_operations_kind
                ON agent_operations(session_id,kind,id DESC);
            CREATE INDEX IF NOT EXISTS agent_sessions_connected
                ON agent_sessions(last_seen_at)
                WHERE ended_at IS NULL AND state='connected';",
        )?;
        let session_id = Uuid::new_v4().to_string();
        let timestamp = now();
        // Only server-selected permission metadata is retained; never arbitrary config fields.
        let policy =
            json!({"mode": policy["mode"], "allowed_operations": policy["allowed_operations"]});
        tx.execute(
            "INSERT INTO agent_sessions(session_id,started_at,last_seen_at,state,process_id,policy)
            VALUES(?1,?2,?2,'connecting',?3,?4)",
            params![
                session_id,
                timestamp,
                std::process::id(),
                policy.to_string()
            ],
        )?;
        tx.commit()?;
        Ok(AgentSession {
            connection: Arc::new(Mutex::new(connection)),
            session_id,
        })
    }

    fn activity_connection(&self) -> Result<Option<Connection>> {
        let path = self.project.join(FILE);
        if !path.exists() {
            return Ok(None);
        }
        let connection = Connection::open_with_flags(
            contained(&path, &self.project)?,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        connection.busy_timeout(Duration::from_millis(500))?;
        connection.pragma_update(None, "query_only", true)?;
        check_database(&connection, &self.project_id)?;
        Ok(Some(connection))
    }

    pub(super) fn backup_activity(&self, project: &Path) -> Result<bool> {
        let Some(connection) = self.activity_connection()? else {
            return Ok(false);
        };
        connection.backup("main", project.join(FILE), None)?;
        let snapshot = Connection::open(project.join(FILE))?;
        snapshot.execute(
            "UPDATE agent_sessions SET state='unknown' WHERE ended_at IS NULL",
            [],
        )?;
        Ok(true)
    }

    pub fn agent_sessions(&self, before: Option<i64>, limit: usize) -> Result<Value> {
        let before = before.unwrap_or(i64::MAX);
        if before <= 0 || !(1..=100).contains(&limit) {
            return Err(Error::InvalidInput("invalid activity page".into()));
        }
        let Some(mut connection) = self.activity_connection()? else {
            return Ok(
                json!({"items":[],"next_before":null,"active_count":0,"recording_available":false}),
            );
        };
        let tx = connection.transaction()?;
        let timestamp = now();
        let active: i64 = tx.query_row("SELECT count(*) FROM agent_sessions WHERE ended_at IS NULL AND state='connected' AND last_seen_at>=?1", [timestamp-STALE_SECONDS], |r| r.get(0))?;
        let mut statement = tx.prepare("SELECT s.id,s.session_id,s.started_at,s.last_seen_at,s.ended_at,s.state,s.client_name,s.client_version,s.process_id,s.policy,
            (SELECT count(*) FROM agent_operations o WHERE o.session_id=s.session_id),
            (SELECT count(*) FROM agent_operations o WHERE o.session_id=s.session_id AND o.outcome IN ('failed','denied','running') AND o.outcome<>'running')
            FROM agent_sessions s WHERE s.id<?1 ORDER BY s.id DESC LIMIT ?2")?;
        let mut items = statement.query_map(params![before, limit as i64+1], |r| {
            let ended: Option<i64> = r.get(4)?;
            let last_seen: i64 = r.get(3)?;
            let state: String = r.get(5)?;
            let status = if ended.is_some() { state.as_str() } else if timestamp-last_seen>STALE_SECONDS { "unknown" } else { state.as_str() };
            Ok(json!({"id":r.get::<_,i64>(0)?,"session_id":r.get::<_,String>(1)?,
                "started_at":r.get::<_,i64>(2)?,"last_seen_at":last_seen,"ended_at":ended,"state":status,
                "client_name":r.get::<_,Option<String>>(6)?,"client_version":r.get::<_,Option<String>>(7)?,
                "process_id":r.get::<_,i64>(8)?,"policy":r.get::<_,String>(9)?,
                "operation_count":r.get::<_,i64>(10)?,"failure_count":r.get::<_,i64>(11)?}))
        })?.collect::<std::result::Result<Vec<_>,_>>()?;
        let more = items.len() > limit;
        items.truncate(limit);
        for item in &mut items {
            item["policy"] = serde_json::from_str(item["policy"].as_str().unwrap_or("{}"))?;
        }
        Ok(
            json!({"next_before":if more { items.last().map(|i|i["id"].clone()) } else {None},
            "items":items,"active_count":active,"recording_available":true}),
        )
    }

    pub fn agent_operations(
        &self,
        session: &str,
        before: Option<i64>,
        kind: Option<&str>,
        failures_only: bool,
        limit: usize,
    ) -> Result<Value> {
        let before = before.unwrap_or(i64::MAX);
        if Uuid::parse_str(session).is_err()
            || before <= 0
            || !(1..=100).contains(&limit)
            || kind.is_some_and(|k| !["read", "write", "discovery"].contains(&k))
        {
            return Err(Error::InvalidInput("invalid activity filter".into()));
        }
        let Some(mut connection) = self.activity_connection()? else {
            return Ok(json!({"items":[],"next_before":null}));
        };
        let tx = connection.transaction()?;
        let session_state: Option<(Option<i64>, i64, String)> = tx
            .query_row(
                "SELECT ended_at,last_seen_at,state FROM agent_sessions WHERE session_id=?1",
                [session],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((ended, last_seen, state)) = session_state else {
            return Err(Error::NotFound);
        };
        let unknown = ended.is_some() || state == "unknown" || now() - last_seen > STALE_SECONDS;
        let mut query = String::from("SELECT id,method,kind,targets,started_at,duration_ms,outcome,error_code,project_sequence
            FROM agent_operations");
        if failures_only {
            let index = if kind.is_some() {
                "agent_operations_abnormal_kind"
            } else {
                "agent_operations_abnormal"
            };
            // Sparse failures must not scan successes when SQLite has no ANALYZE statistics.
            // Older format-1 databases can still be read before a writer adds these indexes.
            let indexed: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)",
                [index],
                |r| r.get(0),
            )?;
            if indexed {
                query.push_str(" INDEXED BY ");
                query.push_str(index);
            }
        }
        query.push_str(" WHERE session_id=?1 AND id<?2");
        if kind.is_some() {
            query.push_str(" AND kind=?4");
        }
        if failures_only {
            query.push_str(" AND outcome IN ('failed','denied','running')");
            if !unknown {
                query.push_str(" AND outcome<>'running'");
            }
        }
        query.push_str(" ORDER BY id DESC LIMIT ?3");
        let mut statement = tx.prepare(&query)?;
        let page_limit = limit as i64 + 1;
        let mut parameters: Vec<&dyn rusqlite::ToSql> = vec![&session, &before, &page_limit];
        if let Some(ref kind) = kind {
            parameters.push(kind);
        }
        let mut items = statement.query_map(parameters.as_slice(), |r| {
            let outcome: String = r.get(6)?;
            Ok(json!({"id":r.get::<_,i64>(0)?,"method":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,
                "targets":r.get::<_,String>(3)?,"started_at":r.get::<_,i64>(4)?,"duration_ms":r.get::<_,Option<i64>>(5)?,
                "outcome":if unknown && outcome=="running" {"unknown"} else {&outcome},
                "error_code":r.get::<_,Option<String>>(7)?,"project_sequence":r.get::<_,Option<i64>>(8)?}))
        })?.collect::<std::result::Result<Vec<_>,_>>()?;
        let more = items.len() > limit;
        items.truncate(limit);
        for item in &mut items {
            item["targets"] = serde_json::from_str(item["targets"].as_str().unwrap_or("[]"))?;
        }
        Ok(
            json!({"next_before":if more {items.last().map(|i|i["id"].clone())} else {None},"items":items}),
        )
    }
}

impl AgentSession {
    pub fn identify(&self, name: &str, version: &str) -> Result<()> {
        lock(&self.connection)?.execute("UPDATE agent_sessions SET client_name=?1,client_version=?2,state='connected',last_seen_at=?3 WHERE session_id=?4 AND ended_at IS NULL",
            params![bounded(name,128),bounded(version,64),now(),self.session_id])?;
        Ok(())
    }

    pub fn heartbeat(&self) -> Result<()> {
        lock(&self.connection)?.execute(
            "UPDATE agent_sessions SET last_seen_at=?1 WHERE session_id=?2 AND ended_at IS NULL",
            params![now(), self.session_id],
        )?;
        Ok(())
    }

    pub fn close(&self, failed: bool) -> Result<()> {
        lock(&self.connection)?.execute("UPDATE agent_sessions SET ended_at=?1,last_seen_at=?1,state=?2 WHERE session_id=?3 AND ended_at IS NULL",
            params![now(),if failed {"connection_failed"} else {"closed"},self.session_id])?;
        Ok(())
    }

    pub fn start_operation(&self, method: &str, kind: &str, targets: &Value) -> Result<i64> {
        if !["read", "write", "discovery"].contains(&kind)
            || method.len() > 64
            || !method
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'/')
        {
            return Err(Error::InvalidInput("invalid activity operation".into()));
        }
        // Targets are a strict allowlist of identifiers; no arbitrary request/response data.
        let mut safe = Vec::new();
        if let Some(targets) = targets.as_array() {
            for item in targets.iter().take(16) {
                let mut target = json!({});
                for key in [
                    "document_id",
                    "task_id",
                    "thread_id",
                    "proposal_id",
                    "relation_id",
                    "handoff_id",
                    "chunk_id",
                ] {
                    if let Some(id) = item[key].as_str().filter(|id| validate_id(id).is_ok()) {
                        target[key] = id.into();
                    }
                }
                for key in ["revision", "expected_revision"] {
                    if let Some(revision) = item[key].as_i64().filter(|r| *r >= 0) {
                        target[key] = revision.into();
                    }
                }
                if target.as_object().is_some_and(|o| !o.is_empty()) {
                    safe.push(target);
                }
            }
        }
        let connection = lock(&self.connection)?;
        let changed = connection.execute("INSERT INTO agent_operations(session_id,method,kind,targets,started_at,outcome)
            SELECT session_id,?2,?3,?4,?5,'running' FROM agent_sessions WHERE session_id=?1 AND ended_at IS NULL",
            params![self.session_id,method,kind,json!(safe).to_string(),now()])?;
        if changed != 1 {
            return Err(Error::Integrity(
                "activity session is closed or missing".into(),
            ));
        }
        Ok(connection.last_insert_rowid())
    }

    pub fn finish_operation(
        &self,
        id: i64,
        duration_ms: u128,
        error_code: Option<&str>,
        sequence: Option<i64>,
    ) -> Result<()> {
        let code = error_code.map(|code| bounded(code, 64));
        let denied = matches!(
            error_code,
            Some(
                "READ_ONLY" | "PROJECT_SCOPE_DENIED" | "OPERATION_SCOPE_DENIED" | "REVIEW_REQUIRED"
            )
        );
        let outcome = if denied {
            "denied"
        } else if code.is_some() {
            "failed"
        } else {
            "success"
        };
        let changed = lock(&self.connection)?.execute("UPDATE agent_operations SET duration_ms=?1,outcome=?2,error_code=?3,project_sequence=?4 WHERE id=?5 AND session_id=?6 AND outcome='running'",
            params![duration_ms.min(i64::MAX as u128) as i64,outcome,code,sequence,id,self.session_id])?;
        if changed != 1 {
            return Err(Error::Integrity(
                "activity operation is missing or already completed".into(),
            ));
        }
        Ok(())
    }
}
