use std::{
    process::Command,
    sync::{Arc, Barrier},
    thread,
};

use super::*;
use crate::embedding::{embed_checked, EmbeddingProvider, ModelLocation};
mod activity_tests;
mod annotation_tests;
mod governance_tests;
mod m1_tests;
mod m2_tests;
mod m3_tests;
mod m4_tests;
mod proposal_tests;

fn drop_governance_sql() -> &'static str {
    "DROP TABLE relation_context; DROP TABLE document_reviews; DROP TABLE operation_intents; DROP TABLE document_protection; DROP TABLE operation_policy;"
}

fn drop_m3_sql() -> &'static str {
    "DROP TABLE relation_context; DROP TABLE document_reviews; DROP TABLE operation_intents; DROP TABLE document_protection; DROP TABLE operation_policy; DROP TABLE retrieval_purposes; DROP TABLE proposal_bodies; DROP TABLE proposals; DROP TABLE annotation_entries; DROP TABLE annotation_threads; DROP TABLE rag_vectors; DROP TABLE rag_cache; DROP TABLE rag_jobs; DROP TABLE rag_fts; DROP TABLE rag_coverage; DROP TABLE rag_chunks; DROP TABLE rag_settings; DROP TABLE rag_generations;"
}

struct Fixture {
    directory: PathBuf,
    store: Store,
}

impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.agent/tmp/plan-core-tests");
        fs::create_dir_all(&root).unwrap();
        let directory = root
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        let store = Store::create(&directory, "project-one", "测试项目", false).unwrap();
        Self { directory, store }
    }

    fn request(&self, id: &str, body: &str) -> PutDocument {
        PutDocument {
            document_id: id.into(),
            expected_revision: 0,
            title: id.into(),
            kind: "design".into(),
            status: "draft".into(),
            body: body.into(),
            source: None,
            idempotency_key: Uuid::new_v4().to_string(),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let connection = std::mem::replace(
            &mut *self.store.connect().unwrap(),
            Connection::open_in_memory().unwrap(),
        );
        drop(connection);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.agent/tmp/plan-core-tests")
            .canonicalize()
            .unwrap();
        if let Ok(path) = self.directory.canonicalize() {
            assert!(path.starts_with(&root) && path != root);
            fs::remove_dir_all(path).unwrap();
        }
    }
}

#[test]
fn restart_history_and_identical_body_reuse() {
    let fixture = Fixture::new();
    let mut request = fixture.request("design", "原始设计：计划持久化");
    let first = fixture.store.put_document(&request).unwrap();
    request.expected_revision = 1;
    request.title = "新版标题".into();
    request.idempotency_key = "second".into();
    let second = fixture.store.put_document(&request).unwrap();
    assert_eq!(first.content_hash, second.content_hash);
    let reopened = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(reopened.get_document("design", None).unwrap().revision, 2);
    assert_eq!(
        reopened.get_document("design", Some(1)).unwrap().title,
        "design"
    );
    assert_eq!(
        reopened.get_document("design", None).unwrap().title,
        "新版标题"
    );
    assert_eq!(reopened.bootstrap().unwrap()["project_sequence"], 2);
    let historical = reopened.get_document("design", Some(1)).unwrap();
    assert!(!historical.is_current);
    assert_eq!(historical.current_revision, 2);
    let report = reopened.audit().unwrap();
    assert!(report.database_ok && report.missing.is_empty() && report.corrupt.is_empty());
    assert_eq!(report.checked_revisions, 2);
}

#[test]
fn retries_are_idempotent_and_payload_reuse_is_rejected() {
    let fixture = Fixture::new();
    let mut request = fixture.request("design", "正文");
    let receipt = fixture.store.put_document(&request).unwrap();
    assert_eq!(fixture.store.put_document(&request).unwrap(), receipt);
    request.body = "不同内容".into();
    assert!(matches!(
        fixture.store.put_document(&request),
        Err(Error::IdempotencyConflict)
    ));
    assert_eq!(
        fixture.store.get_document("design", None).unwrap().revision,
        1
    );
}

#[test]
fn stale_revision_is_rejected() {
    let fixture = Fixture::new();
    let request = fixture.request("design", "最初内容");
    fixture.store.put_document(&request).unwrap();
    let stale = fixture.request("design", "过期会话内容");
    assert!(matches!(
        fixture.store.put_document(&stale),
        Err(Error::RevisionConflict {
            expected: 0,
            current: 1
        })
    ));
    assert!(fixture.store.audit().unwrap().orphan_bodies.is_empty());
}

