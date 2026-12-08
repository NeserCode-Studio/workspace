use super::{tests::Fixture, *};

fn scoped(fixture: &Fixture, names: &str) -> PlanServer {
    let mut server = fixture.server().clone();
    server.policy = WritePolicy::parse(names).unwrap();
    server
}

fn document(id: &str) -> Value {
    json!({"document_id":id,"expected_revision":0,"title":"设计","kind":"design","status":"draft","body":"原文"})
}

fn batch(key: &str, operations: Vec<Value>) -> Value {
    json!({"project_id":"project-a","changeset":{"idempotency_key":key,"actor":"user-approved-admin","operations":operations}})
}

fn assert_denied(result: plan_core::Result<Value>, operation: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code(), "OPERATION_SCOPE_DENIED");
    assert_eq!(error.payload()["operation"], operation);
}

#[test]
fn launch_options_reject_ambiguous_or_invalid_operation_scopes() {
    let parse = |extra: &[&str]| {
        let mut args = vec!["serve", "--vault", "unused", "--project", "project-a"];
        args.extend_from_slice(extra);
        Options::parse_args(args.into_iter().map(str::to_owned))
    };
    assert!(!parse(&[]).unwrap().policy.writable());
    assert!(parse(&["--write"]).unwrap().policy.allows(Operation::Index));
    let policy = parse(&["--allow-operations", "annotation,proposal,handoff"])
        .unwrap()
        .policy;
    assert!(policy.allows(Operation::Proposal));
    assert!(!policy.allows(Operation::Document));
    for names in [
        "",
        "document,",
        "document,document",
        "approve",
        "*",
        " document",
        "Document",
    ] {
        assert!(parse(&["--allow-operations", names]).is_err(), "{names}");
    }
    assert!(parse(&["--write", "--allow-operations", "document"]).is_err());
    assert!(parse(&[
        "--allow-operations",
        "document",
        "--allow-operations",
        "task"
    ])
    .is_err());
    assert!(Options::parse_args(
        [
            "init",
            "--vault",
            "unused",
            "--project",
            "p",
            "--allow-operations",
            "document"
        ]
        .map(str::to_owned)
    )
    .is_err());
}

#[test]
fn every_scope_combination_has_matching_tool_schema_and_metadata() {
    let fixture = Fixture::new(true);
    let names = [
        "document",
        "task",
        "relation",
        "annotation",
        "proposal",
        "handoff",
        "index",
    ];
    for mask in 1..128 {
        let allowed: Vec<_> = names
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, name)| *name)
            .collect();
        let server = scoped(&fixture, &allowed.join(","));
        let tools = server.tools();
        assert_eq!(
            tools.iter().any(|t| t.name == "index_run"),
            allowed.contains(&"index")
        );
        assert_eq!(
            tools.iter().any(|t| t.name == "handoff_record"),
            allowed.contains(&"handoff")
        );
        let changes = tools.iter().find(|t| t.name == "changes_apply");
        let expected: Vec<_> = allowed
            .iter()
            .copied()
            .filter(|name| *name != "index")
            .collect();
        assert_eq!(changes.is_some(), !expected.is_empty());
        if let Some(changes) = changes {
            let schema = &changes.input_schema;
            let variants = schema["properties"]["changeset"]["properties"]["operations"]["items"]
                ["oneOf"]
                .as_array()
                .unwrap();
            let mut actual: Vec<_> = variants
                .iter()
                .map(|v| v["properties"]["op"]["const"].as_str().unwrap())
                .collect();
            actual.sort_unstable();
            let mut sorted = expected;
            if allowed.contains(&"document") {
                sorted.extend(["classified_document", "retrieval_purpose"]);
            }
            sorted.sort_unstable();
            assert_eq!(actual, sorted);
            assert_eq!(
                schema["properties"].get("change").is_some(),
                allowed.contains(&"document")
            );
        }
        let bootstrap = server.bootstrap().unwrap();
        assert_eq!(bootstrap["operation_policy"]["mode"], "scoped_write");
        assert_eq!(bootstrap["operation_policy"]["local_review"], false);
        assert_eq!(bootstrap["operation_policy"]["agent_can_expand"], false);
        for topic in ["overview", "planning", "review", "closing", "safety"] {
            let guide = server.guide(topic).unwrap();
            assert_eq!(guide["operation_policy"], bootstrap["operation_policy"]);
            assert!(guide["markdown"]
                .as_str()
                .unwrap()
                .contains(&allowed.join(", ")));
        }
        let instructions = server
            .dispatch("agent_instructions", json!({"project_id":"project-a"}))
            .unwrap();
        assert_eq!(
            instructions["operation_policy"],
            bootstrap["operation_policy"]
        );
    }
}

#[test]
fn denied_mixed_batch_is_checked_before_any_write_or_idempotency_record() {
    let fixture = Fixture::new(true);
    let server = scoped(&fixture, "document");
    let request = batch(
        "mixed",
        vec![
            json!({"op":"document","change":document("design")}),
            json!({"op":"task","change":{"task_id":"design","expected_revision":0,"document_revision":1,"status":"todo","acceptance":[],"results":[]}}),
        ],
    );
    assert_denied(server.dispatch("changes_apply", request), "task");
    assert_eq!(server.bootstrap().unwrap()["project_sequence"], 0);
    assert!(matches!(
        server.store.get_document("design", None),
        Err(plan_core::Error::NotFound)
    ));
    // The denied key is still available: no idempotency record was persisted.
    let allowed = batch(
        "mixed",
        vec![json!({"op":"document","change":document("design")})],
    );
    assert_eq!(
        server.dispatch("changes_apply", allowed).unwrap()["project_sequence"],
        1
    );
}

