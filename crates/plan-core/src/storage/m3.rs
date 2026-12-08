use super::*;
use crate::{
    chunking::{self, Chunk},
    embedding::{embed_checked, CompatibleProvider, EmbeddingProvider, ModelConfig},
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod audit;
mod preprocessing;
mod retrieval;
pub(super) use audit::audit;
pub use retrieval::RetrievalRequest;

fn index_failure_code(error: &Error) -> &'static str {
    if let Error::ModelUnavailable(message) = error {
        match message.as_str() {
            "invalid embeddings response" => "EMBEDDING_RESPONSE_FORMAT",
            "invalid response dimensions or vector" => "EMBEDDING_VECTOR_INVALID",
            "provider count mismatch"
            | "missing response index"
            | "invalid or duplicate response index" => "EMBEDDING_RESPONSE_COUNT",
            "API key environment variable is not set" | "API key is empty" => "MODEL_KEY_MISSING",
            "request failed or timed out" => "MODEL_CONNECTION_FAILED",
            "HTTP status 404" => "MODEL_HTTP_NOT_FOUND",
            "HTTP status 401" | "HTTP status 403" => "MODEL_HTTP_AUTH",
            "HTTP status 400" => "MODEL_HTTP_BAD_REQUEST",
            "response too large" => "MODEL_RESPONSE_TOO_LARGE",
            value if value.starts_with("HTTP status ") => "MODEL_HTTP_ERROR",
            _ => "MODEL_UNAVAILABLE",
        }
    } else {
        "MODEL_UNAVAILABLE"
    }
}

fn require_m3(connection: &Connection) -> Result<()> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version < 4 {
        return Err(Error::MigrationRequired);
    }
    Ok(())
}