#[test]
fn independent_connections_serialize_compare_and_swap() {
    for _ in 0..16 {
        let fixture = Fixture::new();
        fixture
            .store
            .put_document(&fixture.request("shared", "初始版本"))
            .unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let workers: Vec<_> = (0..2)
            .map(|index| {
                let barrier = barrier.clone();
                let store =
                    Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
                let mut request = fixture.request("shared", &format!("并发写入 {index}"));
                request.expected_revision = 1;
                thread::spawn(move || {
                    barrier.wait();
                    store.put_document(&request)
                })
            })
            .collect();
        let outcomes: Vec<_> = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect();
        assert_eq!(
            outcomes.iter().filter(|result| result.is_ok()).count(),
            1,
            "unexpected concurrent results: {outcomes:?}"
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| matches!(
                    result,
                    Err(Error::RevisionConflict {
                        expected: 1,
                        current: 2
                    })
                ))
                .count(),
            1,
            "unexpected concurrent results: {outcomes:?}"
        );
    }
}

#[test]
fn read_only_and_review_policy_cannot_be_bypassed() {
    let fixture = Fixture::new();
    let mut accepted = fixture.request("constraint", "不允许自动安装模型");
    accepted.kind = "constraint".into();
    accepted.status = "accepted".into();
    fixture.store.put_document(&accepted).unwrap();
    let readonly = Store::open(&fixture.directory, "project-one", Access::ReadOnly).unwrap();
    assert!(matches!(
        readonly.put_document(&fixture.request("other", "禁止写入")),
        Err(Error::ReadOnly)
    ));
    let draft = Store::open(&fixture.directory, "project-one", Access::DraftWrite).unwrap();
    accepted.expected_revision = 1;
    accepted.status = "draft".into();
    accepted.idempotency_key = "overwrite".into();
    assert!(matches!(
        draft.put_document(&accepted),
        Err(Error::ReviewRequired)
    ));
    let mut decision = fixture.request("decision", "Agent 自行批准");
    decision.status = "accepted".into();
    assert!(matches!(
        draft.put_document(&decision),
        Err(Error::ReviewRequired)
    ));
    assert_eq!(
        fixture
            .store
            .get_document("constraint", None)
            .unwrap()
            .status,
        "accepted"
    );
    assert!(fixture.store.audit().unwrap().orphan_bodies.is_empty());
}

#[test]
fn corrupt_and_missing_bodies_are_never_silently_replaced_by_history() {
    let fixture = Fixture::new();
    let request = fixture.request("design", "旧版正文");
    let original = fixture.store.put_document(&request).unwrap();
    let mut update = fixture.request("design", "新版正文");
    update.expected_revision = 1;
    let current = fixture.store.put_document(&update).unwrap();
    let path = fixture
        .store
        .body_path("design", &current.content_hash)
        .unwrap();
    fs::write(&path, "被篡改").unwrap();
    assert!(matches!(
        fixture.store.get_document("design", None),
        Err(Error::Integrity(_))
    ));
    assert_eq!(fixture.store.audit().unwrap().corrupt, vec!["design"]);
    assert_eq!(
        fixture
            .store
            .get_document("design", Some(original.revision))
            .unwrap()
            .body,
        "旧版正文"
    );
    fs::remove_file(path).unwrap();
    assert!(matches!(
        fixture.store.get_document("design", None),
        Err(Error::Integrity(_))
    ));
    assert_eq!(fixture.store.audit().unwrap().missing, vec!["design"]);
}

#[test]
fn chinese_short_queries_identifiers_and_sql_syntax_are_handled_as_text() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request(
            "storage",
            "计划使用 SQLite；通过 expected_revision 和 transaction_with_behavior 更新。",
        ))
        .unwrap();
    for query in [
        "计划",
        "计",
        "SQLite",
        "expected_revision",
        "behavior",
        "计划 SQLite",
    ] {
        let hits = fixture.store.search(query, 8, false).unwrap();
        assert_eq!(
            hits.first().map(|hit| hit.document_id.as_str()),
            Some("storage"),
            "{query}"
        );
    }
    assert!(fixture
        .store
        .search("\" OR 1=1 --", 8, false)
        .unwrap()
        .is_empty());
    assert!(fixture.store.search("不存在", 8, false).unwrap().is_empty());
    assert!(matches!(
        fixture.store.search("计划", 0, false),
        Err(Error::InvalidInput(_))
    ));
}

