use super::*;
use serde_json::json;

#[test]
fn activity_records_reads_denials_and_targets_without_domain_changes_or_private_payloads() {
    let fixture = Fixture::new();
    let before = fixture.store.bootstrap().unwrap();
    let reader = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        reader.agent_sessions(None, 10).unwrap()["recording_available"],
        false
    );
    let session = reader
        .begin_agent_session(
            &json!({"mode":"read_only","allowed_operations":[],"secret":"do-not-store"}),
        )
        .unwrap();
    session.identify("Codex\nclient", "1.0").unwrap();
    let operation = session.start_operation("knowledge_get", "read", &json!([
        {"document_id":"PLAN-MAIN","revision":3,"body":"private-body","query":"private-query","api_key":"private-key"},
        {"document_id":"../private-path","thread_id":"thread-1","expected_revision":0}
    ])).unwrap();
    session
        .finish_operation(operation, 8, None, Some(0))
        .unwrap();
    let denied = session
        .start_operation("changes_apply", "write", &json!([]))
        .unwrap();
    session
        .finish_operation(denied, 1, Some("READ_ONLY"), None)
        .unwrap();
    let page = reader
        .agent_operations(&session.session_id, None, None, false, 1)
        .unwrap();
    assert_eq!(page["items"][0]["outcome"], "denied");
    let next = page["next_before"].as_i64().unwrap();
    let older = reader
        .agent_operations(&session.session_id, Some(next), None, false, 1)
        .unwrap();
    assert_eq!(
        older["items"][0]["targets"][0],
        json!({"document_id":"PLAN-MAIN","revision":3})
    );
    assert_eq!(
        older["items"][0]["targets"][1],
        json!({"thread_id":"thread-1","expected_revision":0})
    );
    let sessions = reader.agent_sessions(None, 10).unwrap();
    assert_eq!(sessions["active_count"], 1);
    assert_eq!(sessions["items"][0]["client_name"], "Codexclient");
    assert_eq!(sessions["items"][0]["failure_count"], 1);
    assert!(!sessions.to_string().contains("do-not-store"));
    let all = reader
        .agent_operations(&session.session_id, None, None, false, 10)
        .unwrap()
        .to_string();
    for secret in [
        "private-body",
        "private-query",
        "private-key",
        "private-path",
    ] {
        assert!(!all.contains(secret));
    }
    assert_eq!(
        reader
            .agent_operations(&session.session_id, None, Some("write"), true, 10)
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(reader
        .agent_operations(&session.session_id, None, Some("bad"), false, 10)
        .is_err());
    assert!(reader
        .agent_operations("invalid-session", None, None, false, 10)
        .is_err());
    assert!(reader.agent_sessions(Some(0), 10).is_err());
    session.close(false).unwrap();
    assert_eq!(
        reader.agent_sessions(None, 10).unwrap()["items"][0]["state"],
        "closed"
    );
    assert_eq!(fixture.store.bootstrap().unwrap(), before);
    assert!(fixture.store.events(i64::MAX, 100).unwrap().is_empty());
}

#[test]
fn activity_stale_sessions_and_inflight_results_remain_unknown_and_backup_preserves_history() {
    let fixture = Fixture::new();
    let session = fixture
        .store
        .begin_agent_session(&json!({"mode":"read_only","allowed_operations":[]}))
        .unwrap();
    session.identify("test", "1").unwrap();
    session
        .start_operation("knowledge_get", "read", &json!([]))
        .unwrap();
    let connection = Connection::open(
        fixture
            .directory
            .join("projects/project-one/agent-activity.sqlite"),
    )
    .unwrap();
    connection
        .execute("UPDATE agent_sessions SET last_seen_at=?1", [now() - 60])
        .unwrap();
    drop(connection);
    assert_eq!(
        fixture.store.agent_sessions(None, 10).unwrap()["items"][0]["state"],
        "unknown"
    );
    assert_eq!(
        fixture.store.agent_sessions(None, 10).unwrap()["active_count"],
        0
    );
    assert_eq!(
        fixture
            .store
            .agent_operations(&session.session_id, None, None, true, 10)
            .unwrap()["items"][0]["outcome"],
        "unknown"
    );
    let backup = fixture.directory.join("backup");
    assert_eq!(
        fixture.store.backup(&backup).unwrap()["agent_activity"],
        true
    );
    let restored = fixture.directory.join("restored");
    Store::restore(&backup, "project-one", &restored).unwrap();
    let restored = Store::open(&restored, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        restored.agent_sessions(None, 10).unwrap()["items"][0]["session_id"],
        session.session_id
    );
    assert_eq!(
        restored
            .agent_operations(&session.session_id, None, None, false, 10)
            .unwrap()["items"][0]["outcome"],
        "unknown"
    );
    session.close(false).unwrap();
}

