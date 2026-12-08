use super::*;
use std::{fs, path::Path};

#[test]
fn retrieval_scope_schema_and_dispatch_expose_scoped_classification_writes() {
    let f = Fixture::new(true);
    let server = f.server();
    let tools = server.tools();
    assert!(!tools.iter().any(|t| t.name.contains("retrieval_purpose")));
    for name in ["knowledge_search", "context_get"] {
        let tool = tools.iter().find(|t| t.name == name).unwrap();
        assert_eq!(
            tool.input_schema["properties"]["retrieval_scope"]["enum"],
            json!(["knowledge", "execution", "evaluation", "all"])
        );
        let result = server.dispatch(name, json!({"project_id":"project-a","query":"恢复","lexical_only":true,"retrieval_scope":"evaluation"})).unwrap();
        assert_eq!(result["retrieval_scope"], "evaluation");
    }
    assert!(server.dispatch("changes_apply", json!({"project_id":"project-a","changeset":{"idempotency_key":"bad-purpose","actor":"local-review","operations":[{"op":"retrieval_purpose","document_id":"doc-a","purpose":"evaluation"}]}})).is_err());
    let request = json!({"project_id":"project-a","changeset":{"idempotency_key":"classified-create","actor":"agent","operations":[{"op":"classified_document","change":{"document_id":"classified-report","expected_revision":0,"title":"Report","kind":"evidence","status":"draft","body":"experiment"},"purpose":"evaluation","expected_purpose_revision":0}]}});
    server.dispatch("changes_apply", request.clone()).unwrap();
    let doc = server
        .dispatch(
            "knowledge_get",
            json!({"project_id":"project-a","document_id":"classified-report"}),
        )
        .unwrap();
    assert_eq!(doc["current_retrieval_purpose"]["purpose"], "evaluation");
    assert_eq!(doc["current_retrieval_purpose"]["needs_review"], false);
    let mut denied = server.clone();
    denied.policy = policy::WritePolicy::parse("task").unwrap();
    assert!(denied.dispatch("changes_apply", request).is_err());
    let tool = denied
        .tools()
        .into_iter()
        .find(|t| t.name == "changes_apply")
        .unwrap();
    assert!(!serde_json::to_string(tool.input_schema.as_ref())
        .unwrap()
        .contains("classified_document"));
}

#[test]
fn activity_completion_failure_preserves_committed_result_and_closed_session_blocks_execution() {
    let fixture = Fixture::new(true);
    let mut server = fixture.server().clone();
    let activity = server
        .store
        .begin_agent_session(&server.policy.metadata())
        .unwrap();
    server.activity = Some(activity.clone());
    let request = json!({"project_id":"project-a","change":{"document_id":"activity-result",
        "expected_revision":0,"title":"result","kind":"design","status":"draft",
        "body":"committed once","idempotency_key":"activity-result"}});
    let result = server
        .record_activity("changes_apply", "write", &request, || {
            let receipt = server.dispatch("changes_apply", request.clone())?;
            let page = server
                .store
                .agent_operations(&activity.session_id, None, None, false, 1)?;
            // Simulate the finalization target no longer matching after a successful domain commit.
            activity.finish_operation(
                page["items"][0]["id"].as_i64().unwrap(),
                1,
                None,
                Some(1),
            )?;
            Ok(receipt)
        })
        .unwrap();
    assert!(result["activity_warning"].is_string());
    assert_eq!(result["project_sequence"], 1);
    assert_eq!(
        server
            .store
            .get_document("activity-result", None)
            .unwrap()
            .revision,
        1
    );
    let retry = server
        .record_activity("changes_apply", "write", &request, || {
            server.dispatch("changes_apply", request.clone())
        })
        .unwrap();
    assert_eq!(retry["project_sequence"], 1);
    assert!(retry.get("activity_warning").is_none());
    activity.close(false).unwrap();
    let executed = std::cell::Cell::new(false);
    assert!(server
        .record_activity("changes_apply", "write", &request, || {
            executed.set(true);
            server.dispatch("changes_apply", request.clone())
        })
        .is_err());
    assert!(!executed.get());
    assert_eq!(server.store.bootstrap().unwrap()["project_sequence"], 1);
}