pub(super) fn migrate(store: &Store) -> Result<()> {
    let mut connection = store.connect()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if (4..=9).contains(&version) {
        return Ok(());
    }
    if version != 3 {
        return Err(Error::UnsupportedFormat(version));
    }
    tx.execute_batch(include_str!("../migration-v4.sql"))?;
    let mut statement = tx.prepare("SELECT id FROM documents ORDER BY id")?;
    let ids = statement
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(statement);
    for id in ids {
        let document = store.get_on(&tx, &id, None)?;
        index_document_on(
            &tx,
            &document.document_id,
            document.revision,
            &document.title,
            &document.body,
            false,
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn index_document_on(
    connection: &Connection,
    id: &str,
    revision: i64,
    title: &str,
    body: &str,
    replace_existing: bool,
) -> Result<()> {
    if connection.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 4 {
        return Ok(());
    }
    if replace_existing {
        connection.execute("DELETE FROM rag_fts WHERE document_id=?1", [id])?;
    }
    let chunks = chunking::split(body);
    if chunks.len() > 4096 {
        return Err(Error::InvalidInput(
            "document exceeds 4096 structural chunks".into(),
        ));
    }
    for chunk in chunks {
        let text_hash = hash(chunk.text.as_bytes());
        connection.execute("INSERT OR IGNORE INTO rag_chunks(document_id,revision,chunk_id,section_id,payload,text_hash) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id, revision, chunk.chunk_id, chunk.section_id, serde_json::to_string(&chunk)?, text_hash])?;
        let tokens = search::index_text(&format!(
            "{id} {title} {} {}",
            chunk.heading_path.join(" "),
            chunk.text
        ));
        connection.execute(
            "INSERT INTO rag_fts(document_id,revision,chunk_id,tokens) VALUES(?1,?2,?3,?4)",
            params![id, revision, chunk.chunk_id, tokens],
        )?;
    }
    connection.execute("INSERT INTO rag_coverage(document_id,revision,chunker) VALUES(?1,?2,?3) ON CONFLICT(document_id) DO UPDATE SET revision=excluded.revision,chunker=excluded.chunker", params![id,revision,chunking::CHUNKER])?;
    connection.execute("UPDATE rag_jobs SET state='stale',lease_token=NULL,lease_until=NULL WHERE document_id=?1 AND revision<>?2 AND state<>'done'", params![id,revision])?;
    connection.execute("INSERT OR IGNORE INTO rag_jobs(generation_id,document_id,revision,state) SELECT id,?1,?2,'pending' FROM rag_generations WHERE state IN ('active','building')", params![id,revision])?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigureModel {
    pub expected_revision: i64,
    pub idempotency_key: String,
    pub config: Option<ModelConfig>,
}

struct Job {
    generation: String,
    fingerprint: String,
    config: ModelConfig,
    id: String,
    revision: i64,
    token: String,
    chunks: Vec<IndexChunk>,
    allow_cloud: bool,
}

struct IndexChunk {
    chunk: Chunk,
    input: String,
    input_hash: String,
    cached: Option<Vec<f32>>,
}

fn decode(bytes: &[u8], dimensions: usize) -> Result<Vec<f32>> {
    if bytes.len() != dimensions * 4 {
        return Err(Error::Integrity("stored chunk vector dimensions".into()));
    }
    let vector: Vec<_> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().expect("four bytes")))
        .collect();
    validate_vector(&vector, dimensions)
        .map_err(|_| Error::Integrity("stored chunk vector invalid".into()))?;
    Ok(vector)
}
fn encode(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

impl Store {
    pub fn rebuild_retrieval_index(&self) -> Result<Value> {
        self.require_write()?;
        if self.access != Access::LocalReview {
            return Err(Error::ReviewRequired);
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_m3(&tx)?;
        tx.execute_batch("DELETE FROM rag_vectors; DELETE FROM rag_cache; DELETE FROM rag_fts; DELETE FROM rag_coverage; DELETE FROM rag_chunks; UPDATE rag_jobs SET state='pending',lease_token=NULL,lease_until=NULL,error_code=NULL WHERE generation_id IN (SELECT id FROM rag_generations WHERE state IN ('active','building')); UPDATE rag_jobs SET state='stale' WHERE generation_id IN (SELECT id FROM rag_generations WHERE state='retired');")?;
        let mut statement = tx.prepare("SELECT id FROM documents ORDER BY id")?;
        let ids = statement
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(statement);
        for id in ids {
            let document = self.get_on(&tx, &id, None)?;
            index_document_on(
                &tx,
                &id,
                document.revision,
                &document.title,
                &document.body,
                false,
            )?;
        }
        tx.commit()?;
        drop(connection);
        self.index_status()
    }
    pub fn configure_model(&self, request: &ConfigureModel) -> Result<Value> {
        self.require_write()?;
        if self.access != Access::LocalReview {
            return Err(Error::ReviewRequired);
        }
        if request.expected_revision < 0
            || request.idempotency_key.trim().is_empty()
            || request.idempotency_key.len() > 128
        {
            return Err(Error::InvalidInput(
                "invalid model configuration revision/key".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_m3(&tx)?;
        let payload_hash = hash(&serde_json::to_vec(
            &json!({"type":"model_config","request":request}),
        )?);
        let replay: Option<(String, String)> = tx
            .query_row(
                "SELECT payload_hash,receipt FROM events WHERE request_key=?1",
                [&request.idempotency_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((old, receipt)) = replay {
            return if old == payload_hash {
                Ok(serde_json::from_str(&receipt)?)
            } else {
                Err(Error::IdempotencyConflict)
            };
        }
        let revision: i64 = tx.query_row("SELECT revision FROM rag_settings", [], |r| r.get(0))?;
        if revision != request.expected_revision {
            return Err(Error::RevisionConflict {
                expected: request.expected_revision,
                current: revision,
            });
        }
        let allow_cloud: bool =
            tx.query_row("SELECT allow_cloud FROM project", [], |r| r.get(0))?;
        let generation = if let Some(config) = &request.config {
            config.validate(allow_cloud)?;
            let id = Uuid::new_v4().to_string();
            let fingerprint = hash(&serde_json::to_vec(
                &json!({"config":config,"chunker":chunking::CHUNKER}),
            )?);
            tx.execute(
                "UPDATE rag_generations SET state='retired' WHERE state='building'",
                [],
            )?;
            tx.execute("INSERT INTO rag_generations(id,fingerprint,config,state,created_at) VALUES(?1,?2,?3,'building',?4)", params![id,fingerprint,serde_json::to_string(config)?,now()])?;
            tx.execute("INSERT INTO rag_jobs(generation_id,document_id,revision,state) SELECT ?1,id,current_revision,'pending' FROM documents", [&id])?;
            tx.execute(
                "UPDATE rag_settings SET revision=revision+1,desired_generation=?1",
                [&id],
            )?;
            Some(id)
        } else {
            tx.execute("UPDATE rag_generations SET state='retired'", [])?;
            tx.execute("UPDATE rag_settings SET revision=revision+1,desired_generation=NULL,active_generation=NULL", [])?;
            None
        };
        tx.execute("UPDATE rag_jobs SET state='stale',lease_token=NULL,lease_until=NULL WHERE state IN ('pending','running','failed') AND generation_id IN (SELECT id FROM rag_generations WHERE state='retired')", [])?;
        let sequence = m2::sequence(&tx)?
            .checked_add(1)
            .ok_or_else(|| Error::Integrity("sequence overflow".into()))?;
        let receipt = json!({"project_id":self.project_id,"revision":revision+1,"generation_id":generation,"project_sequence":sequence});
        tx.execute("UPDATE project SET sequence=?1", [sequence])?;
        tx.execute("INSERT INTO events(sequence,request_key,payload_hash,receipt,created_at) VALUES(?1,?2,?3,?4,?5)",params![sequence,request.idempotency_key,payload_hash,receipt.to_string(),now()])?;
        self.activate_generation_on(&tx)?;
        tx.commit()?;
        Ok(receipt)
    }

    fn activate_generation_on(&self, connection: &Connection) -> Result<()> {
        let desired: Option<String> =
            connection.query_row("SELECT desired_generation FROM rag_settings", [], |r| {
                r.get(0)
            })?;
        let Some(desired) = desired else {
            return Ok(());
        };
        let missing: i64 = connection.query_row("SELECT count(*) FROM documents d WHERE d.status NOT IN ('archived','superseded','rejected') AND NOT EXISTS (SELECT 1 FROM rag_jobs j WHERE j.generation_id=?1 AND j.document_id=d.id AND j.revision=d.current_revision AND j.state='done')", [&desired], |r|r.get(0))?;
        if missing == 0 {
            connection.execute(
                "UPDATE rag_generations SET state=CASE WHEN id=?1 THEN 'active' ELSE 'retired' END",
                [&desired],
            )?;
            connection.execute("UPDATE rag_settings SET active_generation=?1", [&desired])?;
            connection.execute("UPDATE rag_jobs SET state='stale',lease_token=NULL,lease_until=NULL WHERE state IN ('pending','running','failed') AND generation_id<>?1", [&desired])?;
        }
        Ok(())
    }

    pub(super) fn index_status_on(&self, connection: &Connection) -> Result<Value> {
        require_m3(connection)?;
        let (revision, desired, active): (i64, Option<String>, Option<String>) = connection
            .query_row(
                "SELECT revision,desired_generation,active_generation FROM rag_settings",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
        let mut generations = Vec::new();
        let mut statement = connection.prepare("SELECT id,config,state FROM rag_generations WHERE id=?1 OR id=?2 ORDER BY created_at,id")?;
        for row in statement.query_map(params![desired, active], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (id, config, state) = row?;
            let mut counts = BTreeMap::new();
            let mut jobs = connection.prepare(
                "SELECT state,count(*) FROM rag_jobs WHERE generation_id=?1 GROUP BY state",
            )?;
            for row in
                jobs.query_map([&id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            {
                let (key, value) = row?;
                counts.insert(key, value);
            }
            generations.push(json!({"id":id,"state":state,"config":serde_json::from_str::<Value>(&config)?,"jobs":counts}));
        }
        let uncovered: i64 = connection.query_row("SELECT count(*) FROM documents d LEFT JOIN rag_coverage c ON c.document_id=d.id AND c.revision=d.current_revision WHERE c.document_id IS NULL", [], |r|r.get(0))?;
        let (total,done): (i64,i64) = connection.query_row("SELECT count(*),coalesce(sum(CASE WHEN EXISTS(SELECT 1 FROM rag_jobs j WHERE j.generation_id=?1 AND j.document_id=d.id AND j.revision=d.current_revision AND j.state='done') THEN 1 ELSE 0 END),0) FROM documents d WHERE d.status NOT IN ('archived','superseded','rejected')", [&active], |r|Ok((r.get(0)?,r.get(1)?)))?;
        let mut failure_query = connection.prepare("SELECT j.document_id,j.revision,j.error_code FROM rag_jobs j JOIN documents d ON d.id=j.document_id AND d.current_revision=j.revision WHERE j.state='failed' AND (j.generation_id=?1 OR j.generation_id=?2) AND d.status NOT IN ('archived','superseded','rejected') ORDER BY j.document_id,j.generation_id LIMIT 10")?;
        let failures = failure_query.query_map(params![desired,active], |row| {
            Ok(json!({"document_id":row.get::<_,String>(0)?,"revision":row.get::<_,i64>(1)?,"code":row.get::<_,Option<String>>(2)?.unwrap_or_else(||"MODEL_UNAVAILABLE".into())}))
        })?.collect::<std::result::Result<Vec<_>,_>>()?;
        Ok(
            json!({"config_revision":revision,"desired_generation":desired,"active_generation":active,"generations":generations,
            "lexical_uncovered":uncovered,"active_documents":total,"vector_covered_documents":done,
            "embedding_state":if desired.is_none(){"not_configured"}else if active.is_none(){"building"}else if done<total || desired!=active{"lagging"}else{"ready"},
            "project_sequence":m2::sequence(connection)?,"chunker":chunking::CHUNKER,"failures":failures}),
        )
    }

    pub fn index_status(&self) -> Result<Value> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        self.index_status_on(&tx)
    }

    fn claim_job(&self, retry_failed: bool) -> Result<Option<Job>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_m3(&tx)?;
        tx.execute("UPDATE rag_jobs SET state='pending',lease_token=NULL,lease_until=NULL WHERE state='running' AND lease_until<=?1", [now()])?;
        let sql = "SELECT j.generation_id,g.fingerprint,g.config,j.document_id,j.revision FROM rag_jobs j JOIN rag_generations g ON g.id=j.generation_id JOIN documents d ON d.id=j.document_id AND d.current_revision=j.revision WHERE g.state IN ('active','building') AND (j.state='pending' OR (?1 AND j.state='failed')) AND d.status NOT IN ('archived','superseded','rejected') ORDER BY j.attempts,g.created_at,j.document_id LIMIT 1";
        let found: Option<(String, String, String, String, i64)> = tx
            .query_row(sql, [retry_failed], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .optional()?;
        let Some((generation, fingerprint, config, id, revision)) = found else {
            self.activate_generation_on(&tx)?;
            tx.commit()?;
            return Ok(None);
        };
        let config: ModelConfig = serde_json::from_str(&config)?;
        let allow_cloud = tx.query_row("SELECT allow_cloud FROM project", [], |r| r.get(0))?;
        config.validate(allow_cloud)?;
        let document = self.get_on(&tx, &id, Some(revision))?;
        let mut chunks = Vec::new();
        for chunk in chunking::split(&document.body) {
            let Some(input) =
                preprocessing::document_input(&document.title, &chunk, &config.space.preprocessing)
            else {
                continue;
            };
            let input_hash = hash(input.as_bytes());
            let bytes: Option<Vec<u8>> = tx
                .query_row(
                    "SELECT embedding FROM rag_cache WHERE fingerprint=?1 AND text_hash=?2",
                    params![fingerprint, input_hash],
                    |r| r.get(0),
                )
                .optional()?;
            let cached = bytes
                .map(|b| decode(&b, config.space.dimensions))
                .transpose()?;
            chunks.push(IndexChunk {
                chunk,
                input,
                input_hash,
                cached,
            });
        }
        let token = Uuid::new_v4().to_string();
        // A bounded document can have many short sections; reserve the full batch timeout per request.
        let calls = chunks.len().div_ceil(32).max(1) as i64;
        let lease_seconds = calls * (config.timeout_ms.div_ceil(1000) as i64 + 5) + 30;
        tx.execute("UPDATE rag_jobs SET state='running',lease_token=?1,lease_until=?2,attempts=attempts+1,error_code=NULL WHERE generation_id=?3 AND document_id=?4 AND revision=?5",params![token,now()+lease_seconds,generation,id,revision])?;
        tx.commit()?;
        Ok(Some(Job {
            generation,
            fingerprint,
            config,
            id,
            revision,
            token,
            chunks,
            allow_cloud,
        }))
    }

    fn finish_job(&self, job: &Job, result: Result<Vec<Vec<f32>>>) -> Result<&'static str> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: Option<(String,i64,String)> = tx.query_row("SELECT j.state,d.current_revision,g.state FROM rag_jobs j JOIN documents d ON d.id=j.document_id JOIN rag_generations g ON g.id=j.generation_id WHERE j.generation_id=?1 AND j.document_id=?2 AND j.revision=?3 AND j.lease_token=?4 AND j.lease_until>?5",params![job.generation,job.id,job.revision,job.token,now()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        if current.as_ref().is_none_or(|(state, rev, generation)| {
            state != "running" || *rev != job.revision || generation == "retired"
        }) {
            return Ok("discarded");
        }
        let failure_code = result.as_ref().err().map(index_failure_code);
        let outcome = match result {
            Ok(vectors) => {
                if vectors.len() != job.chunks.len() {
                    return Err(Error::Integrity("worker vector count".into()));
                }
                for (indexed, vector) in job.chunks.iter().zip(vectors) {
                    validate_vector(&vector, job.config.space.dimensions)?;
                    let bytes = encode(&vector);
                    tx.execute("INSERT OR REPLACE INTO rag_vectors(generation_id,document_id,revision,chunk_id,embedding) VALUES(?1,?2,?3,?4,?5)",params![job.generation,job.id,job.revision,indexed.chunk.chunk_id,bytes])?;
                    tx.execute("INSERT OR REPLACE INTO rag_cache(fingerprint,text_hash,embedding) VALUES(?1,?2,?3)",params![job.fingerprint,indexed.input_hash,bytes])?;
                }
                "done"
            }
            Err(_) => "failed",
        };
        tx.execute("UPDATE rag_jobs SET state=?1,lease_token=NULL,lease_until=NULL,error_code=?2 WHERE generation_id=?3 AND document_id=?4 AND revision=?5",params![outcome,failure_code,job.generation,job.id,job.revision])?;
        self.activate_generation_on(&tx)?;
        tx.commit()?;
        Ok(outcome)
    }

    pub fn run_index(&self, max_documents: usize, retry_failed: bool) -> Result<Value> {
        self.run_index_with(max_documents, retry_failed, |config, allow, inputs| {
            let provider = CompatibleProvider::new(config.clone(), allow)?;
            embed_checked(&provider, inputs, allow)
        })
    }

    pub fn run_index_with_provider(
        &self,
        max_documents: usize,
        retry_failed: bool,
        provider: &impl EmbeddingProvider,
    ) -> Result<Value> {
        self.run_index_with(max_documents, retry_failed, |config, allow, inputs| {
            if provider.space() != &config.space {
                return Err(Error::ModelMismatch);
            }
            embed_checked(provider, inputs, allow)
        })
    }

    fn run_index_with(
        &self,
        max_documents: usize,
        retry_failed: bool,
        embed: impl Fn(&ModelConfig, bool, &[String]) -> Result<Vec<Vec<f32>>>,
    ) -> Result<Value> {
        self.require_write()?;
        if !(1..=16).contains(&max_documents) {
            return Err(Error::InvalidInput(
                "index batch must be 1–16 documents".into(),
            ));
        }
        let mut outcomes = BTreeMap::<String, usize>::new();
        for _ in 0..max_documents {
            let Some(job) = self.claim_job(retry_failed)? else {
                break;
            };
            let mut vectors: Vec<Option<Vec<f32>>> = job
                .chunks
                .iter()
                .map(|indexed| indexed.cached.clone())
                .collect();
            let indices: Vec<_> = vectors
                .iter()
                .enumerate()
                .filter_map(|(i, v)| v.is_none().then_some(i))
                .collect();
            let result = (|| {
                for batch in indices.chunks(32) {
                    let inputs: Vec<_> =
                        batch.iter().map(|i| job.chunks[*i].input.clone()).collect();
                    let embedded = embed(&job.config, job.allow_cloud, &inputs)?;
                    if embedded.len() != batch.len() {
                        return Err(Error::ModelUnavailable("provider count mismatch".into()));
                    }
                    for (index, vector) in batch.iter().zip(embedded) {
                        vectors[*index] = Some(vector);
                    }
                }
                vectors
                    .into_iter()
                    .map(|v| v.ok_or_else(|| Error::Integrity("missing worker vector".into())))
                    .collect()
            })();
            let outcome = self.finish_job(&job, result)?;
            *outcomes.entry(outcome.into()).or_default() += 1;
            if outcome == "failed" {
                break;
            }
        }
        Ok(json!({"outcomes":outcomes,"status":self.index_status()?}))
    }
}
