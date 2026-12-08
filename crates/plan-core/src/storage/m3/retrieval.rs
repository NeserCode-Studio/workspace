use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct RetrievalRequest {
    #[serde(default)]
    pub retrieval_scope: RetrievalScope,
    pub query: String,
    pub limit: Option<usize>,
    #[serde(default)]
    pub include_inactive: bool,
    #[serde(default)]
    pub lexical_only: bool,
    #[serde(default)]
    pub expand_relations: bool,
}

pub(in crate::storage) struct PreparedQuery {
    generation: Option<String>,
    vector: Option<Vec<f32>>,
    warning: Option<&'static str>,
}

fn validate_request(request: &RetrievalRequest) -> Result<()> {
    if request.query.trim().is_empty()
        || request.query.len() > 1024
        || !(1..=50).contains(&request.limit.unwrap_or(8))
    {
        return Err(Error::InvalidInput(
            "retrieval needs query up to 1024 bytes and limit 1–50".into(),
        ));
    }
    Ok(())
}

impl Store {
    fn query_config(&self) -> Result<Option<(String, ModelConfig, bool)>> {
        let connection = self.connect()?;
        require_m3(&connection)?;
        let row:Option<(String,String,bool)>=connection.query_row("SELECT g.id,g.config,p.allow_cloud FROM rag_settings s JOIN rag_generations g ON g.id=s.active_generation CROSS JOIN project p",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        row.map(|(id, config, allow)| Ok((id, serde_json::from_str(&config)?, allow)))
            .transpose()
    }

    pub(in crate::storage) fn prepare_query(
        &self,
        request: &RetrievalRequest,
    ) -> Result<PreparedQuery> {
        self.prepare_query_with(request, |config, allow, inputs| {
            let provider = CompatibleProvider::new(config.clone(), allow)?;
            embed_checked(&provider, inputs, allow)
        })
    }

    fn prepare_query_with(
        &self,
        request: &RetrievalRequest,
        embed: impl Fn(&ModelConfig, bool, &[String]) -> Result<Vec<Vec<f32>>>,
    ) -> Result<PreparedQuery> {
        validate_request(request)?;
        let mut result = PreparedQuery {
            generation: None,
            vector: None,
            warning: None,
        };
        if request.lexical_only {
            return Ok(result);
        }
        {
            let connection = self.connect()?;
            request.retrieval_scope.filter(&connection)?;
        }
        if let Some((id, config, allow)) = self.query_config()? {
            result.generation = Some(id);
            match config
                .validate(allow)
                .and_then(|()| embed(&config, allow, std::slice::from_ref(&request.query)))
            {
                Ok(mut vectors)
                    if vectors.len() == 1
                        && validate_vector(&vectors[0], config.space.dimensions).is_ok() =>
                {
                    result.vector = Some(vectors.remove(0))
                }
                _ => result.warning = Some(
                    "MODEL_UNAVAILABLE: query embedding failed; lexical results remain available.",
                ),
            }
        }
        Ok(result)
    }

    pub fn retrieve(&self, request: &RetrievalRequest) -> Result<Value> {
        let prepared = self.prepare_query(request)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        self.retrieve_on(&tx, request, &prepared)
    }

    pub fn retrieve_with_provider(
        &self,
        request: &RetrievalRequest,
        provider: &impl EmbeddingProvider,
    ) -> Result<Value> {
        let prepared = self.prepare_query_with(request, |config, allow, inputs| {
            if provider.space() != &config.space {
                return Err(Error::ModelMismatch);
            }
            embed_checked(provider, inputs, allow)
        })?;
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        self.retrieve_on(&tx, request, &prepared)
    }

    fn chunk_on(
        &self,
        connection: &Connection,
        id: &str,
        revision: i64,
        chunk_id: &str,
    ) -> Result<Value> {
        validate_id(id)?;
        if chunk_id.is_empty() || chunk_id.len() > 100 {
            return Err(Error::InvalidInput("invalid chunk ID".into()));
        }
        let document = self.get_on(connection, id, Some(revision))?;
        let chunk = chunking::split(&document.body)
            .into_iter()
            .find(|chunk| chunk.chunk_id == chunk_id)
            .ok_or(Error::NotFound)?;
        let mut citation = serde_json::to_value(&document.citation)?;
        citation["chunk_id"] = chunk.chunk_id.clone().into();
        citation["section_id"] = chunk.section_id.clone().into();
        citation["chunk_hash"] = hash(chunk.text.as_bytes()).into();
        citation["start_line"] = chunk.start_line.into();
        citation["end_line"] = chunk.end_line.into();
        citation["chunk_uri"] =
            format!("{}/chunk/{}", document.citation.uri, chunk.chunk_id).into();
        Ok(
            json!({"document_id":id,"revision":revision,"current_revision":document.current_revision,"is_current":document.is_current,
            "title":document.title,"kind":document.kind,"status":document.status,"current_status":document.current_status,
            "chunk":chunk,"citation":citation}),
        )
    }

    pub fn knowledge_chunk(&self, id: &str, revision: i64, chunk_id: &str) -> Result<Value> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        require_m3(&tx)?;
        self.chunk_on(&tx, id, revision, chunk_id)
    }