#[test]
fn activity_wraps_success_denial_resource_and_conflict_without_storing_arguments() {
    let fixture = Fixture::new(false);
    let mut server = fixture.server().clone();
    let activity = server
        .store
        .begin_agent_session(&server.policy.metadata())
        .unwrap();
    activity.identify("Codex-test", "1").unwrap();
    server.activity = Some(activity.clone());
    let arguments = json!({"project_id":"project-a","query":"private-search","lexical_only":true});
    let before = server.store.bootstrap().unwrap()["project_sequence"].clone();
    server
        .record_activity("knowledge_search", "read", &arguments, || {
            server.dispatch("knowledge_search", arguments.clone())
        })
        .unwrap();
    let arguments = json!({"project_id":"project-a","change":{"document_id":"new","expected_revision":0,"title":"new","kind":"design","status":"draft","body":"private-body","idempotency_key":"blocked"}});
    assert!(server
        .record_activity("changes_apply", "write", &arguments, || server
            .dispatch("changes_apply", arguments.clone()))
        .is_err());
    let uri = "plan://project/other/bootstrap";
    assert!(server
        .record_activity(
            "resources/read",
            "read",
            &server.resource_target(uri),
            || server.resource_value(uri)
        )
        .is_err());
    let rows = server
        .store
        .agent_operations(&activity.session_id, None, None, false, 10)
        .unwrap();
    assert_eq!(rows["items"][0]["outcome"], "denied");
    assert_eq!(rows["items"][1]["outcome"], "denied");
    assert_eq!(rows["items"][2]["outcome"], "success");
    assert!(!rows.to_string().contains("private-search"));
    assert!(!rows.to_string().contains("private-body"));
    assert_eq!(
        server.store.bootstrap().unwrap()["project_sequence"],
        before
    );
    activity.close(false).unwrap();
}

#[test]
fn restore_cli_requires_explicit_new_output_and_rejects_unrelated_flags() {
    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse_args(args.iter().map(|value| (*value).to_owned()))
    }
    let common = ["restore", "--vault", "snapshot", "--project", "project-a"];
    assert!(parse(&common).err().unwrap().contains("--output"));
    let mut args = common.to_vec();
    args.extend(["--output", "new-vault"]);
    let options = parse(&args).unwrap();
    assert_eq!(options.vault, PathBuf::from("snapshot"));
    assert_eq!(options.output, Some(PathBuf::from("new-vault")));
    for flag in ["--write", "--allow-cloud"] {
        let mut invalid = args.clone();
        invalid.push(flag);
        assert!(parse(&invalid).is_err());
    }
    let mut duplicate = args.clone();
    duplicate.extend(["--output", "another-vault"]);
    assert!(parse(&duplicate).is_err());
    assert!(parse(&[
        "audit",
        "--vault",
        "snapshot",
        "--project",
        "project-a",
        "--output",
        "new-vault"
    ])
    .is_err());
}