#[test]
fn activity_multiple_connections_paginate_and_keep_project_scopes_separate() {
    let fixture = Fixture::new();
    let sessions: Vec<_> = (0..3)
        .map(|_| {
            let store = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
            store
                .begin_agent_session(&json!({"mode":"read_only","allowed_operations":[]}))
                .unwrap()
        })
        .collect();
    std::thread::scope(|scope| {
        for session in &sessions {
            scope.spawn(move || {
                for _ in 0..20 {
                    let id = session
                        .start_operation("task_list", "read", &json!([]))
                        .unwrap();
                    session.finish_operation(id, 0, None, None).unwrap();
                }
            });
        }
    });
    let first = fixture.store.agent_sessions(None, 2).unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    let second = fixture
        .store
        .agent_sessions(first["next_before"].as_i64(), 2)
        .unwrap();
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["operation_count"], 20);
    let other = Store::create(&fixture.directory, "project-two", "other", false).unwrap();
    assert_eq!(other.agent_sessions(None, 10).unwrap()["items"], json!([]));
    assert_eq!(
        other
            .agent_operations(&sessions[0].session_id, None, None, false, 10)
            .unwrap()["items"],
        json!([])
    );
    for session in sessions {
        session.close(false).unwrap();
    }
}

#[test]
fn activity_all_filters_keep_order_and_unknown_results_across_pages() {
    let fixture = Fixture::new();
    let session = fixture.store.begin_agent_session(&json!({})).unwrap();
    session.identify("test", "1").unwrap();
    let mut expected = Vec::new();
    for kind in ["read", "write", "discovery"] {
        for code in [None, Some("READ_ONLY"), Some("NOT_FOUND"), Some("running")] {
            let id = session.start_operation("test", kind, &json!([])).unwrap();
            if code != Some("running") {
                session.finish_operation(id, 1, code, None).unwrap();
            }
            expected.push((id, kind, code));
        }
    }
    for closed in [false, true] {
        if closed {
            session.close(false).unwrap();
        }
        for kind in [None, Some("read"), Some("write"), Some("discovery")] {
            for failures_only in [false, true] {
                let wanted: Vec<_> = expected
                    .iter()
                    .rev()
                    .filter(|(_, k, code)| {
                        kind.is_none_or(|filter| filter == *k)
                            && (!failures_only
                                || matches!(code, Some("READ_ONLY" | "NOT_FOUND"))
                                || (closed && *code == Some("running")))
                    })
                    .map(|(id, _, _)| *id)
                    .collect();
                let mut before = None;
                let mut actual = Vec::new();
                loop {
                    let page = fixture
                        .store
                        .agent_operations(&session.session_id, before, kind, failures_only, 2)
                        .unwrap();
                    for row in page["items"].as_array().unwrap() {
                        actual.push(row["id"].as_i64().unwrap());
                        if row["duration_ms"].is_null() {
                            assert_eq!(row["outcome"], if closed { "unknown" } else { "running" });
                        }
                    }
                    before = page["next_before"].as_i64();
                    if before.is_none() {
                        break;
                    }
                }
                assert_eq!(
                    actual, wanted,
                    "kind={kind:?} failures={failures_only} closed={closed}"
                );
            }
        }
    }
}

#[test]
fn activity_closed_sessions_and_missing_or_duplicate_completion_are_rejected() {
    let fixture = Fixture::new();
    let session = fixture.store.begin_agent_session(&json!({})).unwrap();
    let other = fixture.store.begin_agent_session(&json!({})).unwrap();
    let id = session.start_operation("test", "read", &json!([])).unwrap();
    assert!(other.finish_operation(id, 1, None, None).is_err());
    assert!(session.finish_operation(i64::MAX, 1, None, None).is_err());
    session.close(false).unwrap();
    assert!(session.start_operation("test", "read", &json!([])).is_err());
    // Closing a connection must not discard a real result that finishes afterwards.
    session.finish_operation(id, 2, None, Some(0)).unwrap();
    assert!(session
        .finish_operation(id, 3, Some("NOT_FOUND"), None)
        .is_err());
    let rows = fixture
        .store
        .agent_operations(&session.session_id, None, None, false, 10)
        .unwrap();
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(rows["items"][0]["outcome"], "success");
    assert_eq!(rows["items"][0]["duration_ms"], 2);
    other.close(false).unwrap();
}

