use super::*;
use serde_json::{json, Value};

pub(super) fn migrate(store: &Store) -> Result<()> {
    let mut connection = store.connect()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? {
        7 => tx.execute_batch(include_str!("../migration-v8.sql"))?,
        8..=9 => (),
        other => return Err(Error::UnsupportedFormat(other)),
    }
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalScope {
    #[default]
    Knowledge,
    Execution,
    Evaluation,
    All,
}

impl RetrievalScope {
    pub(super) fn filter(self, connection: &Connection) -> Result<String> {
        if connection.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 8 {
            return if matches!(self, Self::Knowledge | Self::All) {
                Ok("1=1".into())
            } else {
                Err(Error::MigrationRequired)
            };
        }
        // Constraint/decision visibility cannot be reduced by optional retrieval metadata.
        let protected = "d.kind IN ('constraint','decision')";
        Ok(match self {
            Self::Knowledge => format!("({protected} OR NOT EXISTS (SELECT 1 FROM retrieval_purposes p WHERE p.document_id=d.id AND p.purpose IN ('execution_record','evaluation')) )"),
            Self::Execution => format!("({protected} OR NOT EXISTS (SELECT 1 FROM retrieval_purposes p WHERE p.document_id=d.id AND p.purpose='evaluation'))"),
            Self::Evaluation => "EXISTS (SELECT 1 FROM retrieval_purposes p WHERE p.document_id=d.id AND p.purpose='evaluation')".into(),
            Self::All => "1=1".into(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetRetrievalPurpose {
    pub document_id: String,
    pub expected_document_revision: i64,
    pub expected_revision: i64,
    pub purpose: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrievalPurposeChange {
    pub document_id: String,
    pub expected_document_revision: i64,
    pub expected_revision: i64,
    pub purpose: String,
}

impl Store {
    pub(super) fn write_retrieval_purpose_on(
        &self,
        tx: &Connection,
        change: &RetrievalPurposeChange,
    ) -> Result<Value> {
        validate_id(&change.document_id)?;
        if change.expected_revision < 0
            || change.expected_document_revision < 1
            || !["knowledge", "execution_record", "evaluation"].contains(&change.purpose.as_str())
        {
            return Err(Error::InvalidInput(
                "invalid retrieval purpose/revision".into(),
            ));
        }
        if tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 8 {
            return Err(Error::MigrationRequired);
        }
        let document = self.get_on(tx, &change.document_id, None)?;
        if document.revision != change.expected_document_revision {
            return Err(Error::RevisionConflict {
                expected: change.expected_document_revision,
                current: document.revision,
            });
        }
        if ["constraint", "decision"].contains(&document.kind.as_str())
            && change.purpose != "knowledge"
        {
            return Err(Error::ReviewRequired);
        }
        let current = self.retrieval_purpose_on(tx, &change.document_id)?["revision"]
            .as_i64()
            .unwrap_or(0);
        if current != change.expected_revision {
            return Err(Error::RevisionConflict {
                expected: change.expected_revision,
                current,
            });
        }
        let revision = current
            .checked_add(1)
            .ok_or_else(|| Error::Integrity("purpose revision overflow".into()))?;
        tx.execute("INSERT INTO retrieval_purposes(document_id,purpose,revision,document_revision,updated_at) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(document_id) DO UPDATE SET purpose=excluded.purpose,revision=excluded.revision,document_revision=excluded.document_revision,updated_at=excluded.updated_at",
            params![change.document_id,change.purpose,revision,document.revision,now()])?;
        self.retrieval_purpose_on(tx, &change.document_id)
    }
    pub(super) fn retrieval_purpose_on(&self, connection: &Connection, id: &str) -> Result<Value> {
        validate_id(id)?;
        let document_revision: i64 = connection
            .query_row(
                "SELECT current_revision FROM documents WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        if connection.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 8 {
            return Ok(
                json!({"document_id":id,"document_revision":document_revision,"revision":0,"purpose":"unclassified","available":false}),
            );
        }
        let row: Option<(String, i64, i64)> = connection.query_row(
            "SELECT purpose,revision,document_revision FROM retrieval_purposes WHERE document_id=?1", [id],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let (purpose, revision, classified_revision) =
            row.unwrap_or(("unclassified".into(), 0, document_revision));
        Ok(
            json!({"document_id":id,"document_revision":document_revision,"revision":revision,"purpose":purpose,
            "classified_document_revision":classified_revision,"needs_review":revision == 0 || classified_revision != document_revision,"available":true}),
        )
    }

    pub fn retrieval_purpose(&self, id: &str) -> Result<Value> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        self.retrieval_purpose_on(&tx, id)
    }

    pub fn set_retrieval_purpose(&self, request: &SetRetrievalPurpose) -> Result<Value> {
        self.require_write()?;
        if self.access != Access::LocalReview {
            return Err(Error::ReviewRequired);
        }
        validate_id(&request.document_id)?;
        if request.expected_revision < 0
            || request.expected_document_revision < 1
            || request.idempotency_key.trim().is_empty()
            || request.idempotency_key.len() > 128
            || !["knowledge", "execution_record", "evaluation"].contains(&request.purpose.as_str())
        {
            return Err(Error::InvalidInput(
                "invalid retrieval purpose/revision/key".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 8 {
            return Err(Error::MigrationRequired);
        }
        let payload_hash = hash(&serde_json::to_vec(
            &json!({"type":"retrieval_purpose","request":request}),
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
        let document = self.get_on(&tx, &request.document_id, None)?;
        if document.revision != request.expected_document_revision {
            return Err(Error::RevisionConflict {
                expected: request.expected_document_revision,
                current: document.revision,
            });
        }
        if ["constraint", "decision"].contains(&document.kind.as_str())
            && request.purpose != "knowledge"
        {
            return Err(Error::ReviewRequired);
        }
        let current = self.retrieval_purpose_on(&tx, &request.document_id)?["revision"]
            .as_i64()
            .unwrap_or(0);
        if current != request.expected_revision {
            return Err(Error::RevisionConflict {
                expected: request.expected_revision,
                current,
            });
        }
        let revision = current
            .checked_add(1)
            .ok_or_else(|| Error::Integrity("purpose revision overflow".into()))?;
        tx.execute("INSERT INTO retrieval_purposes(document_id,purpose,revision,document_revision,updated_at) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(document_id) DO UPDATE SET purpose=excluded.purpose,revision=excluded.revision,document_revision=excluded.document_revision,updated_at=excluded.updated_at",
            params![request.document_id,request.purpose,revision,document.revision,now()])?;
        let sequence = m2::sequence(&tx)?
            .checked_add(1)
            .ok_or_else(|| Error::Integrity("sequence overflow".into()))?;
        let mut receipt = self.retrieval_purpose_on(&tx, &request.document_id)?;
        receipt["operation"] = "retrieval_purpose".into();
        receipt["project_sequence"] = sequence.into();
        tx.execute("UPDATE project SET sequence=?1", [sequence])?;
        tx.execute("INSERT INTO events(sequence,request_key,payload_hash,receipt,created_at) VALUES(?1,?2,?3,?4,?5)", params![sequence,request.idempotency_key,payload_hash,receipt.to_string(),now()])?;
        tx.commit()?;
        Ok(receipt)
    }
}

pub(super) fn audit(connection: &Connection, report: &mut IntegrityReport) -> Result<()> {
    let mut statement = connection.prepare("WITH receipts AS (
        SELECT e.sequence, e.receipt AS value FROM events e WHERE json_extract(e.receipt,'$.operation')='retrieval_purpose' AND json_extract(e.receipt,'$.project_sequence')=e.sequence
        UNION ALL
        SELECT e.sequence, json_extract(j.value,'$.classification') FROM events e, json_each(e.receipt,'$.results') j WHERE json_extract(e.receipt,'$.project_sequence')=e.sequence AND json_extract(j.value,'$.op') IN ('classified_document','retrieval_purpose')
        UNION ALL
        SELECT e.sequence, json_extract(j.value,'$.handoff.classification') FROM events e, json_each(e.receipt,'$.results') j WHERE json_extract(e.receipt,'$.project_sequence')=e.sequence AND json_extract(j.value,'$.op')='handoff'
        ) SELECT p.document_id FROM retrieval_purposes p LEFT JOIN documents d ON d.id=p.document_id LEFT JOIN document_revisions r ON r.document_id=p.document_id AND r.revision=p.document_revision WHERE d.id IS NULL OR r.document_id IS NULL OR p.revision<1 OR p.purpose NOT IN ('knowledge','execution_record','evaluation') OR (d.kind IN ('constraint','decision') AND p.purpose<>'knowledge') OR NOT EXISTS (SELECT 1 FROM receipts e WHERE json_extract(e.value,'$.document_id')=p.document_id AND json_extract(e.value,'$.revision')=p.revision AND json_extract(e.value,'$.purpose')=p.purpose AND json_extract(e.value,'$.classified_document_revision')=p.document_revision)")?;
    for row in statement.query_map([], |r| r.get::<_, String>(0))? {
        report.corrupt.push(format!("retrieval_purpose:{}", row?));
    }
    Ok(())
}