#[test]
fn graph_tool_is_scoped_readonly_and_has_no_network_hint() {
    let fixture = Fixture::new(false);
    let tools = fixture.server().tools();
    let tool =
        serde_json::to_value(tools.iter().find(|tool| tool.name == "graph_read").unwrap()).unwrap();
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert_eq!(tool["annotations"]["openWorldHint"], false);
    assert!(fixture
        .server()
        .dispatch("graph_read", json!({"project_id":"project-a"}))
        .unwrap()["nodes"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(matches!(
        fixture
            .server()
            .dispatch("graph_read", json!({"project_id":"other","view":"impact"})),
        Err(plan_core::Error::ScopeDenied)
    ));
    assert!(matches!(
        fixture.server().dispatch(
            "graph_read",
            json!({"project_id":"project-a","view":"impact"})
        ),
        Err(plan_core::Error::InvalidInput(_))
    ));
    assert!(fixture
        .server()
        .dispatch(
            "graph_read",
            json!({"project_id":"project-a","endpoint":"https://example.invalid"})
        )
        .is_err());
}

pub(super) struct Fixture {
    directory: PathBuf,
    server: Option<PlanServer>,
}

#[tokio::test]
async fn review_tools_roundtrip_through_json_rpc_transport() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let fixture = Fixture::new(true);
    let server = fixture.server().clone();
    let (server_io, client_io) = tokio::io::duplex(65536);
    let (server_read, server_write) = tokio::io::split(server_io);
    let mut task = tokio::spawn(async move {
        server
            .serve((server_read, server_write))
            .await
            .unwrap()
            .waiting()
            .await
            .unwrap();
    });
    let (client_read, mut client_write) = tokio::io::split(client_io);
    let mut reader = BufReader::new(client_read);
    let requests = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"review-test","version":"1"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"agent_guide","arguments":{"project_id":"project-a","topic":"review"}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"changes_apply","arguments":{"project_id":"project-a","changeset":{"actor":"test-agent","idempotency_key":"transport-note","operations":[
            {"op":"document","change":{"document_id":"design","expected_revision":0,"title":"设计","kind":"design","status":"draft","body":"原文"}},
            {"op":"annotation","change":{"thread_id":"note","expected_revision":0,"action":"create","document_id":"design","document_revision":1,"quote":"原文","body":"请说明"}}
        ]}}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"annotation_get","arguments":{"project_id":"project-a","thread_id":"note"}}}),
        json!({"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"plan://project/project-a/guide/review"}}),
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"changes_apply","arguments":{"project_id":"project-a","changeset":{"actor":"test-agent","idempotency_key":"transport-proposal","operations":[{"op":"proposal","change":{"action":"submit","proposal_id":"candidate","title":"完善边界","summary":"按原批注修改","documents":[{"document_id":"design","expected_revision":1,"title":"设计","kind":"design","status":"accepted","body":"候选正文"}],"relations":[],"annotations":[{"thread_id":"note","revision":1}]}}]}}}}),
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"proposal_get","arguments":{"project_id":"project-a","proposal_id":"candidate","document_id":"design"}}}),
        json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"proposal_list","arguments":{"project_id":"project-a","status":"pending"}}}),
        json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"handoff_list","arguments":{"project_id":"project-a"}}}),
        json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"changes_apply","arguments":{"project_id":"project-a","changeset":{"actor":"test-agent","idempotency_key":"transport-selection","operations":[{"op":"annotation","change":{"thread_id":"selection-note","expected_revision":0,"action":"create_selection","document_id":"design","document_revision":2,"proposal_id":"candidate","selection":{"source_start":0,"source_end":12,"text_start":0,"text_end":4,"quote":"候选正文"},"body":"明确异常路径"}}]}}}}),
        json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"annotation_list","arguments":{"project_id":"project-a","proposal_id":"candidate"}}}),
        json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"annotation_get","arguments":{"project_id":"project-a","thread_id":"selection-note"}}}),
    ];
    for request in requests {
        client_write
            .write_all(format!("{request}\n").as_bytes())
            .await
            .unwrap();
        client_write.flush().await.unwrap();
        let response = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
                let value: Value = serde_json::from_str(&line).unwrap();
                if value["id"] == request["id"] {
                    break value;
                }
            }
        })
        .await
        .unwrap();
        assert!(response.get("error").is_none(), "{response}");
        assert_ne!(response["result"]["isError"], true, "{response}");
        if request["id"] == 1 {
            client_write
                .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
                .await
                .unwrap();
        }
        if request["id"] == 4 {
            assert_eq!(
                response["result"]["structuredContent"]["thread"]["thread_id"],
                "note"
            );
        }
        if request["id"] == 5 {
            assert!(response["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("annotation_list"));
        }
        if request["id"] == 7 {
            assert_eq!(response["result"]["structuredContent"]["status"], "pending");
            assert_eq!(
                response["result"]["structuredContent"]["preview"]["before"]["body"],
                "原文"
            );
            assert_eq!(
                response["result"]["structuredContent"]["preview"]["after"]["body"],
                "候选正文"
            );
        }
        if request["id"] == 11 {
            assert_eq!(
                response["result"]["structuredContent"]["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                response["result"]["structuredContent"]["items"][0]["proposal_id"],
                "candidate"
            );
        }
        if request["id"] == 12 {
            assert_eq!(
                response["result"]["structuredContent"]["anchor_state"],
                "candidate"
            );
            assert_eq!(
                response["result"]["structuredContent"]["thread"]["selection"]["quote"],
                "候选正文"
            );
        }
    }
    drop(reader);
    drop(client_write);
    if tokio::time::timeout(std::time::Duration::from_secs(2), &mut task)
        .await
        .is_err()
    {
        task.abort();
        let _ = task.await;
    }
}

#[test]
fn review_tools_scoped_guides_and_atomic_reply_are_available() {
    let fixture = Fixture::new(true);
    let server = fixture.server();
    for name in [
        "annotation_get",
        "annotation_list",
        "agent_guide",
        "proposal_get",
        "proposal_list",
        "handoff_list",
    ] {
        assert!(server.tools().iter().any(|tool| tool.name == name));
        assert!(matches!(
            server.dispatch(name, json!({"project_id":"other","thread_id":"thread-a"})),
            Err(plan_core::Error::ScopeDenied) | Err(plan_core::Error::InvalidInput(_))
        ));
    }
    assert!(server
        .dispatch(
            "agent_guide",
            json!({"project_id":"project-a","topic":"review"})
        )
        .unwrap()["markdown"]
        .as_str()
        .unwrap()
        .contains("annotation_list"));
    server.dispatch("changes_apply", json!({"project_id":"project-a","changeset":{"idempotency_key":"note-once","actor":"claims-to-be-user","operations":[
        {"op":"document","change":{"document_id":"design","expected_revision":0,"title":"设计","kind":"design","status":"draft","body":"待讨论"}},
        {"op":"annotation","change":{"thread_id":"thread-a","expected_revision":0,"action":"create","document_id":"design","document_revision":1,"body":"请明确目标","quote":"待讨论"}}
    ]}})).unwrap();
    let detail = server
        .dispatch(
            "annotation_get",
            json!({"project_id":"project-a","thread_id":"thread-a"}),
        )
        .unwrap();
    assert_eq!(detail["entries"][0]["origin"], "agent");
    assert!(matches!(server.dispatch("changes_apply", json!({"project_id":"project-a","changeset":{"idempotency_key":"cannot-resolve","actor":"user","operations":[{"op":"annotation","change":{"thread_id":"thread-a","expected_revision":1,"action":"resolve"}}]}})), Err(plan_core::Error::ReviewRequired)));
    assert!(server
        .dispatch(
            "annotation_get",
            json!({"project_id":"project-a","thread_id":"thread-a","origin":"local_review"})
        )
        .is_err());
    assert!(matches!(
        server.dispatch(
            "proposal_get",
            json!({"project_id":"other","proposal_id":"p"})
        ),
        Err(plan_core::Error::ScopeDenied)
    ));
    assert!(matches!(server.dispatch("changes_apply",json!({"project_id":"project-a","changeset":{"idempotency_key":"no-proposal-review","actor":"user","operations":[{"op":"proposal","change":{"action":"review","proposal_id":"p","expected_revision":1,"decision":"approve","feedback":""}}]}})),Err(plan_core::Error::ReviewRequired)));
}
impl Fixture {
    pub(super) fn new(writable: bool) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.agent/tmp/mcp-tests");
        fs::create_dir_all(&root).unwrap();
        let directory = root.canonicalize().unwrap().join(uuid_name());
        drop(Store::create(&directory, "project-a", "MCP 测试", false).unwrap());
        let store = Store::open(
            &directory,
            "project-a",
            if writable {
                Access::DraftWrite
            } else {
                Access::ReadOnly
            },
        )
        .unwrap();
        Self {
            directory,
            server: Some(PlanServer {
                activity: None,
                store,
                policy: if writable {
                    WritePolicy::DraftWrite
                } else {
                    WritePolicy::ReadOnly
                },
            }),
        }
    }
    pub(super) fn server(&self) -> &PlanServer {
        self.server.as_ref().unwrap()
    }
}
fn uuid_name() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "m2-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.take();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.agent/tmp/mcp-tests")
            .canonicalize()
            .unwrap();
        let directory = self.directory.canonicalize().unwrap();
        assert!(directory.starts_with(root));
        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn tool_schemas_annotations_and_readonly_dispatch_agree() {
    let fixture = Fixture::new(false);
    let tools = fixture.server().tools();
    let names: Vec<_> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    for name in [
        "task_list",
        "task_get",
        "revision_diff",
        "handoff_get",
        "agent_instructions",
    ] {
        assert!(names.contains(&name));
    }
    assert!(!names.contains(&"changes_apply"));
    assert!(!names.contains(&"handoff_record"));
    let tool = tools
        .iter()
        .find(|tool| tool.name == "context_get")
        .unwrap();
    let value = serde_json::to_value(tool).unwrap();
    assert_eq!(value["annotations"]["readOnlyHint"], true);
    assert_eq!(
        value["inputSchema"]["properties"]["token_budget"]["maximum"],
        64000
    );
    let result=fixture.server().dispatch("changes_apply",json!({"project_id":"project-a","changeset":{
        "idempotency_key":"readonly","actor":"agent","operations":[{"op":"document","change":{
            "document_id":"no-write","expected_revision":0,"title":"禁止写","kind":"design","status":"draft","body":"禁止写"}}]}}));
    assert!(matches!(result, Err(plan_core::Error::ReadOnly)));
}

