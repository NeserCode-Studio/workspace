use crate::{protocol::*, registry::Principal, Service};
use plan_core::storage::{AgentSession, Store};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(crate) struct Connection {
    principal: String,
    session: AgentSession,
    seen: Instant,
}

impl Service {
    pub(crate) fn close_connections(&self, principal: Option<&str>) -> ServiceResult<()> {
        let mut connections = self
            .activities
            .lock()
            .map_err(|_| ServiceError::new("SERVICE_LOCK", "activity state unavailable"))?;
        connections.retain(|_, connection| {
            if principal.is_none_or(|id| id == connection.principal) {
                let _ = connection.session.close(false);
                false
            } else {
                true
            }
        });
        Ok(())
    }
    pub(crate) fn begin_connection(
        &self,
        principal: &Principal,
        store: &Store,
    ) -> ServiceResult<Value> {
        let mut connections = self
            .activities
            .lock()
            .map_err(|_| ServiceError::new("SERVICE_LOCK", "activity state unavailable"))?;
        connections.retain(|_, connection| {
            if connection.seen.elapsed() <= Duration::from_secs(90) {
                true
            } else {
                let _ = connection.session.close(true);
                false
            }
        });
        if connections.len() >= 128 {
            return Err(ServiceError::new(
                "CONNECTION_LIMIT",
                "close inactive Agent connections",
            ));
        }
        let session = store.begin_agent_session(
            &json!({"mode":"service_credential","allowed_operations":principal.operations}),
        )?;
        let id = session.session_id.clone();
        connections.insert(
            id.clone(),
            Connection {
                principal: principal.id.clone(),
                session,
                seen: Instant::now(),
            },
        );
        Ok(json!({"session_id":id}))
    }

    pub(crate) fn connection(
        &self,
        principal: &Principal,
        id: &str,
    ) -> ServiceResult<AgentSession> {
        let mut connections = self
            .activities
            .lock()
            .map_err(|_| ServiceError::new("SERVICE_LOCK", "activity state unavailable"))?;
        let connection = connections
            .get_mut(id)
            .filter(|c| c.principal == principal.id)
            .ok_or_else(|| {
                ServiceError::new(
                    "SESSION_EXPIRED",
                    "Agent connection missing; reconnect explicitly",
                )
            })?;
        if connection.seen.elapsed() > Duration::from_secs(90) {
            let _ = connection.session.close(true);
            connections.remove(id);
            return Err(ServiceError::new(
                "SESSION_EXPIRED",
                "Agent connection heartbeat expired",
            ));
        }
        connection.seen = Instant::now();
        Ok(connection.session.clone())
    }

    pub(crate) fn end_connection(&self, principal: &Principal, id: &str) -> ServiceResult<Value> {
        let session = self.connection(principal, id)?;
        session.close(false)?;
        self.activities
            .lock()
            .map_err(|_| ServiceError::new("SERVICE_LOCK", "activity state unavailable"))?
            .remove(id);
        Ok(Value::Null)
    }
}

pub(crate) fn recorded(
    session: &AgentSession,
    method: &str,
    command: &Value,
    operation: impl FnOnce() -> ServiceResult<Value>,
) -> ServiceResult<Value> {
    let kind = if ["prepare", "execute", "index_run"].contains(&method) {
        "write"
    } else {
        "read"
    };
    let mut targets = vec![command.clone()];
    if let Some(changes) = command["request"]["changes"]["operations"].as_array() {
        targets.extend(changes.iter().map(|change| change["change"].clone()));
    }
    if let Some(read) = command.get("command") {
        targets.push(read.clone());
    }
    let name = if method == "read" {
        command["command"]["method"].as_str().unwrap_or("read")
    } else {
        method
    };
    let id = session.start_operation(name, kind, &json!(targets))?;
    let start = Instant::now();
    let result = operation();
    let code = result.as_ref().err().map(|error| error.code.as_str());
    let sequence = result
        .as_ref()
        .ok()
        .and_then(|value| value["project_sequence"].as_i64());
    if session
        .finish_operation(id, start.elapsed().as_millis(), code, sequence)
        .is_err()
    {
        // Never turn an already committed mutation into an apparent failure that invites a retry.
        return result.map(|mut value| {
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "activity_warning".into(),
                    "operation completed; activity completion unavailable".into(),
                );
            }
            value
        });
    }
    result
}