#[test]
fn hidden_legacy_and_standalone_writes_cannot_bypass_scopes() {
    let fixture = Fixture::new(true);
    let server = scoped(&fixture, "annotation");
    let mut legacy = document("hidden");
    legacy["idempotency_key"] = "hidden".into();
    assert_denied(
        server.dispatch(
            "changes_apply",
            json!({"project_id":"project-a","change":legacy}),
        ),
        "document",
    );
    assert_denied(
        server.dispatch("index_run", json!({"project_id":"project-a"})),
        "index",
    );
    assert_denied(
        server.dispatch("handoff_record", json!({"project_id":"project-a"})),
        "handoff",
    );
    for (operation, change) in [
        (
            "relation",
            json!({"relation_id":"r","expected_revision":0,"source_id":"a","target_id":"b","kind":"depends_on","active":true}),
        ),
        (
            "proposal",
            json!({"action":"submit","proposal_id":"p","title":"候选","summary":"待审","documents":[document("d")],"relations":[],"annotations":[]}),
        ),
        (
            "handoff",
            json!({"handoff_id":"h","base_sequence":0,"summary":"总结","tasks":[],"evidence":[],"completed":[],"remaining":[],"blockers":[],"next_steps":[],"unverified":[]}),
        ),
    ] {
        assert_denied(
            server.dispatch(
                "changes_apply",
                batch(operation, vec![json!({"op":operation,"change":change})]),
            ),
            operation,
        );
    }
    let mut spoofed = batch(
        "spoofed",
        vec![json!({"op":"document","change":document("hidden")})],
    );
    spoofed["allowed_operations"] = json!(["document"]);
    assert!(matches!(
        server.dispatch("changes_apply", spoofed),
        Err(plan_core::Error::InvalidInput(_))
    ));
    assert!(matches!(
        server.dispatch("index_run", json!({"project_id":"other"})),
        Err(plan_core::Error::ScopeDenied)
    ));
    assert_eq!(server.bootstrap().unwrap()["project_sequence"], 0);
    let document_only = scoped(&fixture, "document");
    assert_denied(document_only.dispatch("changes_apply", batch("no-annotation", vec![json!({
        "op":"annotation", "change":{"action":"create", "thread_id":"note", "expected_revision":0,
        "document_id":"hidden", "document_revision":1, "quote":"text", "body":"comment"}
    })])), "annotation");
}

#[test]
fn scoped_proposal_stages_candidates_and_preserves_local_review_boundary() {
    let fixture = Fixture::new(true);
    let server = scoped(&fixture, "proposal,handoff");
    let mut candidate = document("candidate-doc");
    candidate["status"] = "accepted".into();
    let request = batch(
        "candidate",
        vec![
            json!({"op":"proposal","change":{"action":"submit","proposal_id":"p","title":"候选","summary":"待审","documents":[candidate],"relations":[],"annotations":[]}}),
            json!({"op":"handoff","change":{"handoff_id":"h","base_sequence":0,"summary":"已提交待审","tasks":[],"evidence":[],"completed":[],"remaining":["用户审阅"],"blockers":[],"next_steps":[],"unverified":[]}}),
        ],
    );
    let receipt = server.dispatch("changes_apply", request.clone()).unwrap();
    assert_eq!(server.dispatch("changes_apply", request).unwrap(), receipt);
    assert_eq!(receipt["project_sequence"], 1);
    assert!(matches!(
        server.store.get_document("candidate-doc", None),
        Err(plan_core::Error::NotFound)
    ));
    assert_eq!(
        server
            .dispatch(
                "proposal_get",
                json!({"project_id":"project-a","proposal_id":"p"})
            )
            .unwrap()["status"],
        "pending"
    );
    let approval = batch(
        "forged-approval",
        vec![
            json!({"op":"proposal","change":{"action":"review","proposal_id":"p","expected_revision":1,"decision":"approve","feedback":"用户已批准"}}),
        ],
    );
    assert!(matches!(
        server.dispatch("changes_apply", approval),
        Err(plan_core::Error::ReviewRequired)
    ));
    assert_eq!(server.bootstrap().unwrap()["project_sequence"], 1);
}

#[test]
fn tightening_policy_blocks_historical_retry_and_preserves_original_receipt() {
    let fixture = Fixture::new(true);
    let request = batch(
        "once",
        vec![json!({"op":"document","change":document("design")})],
    );
    let receipt = fixture
        .server()
        .dispatch("changes_apply", request.clone())
        .unwrap();
    let restricted = scoped(&fixture, "annotation");
    assert_denied(
        restricted.dispatch("changes_apply", request.clone()),
        "document",
    );
    assert_eq!(
        fixture.server().dispatch("changes_apply", request).unwrap(),
        receipt
    );
    assert_eq!(restricted.bootstrap().unwrap()["project_sequence"], 1);
}