#[test]
fn every_m2_tool_checks_project_scope_before_storage() {
    let fixture = Fixture::new(true);
    let calls = [
        ("task_list", json!({"project_id":"other"})),
        ("task_get", json!({"project_id":"other","task_id":"task-a"})),
        (
            "context_get",
            json!({"project_id":"other","task_id":"task-a"}),
        ),
        (
            "revision_diff",
            json!({"project_id":"other","document_id":"doc-a","before":1,"after":2}),
        ),
        ("handoff_get", json!({"project_id":"other"})),
        ("agent_instructions", json!({"project_id":"other"})),
        (
            "changes_apply",
            json!({"project_id":"other","changeset":{"idempotency_key":"write","actor":"agent","operations":[]}}),
        ),
    ];
    for (name, args) in calls {
        assert!(
            matches!(
                fixture.server().dispatch(name, args),
                Err(plan_core::Error::ScopeDenied)
            ),
            "{name}"
        );
    }
    assert!(matches!(
        fixture.server().dispatch(
            "task_list",
            json!({"project_id":"project-a","approved_by":"user"})
        ),
        Err(plan_core::Error::InvalidInput(_))
    ));
}

#[test]
fn m3_tools_enforce_scope_readonly_and_exact_chunk_resources() {
    let fixture = Fixture::new(false);
    let server = fixture.server();
    for (name, args) in [
        ("index_status", json!({"project_id":"other"})),
        ("index_run", json!({"project_id":"other"})),
        (
            "knowledge_chunk",
            json!({"project_id":"other","document_id":"doc","revision":1,"chunk_id":"s1"}),
        ),
        (
            "knowledge_search",
            json!({"project_id":"other","query":"x"}),
        ),
    ] {
        assert!(matches!(
            server.dispatch(name, args),
            Err(plan_core::Error::ScopeDenied)
        ));
    }
    assert!(matches!(
        server.dispatch("index_run", json!({"project_id":"project-a"})),
        Err(plan_core::Error::ReadOnly)
    ));
    assert!(!server.tools().iter().any(|t| t.name == "index_run"));
    assert!(!server.tools().iter().any(|t| t.name == "configure_model"));
    let tools = Fixture::new(true);
    let listing = tools.server().tools();
    let run =
        serde_json::to_value(listing.iter().find(|t| t.name == "index_run").unwrap()).unwrap();
    assert_eq!(run["annotations"]["openWorldHint"], true);
    assert_eq!(run["annotations"]["idempotentHint"], false);
}