#[test]
fn inactive_states_and_old_text_do_not_leak_into_current_search() {
    let fixture = Fixture::new();
    let mut request = fixture.request("old-design", "使用外部向量数据库");
    request.status = "superseded".into();
    fixture.store.put_document(&request).unwrap();
    assert!(fixture.store.search("向量", 8, false).unwrap().is_empty());
    assert_eq!(fixture.store.search("向量", 8, true).unwrap().len(), 1);
    let mut current = fixture.request("current", "旧版采用 Python 服务");
    fixture.store.put_document(&current).unwrap();
    current.body = "新版采用 Rust 核心".into();
    current.expected_revision = 1;
    current.idempotency_key = "update-current".into();
    fixture.store.put_document(&current).unwrap();
    assert!(fixture.store.search("Python", 8, false).unwrap().is_empty());
    assert_eq!(
        fixture.store.search("Rust", 8, false).unwrap()[0]
            .citation
            .revision,
        2
    );
}

#[test]
fn unrelated_mandatory_constraints_and_decisions_are_included() {
    let fixture = Fixture::new();
    for (id, kind, body) in [
        ("safety", "constraint", "禁止启动常驻服务"),
        ("transport", "decision", "采用 stdio 传输"),
    ] {
        let mut request = fixture.request(id, body);
        request.kind = kind.into();
        request.status = "accepted".into();
        fixture.store.put_document(&request).unwrap();
    }
    fixture
        .store
        .put_document(&fixture.request("diagram", "模块架构图绘制"))
        .unwrap();
    let context = fixture.store.context("架构图", 1).unwrap();
    assert_eq!(context.mandatory.len(), 2);
    assert_eq!(context.relevant.len(), 1);
    assert_eq!(context.project_sequence, 3);
    assert!(context
        .mandatory
        .iter()
        .all(|document| document.status == "accepted"));
}

#[test]
fn project_scope_and_identifiers_are_checked() {
    let fixture = Fixture::new();
    let other = Store::create(&fixture.directory, "project-two", "隔离项目", false).unwrap();
    other
        .put_document(&fixture.request("secret", "另一个项目的私密内容"))
        .unwrap();
    assert!(matches!(
        fixture.store.check_scope("project-two"),
        Err(Error::ScopeDenied)
    ));
    assert!(fixture.store.search("私密", 8, false).unwrap().is_empty());
    assert!(matches!(
        fixture.store.get_document("secret", None),
        Err(Error::NotFound)
    ));
    for id in [
        "../escape",
        "C:\\Windows",
        "con.txt",
        "",
        ".",
        "CON",
        "nul",
        "com1",
        "LPT9",
    ] {
        assert!(matches!(
            fixture.store.get_document(id, None),
            Err(Error::InvalidInput(_))
        ));
    }
}

#[test]
fn audit_detects_a_dangling_current_revision() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("design", "正文"))
        .unwrap();
    fixture
        .store
        .connect()
        .unwrap()
        .execute(
            "UPDATE documents SET current_revision=99 WHERE id='design'",
            [],
        )
        .unwrap();
    assert_eq!(fixture.store.audit().unwrap().corrupt, vec!["design"]);
    assert!(matches!(
        fixture.store.get_document("design", None),
        Err(Error::Integrity(_))
    ));
}

