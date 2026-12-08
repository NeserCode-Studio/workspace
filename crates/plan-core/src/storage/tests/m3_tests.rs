use super::*;
use crate::{
    chunking,
    embedding::{ModelConfig, ModelLocation},
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};

fn config() -> ModelConfig {
    ModelConfig {
        endpoint: "http://127.0.0.1:1/v1/embeddings".into(),
        space: EmbeddingSpace {
            provider: "compatible".into(),
            model: "test-synthetic".into(),
            dimensions: 3,
            preprocessing: "raw-chunk-v1".into(),
            location: ModelLocation::Local,
        },
        api_key_env: None,
        timeout_ms: 100,
    }
}
struct Provider {
    config: ModelConfig,
    calls: AtomicUsize,
    fail: bool,
}
impl Provider {
    fn new() -> Self {
        Self {
            config: config(),
            calls: AtomicUsize::new(0),
            fail: false,
        }
    }
}
impl EmbeddingProvider for Provider {
    fn space(&self) -> &EmbeddingSpace {
        &self.config.space
    }
    fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err(Error::ModelUnavailable("synthetic failure".into()));
        }
        Ok(inputs
            .iter()
            .map(|s| {
                if s.contains("rollback") || s.contains("恢复") {
                    vec![1., 0., 0.]
                } else {
                    vec![0., 1., 0.]
                }
            })
            .collect())
    }
}
fn configure(store: &Store, revision: i64, config: Option<ModelConfig>) -> serde_json::Value {
    store
        .configure_model(&ConfigureModel {
            expected_revision: revision,
            idempotency_key: Uuid::new_v4().to_string(),
            config,
        })
        .unwrap()
}
fn query(text: &str) -> RetrievalRequest {
    RetrievalRequest {
        query: text.into(),
        limit: Some(5),
        ..Default::default()
    }
}

fn check_ranking_evidence(result: &Value) {
    for hit in result["hits"].as_array().unwrap() {
        let parts = hit["ranking_evidence"].as_array().unwrap();
        assert_eq!(parts.len(), hit["sources"].as_array().unwrap().len());
        let mut sum = 0.;
        for part in parts {
            assert!(hit["sources"].as_array().unwrap().contains(&part["source"]));
            let rank = part["rank"].as_u64().unwrap();
            assert!(rank > 0);
            let expected = part["boost"].as_f64().unwrap() + 1. / (60. + rank as f64);
            let contribution = part["contribution"].as_f64().unwrap();
            assert!((contribution - expected).abs() < 1e-14);
            sum += contribution;
            if part["source"] == "lexical" {
                match part["match_kind"].as_str().unwrap() {
                    "strict" => assert!(part.get("coverage_per_mille").is_none()),
                    "bounded_fallback" => {
                        assert!((250..=1000).contains(&part["coverage_per_mille"].as_u64().unwrap()))
                    }
                    other => panic!("unexpected lexical match kind: {other}"),
                }
            } else {
                assert!(part.get("match_kind").is_none());
                assert!(part.get("coverage_per_mille").is_none());
            }
        }
        assert!((sum - hit["score"].as_f64().unwrap()).abs() < 1e-14);
    }
}

#[test]
fn ranking_evidence_preserves_path_ranks_and_only_records_inserted_document_fallback() {
    let f = Fixture::new();
    f.store
        .put_document(&f.request(
            "a",
            "# A\nrollback first\n# B\nrollback second\n# C\nrollback third\n",
        ))
        .unwrap();
    f.store
        .put_document(&f.request("b", "rollback fourth"))
        .unwrap();
    configure(&f.store, 0, Some(config()));
    let provider = Provider::new();
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let result = f
        .store
        .retrieve_with_provider(&query("rollback"), &provider)
        .unwrap();
    check_ranking_evidence(&result);
    let b = result["hits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["document_id"] == "b")
        .unwrap();
    assert_eq!(
        b["ranking_evidence"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["source"] == "vector")
            .unwrap()["rank"],
        4
    );
    assert_eq!(
        result["hits"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|h| h["document_id"] == "a")
            .count(),
        2
    );
    {
        let connection = f.store.connect().unwrap();
        // Simulate an uncovered document without removing the already indexed matches.
        connection
            .execute("DELETE FROM rag_vectors WHERE document_id='b'", [])
            .unwrap();
        connection
            .execute("DELETE FROM rag_fts WHERE document_id='b'", [])
            .unwrap();
        connection
            .execute("DELETE FROM rag_chunks WHERE document_id='b'", [])
            .unwrap();
        connection
            .execute("DELETE FROM rag_coverage WHERE document_id='b'", [])
            .unwrap();
    }
    let uncovered = f
        .store
        .retrieve_with_provider(&query("rollback"), &provider)
        .unwrap();
    check_ranking_evidence(&uncovered);
    for hit in uncovered["hits"].as_array().unwrap() {
        if hit["document_id"] == "b" {
            assert_eq!(hit["sources"], json!(["document_fallback"]));
        } else {
            assert!(!hit["sources"]
                .as_array()
                .unwrap()
                .contains(&json!("document_fallback")));
        }
    }
    assert!(uncovered["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["document_id"] == "b"));
}

#[test]
fn heading_context_generation_preserves_citations_and_invalidates_title_cache() {
    use std::sync::Mutex;
    struct Recording {
        config: ModelConfig,
        inputs: Mutex<Vec<String>>,
    }
    impl EmbeddingProvider for Recording {
        fn space(&self) -> &EmbeddingSpace {
            &self.config.space
        }
        fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
            self.inputs.lock().unwrap().extend_from_slice(inputs);
            Ok(vec![vec![0., 1., 0.]; inputs.len()])
        }
    }
    let f = Fixture::new();
    let mut doc = f.request("doc", "# 根章节\n\n## 重试\n相同正文与幂等键规则。\n");
    doc.title = "写入参考".into();
    f.store.put_document(&doc).unwrap();
    f.store
        .put_document(&f.request("heading", "# 只有标题\n"))
        .unwrap();
    configure(&f.store, 0, Some(config()));
    f.store
        .run_index_with_provider(16, false, &Provider::new())
        .unwrap();
    let old_generation = f.store.index_status().unwrap()["active_generation"].clone();
    let pinned = f
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("幂等键")
        })
        .unwrap()["hits"][0]["citation"]
        .clone();
    let mut v2 = config();
    v2.space.preprocessing = "document-heading-v2".into();
    configure(&f.store, 1, Some(v2.clone()));
    assert_eq!(
        f.store.index_status().unwrap()["active_generation"],
        old_generation
    );
    let provider = Recording {
        config: v2,
        inputs: Mutex::new(vec![]),
    };
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let status = f.store.index_status().unwrap();
    assert_eq!(status["embedding_state"], "ready");
    assert_ne!(status["active_generation"], old_generation);
    assert_eq!(status["chunker"], "markdown-lines-v1");
    {
        let inputs = provider.inputs.lock().unwrap();
        assert_eq!(inputs.len(), 1);
        assert!(inputs[0].contains("Document: 写入参考\nSection: 根章节 > 重试"));
        assert!(inputs[0].ends_with("相同正文与幂等键规则。\n"));
    }
    let current = f
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("幂等键")
        })
        .unwrap();
    assert_eq!(current["hits"][0]["citation"], pinned);
    let original = f
        .store
        .knowledge_chunk("doc", 1, pinned["chunk_id"].as_str().unwrap())
        .unwrap();
    assert!(!original["chunk"]["text"]
        .as_str()
        .unwrap()
        .contains("Document:"));
    doc.expected_revision = 1;
    doc.title = "新的操作语境".into();
    doc.idempotency_key = Uuid::new_v4().to_string();
    f.store.put_document(&doc).unwrap();
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    {
        let inputs = provider.inputs.lock().unwrap();
        assert_eq!(
            inputs.len(),
            2,
            "unchanged body under a new title needs a new embedding"
        );
        assert!(inputs[1].starts_with("Document: 新的操作语境\n"));
    }
    assert_eq!(
        f.store
            .knowledge_chunk("doc", 1, pinned["chunk_id"].as_str().unwrap())
            .unwrap()["citation"],
        pinned
    );
    assert!(f.store.audit().unwrap().corrupt.is_empty());
}

