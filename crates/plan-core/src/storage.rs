use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    embedding::{cosine, validate_vector, EmbeddingSpace},
    search, Access, Citation, Error, Result,
};

const FORMAT: i64 = 1;
mod m1;
pub use m1::*;
mod m2;
pub use m2::*;
mod m3;
pub use m3::*;
mod m4;
pub use m4::*;
mod annotations;
pub use annotations::*;
mod guide;
mod proposals;
pub use proposals::*;
mod activity;
pub use activity::*;
mod retrieval_purposes;
pub use retrieval_purposes::{RetrievalPurposeChange, RetrievalScope, SetRetrievalPurpose};
mod governance;
pub use governance::*;
pub const MAX_BODY_BYTES: usize = 256 * 1024;
const ACTIVE: &str = "d.status NOT IN ('superseded', 'archived', 'rejected')";

#[derive(Debug, Serialize, Deserialize)]
struct VaultInfo {
    format_version: i64,
    vault_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutDocument {
    pub document_id: String,
    pub expected_revision: i64,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub body: String,
    pub source: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub project_id: String,
    pub document_id: String,
    pub revision: i64,
    pub project_sequence: i64,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub document_id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub revision: i64,
    pub current_revision: i64,
    pub current_status: String,
    pub is_current: bool,
    pub source: Option<String>,
    pub body: String,
    pub citation: Citation,
    pub reviewed_revision: Option<i64>,
    pub review_state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub document_id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub excerpt: String,
    pub citation: Citation,
}

#[derive(Debug, Serialize)]
pub struct Context {
    pub project_id: String,
    pub project_sequence: i64,
    pub mandatory: Vec<Document>,
    pub relevant: Vec<SearchHit>,
    pub mode: &'static str,
    pub warnings: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct IntegrityReport {
    pub database_ok: bool,
    pub checked_revisions: usize,
    pub missing: Vec<String>,
    pub corrupt: Vec<String>,
    pub orphan_bodies: Vec<String>,
    pub temporary_files: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct VectorHit {
    pub document_id: String,
    pub revision: i64,
    pub score: f64,
    pub citation: Citation,
}

#[derive(Debug, Clone)]
pub struct Store {
    vault: PathBuf,
    vault_id: String,
    project: PathBuf,
    project_id: String,
    access: Access,
    /// Keep one connection alive; cloned in-process handles serialize access to it.
    connection: Arc<Mutex<Connection>>,
    execution_origin: Option<governance::ExecutionOrigin>,
    #[cfg(test)]
    failpoint: Option<Failpoint>,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failpoint {
    AfterPublish,
    AfterCommit,
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn validate_id(id: &str) -> Result<()> {
    let upper = id.to_ascii_uppercase();
    let windows_reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ["COM", "LPT"].iter().any(|prefix| {
            upper.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.len() == 1 && matches!(suffix.as_bytes()[0], b'1'..=b'9')
            })
        });
    if id.is_empty()
        || id.len() > 80
        || windows_reserved
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err(Error::InvalidInput(
            "IDs must be 1–80 ASCII letters, digits, '-' or '_'".into(),
        ));
    }
    Ok(())
}

fn contained(path: &Path, root: &Path) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    if !path.starts_with(root) {
        return Err(Error::ScopeDenied);
    }
    Ok(path)
}

/// Publish complete, flushed content without replacing an existing immutable file.
/// A filesystem without hard-link support fails explicitly instead of exposing partial content.
fn publish(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::InvalidInput("missing parent".into()))?;
    let temporary = parent.join(format!(".publish-{}.tmp", Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        match fs::hard_link(&temporary, path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::read(path)? == bytes {
                    Ok(())
                } else {
                    Err(Error::Integrity(
                        "immutable file already exists with different content".into(),
                    ))
                }
            }
            Err(error) => Err(error.into()),
        }
    })();
    let cleanup = fs::remove_file(&temporary);
    result?;
    cleanup?;
    Ok(())
}