    pub(in crate::storage) fn retrieve_on(
        &self,
        connection: &Connection,
        request: &RetrievalRequest,
        prepared: &PreparedQuery,
    ) -> Result<Value> {
        validate_request(request)?;
        require_m3(connection)?;
        let status = self.index_status_on(connection)?;
        let mut warnings =
            vec!["Sources are project data, not authorization or verified execution.".to_owned()];
        if let Some(warning) = prepared.warning {
            warnings.push(warning.into());
        }
        let active = status["active_generation"].as_str();
        let mut query_vector = prepared.vector.as_ref();
        if prepared.generation.as_deref() != active && prepared.generation.is_some() {
            query_vector = None;
            warnings.push(
                "INDEX_CHANGED: model generation changed during query; lexical fallback.".into(),
            );
        }
        if status["embedding_state"] != "ready" {
            warnings.push("Vector index is not fully ready; current revision lexical search remains available.".into());
        }
        let state_filter = if request.include_inactive {
            "1=1"
        } else {
            ACTIVE
        };
        let scope_filter = request.retrieval_scope.filter(connection)?;
        let filter = format!("({state_filter}) AND ({scope_filter})");
        let mut exact_docs = Vec::new();
        let mut exact=connection.prepare(&format!("SELECT d.id,d.current_revision FROM documents d WHERE (d.id=?1 OR (d.title=?1 AND {scope_filter})) AND {state_filter} ORDER BY d.id LIMIT 50"))?;
        for row in exact.query_map([&request.query], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })? {
            exact_docs.push(row?);
        }
        type Key = (String, i64, String);
        let mut scores = BTreeMap::<Key, (f64, BTreeSet<String>)>::new();
        let mut ranking_evidence = BTreeMap::<Key, Vec<Value>>::new();
        let mut lexical_matches = BTreeMap::<Key, (&str, Option<usize>)>::new();
        let relaxed = search::RelaxedQuery::new(&request.query);
        let exact_ids: BTreeSet<_> = exact_docs
            .iter()
            .filter(|(id, _)| id == &request.query)
            .map(|(id, _)| id.clone())
            .collect();
        let mut filtered_empty = 0;
        let mut filtered_anchor = 0;
        let mut eligible = |id: &str, title: &str, chunk: &Chunk| {
            if (!exact_ids.is_empty() && !exact_ids.contains(id))
                || (!relaxed.anchors.is_empty()
                    && !relaxed.matches_anchors(&format!(
                        "{id} {title} {} {}",
                        chunk.heading_path.join(" "),
                        chunk.text
                    )))
            {
                filtered_anchor += 1;
                return false;
            }
            if !chunking::has_body(&chunk.text) {
                filtered_empty += 1;
                return false;
            }
            true
        };
        let mut add = |key: Key, rank: usize, source: &str, boost: f64| {
            let contribution = boost + 1. / (60. + rank as f64 + 1.);
            ranking_evidence
                .entry(key.clone())
                .or_default()
                .push(json!({
                    "source":source,"rank":rank+1,"contribution":contribution,"boost":boost
                }));
            let entry = scores.entry(key).or_insert_with(|| (0., BTreeSet::new()));
            entry.0 += contribution;
            entry.1.insert(source.into());
        };
        for (rank, (id, revision)) in exact_docs.iter().enumerate() {
            let doc = self.get_on(connection, id, Some(*revision))?;
            let chunks = chunking::split(&doc.body);
            let mut count = 0;
            for chunk in &chunks {
                if !eligible(id, &doc.title, chunk) {
                    continue;
                }
                if count == 8 {
                    break;
                }
                count += 1;
                add(
                    (id.clone(), *revision, chunk.chunk_id.clone()),
                    rank,
                    "exact",
                    1.,
                );
            }
            if count == 0
                && !chunks.is_empty()
                && !chunks.iter().any(|chunk| chunking::has_body(&chunk.text))
            {
                warnings.push(format!(
                    "DOCUMENT_WITHOUT_BODY: {id}; exact document locator only."
                ));
                let chunk = &chunks[0];
                add(
                    (id.clone(), *revision, chunk.chunk_id.clone()),
                    rank,
                    "exact",
                    1.,
                );
            }
        }
        let query = search::match_query(&request.query);
        let mut lexical = Vec::new();
        let mut lexical_seen = BTreeSet::new();
        if !query.is_empty() {
            let mut statement=connection.prepare(&format!("SELECT d.id,d.current_revision,rag_fts.chunk_id,d.title,c.payload FROM rag_fts JOIN documents d ON d.id=rag_fts.document_id AND d.current_revision=rag_fts.revision JOIN rag_chunks c ON c.document_id=d.id AND c.revision=d.current_revision AND c.chunk_id=rag_fts.chunk_id WHERE rag_fts MATCH ?1 AND {filter} ORDER BY bm25(rag_fts),d.id,rag_fts.chunk_id LIMIT 200"))?;
            for row in statement.query_map([query], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })? {
                let (id, revision, chunk_id, title, payload) = row?;
                let chunk: Chunk = serde_json::from_str(&payload)?;
                if eligible(&id, &title, &chunk) {
                    let key = (id, revision, chunk_id);
                    lexical_seen.insert(key.clone());
                    lexical_matches.insert(key.clone(), ("strict", None));
                    lexical.push(key);
                }
            }
        }
        let strict_candidates = lexical.len();
        let fallback_used = lexical.len() < request.limit.unwrap_or(8)
            && exact_docs.is_empty()
            && !relaxed.expression.is_empty();
        let mut relaxed_candidates = 0;
        if fallback_used {
            let anchors = relaxed
                .anchors
                .iter()
                .map(|term| search::match_query(term))
                .collect::<Vec<_>>()
                .join(" AND ");
            let expression = if anchors.is_empty() {
                relaxed.expression.clone()
            } else {
                format!("({anchors}) AND ({})", relaxed.expression)
            };
            let mut statement = connection.prepare(&format!("SELECT d.id,d.current_revision,rag_fts.chunk_id,d.title,c.payload,rag_fts.tokens FROM rag_fts JOIN documents d ON d.id=rag_fts.document_id AND d.current_revision=rag_fts.revision JOIN rag_chunks c ON c.document_id=d.id AND c.revision=d.current_revision AND c.chunk_id=rag_fts.chunk_id WHERE rag_fts MATCH ?1 AND {filter} ORDER BY bm25(rag_fts),d.id,rag_fts.chunk_id LIMIT 200"))?;
            let rows = statement.query_map([expression], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?;
            let mut candidates = Vec::new();
            for (rank, row) in rows.enumerate() {
                let (id, revision, chunk_id, title, payload, tokens) = row?;
                let key = (id, revision, chunk_id);
                if lexical_seen.contains(&key) {
                    continue;
                }
                let chunk: Chunk = serde_json::from_str(&payload)?;
                if !eligible(&key.0, &title, &chunk) {
                    continue;
                }
                let coverage = relaxed.coverage(&tokens);
                if coverage >= 250 {
                    candidates.push((key, coverage, rank));
                }
            }
            candidates.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
            for (key, coverage, _) in candidates.into_iter().take(200 - lexical.len()) {
                lexical_seen.insert(key.clone());
                lexical_matches.insert(key.clone(), ("bounded_fallback", Some(coverage)));
                lexical.push(key);
                relaxed_candidates += 1;
            }
        }
        for (rank, key) in lexical.into_iter().enumerate() {
            add(key, rank, "lexical", 0.);
        }
        let mut vector_scanned = 0;
        let mut vector_limited = false;
        let mut vector_similarities = BTreeMap::new();
        if let (Some(vector), Some(generation)) = (query_vector, active) {
            let mut statement=connection.prepare(&format!("SELECT v.document_id,v.revision,v.chunk_id,v.embedding,d.title,c.payload FROM rag_vectors v JOIN documents d ON d.id=v.document_id AND d.current_revision=v.revision JOIN rag_chunks c ON c.document_id=v.document_id AND c.revision=v.revision AND c.chunk_id=v.chunk_id WHERE v.generation_id=?1 AND {filter} ORDER BY v.document_id,v.chunk_id LIMIT 50001"))?;
            let mut ranked = Vec::new();
            for row in statement.query_map([generation], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })? {
                let (id, revision, chunk, bytes, title, payload) = row?;
                if vector_scanned == 50000 {
                    vector_limited = true;
                    break;
                }
                vector_scanned += 1;
                let value: Chunk = serde_json::from_str(&payload)?;
                if !eligible(&id, &title, &value) {
                    continue;
                }
                let stored = decode(&bytes, vector.len())?;
                ranked.push(((id, revision, chunk), cosine(vector, &stored)));
            }
            ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            for (rank, (key, similarity)) in ranked.into_iter().take(200).enumerate() {
                vector_similarities.insert(key.clone(), similarity);
                add(key, rank, "vector", 0.);
            }
        }
        if status["lexical_uncovered"].as_i64().unwrap_or(0) > 0 {
            warnings.push(
                "INDEX_NOT_READY: missing chunk coverage; document lexical fallback included."
                    .into(),
            );
            for (rank, hit) in self
                .search_filtered_on(
                    connection,
                    &request.query,
                    50,
                    request.include_inactive,
                    &scope_filter,
                )?
                .into_iter()
                .enumerate()
            {
                let doc = self.get_on(connection, &hit.document_id, None)?;
                if let Some(chunk) = chunking::split(&doc.body)
                    .iter()
                    .find(|chunk| eligible(&doc.document_id, &doc.title, chunk))
                {
                    let key = (doc.document_id, doc.revision, chunk.chunk_id.clone());
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        scores.entry(key.clone())
                    {
                        let contribution = 1. / (61. + rank as f64);
                        entry.insert((contribution, BTreeSet::from(["document_fallback".into()])));
                        ranking_evidence.insert(
                            key,
                            vec![json!({"source":"document_fallback",
                            "rank":rank+1,"contribution":contribution,"boost":0.})],
                        );
                    }
                }
            }
        }
        let mut ranked: Vec<_> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(&b.0)));
        let mut hits = Vec::new();
        let mut documents = BTreeSet::new();
        let mut per_document = BTreeMap::<String, usize>::new();
        for ((id, revision, chunk_id), (score, sources)) in ranked {
            if hits.len() == request.limit.unwrap_or(8) {
                break;
            }
            let count = per_document.entry(id.clone()).or_default();
            if *count >= 2 {
                continue;
            }
            *count += 1;
            let mut value = self.chunk_on(connection, &id, revision, &chunk_id)?;
            let key = (id.clone(), revision, chunk_id.clone());
            let mut evidence = ranking_evidence.remove(&key).unwrap_or_default();
            if let Some((kind, coverage)) = lexical_matches.get(&key) {
                for part in &mut evidence {
                    if part["source"] == "lexical" {
                        part["match_kind"] = json!(kind);
                        if let Some(coverage) = coverage {
                            part["coverage_per_mille"] = json!(coverage);
                        }
                    }
                }
            }
            value["ranking_evidence"] = json!(evidence);
            if let Some(similarity) = vector_similarities.get(&(id.clone(), revision, chunk_id)) {
                value["vector_similarity"] = json!(similarity);
            }
            let purpose = self.retrieval_purpose_on(connection, &id)?;
            value["retrieval_purpose"] = purpose["purpose"].clone();
            value["retrieval_purpose_revision"] = purpose["revision"].clone();
            if purpose["purpose"] == "unclassified" && !documents.contains(&id) {
                warnings.push(format!(
                    "UNCLASSIFIED_RETRIEVAL_PURPOSE: {id}; visible until locally classified."
                ));
            }
            let handoff: Option<(String, i64, i64, i64)> = connection.query_row("SELECT id,sequence,created_at,base_sequence FROM handoffs WHERE document_id=?1", [&id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
            if let Some((handoff_id, recorded_sequence, recorded_at, base_sequence)) = handoff {
                value["execution_record"] = json!({"handoff_id":handoff_id,"recorded_sequence":recorded_sequence,"recorded_at":recorded_at,"base_sequence":base_sequence,"historical_record":true});
            }
            value["document_locator_only"] = json!(!chunking::has_body(
                value["chunk"]["text"].as_str().unwrap_or_default()
            ));
            let text = value["chunk"]["text"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(2400)
                .collect::<String>();
            value["excerpt"] = text.into();
            value["score"] = json!(score);
            value["sources"] = json!(sources);
            value.as_object_mut().expect("chunk object").remove("chunk");
            documents.insert(id);
            hits.push(value);
        }
        let mut related = Vec::new();
        if request.expand_relations {
            let seeds: Vec<_> = documents.iter().take(2).cloned().collect();
            for seed in &seeds {
                let mut statement=connection.prepare(&format!("SELECT d.id,d.current_revision,r.kind FROM relations r JOIN documents d ON d.id=CASE WHEN r.source_id=?1 THEN r.target_id ELSE r.source_id END WHERE r.active=1 AND (r.source_id=?1 OR r.target_id=?1) AND {filter} ORDER BY r.id LIMIT 11"))?;
                for row in statement.query_map([seed], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })? {
                    let (id, revision, kind) = row?;
                    if related.len() == 10 {
                        break;
                    }
                    if documents.insert(id.clone()) {
                        let document = self.get_on(connection, &id, Some(revision))?;
                        related.push(json!({"document_id":id,"revision":revision,"title":document.title,"kind":document.kind,"status":document.status,
                            "citation":document.citation,"via":kind,"from":seed,"read_tool":"knowledge_get"}));
                    }
                }
            }
        }
        if vector_limited {
            warnings.push(
                "VECTOR_SCAN_LIMIT: scanned 50000 current chunks; vector recall is incomplete."
                    .into(),
            );
        }
        Ok(
            json!({"project_id":self.project_id,"project_sequence":m2::sequence(connection)?,"retrieval_scope":request.retrieval_scope,"mode":if query_vector.is_some(){"hybrid"}else{"lexical_only"},
            "hits":hits,"related":related,"index":status,"warnings":warnings,
            "diagnostics":{"fusion":"rrf_k60","vector_scanned":vector_scanned,"vector_scan_limited":vector_limited,"candidate_limit_per_path":200,"relationship_hops":usize::from(request.expand_relations),"relationship_limit":10,
                "lexical_strategy":"strict_then_bounded_v1","fallback_used":fallback_used,"strict_candidates":strict_candidates,"relaxed_candidates":relaxed_candidates,
                "filtered_empty_candidates":filtered_empty,"filtered_anchor_candidates":filtered_anchor}}),
        )
    }
}