#[test]
fn exact_vector_scan_records_a_small_scale_baseline() {
    let fixture = Fixture::new();
    let mut model = space();
    model.dimensions = 64;
    let generation = fixture.store.create_generation(&model).unwrap();
    let vector = |index: usize| -> Vec<f32> {
        (0..64)
            .map(|dimension| (((index + 1) * (dimension + 1)) as f64 * 0.017).sin() as f32)
            .collect()
    };
    let write_start = std::time::Instant::now();
    for index in 0..256 {
        let id = format!("vector-{index:03}");
        fixture
            .store
            .put_document(&fixture.request(&id, "向量规模验证"))
            .unwrap();
        fixture
            .store
            .put_vector(&generation, &model, &id, 1, &vector(index))
            .unwrap();
    }
    let write_ms = write_start.elapsed().as_secs_f64() * 1000.0;
    let mut timings = Vec::new();
    for _ in 0..20 {
        let start = std::time::Instant::now();
        let results = fixture
            .store
            .vector_search(&generation, &model, &vector(73), 5)
            .unwrap();
        assert_eq!(results[0].document_id, "vector-073");
        timings.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    timings.sort_by(f64::total_cmp);
    let report = serde_json::json!({
        "documents": 256, "dimensions": 64, "queries": 20,
        "synthetic_vectors": true, "backend": "SQLite BLOB + Rust exact cosine scan",
        "write_ms": write_ms, "search_median_ms": timings[10], "search_max_ms": timings[19],
        "limitation": "Correctness/scale baseline only; not a real embedding model quality benchmark."
    });
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.agent/reports");
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("m0-vector-baseline.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

#[test]
fn future_format_is_rejected_before_writing() {
    let fixture = Fixture::new();
    let connection = fixture.store.connect().unwrap();
    connection.pragma_update(None, "user_version", 999).unwrap();
    assert!(matches!(
        Store::open(&fixture.directory, "project-one", Access::DraftWrite),
        Err(Error::UnsupportedFormat(999))
    ));
}

#[test]
fn backup_contains_all_referenced_revisions_and_reopens() {
    let fixture = Fixture::new();
    let mut request = fixture.request("design", "第一版");
    fixture.store.put_document(&request).unwrap();
    request.expected_revision = 1;
    request.body = "第二版".into();
    request.idempotency_key = "second".into();
    fixture.store.put_document(&request).unwrap();
    let output = fixture.directory.join("snapshot");
    let manifest = fixture.store.backup(&output).unwrap();
    let restored = Store::open(&output, "project-one", Access::ReadOnly).unwrap();
    assert_eq!(manifest["project_sequence"], 2);
    assert_eq!(
        restored.get_document("design", Some(1)).unwrap().body,
        "第一版"
    );
    assert_eq!(
        restored.get_document("design", None).unwrap().body,
        "第二版"
    );
    assert!(restored.audit().unwrap().database_ok);
    assert!(
        fixture.store.backup(&output).is_err(),
        "existing backups must not be overwritten"
    );
}

fn space() -> EmbeddingSpace {
    EmbeddingSpace {
        provider: "local-test".into(),
        model: "fixture-model-v1".into(),
        dimensions: 3,
        preprocessing: "cjk-v1".into(),
        location: ModelLocation::Local,
    }
}

#[test]
fn vectors_are_isolated_by_model_revision_and_state() {
    let fixture = Fixture::new();
    let model = space();
    let generation = fixture.store.create_generation(&model).unwrap();
    for (id, vector) in [("near", [1.0, 0.0, 0.0]), ("far", [0.0, 1.0, 0.0])] {
        fixture
            .store
            .put_document(&fixture.request(id, "示例正文"))
            .unwrap();
        fixture
            .store
            .put_vector(&generation, &model, id, 1, &vector)
            .unwrap();
    }
    let hits = fixture
        .store
        .vector_search(&generation, &model, &[1.0, 0.0, 0.0], 2)
        .unwrap();
    assert_eq!(hits[0].document_id, "near");
    assert!((hits[0].score - 1.0).abs() < 1e-9);
    let mut mismatch = model.clone();
    mismatch.model = "other-model".into();
    assert!(matches!(
        fixture
            .store
            .vector_search(&generation, &mismatch, &[1.0, 0.0, 0.0], 2),
        Err(Error::ModelMismatch)
    ));
    assert!(fixture
        .store
        .put_vector(&generation, &model, "near", 1, &[1.0, f32::NAN, 0.0])
        .is_err());
    assert!(fixture
        .store
        .vector_search(&generation, &model, &[0.0, 0.0, 0.0], 2)
        .is_err());
    let mut update = fixture.request("near", "新正文，尚未生成向量");
    update.expected_revision = 1;
    fixture.store.put_document(&update).unwrap();
    let hits = fixture
        .store
        .vector_search(&generation, &model, &[1.0, 0.0, 0.0], 2)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].document_id, "far");
    assert!(matches!(
        fixture
            .store
            .put_vector(&generation, &model, "near", 1, &[1.0, 0.0, 0.0]),
        Err(Error::RevisionConflict { .. })
    ));
    let mut archived = fixture.request("far", "归档内容");
    archived.expected_revision = 1;
    archived.status = "archived".into();
    fixture.store.put_document(&archived).unwrap();
    fixture
        .store
        .put_vector(&generation, &model, "far", 2, &[1.0, 0.0, 0.0])
        .unwrap();
    assert!(fixture
        .store
        .vector_search(&generation, &model, &[1.0, 0.0, 0.0], 2)
        .unwrap()
        .is_empty());
}

struct Provider {
    model: EmbeddingSpace,
    vectors: Vec<Vec<f32>>,
}
impl EmbeddingProvider for Provider {
    fn space(&self) -> &EmbeddingSpace {
        &self.model
    }
    fn embed(&self, _inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(self.vectors.clone())
    }
}

#[test]
fn provider_contract_checks_cloud_policy_counts_and_dimensions() {
    let fixture = Fixture::new();
    let mut model = space();
    model.location = ModelLocation::Cloud;
    assert!(matches!(
        fixture.store.create_generation(&model),
        Err(Error::ModelPolicyDenied)
    ));
    let provider = Provider {
        model,
        vectors: vec![vec![1.0, 0.0, 0.0]],
    };
    assert!(matches!(
        embed_checked(&provider, &["正文".into()], false),
        Err(Error::ModelPolicyDenied)
    ));
    assert!(embed_checked(&provider, &["正文".into()], true).is_ok());
    assert!(embed_checked(&provider, &["一".into(), "二".into()], true).is_err());
    let malformed = Provider {
        model: space(),
        vectors: vec![vec![1.0]],
    };
    assert!(embed_checked(&malformed, &["正文".into()], false).is_err());
}

#[test]
fn actual_process_exit_after_publish_preserves_previous_commit() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("crash", "上个已提交版本"))
        .unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "storage::tests::crash_worker", "--ignored"])
        .env("PLAN_CORE_TEST_VAULT", &fixture.directory)
        .env("PLAN_CORE_TEST_POINT", "publish")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(86));
    let reopened = Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
    assert_eq!(
        reopened.get_document("crash", None).unwrap().body,
        "上个已提交版本"
    );
    let report = reopened.audit().unwrap();
    assert!(report.missing.is_empty() && report.corrupt.is_empty());
    assert_eq!(report.orphan_bodies.len(), 1);
}