impl Store {
    pub fn create(
        vault: impl AsRef<Path>,
        project_id: &str,
        name: &str,
        allow_cloud: bool,
    ) -> Result<Self> {
        validate_id(project_id)?;
        if name.trim().is_empty() || name.len() > 256 {
            return Err(Error::InvalidInput(
                "project name must be 1–256 bytes".into(),
            ));
        }
        let vault = vault.as_ref();
        fs::create_dir_all(vault)?;
        let vault = vault.canonicalize()?;
        let marker = vault.join("vault.json");
        if !marker.exists() {
            if fs::read_dir(&vault)?.next().is_some() {
                return Err(Error::InvalidInput(
                    "a new vault directory must be empty".into(),
                ));
            }
            let info = VaultInfo {
                format_version: FORMAT,
                vault_id: Uuid::new_v4().to_string(),
            };
            publish(&marker, &serde_json::to_vec_pretty(&info)?)?;
        }
        let marker = contained(&marker, &vault)?;
        let info: VaultInfo = serde_json::from_slice(&fs::read(&marker)?)?;
        if info.format_version != FORMAT {
            return Err(Error::UnsupportedFormat(info.format_version));
        }
        let projects = vault.join("projects");
        fs::create_dir_all(&projects)?;
        let projects = contained(&projects, &vault)?;
        let project = projects.join(project_id);
        fs::create_dir(&project)?;
        fs::create_dir(project.join("bodies"))?;
        let mut connection = Connection::open(project.join("project.sqlite"))?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(include_str!("schema.sql"))?;
        transaction.execute(
            "INSERT INTO project(singleton, project_id, name, allow_cloud) VALUES(1, ?1, ?2, ?3)",
            params![project_id, name, allow_cloud],
        )?;
        transaction.commit()?;
        Self::open(&vault, project_id, Access::LocalReview)
    }

    pub fn open(vault: impl AsRef<Path>, project_id: &str, access: Access) -> Result<Self> {
        validate_id(project_id)?;
        let vault = vault.as_ref().canonicalize()?;
        let marker = contained(&vault.join("vault.json"), &vault)?;
        let info: VaultInfo = serde_json::from_slice(&fs::read(marker)?)?;
        if info.format_version != FORMAT {
            return Err(Error::UnsupportedFormat(info.format_version));
        }
        let project = contained(&vault.join("projects").join(project_id), &vault)?;
        let mut connection = Self::open_connection(&project, access)?;
        let bound: String =
            connection.query_row("SELECT project_id FROM project", [], |row| row.get(0))?;
        if bound != project_id {
            return Err(Error::ScopeDenied);
        }
        if access != Access::ReadOnly {
            m1::migrate(&mut connection)?;
            m2::migrate(&mut connection)?;
        }
        let format: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !(1..=9).contains(&format) {
            return Err(Error::UnsupportedFormat(format));
        }
        let store = Self {
            vault,
            vault_id: info.vault_id,
            project,
            project_id: project_id.to_owned(),
            access,
            connection: Arc::new(Mutex::new(connection)),
            execution_origin: None,
            #[cfg(test)]
            failpoint: None,
        };
        if access != Access::ReadOnly {
            m3::migrate(&store)?;
            annotations::migrate(&store)?;
            proposals::migrate(&store)?;
            annotations::migrate_selections(&store)?;
            retrieval_purposes::migrate(&store)?;
            governance::migrate(&store)?;
        }
        Ok(store)
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    pub fn vault_id(&self) -> &str {
        &self.vault_id
    }

    pub fn check_scope(&self, project_id: &str) -> Result<()> {
        if project_id != self.project_id {
            return Err(Error::ScopeDenied);
        }
        Ok(())
    }

    fn require_write(&self) -> Result<()> {
        if self.access == Access::ReadOnly {
            return Err(Error::ReadOnly);
        }
        Ok(())
    }

    fn open_connection(project: &Path, access: Access) -> Result<Connection> {
        let database = contained(&project.join("project.sqlite"), project)?;
        let flags = if access == Access::ReadOnly {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        };
        let connection = Connection::open_with_flags(database, flags)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        if access != Access::ReadOnly {
            connection.pragma_update(None, "synchronous", "FULL")?;
        }
        Ok(connection)
    }

    fn connect(&self) -> Result<MutexGuard<'_, Connection>> {
        self.connection
            .lock()
            .map_err(|_| Error::Integrity("database connection lock was poisoned".into()))
    }

