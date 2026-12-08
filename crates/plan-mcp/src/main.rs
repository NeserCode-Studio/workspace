use plan_core::storage::Store;
use rmcp::{model::*, ErrorData, ServiceExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, path::PathBuf};
use workspace_service::{transport, Credential, ServiceError, ServiceResult};

mod catalog;
#[allow(dead_code)]
mod m2_api;
#[allow(dead_code)]
mod m3_api;
#[allow(dead_code)]
mod m4_api;
mod policy;
mod remote;
#[allow(dead_code)]
mod review_api;
use policy::{Operation, WritePolicy};
#[cfg(test)]
mod legacy;

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopeArgs {
    project_id: String,
}

fn parse<T: serde::de::DeserializeOwned>(value: Value) -> plan_core::Result<T> {
    serde_json::from_value(value).map_err(|error| plan_core::Error::InvalidInput(error.to_string()))
}

fn tool(
    name: &'static str,
    description: &'static str,
    mut properties: Value,
    required: &[&str],
) -> Tool {
    properties["project_id"] = json!({"type":"string", "description":"The project bound to this MCP launch configuration."});
    let mut schema = json!({"type":"object", "properties":properties, "required":required, "additionalProperties":false});
    if name == "changes_apply" {
        schema["oneOf"] = json!([
            {"required":["change"],"not":{"required":["changeset"]}},
            {"required":["changeset"],"not":{"required":["change"]}}
        ]);
    }
    if name == "context_get" {
        schema["anyOf"] = json!([{"required":["task_id"]},{"required":["query"]}]);
    }
    let mut tool = Tool::new(
        name,
        description,
        schema.as_object().expect("object schema").clone(),
    );
    let writes = [
        "changes_apply",
        "handoff_record",
        "index_run",
        "operation_prepare",
        "operation_execute",
    ]
    .contains(&name);
    let network = ["knowledge_search", "context_get", "index_run"].contains(&name);
    tool.annotations=Some(serde_json::from_value(json!({"readOnlyHint":!writes,"destructiveHint":writes,"idempotentHint":!network,"openWorldHint":network})).expect("valid tool annotations"));
    tool
}

struct Options {
    credential: PathBuf,
    project: String,
    policy: Option<WritePolicy>,
}

impl Options {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut args = args.into_iter();
        if args.next().as_deref() != Some("serve") {
            return Err("use plan-mcp serve --credential <protected-file> --project <id> [--allow-operations <categories>]".into());
        }
        let mut seen = HashSet::new();
        let mut credential = None;
        let mut project = None;
        let mut policy = None;
        while let Some(option) = args.next() {
            if !seen.insert(option.clone()) {
                return Err(format!("duplicate option: {option}"));
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value: {option}"))?;
            match option.as_str() {
                "--credential" => credential = Some(PathBuf::from(value)),
                "--project" => project = Some(value),
                "--allow-operations" => policy = Some(if value == "none" { WritePolicy::ReadOnly } else { WritePolicy::parse(&value)? }),
                _ => return Err(format!("unsupported option: {option}; direct Vault access has been removed; use a service-issued credential")),
            }
        }
        Ok(Self {
            credential: credential.ok_or("--credential is required")?,
            project: project.ok_or("--project is required")?,
            policy,
        })
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(directory) = maintenance_directory(&args).map_err(std::io::Error::other)? {
        workspace_service::stop_host(&directory).await?;
        return Ok(());
    }
    let options = Options::parse(args).map_err(std::io::Error::other)?;
    let credential = transport::read_credential(&options.credential)?;
    let server = remote::RemoteServer::connect(credential, options.project, options.policy).await?;
    let running = server.clone().serve(rmcp::transport::stdio()).await?;
    let waiting = running.waiting();
    tokio::pin!(waiting);
    let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(15));
    let result = loop {
        tokio::select! {
            result = &mut waiting => break result,
            _ = heartbeat.tick() => { let _ = server.heartbeat().await; }
        }
    };
    let _ = server.disconnect().await;
    result?;
    Ok(())
}

fn maintenance_directory(args: &[String]) -> Result<Option<PathBuf>, String> {
    if args.first().map(String::as_str) != Some("stop-service") {
        return Ok(None);
    }
    if args.len() != 3 || args[1] != "--state" || !PathBuf::from(&args[2]).is_absolute() {
        return Err("use plan-mcp stop-service --state <absolute-service-directory>".into());
    }
    Ok(Some(PathBuf::from(&args[2])))
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("plan-mcp: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod maintenance_tests {
    use super::*;
    #[test]
    fn requires_explicit_absolute_state_and_no_extra_flags() {
        let args = |values: &[&str]| values.iter().map(|s| (*s).into()).collect::<Vec<String>>();
        assert!(maintenance_directory(&args(&["serve"])).unwrap().is_none());
        assert!(maintenance_directory(&args(&["stop-service"])).is_err());
        assert!(maintenance_directory(&args(&["stop-service", "--state", "relative"])).is_err());
        let absolute = std::env::current_dir().unwrap().join(".agent/tmp/service");
        assert_eq!(
            maintenance_directory(&[
                "stop-service".into(),
                "--state".into(),
                absolute.to_string_lossy().into()
            ])
            .unwrap(),
            Some(absolute)
        );
    }
}
