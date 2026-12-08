use super::*;

fn target(value: &Value) -> Value {
    let mut selected = json!({});
    for key in [
        "document_id",
        "task_id",
        "thread_id",
        "proposal_id",
        "relation_id",
        "handoff_id",
        "chunk_id",
        "revision",
        "expected_revision",
    ] {
        if let Some(value) = value.get(key) {
            selected[key] = value.clone();
        }
    }
    selected
}

impl PlanServer {
    pub(super) fn record_activity(
        &self,
        method: &str,
        kind: &str,
        arguments: &Value,
        operation: impl FnOnce() -> plan_core::Result<Value>,
    ) -> plan_core::Result<Value> {
        let Some(activity) = &self.activity else {
            return operation();
        };
        let started = std::time::Instant::now();
        let mut targets = vec![target(arguments)];
        if let Some(operations) = arguments["changeset"]["operations"].as_array() {
            targets.extend(operations.iter().take(16).map(|op| target(&op["change"])));
        }
        if arguments["change"].is_object() {
            targets.push(target(&arguments["change"]));
        }
        targets.retain(|item| item.as_object().is_some_and(|object| !object.is_empty()));
        let id = activity
            .start_operation(method, kind, &json!(targets))
            .map_err(|_| {
                plan_core::Error::Integrity(
                    "agent activity unavailable; operation not executed".into(),
                )
            })?;
        let mut result = operation();
        let code = result.as_ref().err().map(|error| error.code());
        let sequence = result
            .as_ref()
            .ok()
            .and_then(|value| value["project_sequence"].as_i64());
        if activity
            .finish_operation(id, started.elapsed().as_millis(), code, sequence)
            .is_err()
        {
            eprintln!("plan-mcp: operation completed but final activity record could not be saved");
            if let Ok(value) = &mut result {
                if let Some(object) = value.as_object_mut() {
                    object.insert("activity_warning".into(), "Operation completed; activity result could not be saved. Read current state before retrying.".into());
                }
            }
        }
        result
    }

    pub(super) fn resource_target(&self, uri: &str) -> Value {
        let prefix = format!("plan://project/{}/document/", self.store.project_id());
        let Some(suffix) = uri.strip_prefix(&prefix) else {
            return Value::Null;
        };
        let mut parts = suffix.split('/');
        let id = parts.next();
        if parts.next() != Some("revision") {
            return Value::Null;
        }
        json!({"document_id":id,"revision":parts.next().and_then(|r|r.parse::<i64>().ok())})
    }

    pub(super) fn resource_value(&self, uri: &str) -> plan_core::Result<Value> {
        let prefix = format!("plan://project/{}/", self.store.project_id());
        let suffix = uri
            .strip_prefix(&prefix)
            .ok_or(plan_core::Error::ScopeDenied)?;
        if suffix == "bootstrap" {
            return self.bootstrap();
        }
        if let Some(topic) = suffix.strip_prefix("guide/") {
            return self.guide(topic);
        }
        let parts: Vec<_> = suffix.split('/').collect();
        if ![4, 6].contains(&parts.len())
            || parts[0] != "document"
            || parts[2] != "revision"
            || (parts.len() == 6 && parts[4] != "chunk")
        {
            return Err(plan_core::Error::InvalidInput(
                "invalid document revision URI".into(),
            ));
        }
        let revision = parts[3]
            .parse()
            .map_err(|_| plan_core::Error::InvalidInput("invalid revision".into()))?;
        if parts.len() == 6 {
            self.store.knowledge_chunk(parts[1], revision, parts[5])
        } else {
            Ok(serde_json::to_value(
                self.store.get_document(parts[1], Some(revision))?,
            )?)
        }
    }
}