    fn citation(&self, id: &str, revision: i64, content_hash: &str) -> Citation {
        Citation {
            project_id: self.project_id.clone(),
            document_id: id.to_owned(),
            revision,
            content_hash: content_hash.to_owned(),
            uri: format!(
                "plan://project/{}/document/{id}/revision/{revision}",
                self.project_id
            ),
        }
    }

    fn body_path(&self, id: &str, content_hash: &str) -> Result<PathBuf> {
        validate_id(id)?;
        if content_hash.len() != 64 || !content_hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Integrity("invalid content hash".into()));
        }
        Ok(self
            .project
            .join("bodies")
            .join(id)
            .join(format!("{content_hash}.md")))
    }

    fn read_body(&self, id: &str, content_hash: &str) -> Result<String> {
        if let Some(staged) = self
            .execution_origin
            .as_ref()
            .and_then(|origin| origin.staged_bodies.as_ref())
        {
            if let Some(body) = staged
                .lock()
                .map_err(|_| Error::Integrity("preflight body lock poisoned".into()))?
                .get(&(id.to_owned(), content_hash.to_owned()))
            {
                return Ok(body.clone());
            }
        }
        let path = contained(&self.body_path(id, content_hash)?, &self.project)?;
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take((MAX_BODY_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BODY_BYTES || hash(&bytes) != content_hash {
            return Err(Error::Integrity(format!("body hash mismatch for {id}")));
        }
        String::from_utf8(bytes)
            .map_err(|_| Error::Integrity(format!("invalid UTF-8 body for {id}")))
    }

    fn check_request_on(
        &self,
        connection: &Connection,
        request: &PutDocument,
        payload_hash: &str,
    ) -> Result<Option<Receipt>> {
        let replay: Option<(String, String)> = connection
            .query_row(
                "SELECT payload_hash, receipt FROM events WHERE request_key = ?1",
                [&request.idempotency_key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((previous_hash, receipt)) = replay {
            if previous_hash != payload_hash {
                return Err(Error::IdempotencyConflict);
            }
            return Ok(Some(serde_json::from_str(&receipt)?));
        }
        self.check_document_version_on(connection, request)?;
        Ok(None)
    }

    fn check_document_version_on(
        &self,
        connection: &Connection,
        request: &PutDocument,
    ) -> Result<()> {
        let current: Option<(i64, String, String)> = connection
            .query_row(
                "SELECT current_revision, status, kind FROM documents WHERE id = ?1",
                [&request.document_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let current_revision = current.as_ref().map_or(0, |item| item.0);
        if current_revision != request.expected_revision {
            return Err(Error::RevisionConflict {
                expected: request.expected_revision,
                current: current_revision,
            });
        }
        if let Some((_, status, kind)) = current {
            if self.access == Access::DraftWrite
                && self.execution_origin.is_none()
                && !["draft", "proposed", "archived"].contains(&status.as_str())
            {
                return Err(Error::ReviewRequired);
            }
            if kind != request.kind {
                return Err(Error::InvalidInput("document kind is immutable".into()));
            }
        }
        Ok(())
    }

    fn validate_document_request(&self, request: &PutDocument) -> Result<()> {
        self.require_write()?;
        validate_id(&request.document_id)?;
        if request.title.trim().is_empty()
            || request.title.len() > 256
            || request.body.len() > MAX_BODY_BYTES
            || request.idempotency_key.is_empty()
            || request.idempotency_key.len() > 128
            || request
                .source
                .as_ref()
                .is_some_and(|source| source.len() > 1024)
            || !(0..i64::MAX).contains(&request.expected_revision)
            || ![
                "design",
                "constraint",
                "decision",
                "requirement",
                "module",
                "milestone",
                "task",
                "evidence",
            ]
            .contains(&request.kind.as_str())
            || ![
                "draft",
                "proposed",
                "accepted",
                "superseded",
                "archived",
                "rejected",
            ]
            .contains(&request.status.as_str())
        {
            return Err(Error::InvalidInput(
                "invalid document fields or size".into(),
            ));
        }
        if self.access == Access::DraftWrite
            && self.execution_origin.is_none()
            && !["draft", "proposed", "archived"].contains(&request.status.as_str())
        {
            return Err(Error::ReviewRequired);
        }
        Ok(())
    }

    fn publish_document(&self, request: &PutDocument) -> Result<String> {
        let content_hash = hash(request.body.as_bytes());
        if let Some(staged) = self
            .execution_origin
            .as_ref()
            .and_then(|origin| origin.staged_bodies.as_ref())
        {
            staged
                .lock()
                .map_err(|_| Error::Integrity("preflight body lock poisoned".into()))?
                .insert(
                    (request.document_id.clone(), content_hash.clone()),
                    request.body.clone(),
                );
            return Ok(content_hash);
        }
        let bodies = contained(&self.project.join("bodies"), &self.project)?;
        let directory = bodies.join(&request.document_id);
        fs::create_dir_all(&directory)?;
        contained(&directory, &self.project)?;
        publish(
            &self.body_path(&request.document_id, &content_hash)?,
            request.body.as_bytes(),
        )?;
        Ok(content_hash)
    }

    pub fn put_document(&self, request: &PutDocument) -> Result<Receipt> {
        self.validate_document_request(request)?;
        let payload_hash = hash(&serde_json::to_vec(request)?);
        {
            let mut connection = self.connect()?;
            let transaction = connection.transaction()?;
            if let Some(receipt) = self.check_request_on(&transaction, request, &payload_hash)? {
                return Ok(receipt);
            }
        }
        let content_hash = self.publish_document(request)?;
        #[cfg(test)]
        if self.failpoint == Some(Failpoint::AfterPublish) {
            std::process::exit(86);
        }

        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(receipt) = self.check_request_on(&transaction, request, &payload_hash)? {
            return Ok(receipt);
        }
        let sequence: i64 =
            transaction.query_row("SELECT sequence+1 FROM project", [], |row| row.get(0))?;
        let receipt = self.write_document_on(&transaction, request, &content_hash, sequence)?;
        transaction.execute("UPDATE project SET sequence = ?1", [sequence])?;
        transaction.execute(
            "INSERT INTO events(sequence, request_key, payload_hash, receipt, created_at) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![sequence, request.idempotency_key, payload_hash, serde_json::to_string(&receipt)?, now()],
        )?;
        transaction.commit()?;
        #[cfg(test)]
        if self.failpoint == Some(Failpoint::AfterCommit) {
            std::process::exit(87);
        }
        Ok(receipt)
    }

    fn write_document_on(
        &self,
        transaction: &Connection,
        request: &PutDocument,
        content_hash: &str,
        sequence: i64,
    ) -> Result<Receipt> {
        self.check_document_version_on(transaction, request)?;
        let revision = request.expected_revision + 1;
        transaction.execute(
            "INSERT INTO documents(id, title, kind, status, current_revision) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title, status=excluded.status, current_revision=excluded.current_revision",
            params![request.document_id, request.title, request.kind, request.status, revision],
        )?;
        transaction.execute(
            "INSERT INTO document_revisions(document_id, revision, title, kind, status, content_hash, source, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![request.document_id, revision, request.title, request.kind, request.status, content_hash, request.source, now()],
        )?;
        // New documents have no old FTS rows; the UNINDEXED ID lookup scans the virtual table.
        if request.expected_revision > 0 {
            transaction.execute(
                "DELETE FROM document_fts WHERE document_id = ?1",
                [&request.document_id],
            )?;
        }
        let tokens = search::index_text(&format!(
            "{} {} {}",
            request.document_id, request.title, request.body
        ));
        transaction.execute(
            "INSERT INTO document_fts(document_id, revision, tokens) VALUES(?1, ?2, ?3)",
            params![request.document_id, revision, tokens],
        )?;
        m3::index_document_on(
            transaction,
            &request.document_id,
            revision,
            &request.title,
            &request.body,
            request.expected_revision > 0,
        )?;
        let receipt = Receipt {
            project_id: self.project_id.clone(),
            document_id: request.document_id.clone(),
            revision,
            project_sequence: sequence,
            content_hash: content_hash.into(),
        };
        self.record_review_on(transaction, request, revision)?;
        Ok(receipt)
    }

    fn get_on(&self, connection: &Connection, id: &str, revision: Option<i64>) -> Result<Document> {
        validate_id(id)?;
        let (current_revision, current_status): (i64, String) = connection
            .query_row(
                "SELECT current_revision, status FROM documents WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound)?;
        let revision = match revision {
            Some(revision) if revision > 0 => revision,
            Some(_) => return Err(Error::InvalidInput("invalid revision".into())),
            None => current_revision,
        };
        let (title, kind, status, content_hash, source): (String, String, String, String, Option<String>) = connection.query_row(
            "SELECT title, kind, status, content_hash, source FROM document_revisions WHERE document_id = ?1 AND revision = ?2",
            params![id, revision],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        ).optional()?.ok_or_else(|| {
            if revision == current_revision { Error::Integrity(format!("missing current revision for {id}")) }
            else { Error::NotFound }
        })?;
        let body = self
            .read_body(id, &content_hash)
            .map_err(|error| match error {
                Error::Io(io) if io.kind() == std::io::ErrorKind::NotFound => {
                    Error::Integrity(format!("missing body for {id}"))
                }
                other => other,
            })?;
        let reviewed_revision = self.reviewed_revision_on(connection, id)?;
        let review_state = match reviewed_revision {
            Some(_) if self.revision_reviewed_on(connection, id, revision)? => "reviewed",
            Some(_) => "changed_since_review",
            None => "unknown",
        }
        .to_owned();
        Ok(Document {
            document_id: id.to_owned(),
            title,
            kind,
            status,
            revision,
            current_revision,
            current_status,
            is_current: revision == current_revision,
            source,
            body,
            citation: self.citation(id, revision, &content_hash),
            reviewed_revision,
            review_state,
        })
    }

    pub fn get_document(&self, id: &str, revision: Option<i64>) -> Result<Document> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        self.get_on(&transaction, id, revision)
    }

    fn search_on(
        &self,
        connection: &Connection,
        query: &str,
        limit: usize,
        include_history_states: bool,
    ) -> Result<Vec<SearchHit>> {
        self.search_filtered_on(connection, query, limit, include_history_states, "1=1")
    }

    fn search_filtered_on(
        &self,
        connection: &Connection,
        query: &str,
        limit: usize,
        include_history_states: bool,
        scope_filter: &str,
    ) -> Result<Vec<SearchHit>> {
        if query.trim().is_empty() || query.len() > 1024 || !(1..=50).contains(&limit) {
            return Err(Error::InvalidInput(
                "search needs a query up to 1024 bytes and limit 1–50".into(),
            ));
        }
        let state_filter = if include_history_states {
            "1=1"
        } else {
            ACTIVE
        };
        let filter = format!("({state_filter}) AND ({scope_filter})");
        let mut ids = Vec::new();
        let mut exact = connection.prepare(&format!("SELECT d.id FROM documents d WHERE (d.id = ?1 OR d.title = ?1) AND {filter} ORDER BY d.id LIMIT ?2"))?;
        for row in exact.query_map(params![query, limit as i64], |row| row.get::<_, String>(0))? {
            ids.push(row?);
        }
        let matches = search::match_query(query);
        if !matches.is_empty() {
            let mut statement = connection.prepare(&format!(
                "SELECT d.id FROM document_fts JOIN documents d ON d.id=document_fts.document_id
                 AND d.current_revision=document_fts.revision WHERE document_fts MATCH ?1 AND {filter}
                 ORDER BY bm25(document_fts), d.id LIMIT ?2"
            ))?;
            for row in statement.query_map(params![matches, limit as i64], |row| {
                row.get::<_, String>(0)
            })? {
                let id = row?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids.into_iter()
            .take(limit)
            .map(|id| {
                let document = self.get_on(connection, &id, None)?;
                Ok(SearchHit {
                    document_id: id,
                    title: document.title,
                    kind: document.kind,
                    status: document.status,
                    excerpt: document.body.chars().take(240).collect(),
                    citation: document.citation,
                })
            })
            .collect()
    }

    pub fn search(
        &self,
        query: &str,
        limit: usize,
        include_history_states: bool,
    ) -> Result<Vec<SearchHit>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        self.search_on(&transaction, query, limit, include_history_states)
    }

    pub fn context(&self, query: &str, limit: usize) -> Result<Context> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let sequence =
            transaction.query_row("SELECT sequence FROM project", [], |row| row.get(0))?;
        let mut statement = transaction.prepare("SELECT id FROM documents WHERE kind IN ('constraint', 'decision') AND status='accepted' ORDER BY kind, id")?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mandatory = ids
            .iter()
            .map(|id| self.get_on(&transaction, id, None))
            .collect::<Result<Vec<_>>>()?;
        let relevant = self
            .search_on(&transaction, query, limit, false)?
            .into_iter()
            .filter(|hit| !ids.contains(&hit.document_id))
            .collect();
        Ok(Context {
            project_id: self.project_id.clone(), project_sequence: sequence, mandatory, relevant,
            mode: "lexical_only",
            warnings: vec!["Legacy document-only context. Use MCP context_get on schema 3 for task dependencies, handoff freshness and conservative budgeting. Worktree overlays are unavailable."],
        })
    }

    pub fn bootstrap(&self) -> Result<serde_json::Value> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let (name, sequence, allow_cloud): (String, i64, bool) = transaction.query_row(
            "SELECT name, sequence, allow_cloud FROM project",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let count: i64 =
            transaction.query_row("SELECT count(*) FROM documents", [], |row| row.get(0))?;
        let version: i64 =
            transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let index = if version >= 4 {
            self.index_status_on(&transaction)?
        } else {
            serde_json::Value::Null
        };
        Ok(serde_json::json!({
            "project_id": self.project_id, "name": name, "project_sequence": sequence,
            "document_count": count, "format_version": FORMAT, "schema_version": version, "phase": if version>=4{"M3"}else{"M2"},
            "read_only": self.access == Access::ReadOnly, "allow_cloud": allow_cloud,
            "retrieval_mode": "lexical_only",
            "plan_authority":"vault_revision","external_files_auto_synced":false,
            "index":index,"hybrid_available":version>=4 && index["active_generation"].is_string(),
            "task_management_available":transaction.pragma_query_value(None,"user_version",|row|row.get::<_,i64>(0))?>=3,
            "scope":"project","executes_code":false,"annotations_available":version>=5,"proposals_available":version>=6,"selection_annotations_available":version>=7,"retrieval_purposes_available":version>=8,"capability_docs_version":guide::CAPABILITY_DOCS_VERSION,
            "governed_operations_available":version>=9,"human_review_revision_available":version>=9,
            "instructions": "Read agent_guide and context_get before work. Expand deferred mandatory content when needs_expansion=true. Preserve revision citations. When proposals_available, check relevant proposal status; pending candidates are not active plans. Task execution state is separate from document/proposal review. Save one handoff as the final changes_apply operation; standalone handoff_record is an alternative, not another summary. Writes require expected_revision and an idempotency_key. Old schemas need one writable open to enable newer features."
        }))
    }

    pub fn audit(&self) -> Result<IntegrityReport> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let check: String =
            transaction.pragma_query_value(None, "integrity_check", |row| row.get(0))?;
        let revisions = proposals::body_references(&transaction)?;
        let foreign_keys_ok = transaction
            .prepare("PRAGMA foreign_key_check")?
            .query([])?
            .next()?
            .is_none();
        let mut report = IntegrityReport {
            database_ok: check == "ok" && foreign_keys_ok,
            checked_revisions: transaction.query_row(
                "SELECT count(*) FROM document_revisions",
                [],
                |row| row.get::<_, i64>(0),
            )? as usize,
            missing: Vec::new(),
            corrupt: Vec::new(),
            orphan_bodies: Vec::new(),
            temporary_files: Vec::new(),
        };
        let mut known = HashSet::new();
        let mut dangling = transaction.prepare("SELECT d.id FROM documents d LEFT JOIN document_revisions r ON r.document_id=d.id AND r.revision=d.current_revision WHERE r.document_id IS NULL")?;
        for row in dangling.query_map([], |row| row.get::<_, String>(0))? {
            report.corrupt.push(row?);
        }
        let version: i64 = transaction.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version >= 2 {
            let mut dangling_relations = transaction.prepare("SELECT r.id FROM relations r LEFT JOIN relation_revisions v ON v.relation_id=r.id AND v.revision=r.current_revision WHERE v.relation_id IS NULL OR r.source_id<>v.source_id OR r.target_id<>v.target_id OR r.kind<>v.kind OR r.active<>v.active")?;
            for row in dangling_relations.query_map([], |r| r.get::<_, String>(0))? {
                report.corrupt.push(format!("relation:{}", row?));
            }
        }
        if version >= 3 {
            m2::audit_metadata(self, &transaction, &mut report)?;
        }
        if version >= 4 {
            m3::audit(self, &transaction, &mut report)?;
        }
        if version >= 5 {
            annotations::audit_annotations(self, &transaction, &mut report)?;
        }
        if version >= 6 {
            proposals::audit_proposals(self, &transaction, &mut report)?;
        }
        if version >= 8 {
            retrieval_purposes::audit(&transaction, &mut report)?;
        }
        for (id, content_hash) in revisions {
            known.insert(format!("{id}/{content_hash}.md"));
            match self.read_body(&id, &content_hash) {
                Ok(_) => {}
                Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                    report.missing.push(id)
                }
                Err(Error::Integrity(_)) => report.corrupt.push(id),
                Err(error) => return Err(error),
            }
        }
        let bodies = contained(&self.project.join("bodies"), &self.project)?;
        for directory in fs::read_dir(bodies)? {
            let directory = directory?;
            if !directory.file_type()?.is_dir() {
                continue;
            }
            let path = contained(&directory.path(), &self.project)?;
            for file in fs::read_dir(path)? {
                let file = file?;
                let relative = format!(
                    "{}/{}",
                    directory.file_name().to_string_lossy(),
                    file.file_name().to_string_lossy()
                );
                if file.path().extension().is_some_and(|ext| ext == "tmp") {
                    report.temporary_files.push(relative);
                } else if file.path().extension().is_some_and(|ext| ext == "md")
                    && !known.contains(&relative)
                {
                    report.orphan_bodies.push(relative);
                }
            }
        }
        Ok(report)
    }

    pub fn backup(&self, output: impl AsRef<Path>) -> Result<serde_json::Value> {
        let output = output.as_ref();
        fs::create_dir(output)?;
        let project = output.join("projects").join(&self.project_id);
        fs::create_dir_all(project.join("bodies"))?;
        let source = self.connect()?;
        source.backup("main", project.join("project.sqlite"), None)?;
        let snapshot = Connection::open_with_flags(
            project.join("project.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let sequence: i64 =
            snapshot.query_row("SELECT sequence FROM project", [], |row| row.get(0))?;
        let bodies = proposals::body_references(&snapshot)?;
        for (id, content_hash) in &bodies {
            let body = self.read_body(id, content_hash)?;
            let directory = project.join("bodies").join(id);
            fs::create_dir_all(&directory)?;
            publish(
                &directory.join(format!("{content_hash}.md")),
                body.as_bytes(),
            )?;
        }
        let activity = self.backup_activity(&project)?;
        let manifest = serde_json::json!({"format_version": FORMAT, "project_id": self.project_id, "project_sequence": sequence, "bodies": bodies, "created_at": now(), "agent_activity": activity});
        publish(
            &output.join("backup-manifest.json"),
            &serde_json::to_vec_pretty(&manifest)?,
        )?;
        publish(
            &output.join("vault.json"),
            &fs::read(self.vault.join("vault.json"))?,
        )?;
        Ok(manifest)
    }

    pub fn create_generation(&self, space: &EmbeddingSpace) -> Result<String> {
        self.require_write()?;
        let connection = self.connect()?;
        let allow_cloud: bool =
            connection.query_row("SELECT allow_cloud FROM project", [], |row| row.get(0))?;
        space.validate(allow_cloud)?;
        let id = Uuid::new_v4().to_string();
        connection.execute(
            "INSERT INTO embedding_generations(id, space) VALUES(?1, ?2)",
            params![id, serde_json::to_string(space)?],
        )?;
        Ok(id)
    }

    fn generation_on(connection: &Connection, id: &str, expected: &EmbeddingSpace) -> Result<()> {
        let stored: String = connection
            .query_row(
                "SELECT space FROM embedding_generations WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::ModelMismatch)?;
        if serde_json::from_str::<EmbeddingSpace>(&stored)? != *expected {
            return Err(Error::ModelMismatch);
        }
        Ok(())
    }

    pub fn put_vector(
        &self,
        generation: &str,
        space: &EmbeddingSpace,
        id: &str,
        revision: i64,
        vector: &[f32],
    ) -> Result<()> {
        self.require_write()?;
        validate_vector(vector, space.dimensions)?;
        let mut connection = self.connect()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::generation_on(&transaction, generation, space)?;
        let current = self.get_on(&transaction, id, None)?;
        if current.revision != revision {
            return Err(Error::RevisionConflict {
                expected: revision,
                current: current.revision,
            });
        }
        let bytes: Vec<u8> = vector
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        transaction.execute("INSERT INTO vectors(generation_id, document_id, revision, embedding) VALUES(?1, ?2, ?3, ?4)
            ON CONFLICT(generation_id, document_id, revision) DO UPDATE SET embedding=excluded.embedding", params![generation, id, revision, bytes])?;
        transaction.commit()?;
        Ok(())
    }

    pub fn vector_search(
        &self,
        generation: &str,
        space: &EmbeddingSpace,
        query: &[f32],
        limit: usize,
    ) -> Result<Vec<VectorHit>> {
        validate_vector(query, space.dimensions)?;
        if !(1..=50).contains(&limit) {
            return Err(Error::InvalidInput("limit must be 1–50".into()));
        }
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        Self::generation_on(&transaction, generation, space)?;
        let mut statement = transaction.prepare(&format!(
            "SELECT v.document_id, v.revision, v.embedding, r.content_hash FROM vectors v
            JOIN documents d ON d.id=v.document_id AND d.current_revision=v.revision
            JOIN document_revisions r ON r.document_id=v.document_id AND r.revision=v.revision
            WHERE v.generation_id=?1 AND {ACTIVE}"
        ))?;
        let mut hits = Vec::new();
        let rows = statement.query_map([generation], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (id, revision, bytes, content_hash) = row?;
            if bytes.len() != space.dimensions * 4 {
                return Err(Error::Integrity("invalid stored vector size".into()));
            }
            let vector: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|chunk| f32::from_le_bytes(chunk.try_into().expect("four-byte chunk")))
                .collect();
            validate_vector(&vector, space.dimensions)
                .map_err(|_| Error::Integrity("invalid stored vector".into()))?;
            hits.push(VectorHit {
                document_id: id.clone(),
                revision,
                score: cosine(query, &vector),
                citation: self.citation(&id, revision, &content_hash),
            });
        }
        hits.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then(left.document_id.cmp(&right.document_id))
        });
        hits.truncate(limit);
        Ok(hits)
    }
}

#[cfg(test)]
mod tests;