#[test]
fn task_context_and_handoff_dispatch_preserve_revisions_and_idempotency() {
    let fixture = Fixture::new(true);
    let server = fixture.server();
    let request = json!({"project_id":"project-a","changeset":{"idempotency_key":"create-task","expected_sequence":0,"actor":"agent","operations":[
        {"op":"document","change":{"document_id":"task-a","expected_revision":0,"title":"首个任务","kind":"task","status":"draft","body":"实现任务上下文"}},
        {"op":"task","change":{"task_id":"task-a","expected_revision":0,"document_revision":1,"status":"todo","acceptance":[{"id":"check","description":"保存证据","requires_user":false}],"results":[]}}
    ]}});
    let result = server.dispatch("changes_apply", request.clone()).unwrap();
    assert_eq!(result["project_sequence"], 1);
    assert_eq!(server.dispatch("changes_apply", request).unwrap(), result);
    let context = server
        .dispatch(
            "context_get",
            json!({"project_id":"project-a","task_id":"task-a"}),
        )
        .unwrap();
    assert_eq!(context["task"]["execution"]["status"], "todo");
    assert_eq!(context["task"]["document"]["revision"], 1);
    let record = json!({"project_id":"project-a","idempotency_key":"handoff-one","actor":"agent","handoff":{
        "handoff_id":"session-one","base_sequence":1,"summary":"保存任务后交接","tasks":[{"task_id":"task-a","revision":1}],"evidence":[],"completed":[],"remaining":["实现"],"blockers":[],"next_steps":["获取上下文"],"unverified":["未运行测试"]}});
    let receipt = server.dispatch("handoff_record", record.clone()).unwrap();
    assert_eq!(receipt["project_sequence"], 2);
    assert_eq!(server.dispatch("handoff_record", record).unwrap(), receipt);
    let handoff = server
        .dispatch("handoff_get", json!({"project_id":"project-a"}))
        .unwrap();
    assert_eq!(handoff["code_baseline"], "unknown");
    assert_eq!(handoff["sequence_changed"], false);
    assert_eq!(
        server
            .dispatch(
                "task_get",
                json!({"project_id":"project-a","task_id":"task-a"})
            )
            .unwrap()["task"]["status"],
        "todo"
    );
}
