#![cfg(windows)]
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use plan_core::storage::Store;
use serde_json::{json, Value};
use workspace_service::{transport, Credential, Service};

struct Fixture {
    local: Store,
    runtime: tokio::runtime::Runtime,
    manager: Credential,
    agent_path: PathBuf,
    project_key: String,
    service_thread: Option<JoinHandle<()>>,
    _cleanup: Cleanup,
}

struct Cleanup(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.agent/tmp/mcp-review-workflow");
        fs::create_dir_all(&root).unwrap();
        let directory = root.canonicalize().unwrap().join(format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let local = Store::create(&directory, "review-test", "审阅测试库", false).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let pipe = format!(
            r"\\.\pipe\mcp-review-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let service = std::sync::Arc::new(Service::open(directory.join("service"), &pipe).unwrap());
        let manager = transport::read_credential(&service.initialize_manager().unwrap()).unwrap();
        let service_thread = thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(transport::serve(service))
                .unwrap();
        });
        let mut ready = false;
        for _ in 0..100 {
            if runtime
                .block_on(transport::request(&manager, json!({"op":"status"})))
                .is_ok()
            {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(ready, "test service failed to start");
        let project = runtime
            .block_on(transport::request(
                &manager,
                json!({"op":"register_project","vault":directory,"project_id":"review-test"}),
            ))
            .unwrap();
        let project_key = project["project_key"].as_str().unwrap().to_owned();
        let agent = runtime.block_on(transport::request(&manager, json!({"op":"issue_agent","project_key":project_key,"operations":["document","task","relation","annotation","proposal","handoff"]}))).unwrap();
        let agent_path = PathBuf::from(agent["credential_path"].as_str().unwrap());
        let cleanup = Cleanup(directory.clone());
        Self {
            local,
            runtime,
            manager,
            agent_path,
            project_key,
            service_thread: Some(service_thread),
            _cleanup: cleanup,
        }
    }

    fn apply(&self, key: &str, operations: Vec<Value>) {
        let request =
            json!({"idempotency_key":key,"actor":"local-test-user","operations":operations});
        self.manage(json!({"op":"project","project_key":self.project_key,"command":{"method":"apply","changeset":request}}));
    }

    fn manage(&self, request: Value) -> Value {
        self.runtime
            .block_on(transport::request(&self.manager, request))
            .unwrap()
    }

    fn stop(&mut self) {
        if let Some(handle) = self.service_thread.take() {
            self.manage(json!({"op":"stop"}));
            handle.join().unwrap();
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.agent/tmp/mcp-review-workflow")
            .canonicalize()
            .unwrap();
        assert!(self.0.starts_with(root));
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Client {
    child: Child,
    input: ChildStdin,
    output: Receiver<String>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
}

impl Client {
    fn new(fixture: &Fixture) -> Self {
        Self::with_operations(fixture, "annotation,proposal,handoff")
    }

    fn with_operations(fixture: &Fixture, operations: &str) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_plan-mcp"));
        command
            .args(["serve", "--credential"])
            .arg(&fixture.agent_path)
            .args(["--project", "review-test", "--allow-operations", operations])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, output) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            input,
            output,
            reader: Some(reader),
            next_id: 0,
        };
        client.call(
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"plan-review-integration-test","version":"1"}}),
        );
        writeln!(
            client.input,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        client.input.flush().unwrap();
        client
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        writeln!(
            self.input,
            "{}",
            json!({"jsonrpc":"2.0","id":self.next_id,"method":method,"params":params})
        )
        .unwrap();
        self.input.flush().unwrap();
        loop {
            let line = self
                .output
                .recv_timeout(Duration::from_secs(15))
                .expect("MCP response timeout or process exit");
            let response: Value = serde_json::from_str(&line).expect("only JSON-RPC on stdout");
            if response["id"] == self.next_id {
                assert!(response.get("error").is_none(), "{response}");
                return response["result"].clone();
            }
            assert!(
                response.get("method").is_some(),
                "unexpected response: {response}"
            );
        }
    }

    fn tool(&mut self, name: &str, mut arguments: Value) -> Value {
        arguments["project_id"] = "review-test".into();
        let result = self.call("tools/call", json!({"name":name,"arguments":arguments}));
        assert_ne!(result["isError"], true, "{result}");
        result.get("structuredContent").cloned().unwrap_or_else(|| {
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
        })
    }

    fn error(&mut self, name: &str, mut arguments: Value) -> Value {
        arguments["project_id"] = "review-test".into();
        let result = self.call("tools/call", json!({"name":name,"arguments":arguments}));
        assert_eq!(result["isError"], true, "{result}");
        result.get("structuredContent").cloned().unwrap_or_else(|| {
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
        })
    }

    fn apply(&mut self, key: &str, operations: Vec<Value>) -> Value {
        self.tool("changes_apply", json!({"changeset":{"idempotency_key":key,"actor":"external-agent","operations":operations}}))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn document(id: &str, kind: &str, body: &str, expected_revision: i64) -> Value {
    json!({"document_id":id,"expected_revision":expected_revision,"title":id,
        "kind":kind,"status":"accepted","body":body})
}

fn selection_note(
    id: &str,
    body: &str,
    quote: &str,
    proposal: Option<&str>,
    revision: i64,
) -> Value {
    let start = body.find(quote).unwrap();
    json!({"op":"annotation","change":{"action":"create_selection","thread_id":id,
        "expected_revision":0,"document_id":"design","document_revision":revision,
        "proposal_id":proposal,"body":"请明确重试条件与次数上限",
        "selection":{"source_start":start,"source_end":start+quote.len(),
            "text_start":0,"text_end":quote.encode_utf16().count(),"quote":quote}}})
}

fn proposal(
    id: &str,
    supersedes: Option<&str>,
    body: &str,
    thread: &str,
    thread_revision: i64,
) -> Value {
    json!({"op":"proposal","change":{"action":"submit","proposal_id":id,"title":"补足故障恢复",
        "summary":"按选区批注修订","supersedes":supersedes,
        "documents":[document("design","design",body,1)],"relations":[],
        "annotations":[{"thread_id":thread,"revision":thread_revision}]}})
}

fn reply(thread: &str, revision: i64, body: &str) -> Value {
    json!({"op":"annotation","change":{"action":"reply","thread_id":thread,
        "expected_revision":revision,"body":body,"changes":[]}})
}

fn handoff(id: &str, base_sequence: i64) -> Value {
    json!({"op":"handoff","change":{"handoff_id":id,"base_sequence":base_sequence,
        "summary":"已保存按批注修订的候选，等待本地审阅","tasks":[{"task_id":"task","revision":1}],
        "evidence":[],"completed":[],"remaining":["本地审阅"],"blockers":[],
        "next_steps":["核对最新方案状态"],"unverified":["人工功能验收"]}})
}

#[test]
fn selected_feedback_return_revision_and_approval_survive_agent_restarts() {
    let fixture = Fixture::new();
    let original = "# 设计\n\n接口必须串行执行。\n";
    fixture.apply("initial", vec![
        json!({"op":"document","change":document("design","design",original,0)}),
        json!({"op":"document","change":document("task","task","实现故障恢复",0)}),
        json!({"op":"task","change":{"task_id":"task","expected_revision":0,"document_revision":1,
            "status":"todo","acceptance":[{"id":"manual","description":"人工功能验收","requires_user":true}],"results":[]}}),
    ]);
    fixture.apply(
        "selected-feedback",
        vec![selection_note(
            "original-note",
            original,
            "接口必须串行执行。",
            None,
            1,
        )],
    );

    let mut first = Client::new(&fixture);
    let bootstrap = first.tool("project_bootstrap", json!({}));
    assert_eq!(
        bootstrap["operation_policy"]["allowed_operations"],
        json!(["annotation", "proposal", "handoff"])
    );
    let feedback = first.tool(
        "annotation_get",
        json!({"thread_id":"original-note","limit":1}),
    );
    assert_eq!(feedback["thread"]["quote"], "接口必须串行执行。");
    assert_eq!(feedback["entries"][0]["origin"], "local_review");
    assert_eq!(
        first.tool(
            "knowledge_get",
            json!({"document_id":"design","revision":1})
        )["body"],
        original
    );
    let candidate = "# 设计\n\n接口必须串行执行。\n\n失败时重试。\n";
    let operations = vec![
        reply("original-note", 1, "已提交 proposal-first，仍待用户核对"),
        proposal("proposal-first", None, candidate, "original-note", 2),
        handoff(
            "delivery-first",
            bootstrap["project_sequence"].as_i64().unwrap(),
        ),
    ];
    let receipt = first.apply("first-delivery", operations.clone());
    assert_eq!(first.apply("first-delivery", operations), receipt);
    assert_eq!(
        fixture.local.get_document("design", None).unwrap().body,
        original
    );
    drop(first);

    fixture.apply(
        "candidate-feedback",
        vec![selection_note(
            "candidate-note",
            candidate,
            "失败时重试。",
            Some("proposal-first"),
            2,
        )],
    );
    fixture.apply("return-first", vec![json!({"op":"proposal","change":{"action":"review",
        "proposal_id":"proposal-first","expected_revision":1,"decision":"return","feedback":"请按候选正文批注修改"}})]);

    let mut second = Client::new(&fixture);
    let returned = second.tool("proposal_get", json!({"proposal_id":"proposal-first"}));
    assert_eq!(returned["status"], "returned");
    assert_eq!(returned["feedback"], "请按候选正文批注修改");
    assert_eq!(
        second.tool(
            "proposal_get",
            json!({"proposal_id":"proposal-first","document_id":"design"})
        )["preview"]["after"]["body"],
        candidate
    );
    let notes = second.tool("annotation_list", json!({"proposal_id":"proposal-first"}));
    assert_eq!(notes["items"].as_array().unwrap().len(), 1);
    let detail = second.tool("annotation_get", json!({"thread_id":"candidate-note"}));
    assert_eq!(detail["source_citation"]["proposal_id"], "proposal-first");
    assert_eq!(detail["thread"]["quote"], "失败时重试。");
    let prior = second.tool("handoff_get", json!({}));
    assert_eq!(prior["handoff"]["handoff_id"], "delivery-first");
    let fixed = "# 设计\n\n接口必须串行执行。\n\n仅临时网络错误重试，最多 3 次；每次等待 1 秒。\n";
    let base = second.tool("project_bootstrap", json!({}))["project_sequence"]
        .as_i64()
        .unwrap();
    second.apply(
        "second-delivery",
        vec![
            reply(
                "candidate-note",
                1,
                "proposal-second 已限定网络错误与次数，等待审阅",
            ),
            proposal(
                "proposal-second",
                Some("proposal-first"),
                fixed,
                "candidate-note",
                2,
            ),
            handoff("delivery-second", base),
        ],
    );
    let history = second.tool("handoff_list", json!({}));
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        fixture.local.get_document("design", None).unwrap().revision,
        1
    );
    assert_eq!(
        fixture
            .local
            .annotation_get("candidate-note", 0, 10)
            .unwrap()["thread"]["status"],
        "open"
    );
    let before_review = second.tool("project_bootstrap", json!({}))["project_sequence"]
        .as_i64()
        .unwrap();
    drop(second);

    fixture.apply("approve-second", vec![json!({"op":"proposal","change":{"action":"review",
        "proposal_id":"proposal-second","expected_revision":1,"decision":"approve","feedback":"边界已明确"}})]);
    fixture.apply(
        "resolve-candidate",
        vec![json!({"op":"annotation","change":{"action":"resolve",
        "thread_id":"candidate-note","expected_revision":2}})],
    );

    let mut third = Client::new(&fixture);
    let approved = third.tool("proposal_get", json!({"proposal_id":"proposal-second"}));
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["supersedes"], "proposal-first");
    assert_eq!(
        third.tool("knowledge_get", json!({"document_id":"design"}))["body"],
        fixed
    );
    let changes = third.tool("annotation_list", json!({"since_sequence":before_review}));
    assert!(changes["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["thread_id"] == "candidate-note" && item["status"] == "resolved"));
    let source = third.tool(
        "proposal_get",
        json!({"proposal_id":"proposal-first","document_id":"design"}),
    );
    assert_eq!(source["preview"]["after"]["body"], candidate);
    let task = third.tool("task_get", json!({"task_id":"task"}));
    assert_eq!(task["task"]["status"], "todo");
    assert_eq!(task["task"]["user_reviewed"], false);
    assert_eq!(
        third.tool("handoff_list", json!({}))["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let audit = fixture.local.audit().unwrap();
    assert!(audit.database_ok && audit.missing.is_empty() && audit.corrupt.is_empty());
}

#[test]
fn service_approval_scope_revocation_and_offline_never_fall_back() {
    let mut fixture = Fixture::new();
    fixture.apply(
        "seed-rule",
        vec![json!({"op":"document","change":document("rule","constraint","必须保留人工验收",0)})],
    );
    let mut writer = Client::with_operations(&fixture, "document,relation");
    let request = json!({"reason":"修订受保护规则","changes":{"idempotency_key":"rule-update","actor":"local_review","operations":[{"op":"document","change":document("rule","constraint","必须保留人工验收\n新增说明",1)}]}});
    let pending = writer.tool("operation_prepare", json!({"request":request}));
    assert_eq!(pending["state"], "pending");
    let id = pending["intent_id"].as_str().unwrap();
    assert_eq!(
        writer.error("operation_execute", json!({"intent_id":id}))["code"],
        "APPROVAL_REQUIRED"
    );
    assert_eq!(
        fixture.local.get_document("rule", None).unwrap().revision,
        1
    );
    fixture.manage(json!({"op":"project","project_key":fixture.project_key,"command":{"method":"review_operation","intent_id":id,"approve":true,"note":"本地用户批准"}}));
    let receipt = writer.tool("operation_execute", json!({"intent_id":id}));
    assert_eq!(
        writer.tool("operation_execute", json!({"intent_id":id})),
        receipt
    );
    assert_eq!(
        writer.tool("operation_get", json!({"intent_id":id}))["state"],
        "applied"
    );
    assert_eq!(
        fixture.local.get_document("rule", None).unwrap().revision,
        2
    );

    let mut limited = Client::new(&fixture);
    assert_eq!(
        limited.error("operation_execute", json!({"intent_id":id}))["code"],
        "OPERATION_SCOPE_DENIED"
    );
    assert_eq!(limited.error("changes_apply",json!({"changeset":{"idempotency_key":"smuggled","actor":"user","operations":[{"op":"document","change":document("unexpected","design","禁止越权",0)}]}}))["code"],"OPERATION_SCOPE_DENIED");
    assert!(fixture.local.get_document("unexpected", None).is_err());
    let denied = writer.call(
        "tools/call",
        json!({"name":"project_bootstrap","arguments":{"project_id":"other"}}),
    );
    assert_eq!(denied["isError"], true);

    let credential = transport::read_credential(&fixture.agent_path).unwrap();
    fixture.manage(json!({"op":"revoke","principal_id":credential.principal_id}));
    assert_eq!(
        writer.error("project_bootstrap", json!({}))["code"],
        "AUTHENTICATION_FAILED"
    );
    fixture.stop();
    assert_eq!(writer.error("changes_apply",json!({"changeset":{"idempotency_key":"offline","actor":"user","operations":[{"op":"document","change":document("offline","design","不允许回退",0)}]}}))["code"],"SERVICE_UNAVAILABLE");
    assert!(fixture.local.get_document("offline", None).is_err());
}

#[test]
fn production_cli_refuses_direct_vault_and_maintenance_commands() {
    for args in [
        vec!["serve", "--vault", "unused", "--project", "p", "--write"],
        vec!["init", "--vault", "unused", "--project", "p"],
        vec![
            "restore",
            "--vault",
            "unused",
            "--project",
            "p",
            "--output",
            "unused",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_plan-mcp"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}