#[test]
fn raw_vector_similarity_is_diagnostic_and_absent_for_lexical_or_failed_models() {
    let f = Fixture::new();
    for (id, body) in [
        ("aligned", "rollback 恢复快照并校验"),
        ("orthogonal", "独立的界面布局说明"),
    ] {
        f.store.put_document(&f.request(id, body)).unwrap();
    }
    configure(&f.store, 0, Some(config()));
    let provider = Provider::new();
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let result = f
        .store
        .retrieve_with_provider(&query("rollback"), &provider)
        .unwrap();
    let hits = result["hits"].as_array().unwrap();
    check_ranking_evidence(&result);
    assert_eq!(
        hits.iter().find(|h| h["document_id"] == "aligned").unwrap()["ranking_evidence"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        hits.iter()
            .find(|h| h["document_id"] == "orthogonal")
            .unwrap()["ranking_evidence"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        hits.iter().find(|h| h["document_id"] == "aligned").unwrap()["vector_similarity"],
        1.0
    );
    assert_eq!(
        hits.iter()
            .find(|h| h["document_id"] == "orthogonal")
            .unwrap()["vector_similarity"],
        0.0
    );
    assert!(hits.iter().all(|h| h["score"].as_f64().unwrap() < 0.1));
    let lexical = f
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("rollback")
        })
        .unwrap();
    assert!(lexical["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h.get("vector_similarity").is_none()));
    check_ranking_evidence(&lexical);
    assert!(lexical["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["ranking_evidence"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["source"] != "vector")));
    let broken = Provider {
        fail: true,
        ..Provider::new()
    };
    let fallback = f
        .store
        .retrieve_with_provider(&query("rollback"), &broken)
        .unwrap();
    assert_eq!(fallback["mode"], "lexical_only");
    check_ranking_evidence(&fallback);
    assert!(fallback["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["ranking_evidence"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["source"] != "vector")));
    assert!(fallback["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h.get("vector_similarity").is_none()));
}

fn purpose_change(id: &str, purpose: &str) -> SetRetrievalPurpose {
    SetRetrievalPurpose {
        document_id: id.into(),
        expected_document_revision: 1,
        expected_revision: 0,
        purpose: purpose.into(),
        idempotency_key: Uuid::new_v4().to_string(),
    }
}

#[test]
fn purpose_scopes_filter_lexical_vectors_titles_and_keep_explicit_ids() {
    let f = Fixture::new();
    for id in ["unknown", "knowledge", "execution", "evaluation"] {
        let mut doc = f.request(id, "# 恢复规则\nrollback 校验快照以后恢复正文。");
        doc.title = format!("标题{id}");
        f.store.put_document(&doc).unwrap();
    }
    for (id, purpose) in [
        ("knowledge", "knowledge"),
        ("execution", "execution_record"),
        ("evaluation", "evaluation"),
    ] {
        f.store
            .set_retrieval_purpose(&purpose_change(id, purpose))
            .unwrap();
    }
    configure(&f.store, 0, Some(config()));
    let provider = Provider::new();
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    for lexical_only in [true, false] {
        for (scope, expected) in [
            (RetrievalScope::Knowledge, vec!["knowledge", "unknown"]),
            (
                RetrievalScope::Execution,
                vec!["execution", "knowledge", "unknown"],
            ),
            (RetrievalScope::Evaluation, vec!["evaluation"]),
            (
                RetrievalScope::All,
                vec!["evaluation", "execution", "knowledge", "unknown"],
            ),
        ] {
            let request = RetrievalRequest {
                lexical_only,
                retrieval_scope: scope,
                ..query(if lexical_only { "恢复" } else { "rollback" })
            };
            let result = f.store.retrieve_with_provider(&request, &provider).unwrap();
            let mut ids: Vec<_> = result["hits"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| h["document_id"].as_str().unwrap())
                .collect();
            ids.sort();
            ids.dedup();
            assert_eq!(
                ids, expected,
                "scope {scope:?}, lexical {lexical_only}: {result}"
            );
            assert_eq!(
                result["retrieval_scope"],
                serde_json::to_value(scope).unwrap()
            );
        }
    }
    let exact = f
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("evaluation")
        })
        .unwrap();
    assert_eq!(exact["hits"][0]["document_id"], "evaluation");
    assert!(f
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("标题evaluation")
        })
        .unwrap()["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|hit| hit["document_id"] != "evaluation"));
    assert!(f
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("恢复")
        })
        .unwrap()["warnings"]
        .to_string()
        .contains("UNCLASSIFIED_RETRIEVAL_PURPOSE"));
}

#[test]
fn purpose_cas_replay_permissions_and_backup_preserve_body_and_vectors() {
    let f = Fixture::new();
    f.store
        .put_document(&f.request("doc", "rollback 校验快照以后恢复正文。"))
        .unwrap();
    configure(&f.store, 0, Some(config()));
    f.store
        .run_index_with_provider(16, false, &Provider::new())
        .unwrap();
    let before = f.store.index_status().unwrap();
    let document = f.store.get_document("doc", None).unwrap();
    let mut change = purpose_change("doc", "evaluation");
    let first = f.store.set_retrieval_purpose(&change).unwrap();
    assert_eq!(f.store.set_retrieval_purpose(&change).unwrap(), first);
    change.purpose = "knowledge".into();
    assert!(matches!(
        f.store.set_retrieval_purpose(&change),
        Err(Error::IdempotencyConflict)
    ));
    change.idempotency_key = Uuid::new_v4().to_string();
    assert!(matches!(
        f.store.set_retrieval_purpose(&change),
        Err(Error::RevisionConflict { .. })
    ));
    change.expected_revision = 1;
    change.expected_document_revision = 2;
    assert!(matches!(
        f.store.set_retrieval_purpose(&change),
        Err(Error::RevisionConflict { .. })
    ));
    for access in [Access::ReadOnly, Access::DraftWrite] {
        let restricted = Store::open(&f.directory, "project-one", access).unwrap();
        assert!(restricted
            .set_retrieval_purpose(&purpose_change("doc", "knowledge"))
            .is_err());
    }
    assert_eq!(
        f.store
            .get_document("doc", None)
            .unwrap()
            .citation
            .content_hash,
        document.citation.content_hash
    );
    assert_eq!(f.store.get_document("doc", None).unwrap().revision, 1);
    let mut after = f.store.index_status().unwrap();
    after["project_sequence"] = before["project_sequence"].clone();
    assert_eq!(after, before);
    assert!(f.store.audit().unwrap().corrupt.is_empty());
    let snapshot = f.directory.join("snapshot");
    f.store.backup(&snapshot).unwrap();
    let restored = Store::open(&snapshot, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        restored.retrieval_purpose("doc").unwrap()["purpose"],
        "evaluation"
    );
    assert!(restored.audit().unwrap().corrupt.is_empty());
    f.store
        .connect()
        .unwrap()
        .execute(
            "UPDATE retrieval_purposes SET purpose='knowledge' WHERE document_id='doc'",
            [],
        )
        .unwrap();
    assert!(f
        .store
        .audit()
        .unwrap()
        .corrupt
        .contains(&"retrieval_purpose:doc".to_string()));
}

#[test]
fn purpose_migration_and_mandatory_context_keep_unknown_and_constraints_visible() {
    let f = Fixture::new();
    let mut doc = f.request("rule", "必须校验快照再恢复正文。");
    doc.kind = "constraint".into();
    doc.status = "accepted".into();
    f.store.put_document(&doc).unwrap();
    assert!(matches!(
        f.store
            .set_retrieval_purpose(&purpose_change("rule", "evaluation")),
        Err(Error::ReviewRequired)
    ));
    let context = f
        .store
        .agent_context(&AgentContextRequest {
            query: Some("恢复".into()),
            lexical_only: true,
            retrieval_scope: RetrievalScope::Evaluation,
            ..Default::default()
        })
        .unwrap();
    assert!(
        context["mandatory"].to_string().contains("rule"),
        "{context}"
    );
    f.store
        .connect()
        .unwrap()
        .execute_batch(&format!(
            "{} DROP TABLE retrieval_purposes; PRAGMA user_version=7;",
            drop_governance_sql()
        ))
        .unwrap();
    let read = Store::open(&f.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(read.retrieval_purpose("rule").unwrap()["available"], false);
    assert!(!read
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("恢复")
        })
        .unwrap()["hits"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(matches!(
        read.retrieve(&RetrievalRequest {
            lexical_only: true,
            retrieval_scope: RetrievalScope::Evaluation,
            ..query("恢复")
        }),
        Err(Error::MigrationRequired)
    ));
    drop(read);
    let migrated = Store::open(&f.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(migrated.bootstrap().unwrap()["schema_version"], 9);
    assert_eq!(
        migrated.get_document("rule", Some(1)).unwrap().body,
        doc.body
    );
    assert_eq!(
        migrated.retrieval_purpose("rule").unwrap()["purpose"],
        "unclassified"
    );
}

#[test]
fn purpose_filter_precedes_fts_quota_and_relation_expansion() {
    let f = Fixture::new();
    for n in 0..205 {
        let id = format!("evaluation-{n:03}");
        f.store
            .put_document(&f.request(&id, "恢复规则 恢复规则 恢复规则"))
            .unwrap();
        f.store
            .set_retrieval_purpose(&purpose_change(&id, "evaluation"))
            .unwrap();
    }
    f.store
        .put_document(&f.request("valid", "恢复规则以及备份校验后再操作的详细说明。"))
        .unwrap();
    f.store
        .put_relation(&PutRelation {
            relation_id: "link".into(),
            expected_revision: 0,
            source_id: "valid".into(),
            target_id: "evaluation-000".into(),
            kind: "relates_to".into(),
            active: true,
            idempotency_key: Uuid::new_v4().to_string(),
        })
        .unwrap();
    let request = RetrievalRequest {
        lexical_only: true,
        expand_relations: true,
        limit: Some(1),
        ..query("恢复规则")
    };
    let result = f.store.retrieve(&request).unwrap();
    assert_eq!(result["hits"][0]["document_id"], "valid");
    assert!(result["related"].as_array().unwrap().is_empty());
    let all = f
        .store
        .retrieve(&RetrievalRequest {
            retrieval_scope: RetrievalScope::All,
            query: "valid".into(),
            ..request
        })
        .unwrap();
    assert_eq!(all["related"][0]["document_id"], "evaluation-000");
}

#[test]
fn empty_headings_do_not_consume_answer_slots_or_change_pinned_chunks() {
    let fixture = Fixture::new();
    let body = "# 恢复\n\n## 恢复步骤\n先校验正文哈希，再恢复备份。\n\n## 恢复记录\n";
    fixture
        .store
        .put_document(&fixture.request("restore", body))
        .unwrap();
    let pinned = chunking::split(body)[0].clone();
    assert!(!chunking::has_body(&pinned.text));
    let request = RetrievalRequest {
        lexical_only: true,
        limit: Some(1),
        ..query("恢复")
    };
    let result = fixture.store.retrieve(&request).unwrap();
    assert!(result["hits"][0]["excerpt"]
        .as_str()
        .unwrap()
        .contains("校验正文"));
    assert!(
        result["diagnostics"]["filtered_empty_candidates"]
            .as_u64()
            .unwrap()
            > 0
    );
    let old = fixture
        .store
        .knowledge_chunk("restore", 1, &pinned.chunk_id)
        .unwrap();
    assert_eq!(old["chunk"]["text"], pinned.text);
    let mut update = fixture.request("restore", "# 新标题\n当前正文");
    update.expected_revision = 1;
    fixture.store.put_document(&update).unwrap();
    assert_eq!(
        fixture
            .store
            .knowledge_chunk("restore", 1, &pinned.chunk_id)
            .unwrap()["chunk"]["text"],
        pinned.text
    );
    for text in [
        "短规则",
        "- 禁止覆盖",
        "|甲|乙|\n|--|--|",
        "```md\n# 代码里的标题\n```",
        "    # 缩进代码",
        "    ====",
        "```md\n~~~\n```",
        "标题\r\n===\r\n\r\n正文\r\n",
        "标题\n---\n# 次级标题\n\n- 有效规则\n",
        "```md\n\n# 代码正文\n```",
        "# 标题\n```\n```\n末行规则",
    ] {
        assert!(chunking::has_body(text), "{text}");
    }
    for text in [
        "# 标题",
        "标题\n====",
        "标题\n---",
        "\n",
        "```\n```",
        "标题\r\n===\r\n\r\n# 次级标题\r\n",
        "# 标题\n\n```\n\n```\n尾部标题\n---\n",
    ] {
        assert!(!chunking::has_body(text), "{text}");
    }
}

#[test]
fn bounded_fallback_recalls_rules_and_preserves_symbols_and_active_revisions() {
    let fixture = Fixture::new();
    for (id, body) in [
        (
            "retry",
            "# 重试\nchanges_apply 超时响应丢失时，使用原幂等 key 和完全相同载荷重试。",
        ),
        ("unrelated", "# 刷新\n超时以后重新连接。"),
        ("archived", "# 重试\nchanges_apply 超时载荷幂等重试。"),
        ("title-only", "# 独有标题\n"),
    ] {
        let mut change = fixture.request(id, body);
        if id == "archived" {
            change.status = "archived".into();
        }
        fixture.store.put_document(&change).unwrap();
    }
    let request = RetrievalRequest {
        lexical_only: true,
        ..query("changes_apply 超时了如何防止重复写入？")
    };
    let result = fixture.store.retrieve(&request).unwrap();
    assert_eq!(result["hits"][0]["document_id"], "retry");
    assert_eq!(result["diagnostics"]["fallback_used"], true);
    check_ranking_evidence(&result);
    assert_eq!(
        result["hits"][0]["ranking_evidence"][0]["match_kind"],
        "bounded_fallback"
    );
    assert!(result["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["document_id"] == "retry"));
    for absent in [
        "unknown_symbol 如何超时重试？",
        "TASK-ABSENT-93F8",
        "量子菠萝传送门怎么烹饪？",
    ] {
        assert!(fixture
            .store
            .retrieve(&RetrievalRequest {
                lexical_only: true,
                ..query(absent)
            })
            .unwrap()["hits"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    let exact = fixture
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("retry")
        })
        .unwrap();
    assert!(exact["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["document_id"] == "retry"));
    assert!(exact["hits"][0]["sources"]
        .as_array()
        .unwrap()
        .contains(&json!("exact")));
    check_ranking_evidence(&exact);
    assert_eq!(exact["hits"][0]["ranking_evidence"][0]["source"], "exact");
    assert_eq!(exact["hits"][0]["ranking_evidence"][0]["boost"], 1.);
    let locator = fixture
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            ..query("title-only")
        })
        .unwrap();
    assert_eq!(locator["hits"][0]["document_id"], "title-only");
    assert!(locator["warnings"]
        .to_string()
        .contains("DOCUMENT_WITHOUT_BODY"));
    let strict = fixture
        .store
        .retrieve(&RetrievalRequest {
            lexical_only: true,
            limit: Some(1),
            ..query("幂等")
        })
        .unwrap();
    assert_eq!(strict["diagnostics"]["fallback_used"], false);
    check_ranking_evidence(&strict);
    assert_eq!(
        strict["hits"][0]["ranking_evidence"][0]["match_kind"],
        "strict"
    );
    let before = fixture.store.bootstrap().unwrap()["project_sequence"].clone();
    fixture.store.retrieve(&request).unwrap();
    assert_eq!(
        fixture.store.bootstrap().unwrap()["project_sequence"],
        before
    );
}

#[test]
fn vector_candidates_respect_body_quality_and_missing_symbol_even_during_model_failure() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("a", "# 空标题\n\n## 恢复\n恢复规则"))
        .unwrap();
    fixture
        .store
        .put_document(&fixture.request("b", "# 空标题\n"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    let provider = Provider::new();
    fixture
        .store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let result = fixture
        .store
        .retrieve_with_provider(&query("rollback"), &provider)
        .unwrap();
    assert!(!result["hits"].as_array().unwrap().is_empty());
    for h in result["hits"].as_array().unwrap() {
        assert!(chunking::has_body(h["excerpt"].as_str().unwrap()));
    }
    assert!(fixture
        .store
        .retrieve_with_provider(&query("unknown_symbol"), &provider)
        .unwrap()["hits"]
        .as_array()
        .unwrap()
        .is_empty());
    let broken = Provider {
        fail: true,
        ..Provider::new()
    };
    let fallback = fixture
        .store
        .retrieve_with_provider(&query("正文恢复应该如何操作？"), &broken)
        .unwrap();
    assert_eq!(fallback["mode"], "lexical_only");
    assert_eq!(fallback["hits"][0]["document_id"], "a");
}

#[test]
fn chunk_ranges_preserve_fences_tables_unicode_and_historical_citations() {
    let body="# 主标题\r\n\n## 恢复\n正文\n\n```md\n# 代码标题\n```\n\n|甲|乙|\n|--|--|\n|一|二|\n\n下一节\n======\n内容\n";
    let chunks = chunking::split(body);
    assert_eq!(
        chunks.iter().map(|c| c.text.as_str()).collect::<String>(),
        body
    );
    assert!(!chunks
        .iter()
        .any(|c| c.heading_path.iter().any(|h| h == "代码标题")));
    assert!(chunks
        .iter()
        .any(|c| c.text.contains("```md\n# 代码标题\n```")));
    assert!(chunks.iter().any(|c| c.heading_path == ["下一节"]));
    let long = "中文🙂".repeat(3000);
    let split = chunking::split(&long);
    assert_eq!(
        split.iter().map(|c| c.text.as_str()).collect::<String>(),
        long
    );
    assert!(split.iter().all(|c| c.text.len() <= 12000 && c.continued));
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", body))
        .unwrap();
    let read = fixture
        .store
        .knowledge_chunk("doc", 1, &chunks[1].chunk_id)
        .unwrap();
    assert_eq!(read["chunk"]["text"], chunks[1].text);
    let mut changed = fixture.request("doc", "new");
    changed.expected_revision = 1;
    fixture.store.put_document(&changed).unwrap();
    assert_eq!(
        fixture
            .store
            .knowledge_chunk("doc", 1, &chunks[1].chunk_id)
            .unwrap()["is_current"],
        false
    );
}

#[test]
fn configuration_cas_policy_idempotency_and_agent_cannot_choose_endpoints() {
    let fixture = Fixture::new();
    let request = ConfigureModel {
        expected_revision: 0,
        idempotency_key: "config".into(),
        config: Some(config()),
    };
    let first = fixture.store.configure_model(&request).unwrap();
    assert_eq!(first, fixture.store.configure_model(&request).unwrap());
    let stale = ConfigureModel {
        idempotency_key: "stale".into(),
        ..request.clone()
    };
    assert!(matches!(
        fixture.store.configure_model(&stale),
        Err(Error::RevisionConflict { .. })
    ));
    let writer = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    assert!(matches!(
        writer.configure_model(&stale),
        Err(Error::ReviewRequired)
    ));
    let mut cloud = config();
    cloud.space.location = ModelLocation::Cloud;
    cloud.endpoint = "https://example.invalid/embeddings".into();
    assert!(matches!(
        fixture.store.configure_model(&ConfigureModel {
            expected_revision: 1,
            idempotency_key: "cloud".into(),
            config: Some(cloud)
        }),
        Err(Error::ModelPolicyDenied)
    ));
    let mut remote = config();
    remote.endpoint = "http://192.168.1.10/embeddings".into();
    assert!(remote.validate(false).is_err());
    remote.endpoint = "http://127.0.0.1/v1/embeddings?api_key=secret".into();
    assert!(remote.validate(false).is_err());
    configure(&fixture.store, 1, None);
    assert_eq!(
        fixture.store.index_status().unwrap()["embedding_state"],
        "not_configured"
    );
}

#[test]
fn fresh_and_revised_indexes_keep_results_after_repeated_rebuilds() {
    let fixture = Fixture::new();
    for (id, body) in [
        ("fresh", "# 恢复\n共同正文 freshonly"),
        ("revised", "# 恢复\n共同正文 oldonly"),
        ("inactive", "# 恢复\n共同正文 hiddenonly"),
        ("empty", ""),
    ] {
        let mut request = fixture.request(id, body);
        if id == "inactive" {
            request.status = "archived".into();
        }
        fixture.store.put_document(&request).unwrap();
        fixture.store.put_document(&request).unwrap();
    }
    let mut revised = fixture.request("revised", "# 恢复\n共同正文 newonly");
    revised.expected_revision = 1;
    fixture.store.put_document(&revised).unwrap();
    assert!(fixture
        .store
        .search("oldonly", 8, false)
        .unwrap()
        .is_empty());
    assert!(fixture.store.retrieve(&query("oldonly")).unwrap()["hits"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        fixture.store.get_document("revised", Some(1)).unwrap().body,
        "# 恢复\n共同正文 oldonly"
    );
    let requests: Vec<_> = ["恢复", "freshonly", "newonly", "hiddenonly", "empty"]
        .into_iter()
        .flat_map(|text| {
            [false, true].map(|include_inactive| RetrievalRequest {
                query: text.into(),
                include_inactive,
                lexical_only: true,
                limit: Some(8),
                ..Default::default()
            })
        })
        .collect();
    let before: Vec<_> = requests
        .iter()
        .map(|request| fixture.store.retrieve(request).unwrap())
        .collect();
    assert!(before[6]["hits"].as_array().unwrap().is_empty());
    assert_eq!(before[7]["hits"][0]["document_id"], "inactive");
    for _ in 0..2 {
        fixture.store.rebuild_retrieval_index().unwrap();
        for (request, expected) in requests.iter().zip(&before) {
            assert_eq!(&fixture.store.retrieve(request).unwrap(), expected);
        }
        let audit = fixture.store.audit().unwrap();
        assert!(audit.database_ok && audit.corrupt.is_empty() && audit.missing.is_empty());
    }
}

#[test]
fn hybrid_retrieves_synonyms_filters_revisions_and_falls_back_on_provider_failure() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("restore", "# 恢复\n备份恢复流程"))
        .unwrap();
    fixture
        .store
        .put_document(&fixture.request("design", "# 配色\n颜色设计"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    let provider = Provider::new();
    assert_eq!(
        fixture
            .store
            .run_index_with_provider(16, false, &provider)
            .unwrap()["outcomes"]["done"],
        2
    );
    let result = fixture
        .store
        .retrieve_with_provider(&query("rollback"), &provider)
        .unwrap();
    assert_eq!(result["mode"], "hybrid");
    assert_eq!(result["hits"][0]["document_id"], "restore");
    assert_eq!(result["index"]["embedding_state"], "ready");
    let mut changed = fixture.request("restore", "# 新流程\n不同文字");
    changed.expected_revision = 1;
    fixture.store.put_document(&changed).unwrap();
    let result = fixture
        .store
        .retrieve_with_provider(&query("rollback"), &provider)
        .unwrap();
    assert_eq!(result["index"]["embedding_state"], "lagging");
    assert!(!result["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["document_id"] == "restore" && h["revision"] == 1));
    let broken = Provider {
        fail: true,
        ..Provider::new()
    };
    let result = fixture
        .store
        .retrieve_with_provider(&query("新流程"), &broken)
        .unwrap();
    assert_eq!(result["mode"], "lexical_only");
    assert_eq!(result["hits"][0]["revision"], 2);
    assert!(result["warnings"].to_string().contains("MODEL_UNAVAILABLE"));
    let mut archive = changed;
    archive.expected_revision = 2;
    archive.status = "archived".into();
    archive.idempotency_key = "archive".into();
    fixture.store.put_document(&archive).unwrap();
    assert!(fixture
        .store
        .retrieve_with_provider(&query("新流程"), &broken)
        .unwrap()["hits"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn vector_scan_limit_preserves_current_revision_and_generation_filters() {
    let f = Fixture::new();
    f.store
        .put_document(&f.request("bulk", "# 内容\n恢复旧版本"))
        .unwrap();
    configure(&f.store, 0, Some(config()));
    let provider = Provider::new();
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let mut revised = f.request("bulk", "# 内容\n恢复当前版本");
    revised.expected_revision = 1;
    f.store.put_document(&revised).unwrap();
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let mut next = config();
    next.space.model = "scan-boundary".into();
    configure(&f.store, 1, Some(next.clone()));
    let provider = Provider {
        config: next,
        ..Provider::new()
    };
    f.store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    {
        let c = f.store.connect().unwrap();
        let (generation, bytes): (String, Vec<u8>) = c.query_row(
            "SELECT v.generation_id,v.embedding FROM rag_vectors v JOIN rag_settings s ON s.active_generation=v.generation_id WHERE v.document_id='bulk' AND v.revision=2 LIMIT 1",
            [], |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert!(
            c.query_row(
                "SELECT count(DISTINCT revision) FROM rag_chunks WHERE document_id='bulk'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap()
                > 1
        );
        assert!(
            c.query_row(
                "SELECT count(DISTINCT generation_id) FROM rag_vectors",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap()
                > 1
        );
        // Heading-only chunks consume the scan budget but cannot become answer hits.
        let mut chunk = chunking::split("# Empty").remove(0);
        chunk.text = "# Empty".into();
        let payload = serde_json::to_string(&chunk).unwrap();
        c.execute("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<50001) INSERT INTO rag_chunks(document_id,revision,chunk_id,section_id,payload,text_hash) SELECT 'bulk',2,printf('boundary-%05d',x),'empty',?1,'fixture' FROM n", [&payload]).unwrap();
        c.execute("INSERT INTO rag_vectors(generation_id,document_id,revision,chunk_id,embedding) SELECT ?1,document_id,revision,chunk_id,?2 FROM rag_chunks WHERE document_id='bulk' AND revision=2 AND chunk_id LIKE 'boundary-%'", params![generation, bytes]).unwrap();
        // The first row beyond the budget must never reach payload decoding.
        c.execute("UPDATE rag_chunks SET payload='invalid-json' WHERE document_id='bulk' AND revision=2 AND chunk_id='boundary-50001'", []).unwrap();
    }
    let result = f
        .store
        .retrieve_with_provider(&query("恢复"), &provider)
        .unwrap();
    assert_eq!(result["diagnostics"]["vector_scanned"], 50000);
    assert_eq!(result["diagnostics"]["vector_scan_limited"], true);
    assert!(result["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap().starts_with("VECTOR_SCAN_LIMIT:")));
    assert!(result["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["revision"] == 2));
}

#[test]
fn generation_switch_waits_for_coverage_cache_reuse_and_failed_jobs_retry() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", "# 内容\n恢复"))
        .unwrap();
    let first = configure(&fixture.store, 0, Some(config()));
    let provider = Provider::new();
    fixture
        .store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    let mut next = config();
    next.space.model = "different".into();
    configure(&fixture.store, 1, Some(next.clone()));
    assert_eq!(
        fixture.store.index_status().unwrap()["active_generation"],
        first["generation_id"]
    );
    let broken = Provider {
        config: next.clone(),
        fail: true,
        ..Provider::new()
    };
    assert_eq!(
        fixture
            .store
            .run_index_with_provider(16, false, &broken)
            .unwrap()["outcomes"]["failed"],
        1
    );
    assert!(fixture
        .store
        .run_index_with_provider(16, false, &broken)
        .unwrap()["outcomes"]
        .as_object()
        .unwrap()
        .is_empty());
    let good = Provider {
        config: next,
        ..Provider::new()
    };
    fixture
        .store
        .run_index_with_provider(16, true, &good)
        .unwrap();
    assert_ne!(
        fixture.store.index_status().unwrap()["active_generation"],
        first["generation_id"]
    );
    configure(&fixture.store, 2, Some(config()));
    let calls = provider.calls.load(Ordering::SeqCst);
    fixture
        .store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    assert_eq!(calls, provider.calls.load(Ordering::SeqCst));
    assert_eq!(
        fixture.store.index_status().unwrap()["embedding_state"],
        "ready"
    );
}

#[test]
fn index_failures_persist_safe_diagnostics_and_clear_after_retry() {
    struct Broken(EmbeddingSpace, &'static str);
    impl EmbeddingProvider for Broken {
        fn space(&self) -> &EmbeddingSpace {
            &self.0
        }
        fn embed(&self, _: &[String]) -> Result<Vec<Vec<f32>>> {
            Err(Error::ModelUnavailable(self.1.into()))
        }
    }
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", "# 索引\n失败原因"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    let result = fixture
        .store
        .run_index_with_provider(
            1,
            false,
            &Broken(config().space, "invalid embeddings response"),
        )
        .unwrap();
    assert_eq!(
        result["status"]["failures"][0],
        json!({"document_id":"doc","revision":1,"code":"EMBEDDING_RESPONSE_FORMAT"})
    );
    assert_eq!(
        fixture.store.index_status().unwrap()["failures"],
        result["status"]["failures"]
    );
    for (message, code) in [
        ("PRIVATE_PROMPT_OR_KEY", "MODEL_UNAVAILABLE"),
        ("HTTP status 404", "MODEL_HTTP_NOT_FOUND"),
        (
            "invalid response dimensions or vector",
            "EMBEDDING_VECTOR_INVALID",
        ),
    ] {
        let failed = fixture
            .store
            .run_index_with_provider(1, true, &Broken(config().space, message))
            .unwrap();
        assert_eq!(failed["status"]["failures"][0]["code"], code);
        assert!(!failed.to_string().contains("PRIVATE_PROMPT_OR_KEY"));
    }
    let recovered = fixture
        .store
        .run_index_with_provider(1, true, &Provider::new())
        .unwrap();
    assert_eq!(recovered["status"]["failures"], json!([]));
    assert_eq!(recovered["status"]["embedding_state"], "ready");
}

#[test]
fn blank_documents_keep_lexical_citations_without_blocking_vector_activation() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("empty", ""))
        .unwrap();
    fixture
        .store
        .put_document(&fixture.request("whitespace", " \n\t"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    let provider = Provider {
        fail: true,
        ..Provider::new()
    };
    let result = fixture
        .store
        .run_index_with_provider(16, false, &provider)
        .unwrap();
    assert_eq!(result["outcomes"]["done"], 2);
    assert_eq!(result["status"]["embedding_state"], "ready");
    assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    let mut request = query("empty");
    request.lexical_only = true;
    let hit = fixture.store.retrieve(&request).unwrap()["hits"][0].clone();
    assert_eq!(hit["document_id"], "empty");
    assert_eq!(
        fixture
            .store
            .knowledge_chunk("empty", 1, hit["citation"]["chunk_id"].as_str().unwrap())
            .unwrap()["chunk"]["text"],
        ""
    );
}

#[test]
fn query_discards_embedding_when_model_is_disabled_during_request() {
    struct Disabling {
        store: Store,
        config: ModelConfig,
    }
    impl EmbeddingProvider for Disabling {
        fn space(&self) -> &EmbeddingSpace {
            &self.config.space
        }
        fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
            configure(&self.store, 1, None);
            Ok(vec![vec![1., 0., 0.]; inputs.len()])
        }
    }
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", "恢复"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    fixture
        .store
        .run_index_with_provider(16, false, &Provider::new())
        .unwrap();
    let result = fixture
        .store
        .retrieve_with_provider(
            &query("恢复"),
            &Disabling {
                store: fixture.store.clone(),
                config: config(),
            },
        )
        .unwrap();
    assert_eq!(result["mode"], "lexical_only");
    assert_eq!(result["hits"][0]["document_id"], "doc");
    assert!(result["warnings"].to_string().contains("INDEX_CHANGED"));
}

#[test]
fn model_work_releases_database_lock_and_discards_late_revision_result() {
    struct Mutating {
        store: Store,
        config: ModelConfig,
    }
    impl EmbeddingProvider for Mutating {
        fn space(&self) -> &EmbeddingSpace {
            &self.config.space
        }
        fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
            self.store.put_document(&PutDocument {
                document_id: "doc".into(),
                expected_revision: 1,
                title: "new".into(),
                kind: "design".into(),
                status: "draft".into(),
                body: "new".into(),
                source: None,
                idempotency_key: "during-embed".into(),
            })?;
            Ok(vec![vec![1., 0., 0.]; inputs.len()])
        }
    }
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", "old"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    let provider = Mutating {
        store: fixture.store.clone(),
        config: config(),
    };
    let result = fixture
        .store
        .run_index_with_provider(1, false, &provider)
        .unwrap();
    assert_eq!(result["outcomes"]["discarded"], 1);
    let count: i64 = fixture
        .store
        .connect()
        .unwrap()
        .query_row("SELECT count(*) FROM rag_vectors", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(fixture.store.get_document("doc", None).unwrap().revision, 2);
}

#[test]
fn schema_three_readonly_migration_backup_and_atomic_outbox() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", "# 恢复\n备份"))
        .unwrap();
    {
        let c = fixture.store.connect().unwrap();
        c.execute_batch(drop_m3_sql()).unwrap();
        c.pragma_update(None, "user_version", 3).unwrap();
    }
    let read = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(matches!(read.index_status(), Err(Error::MigrationRequired)));
    assert_eq!(read.search("恢复", 5, false).unwrap().len(), 1);
    drop(read);
    let migrated = Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(
        migrated.retrieve(&query("恢复")).unwrap()["hits"][0]["document_id"],
        "doc"
    );
    configure(&migrated, 0, Some(config()));
    migrated
        .run_index_with_provider(16, false, &Provider::new())
        .unwrap();
    let snapshot = fixture.directory.join("snapshot");
    migrated.backup(&snapshot).unwrap();
    let restored = Store::open(&snapshot, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(
        restored
            .retrieve_with_provider(&query("rollback"), &Provider::new())
            .unwrap()["mode"],
        "hybrid"
    );
    let sequence = migrated.bootstrap().unwrap()["project_sequence"].clone();
    let failed = ChangeSet {
        idempotency_key: "failed-batch".into(),
        expected_sequence: None,
        actor: "agent".into(),
        operations: vec![
            AgentChange::Document {
                change: DocumentMutation {
                    document_id: "rolled".into(),
                    expected_revision: 0,
                    title: "rolled".into(),
                    kind: "design".into(),
                    status: "draft".into(),
                    body: "rollback".into(),
                    source: None,
                },
            },
            AgentChange::Document {
                change: DocumentMutation {
                    document_id: "doc".into(),
                    expected_revision: 0,
                    title: "stale".into(),
                    kind: "design".into(),
                    status: "draft".into(),
                    body: "stale".into(),
                    source: None,
                },
            },
        ],
    };
    assert!(migrated.apply_changes(&failed).is_err());
    assert_eq!(migrated.bootstrap().unwrap()["project_sequence"], sequence);
    let count: i64 = migrated
        .connect()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM rag_jobs WHERE document_id='rolled'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn index_lease_prevents_duplicate_claims_and_expiry_discards_old_worker() {
    use std::sync::mpsc;
    struct Waiting {
        config: ModelConfig,
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }
    impl EmbeddingProvider for Waiting {
        fn space(&self) -> &EmbeddingSpace {
            &self.config.space
        }
        fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
            self.entered.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            Ok(vec![vec![1., 0., 0.]; inputs.len()])
        }
    }
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("doc", "恢复"))
        .unwrap();
    configure(&fixture.store, 0, Some(config()));
    let (entered, signal) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let store = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    let handle = thread::spawn(move || {
        store.run_index_with_provider(
            1,
            false,
            &Waiting {
                config: config(),
                entered,
                release: Mutex::new(wait),
            },
        )
    });
    signal.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(fixture
        .store
        .run_index_with_provider(1, false, &Provider::new())
        .unwrap()["outcomes"]
        .as_object()
        .unwrap()
        .is_empty());
    fixture
        .store
        .connect()
        .unwrap()
        .execute(
            "UPDATE rag_jobs SET lease_until=0 WHERE state='running'",
            [],
        )
        .unwrap();
    assert_eq!(
        fixture
            .store
            .run_index_with_provider(1, false, &Provider::new())
            .unwrap()["outcomes"]["done"],
        1
    );
    release.send(()).unwrap();
    assert_eq!(handle.join().unwrap().unwrap()["outcomes"]["discarded"], 1);
    assert_eq!(
        fixture.store.index_status().unwrap()["embedding_state"],
        "ready"
    );
}

#[test]
fn index_audit_rebuild_relation_bound_and_mandatory_context_are_independent_of_models() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("seed", "exact seed"))
        .unwrap();
    let mut mandatory = fixture.request("mandatory", "不可遗漏约束");
    mandatory.kind = "constraint".into();
    mandatory.status = "accepted".into();
    fixture.store.put_document(&mandatory).unwrap();
    for i in 0..13 {
        let id = format!("related-{i}");
        fixture
            .store
            .put_document(&fixture.request(&id, "linked content"))
            .unwrap();
        fixture
            .store
            .put_relation(&PutRelation {
                relation_id: format!("link-{i}"),
                expected_revision: 0,
                source_id: "seed".into(),
                target_id: id,
                kind: "relates_to".into(),
                active: true,
                idempotency_key: Uuid::new_v4().to_string(),
            })
            .unwrap();
    }
    let mut request = query("seed");
    request.expand_relations = true;
    let result = fixture.store.retrieve(&request).unwrap();
    assert_eq!(result["related"].as_array().unwrap().len(), 10);
    configure(&fixture.store, 0, Some(config()));
    fixture
        .store
        .run_index_with_provider(16, false, &Provider::new())
        .unwrap();
    let context = fixture
        .store
        .agent_context(&AgentContextRequest {
            query: Some("seed".into()),
            retrieval_scope: RetrievalScope::Knowledge,
            task_id: None,
            limit: Some(5),
            token_budget: Some(512),
            lexical_only: false,
        })
        .unwrap();
    assert!(context["mandatory"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["document_id"] == "mandatory"));
    assert_eq!(context["needs_expansion"], true);
    fixture
        .store
        .connect()
        .unwrap()
        .execute(
            "UPDATE rag_chunks SET payload='{}' WHERE document_id='seed'",
            [],
        )
        .unwrap();
    assert!(fixture
        .store
        .audit()
        .unwrap()
        .corrupt
        .iter()
        .any(|entry| entry.starts_with("rag-chunk:seed")));
    let rebuilt = fixture.store.rebuild_retrieval_index().unwrap();
    assert_eq!(rebuilt["embedding_state"], "lagging");
    assert!(fixture.store.audit().unwrap().corrupt.is_empty());
    assert_eq!(
        fixture.store.retrieve(&request).unwrap()["hits"][0]["document_id"],
        "seed"
    );
}