#[test]
fn actual_process_exit_after_commit_allows_idempotent_retry() {
    let fixture = Fixture::new();
    fixture
        .store
        .put_document(&fixture.request("crash", "上个已提交版本"))
        .unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "storage::tests::crash_worker", "--ignored"])
        .env("PLAN_CORE_TEST_VAULT", &fixture.directory)
        .env("PLAN_CORE_TEST_POINT", "commit")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(87));
    let reopened = Store::open(&fixture.directory, "project-one", Access::LocalReview).unwrap();
    let request = crash_request();
    let receipt = reopened.put_document(&request).unwrap();
    assert_eq!(receipt.revision, 2);
    assert_eq!(reopened.bootstrap().unwrap()["project_sequence"], 2);
    assert_eq!(
        reopened.get_document("crash", None).unwrap().body,
        request.body
    );
}

fn crash_request() -> PutDocument {
    PutDocument {
        document_id: "crash".into(),
        expected_revision: 1,
        title: "故障验证".into(),
        kind: "design".into(),
        status: "draft".into(),
        body: "故障点的新内容".into(),
        source: None,
        idempotency_key: "crash-request".into(),
    }
}

#[test]
#[ignore = "subprocess entry used only by the two crash recovery tests"]
fn crash_worker() {
    let directory = PathBuf::from(std::env::var("PLAN_CORE_TEST_VAULT").unwrap());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.agent/tmp/plan-core-tests")
        .canonicalize()
        .unwrap();
    assert!(directory.canonicalize().unwrap().starts_with(root));
    let mut store = Store::open(&directory, "project-one", Access::LocalReview).unwrap();
    store.failpoint = Some(
        if std::env::var("PLAN_CORE_TEST_POINT").unwrap() == "publish" {
            Failpoint::AfterPublish
        } else {
            Failpoint::AfterCommit
        },
    );
    store.put_document(&crash_request()).unwrap();
    panic!("failpoint was not reached");
}
