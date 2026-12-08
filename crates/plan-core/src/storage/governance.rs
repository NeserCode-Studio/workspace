use super::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod intents;
pub use intents::*;

pub(super) fn migrate(store: &Store) -> Result<()> {
    let mut connection = store.connect()?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version == 9 {
        return Ok(());
    }
    if version != 8 {
        return Err(Error::UnsupportedFormat(version));
    }
    connection.pragma_update(None, "foreign_keys", false)?;
    let result = (|| {
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == 8 {
            tx.execute_batch(include_str!("../migration-v9.sql"))?;
        } else if version != 9 {
            return Err(Error::UnsupportedFormat(version));
        }
        if tx
            .prepare("PRAGMA foreign_key_check")?
            .query([])?
            .next()?
            .is_some()
        {
            return Err(Error::Integrity(
                "governance migration foreign key check failed".into(),
            ));
        }
        tx.commit()?;
        Ok(())
    })();
    connection.pragma_update(None, "foreign_keys", true)?;
    result
}

fn available(connection: &Connection) -> Result<bool> {
    Ok(connection.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? >= 9)
}

fn require_governance(connection: &Connection) -> Result<()> {
    if !available(connection)? {
        return Err(Error::MigrationRequired);
    }
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationBasis {
    pub source_revision: i64,
    pub target_revision: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RelationContext {
    pub source_revision: i64,
    pub target_revision: i64,
    pub source_hash: String,
    pub target_hash: String,
    pub reason: String,
    pub origin: String,
    pub stale: bool,
}

type StagedBodies = Arc<Mutex<BTreeMap<(String, String), String>>>;

#[derive(Debug, Clone)]
pub(super) struct ExecutionOrigin {
    principal_id: String,
    reason: String,
    relation_bases: BTreeMap<String, RelationBasis>,
    pub(super) staged_bodies: Option<StagedBodies>,
}

impl Store {
    pub(super) fn relation_context_on(
        &self,
        connection: &Connection,
        id: &str,
        revision: i64,
    ) -> Result<Option<RelationContext>> {
        if !available(connection)? {
            return Ok(None);
        }
        Ok(connection.query_row(
            "SELECT c.source_revision,c.target_revision,c.source_hash,c.target_hash,c.reason,c.origin,
             c.source_revision<>s.current_revision OR c.target_revision<>t.current_revision
             FROM relation_context c JOIN relation_revisions r ON r.relation_id=c.relation_id AND r.revision=c.revision
             JOIN documents s ON s.id=r.source_id JOIN documents t ON t.id=r.target_id
             WHERE c.relation_id=?1 AND c.revision=?2",
            params![id, revision],
            |r| Ok(RelationContext { source_revision:r.get(0)?, target_revision:r.get(1)?,
                source_hash:r.get(2)?, target_hash:r.get(3)?, reason:r.get(4)?, origin:r.get(5)?, stale:r.get(6)? }),
        ).optional()?)
    }

    pub(super) fn record_relation_context_on(
        &self,
        tx: &Connection,
        request: &PutRelation,
        revision: i64,
    ) -> Result<()> {
        if !available(tx)? {
            return Ok(());
        }
        let basis = self
            .execution_origin
            .as_ref()
            .and_then(|o| o.relation_bases.get(&request.relation_id));
        let source = self.get_on(tx, &request.source_id, basis.map(|b| b.source_revision))?;
        let target = self.get_on(tx, &request.target_id, basis.map(|b| b.target_revision))?;
        let (reason, origin) = self
            .execution_origin
            .as_ref()
            .map_or(("Local relation change", "local_review"), |o| {
                (o.reason.as_str(), o.principal_id.as_str())
            });
        tx.execute(
            "INSERT INTO relation_context VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                request.relation_id,
                revision,
                source.revision,
                target.revision,
                source.citation.content_hash,
                target.citation.content_hash,
                reason,
                origin
            ],
        )?;
        Ok(())
    }

    pub(super) fn reviewed_revision_on(
        &self,
        connection: &Connection,
        id: &str,
    ) -> Result<Option<i64>> {
        if !available(connection)? {
            return Ok(None);
        }
        Ok(connection.query_row(
            "SELECT MAX(revision) FROM document_reviews WHERE document_id=?1",
            [id],
            |r| r.get(0),
        )?)
    }

    pub(super) fn revision_reviewed_on(
        &self,
        connection: &Connection,
        id: &str,
        revision: i64,
    ) -> Result<bool> {
        if !available(connection)? {
            return Ok(false);
        }
        Ok(connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM document_reviews WHERE document_id=?1 AND revision=?2)",
            params![id, revision],
            |r| r.get(0),
        )?)
    }

    pub(super) fn record_review_on(
        &self,
        tx: &Connection,
        request: &PutDocument,
        revision: i64,
    ) -> Result<()> {
        if self.access == Access::LocalReview
            && self.execution_origin.is_none()
            && request.status == "accepted"
            && available(tx)?
        {
            tx.execute("INSERT INTO document_reviews(document_id,revision,reviewed_at,origin) VALUES(?1,?2,?3,'local_review')",
                params![request.document_id,revision,now()])?;
        }
        Ok(())
    }

    pub fn relation_migration_conflicts(&self) -> Result<Value> {
        let connection = self.connect()?;
        require_governance(&connection)?;
        let mut statement = connection.prepare(
            "SELECT a.id,b.id FROM relations a JOIN relations b ON a.source_id=b.target_id AND a.target_id=b.source_id
             WHERE a.kind='relates_to' AND b.kind='relates_to' AND a.active=1 AND b.active=1 AND a.id<b.id ORDER BY a.id,b.id LIMIT 201")?;
        let mut items = statement.query_map([], |r| Ok(json!({"relation_id":r.get::<_,String>(0)?,"duplicate_id":r.get::<_,String>(1)?})))?
            .collect::<std::result::Result<Vec<_>,_>>()?;
        let truncated = items.len() > 200;
        items.truncate(200);
        Ok(json!({"items":items,"truncated":truncated,"history_preserved":true}))
    }
}
