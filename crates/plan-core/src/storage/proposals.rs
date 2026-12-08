use super::*;
use serde_json::{json, Value};

pub(super) fn migrate(store: &Store) -> Result<()> {
    let mut connection = store.connect()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
        5 => tx.execute_batch(include_str!("../migration-v6.sql"))?,
        6..=9 => (),
        other => return Err(Error::UnsupportedFormat(other)),
    }
    tx.commit()?;
    Ok(())
}

fn require_proposals(connection: &Connection) -> Result<()> {
    if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 6 {
        return Err(Error::MigrationRequired);
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationReference {
    pub thread_id: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProposalMutation {
    Submit {
        proposal_id: String,
        title: String,
        summary: String,
        supersedes: Option<String>,
        documents: Vec<DocumentMutation>,
        relations: Vec<RelationMutation>,
        annotations: Vec<AnnotationReference>,
    },
    Review {
        proposal_id: String,
        expected_revision: i64,
        decision: String,
        feedback: String,
    },
}

impl ProposalMutation {
    pub(super) fn id(&self) -> &str {
        match self {
            Self::Submit { proposal_id, .. } | Self::Review { proposal_id, .. } => proposal_id,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalListRequest {
    pub status: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalCursor {
    project_id: String,
    sequence: i64,
    status: Option<String>,
    after_sequence: i64,
    after_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    document_id: String,
    expected_revision: i64,
    title: String,
    kind: String,
    status: String,
    source: Option<String>,
    content_hash: String,
}

impl Candidate {
    fn hydrate(&self, store: &Store) -> Result<DocumentMutation> {
        Ok(DocumentMutation {
            document_id: self.document_id.clone(),
            expected_revision: self.expected_revision,
            title: self.title.clone(),
            kind: self.kind.clone(),
            status: self.status.clone(),
            source: self.source.clone(),
            body: store.read_body(&self.document_id, &self.content_hash)?,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    title: String,
    summary: String,
    supersedes: Option<String>,
    documents: Vec<Candidate>,
    relations: Vec<RelationMutation>,
    annotations: Vec<AnnotationReference>,
    basis: Vec<DocumentReference>,
}

fn load_payload(connection: &Connection, id: &str) -> Result<Payload> {
    let (payload, digest): (String, String) = connection
        .query_row(
            "SELECT payload,payload_hash FROM proposals WHERE id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or(Error::NotFound)?;
    if hash(payload.as_bytes()) != digest {
        return Err(Error::Integrity("proposal payload hash mismatch".into()));
    }
    Ok(serde_json::from_str(&payload)?)
}

fn current_revision(connection: &Connection, table: &str, id: &str) -> Result<i64> {
    let sql = match table {
        "documents" => "SELECT current_revision FROM documents WHERE id=?1",
        "relations" => "SELECT current_revision FROM relations WHERE id=?1",
        _ => unreachable!(),
    };
    Ok(connection
        .query_row(sql, [id], |row| row.get(0))
        .optional()?
        .unwrap_or(0))
}

impl Store {
    pub(super) fn proposal_annotation_source(
        &self,
        connection: &Connection,
        proposal_id: &str,
        document_id: &str,
        revision: i64,
    ) -> Result<String> {
        let payload = load_payload(connection, proposal_id)?;
        let candidate = payload
            .documents
            .iter()
            .find(|candidate| candidate.document_id == document_id)
            .ok_or(Error::NotFound)?;
        if revision != candidate.expected_revision + 1 {
            return Err(Error::InvalidInput(
                "selection must reference the immutable candidate revision".into(),
            ));
        }
        self.read_body(document_id, &candidate.content_hash)
    }

    pub(super) fn write_proposal_on(
        &self,
        tx: &Connection,
        change: &ProposalMutation,
        request: &ChangeSet,
        base_sequence: i64,
        next_sequence: i64,
    ) -> Result<Value> {
        require_proposals(tx)?;
        validate_id(change.id())?;
        match change {
            ProposalMutation::Submit {
                proposal_id,
                title,
                summary,
                supersedes,
                documents,
                relations,
                annotations,
            } => {
                if title.trim().is_empty()
                    || title.len() > 256
                    || summary.trim().is_empty()
                    || summary.len() > 16384
                    || documents.len() + relations.len() == 0
                    || documents.len() + relations.len() > 16
                    || annotations.len() > 32
                {
                    return Err(Error::InvalidInput(
                        "proposal requires title, summary and 1–16 document/relation changes"
                            .into(),
                    ));
                }
                if tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM proposals WHERE id=?1)",
                    [proposal_id],
                    |row| row.get::<_, bool>(0),
                )? {
                    return Err(Error::InvalidInput(
                        "proposal IDs are immutable; submit a new ID".into(),
                    ));
                }
                if let Some(previous) = supersedes {
                    validate_id(previous)?;
                    let state: String = tx
                        .query_row(
                            "SELECT status FROM proposals WHERE id=?1",
                            [previous],
                            |row| row.get(0),
                        )
                        .optional()?
                        .ok_or(Error::NotFound)?;
                    if state != "returned" {
                        return Err(Error::InvalidInput(
                            "supersedes must reference a returned proposal".into(),
                        ));
                    }
                }
                let mut seen = HashSet::new();
                for reference in annotations {
                    validate_id(&reference.thread_id)?;
                    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM annotation_entries WHERE thread_id=?1 AND revision=?2)", params![reference.thread_id,reference.revision], |row| row.get(0))?;
                    if !exists || !seen.insert(&reference.thread_id) {
                        return Err(Error::InvalidInput(
                            "invalid or repeated proposal annotation reference".into(),
                        ));
                    }
                }
                let operations = documents
                    .iter()
                    .cloned()
                    .map(|change| AgentChange::Document { change })
                    .chain(
                        relations
                            .iter()
                            .cloned()
                            .map(|change| AgentChange::Relation { change }),
                    )
                    .collect();
                let dry_run = ChangeSet {
                    idempotency_key: request.idempotency_key.clone(),
                    expected_sequence: None,
                    actor: request.actor.clone(),
                    operations,
                };
                let reviewer = Store {
                    access: Access::LocalReview,
                    ..self.clone()
                };
                // Validate the exact candidate graph, then roll back every live-table change.
                // Immutable body files remain and are referenced by the saved proposal.
                tx.execute_batch("SAVEPOINT proposal_validation")?;
                reviewer.apply_operations_on(tx, &dry_run, base_sequence, next_sequence)?;
                tx.execute_batch("ROLLBACK TO proposal_validation; RELEASE proposal_validation")?;
                let mut basis = Vec::new();
                let mut endpoints = HashSet::new();
                for relation in relations {
                    for id in [&relation.source_id, &relation.target_id] {
                        if !documents.iter().any(|doc| &doc.document_id == id)
                            && endpoints.insert(id)
                        {
                            basis.push(DocumentReference {
                                document_id: id.clone(),
                                revision: current_revision(tx, "documents", id)?,
                            });
                        }
                    }
                }
                let payload = Payload {
                    title: title.clone(),
                    summary: summary.clone(),
                    supersedes: supersedes.clone(),
                    documents: documents
                        .iter()
                        .map(|doc| Candidate {
                            document_id: doc.document_id.clone(),
                            expected_revision: doc.expected_revision,
                            title: doc.title.clone(),
                            kind: doc.kind.clone(),
                            status: doc.status.clone(),
                            source: doc.source.clone(),
                            content_hash: hash(doc.body.as_bytes()),
                        })
                        .collect(),
                    relations: relations.clone(),
                    annotations: annotations.clone(),
                    basis,
                };
                let encoded = serde_json::to_string(&payload)?;
                let origin = if self.access == Access::LocalReview {
                    "local_review"
                } else {
                    "agent"
                };
                tx.execute("INSERT INTO proposals(id,title,summary,payload,payload_hash,status,revision,actor,origin,supersedes,created_sequence,updated_sequence,created_at) VALUES(?1,?2,?3,?4,?5,'pending',1,?6,?7,?8,?9,?9,?10)",params![proposal_id,title,summary,encoded,hash(encoded.as_bytes()),request.actor,origin,supersedes,next_sequence,now()])?;
                for candidate in &payload.documents {
                    tx.execute("INSERT INTO proposal_bodies(proposal_id,document_id,content_hash) VALUES(?1,?2,?3)", params![proposal_id,candidate.document_id,candidate.content_hash])?;
                }
                Ok(
                    json!({"proposal_id":proposal_id,"title":title,"revision":1,"status":"pending","project_sequence":next_sequence,"origin":origin}),
                )
            }
            ProposalMutation::Review {
                proposal_id,
                expected_revision,
                decision,
                feedback,
            } => {
                if self.access != Access::LocalReview {
                    return Err(Error::ReviewRequired);
                }
                if !["approve", "return"].contains(&decision.as_str())
                    || feedback.len() > 16384
                    || (decision == "return" && feedback.trim().is_empty())
                {
                    return Err(Error::InvalidInput(
                        "return requires feedback; decision must be approve or return".into(),
                    ));
                }
                let (revision, status): (i64, String) = tx
                    .query_row(
                        "SELECT revision,status FROM proposals WHERE id=?1",
                        [proposal_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?
                    .ok_or(Error::NotFound)?;
                if revision != *expected_revision {
                    return Err(Error::RevisionConflict {
                        expected: *expected_revision,
                        current: revision,
                    });
                }
                if status != "pending" {
                    return Err(Error::InvalidInput(
                        "only pending proposals can be reviewed".into(),
                    ));
                }
                let payload = load_payload(tx, proposal_id)?;
                let mut applied = Vec::new();
                if decision == "approve" {
                    for reference in &payload.basis {
                        let current = current_revision(tx, "documents", &reference.document_id)?;
                        if current != reference.revision {
                            return Err(Error::RevisionConflict {
                                expected: reference.revision,
                                current,
                            });
                        }
                    }
                    let operations = payload
                        .documents
                        .iter()
                        .map(|doc| {
                            Ok(AgentChange::Document {
                                change: doc.hydrate(self)?,
                            })
                        })
                        .chain(
                            payload
                                .relations
                                .iter()
                                .cloned()
                                .map(|change| Ok(AgentChange::Relation { change })),
                        )
                        .collect::<Result<Vec<_>>>()?;
                    let apply = ChangeSet {
                        idempotency_key: request.idempotency_key.clone(),
                        expected_sequence: None,
                        actor: request.actor.clone(),
                        operations,
                    };
                    applied = self.apply_operations_on(tx, &apply, base_sequence, next_sequence)?;
                }
                let status = if decision == "approve" {
                    "approved"
                } else {
                    "returned"
                };
                tx.execute("UPDATE proposals SET status=?2,revision=2,updated_sequence=?3,feedback=?4,reviewed_at=?5 WHERE id=?1",params![proposal_id,status,next_sequence,feedback,now()])?;
                Ok(
                    json!({"proposal_id":proposal_id,"title":payload.title,"revision":2,"status":status,"project_sequence":next_sequence,"origin":"local_review","feedback":feedback,"applied":applied}),
                )
            }
        }
    }

    pub fn proposal_list(&self, request: &ProposalListRequest) -> Result<Value> {
        let limit = request.limit.unwrap_or(20);
        if !(1..=100).contains(&limit)
            || request
                .status
                .as_deref()
                .is_some_and(|value| !["pending", "approved", "returned"].contains(&value))
            || request
                .cursor
                .as_ref()
                .is_some_and(|value| value.len() > 2048)
        {
            return Err(Error::InvalidInput("invalid proposal list filter".into()));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        require_proposals(&tx)?;
        let seq = m2::sequence(&tx)?;
        let cursor = request
            .cursor
            .as_ref()
            .map(|value| serde_json::from_str::<ProposalCursor>(value))
            .transpose()
            .map_err(|_| Error::InvalidInput("invalid proposal cursor".into()))?;
        if let Some(cursor) = &cursor {
            if cursor.project_id != self.project_id || cursor.status != request.status {
                return Err(Error::InvalidInput(
                    "proposal cursor filter mismatch".into(),
                ));
            }
            if cursor.sequence != seq {
                return Err(Error::SequenceConflict {
                    expected: cursor.sequence,
                    current: seq,
                });
            }
        }
        let after = cursor
            .as_ref()
            .map_or(i64::MAX, |value| value.after_sequence);
        let after_id = cursor.as_ref().map_or("", |value| value.after_id.as_str());
        let sql = if request.status.is_some() {
            "SELECT id,title,status,revision,updated_sequence,created_sequence,created_at FROM proposals WHERE status=?1 AND (updated_sequence<?2 OR (updated_sequence=?2 AND id>?3)) ORDER BY updated_sequence DESC,id LIMIT ?4"
        } else {
            "SELECT id,title,status,revision,updated_sequence,created_sequence,created_at FROM proposals WHERE ?1 IS NULL AND (updated_sequence<?2 OR (updated_sequence=?2 AND id>?3)) ORDER BY updated_sequence DESC,id LIMIT ?4"
        };
        let mut statement = tx.prepare(sql)?;
        let mut items = statement.query_map(params![request.status,after,after_id,limit as i64+1],|row|Ok(json!({"proposal_id":row.get::<_,String>(0)?,"title":row.get::<_,String>(1)?,"status":row.get::<_,String>(2)?,"revision":row.get::<_,i64>(3)?,"updated_sequence":row.get::<_,i64>(4)?,"created_sequence":row.get::<_,i64>(5)?,"created_at":row.get::<_,i64>(6)?})))?.collect::<std::result::Result<Vec<_>,_>>()?;
        let has_more = items.len() > limit;
        items.truncate(limit);
        let next_cursor = if has_more {
            let last = items.last().unwrap();
            Some(serde_json::to_string(&ProposalCursor {
                project_id: self.project_id.clone(),
                sequence: seq,
                status: request.status.clone(),
                after_sequence: last["updated_sequence"].as_i64().unwrap(),
                after_id: last["proposal_id"].as_str().unwrap().into(),
            })?)
        } else {
            None
        };
        Ok(
            json!({"items":items,"has_more":has_more,"next_cursor":next_cursor,"project_sequence":seq}),
        )
    }

    pub fn proposal_get(&self, id: &str, document_id: Option<&str>) -> Result<Value> {
        validate_id(id)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        require_proposals(&tx)?;
        let payload = load_payload(&tx, id)?;
        let mut result:Value = tx.query_row("SELECT status,revision,actor,origin,created_sequence,updated_sequence,feedback,created_at,reviewed_at FROM proposals WHERE id=?1",[id],|row|Ok(json!({"proposal_id":id,"status":row.get::<_,String>(0)?,"revision":row.get::<_,i64>(1)?,"actor":row.get::<_,String>(2)?,"origin":row.get::<_,String>(3)?,"created_sequence":row.get::<_,i64>(4)?,"updated_sequence":row.get::<_,i64>(5)?,"feedback":row.get::<_,Option<String>>(6)?,"created_at":row.get::<_,i64>(7)?,"reviewed_at":row.get::<_,Option<i64>>(8)?})))?;
        let mut conflicts = Vec::new();
        let mut documents = Vec::new();
        for candidate in &payload.documents {
            let current = current_revision(&tx, "documents", &candidate.document_id)?;
            if current != candidate.expected_revision {
                conflicts.push(format!("document:{}", candidate.document_id));
            }
            let mut value = serde_json::to_value(candidate)?;
            value["current_revision"] = current.into();
            documents.push(value);
        }
        let mut relations = Vec::new();
        for relation in &payload.relations {
            let current = current_revision(&tx, "relations", &relation.relation_id)?;
            if current != relation.expected_revision {
                conflicts.push(format!("relation:{}", relation.relation_id));
            }
            let before:Option<Value>=tx.query_row("SELECT source_id,target_id,kind,active FROM relation_revisions WHERE relation_id=?1 AND revision=?2",params![relation.relation_id,relation.expected_revision],|row|Ok(json!({"source_id":row.get::<_,String>(0)?,"target_id":row.get::<_,String>(1)?,"kind":row.get::<_,String>(2)?,"active":row.get::<_,bool>(3)?}))).optional()?;
            relations.push(json!({"change":relation,"before":before,"current_revision":current}));
        }
        for reference in &payload.basis {
            if current_revision(&tx, "documents", &reference.document_id)? != reference.revision {
                conflicts.push(format!("endpoint:{}", reference.document_id));
            }
        }
        result["title"] = payload.title.into();
        result["summary"] = payload.summary.into();
        result["supersedes"] = json!(payload.supersedes);
        result["documents"] = json!(documents);
        result["relations"] = json!(relations);
        result["annotations"] = json!(payload.annotations);
        result["can_approve"] = json!(result["status"] == "pending" && conflicts.is_empty());
        result["conflicts"] = json!(conflicts);
        result["project_sequence"] = m2::sequence(&tx)?.into();
        if let Some(document_id) = document_id {
            let candidate = payload
                .documents
                .iter()
                .find(|doc| doc.document_id == document_id)
                .ok_or(Error::NotFound)?;
            let before = if candidate.expected_revision == 0 {
                None
            } else {
                Some(self.get_on(&tx, document_id, Some(candidate.expected_revision))?)
            };
            let after = candidate.hydrate(self)?;
            let old: Vec<&str> = before
                .as_ref()
                .map_or("", |doc| doc.body.as_str())
                .split('\n')
                .collect();
            let new: Vec<&str> = after.body.split('\n').collect();
            let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let suffix = old[prefix..]
                .iter()
                .rev()
                .zip(new[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            result["preview"] = json!({"before":before,"after":after,"removed":old[prefix..old.len()-suffix],"added":new[prefix..new.len()-suffix]});
        }
        Ok(result)
    }
}

pub(super) fn body_references(connection: &Connection) -> Result<Vec<(String, String)>> {
    let version =
        connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
    let sql = if version >= 6 {
        "SELECT document_id,content_hash FROM document_revisions UNION SELECT document_id,content_hash FROM proposal_bodies ORDER BY document_id,content_hash"
    } else {
        "SELECT DISTINCT document_id,content_hash FROM document_revisions ORDER BY document_id,content_hash"
    };
    let mut statement = connection.prepare(sql)?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(super) fn audit_proposals(
    store: &Store,
    connection: &Connection,
    report: &mut IntegrityReport,
) -> Result<()> {
    let mut statement=connection.prepare("SELECT id,title,summary,status,revision,created_sequence,updated_sequence,feedback,origin FROM proposals")?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (id, title, summary, status, revision, created, updated, feedback, origin) in rows {
        let payload = match load_payload(connection, &id) {
            Ok(value) => value,
            Err(_) => {
                report.corrupt.push(format!("proposal:{id}"));
                continue;
            }
        };
        let pending = status == "pending";
        let mut valid = payload.title == title
            && payload.summary == summary
            && revision == if pending { 1 } else { 2 }
            && created > 0
            && updated >= created
            && updated <= m2::sequence(connection)?
            && (!pending || (created == updated && feedback.is_none()))
            && ["agent", "local_review"].contains(&origin.as_str());
        let event_receipt = |sequence: i64| -> Result<Value> {
            let encoded: Option<String> = connection
                .query_row(
                    "SELECT receipt FROM events WHERE sequence=?1",
                    [sequence],
                    |row| row.get(0),
                )
                .optional()?;
            let event: Value = encoded
                .map(|value| serde_json::from_str(&value))
                .transpose()?
                .unwrap_or(Value::Null);
            Ok(event["results"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|item| item["op"] == "proposal" && item["receipt"]["proposal_id"] == id)
                .map(|item| item["receipt"].clone())
                .unwrap_or(Value::Null))
        };
        let created_receipt = event_receipt(created)?;
        valid &= created_receipt["revision"] == 1
            && created_receipt["status"] == "pending"
            && created_receipt["origin"] == origin;
        if !pending {
            let reviewed_receipt = event_receipt(updated)?;
            valid &= updated > created
                && reviewed_receipt["revision"] == 2
                && reviewed_receipt["status"] == status
                && reviewed_receipt["origin"] == "local_review"
                && reviewed_receipt["feedback"] == json!(feedback);
            if status == "approved" {
                for doc in &payload.documents {
                    let exists:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM document_revisions WHERE document_id=?1 AND revision=?2 AND content_hash=?3 AND title=?4 AND kind=?5 AND status=?6)",params![doc.document_id,doc.expected_revision+1,doc.content_hash,doc.title,doc.kind,doc.status],|row|row.get(0))?;
                    valid &= exists;
                }
                for relation in &payload.relations {
                    let exists:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM relation_revisions WHERE relation_id=?1 AND revision=?2 AND source_id=?3 AND target_id=?4 AND kind=?5 AND active=?6)",params![relation.relation_id,relation.expected_revision+1,relation.source_id,relation.target_id,relation.kind,relation.active],|row|row.get(0))?;
                    valid &= exists;
                }
            }
        }
        let mut expected: Vec<_> = payload
            .documents
            .iter()
            .map(|doc| (doc.document_id.clone(), doc.content_hash.clone()))
            .collect();
        expected.sort();
        let mut bodies=connection.prepare("SELECT document_id,content_hash FROM proposal_bodies WHERE proposal_id=?1 ORDER BY document_id,content_hash")?;
        let actual = bodies
            .query_map([&id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        valid &= expected == actual;
        for doc in &payload.documents {
            if doc.expected_revision > 0
                && store
                    .get_on(connection, &doc.document_id, Some(doc.expected_revision))
                    .is_err()
            {
                valid = false;
            }
        }
        for reference in &payload.annotations {
            let exists:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM annotation_entries WHERE thread_id=?1 AND revision=?2)",params![reference.thread_id,reference.revision],|row|row.get(0))?;
            valid &= exists;
        }
        if !valid {
            report.corrupt.push(format!("proposal:{id}"));
        }
    }
    Ok(())
}