#[test]
fn activity_existing_format_one_remains_readable_and_gets_additive_indexes_on_connect() {
    let fixture = Fixture::new();
    let first = fixture.store.begin_agent_session(&json!({})).unwrap();
    let id = first.start_operation("test", "read", &json!([])).unwrap();
    first
        .finish_operation(id, 1, Some("NOT_FOUND"), None)
        .unwrap();
    first.close(false).unwrap();
    drop(first);
    let connection = Connection::open(
        fixture
            .directory
            .join("projects/project-one/agent-activity.sqlite"),
    )
    .unwrap();
    connection
        .execute_batch(
            "DROP INDEX IF EXISTS agent_operations_abnormal;
        DROP INDEX IF EXISTS agent_operations_abnormal_kind;
        DROP INDEX IF EXISTS agent_operations_kind;
        DROP INDEX IF EXISTS agent_sessions_connected;",
        )
        .unwrap();
    let reader = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        reader.agent_sessions(None, 10).unwrap()["items"][0]["failure_count"],
        1
    );
    let session_id: String = connection
        .query_row("SELECT session_id FROM agent_sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        reader
            .agent_operations(&session_id, None, Some("read"), true, 10)
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let next = reader.begin_agent_session(&json!({})).unwrap();
    let count: i64 = connection.query_row("SELECT count(*) FROM sqlite_master WHERE type='index'
        AND name IN ('agent_operations_abnormal','agent_operations_abnormal_kind','agent_operations_kind','agent_sessions_connected')", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 4);
    assert_eq!(
        connection
            .pragma_query_value::<i64, _>(None, "user_version", |r| r.get(0))
            .unwrap(),
        1
    );
    assert_eq!(
        reader.agent_sessions(None, 10).unwrap()["items"][1]["operation_count"],
        1
    );
    next.close(false).unwrap();
}

#[test]
#[ignore = "manual 200k-row activity query profile; no timing assertions"]
fn activity_query_profile() {
    let fixture = Fixture::new();
    let session = fixture.store.begin_agent_session(&json!({})).unwrap();
    session.identify("profile", "1").unwrap();
    let mut connection = Connection::open(
        fixture
            .directory
            .join("projects/project-one/agent-activity.sqlite"),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let tx = connection.transaction().unwrap();
    tx.execute(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<200000)
        INSERT INTO agent_operations(session_id,method,kind,targets,started_at,duration_ms,outcome)
        SELECT ?1,'knowledge_get',CASE WHEN i%10=0 THEN 'write' ELSE 'read' END,'[]',?2,1,
        CASE WHEN i<=100 AND i%10=0 THEN 'failed' ELSE 'success' END FROM n",
        params![session.session_id, now()],
    )
    .unwrap();
    tx.commit().unwrap();
    let insert_ms = started.elapsed().as_secs_f64() * 1000.0;
    session.heartbeat().unwrap();
    let mut measurements = json!({"rows":200000,"insert_ms":insert_ms});
    for case in ["sessions", "latest", "failures", "write", "write_failures"] {
        let mut timings = Vec::new();
        for _ in 0..9 {
            let started = std::time::Instant::now();
            let result = if case == "sessions" {
                fixture.store.agent_sessions(None, 30).unwrap()
            } else {
                fixture
                    .store
                    .agent_operations(
                        &session.session_id,
                        None,
                        case.starts_with("write").then_some("write"),
                        case.contains("failures"),
                        40,
                    )
                    .unwrap()
            };
            if case.contains("failures") {
                assert_eq!(result["items"].as_array().unwrap().len(), 10);
            }
            timings.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        timings.sort_by(f64::total_cmp);
        measurements[case] = json!({"median_ms":timings[4],"samples_ms":timings});
    }
    println!("ACTIVITY_PROFILE={measurements}");
    session.close(false).unwrap();
}
