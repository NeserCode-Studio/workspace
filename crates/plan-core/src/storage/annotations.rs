use super::*;
use serde_json::{json, Value};

pub(super) fn migrate(store: &Store) -> Result<()> {
    let mut connection = store.connect()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    match version {
        4 => tx.execute_batch(include_str!("../migration-v5.sql"))?,
        5..=9 => (),
        other => return Err(Error::UnsupportedFormat(other)),
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn migrate_selections(store: &Store) -> Result<()> {
    let mut connection = store.connect()?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
        6 => tx.execute_batch(include_str!("../migration-v7.sql"))?,
        7..=9 => (),
        other => return Err(Error::UnsupportedFormat(other)),
    }
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextSelection {
    pub source_start: usize,
    pub source_end: usize,
    pub text_start: usize,
    pub text_end: usize,
    pub quote: String,
}

impl TextSelection {
    fn validate(&self, body: &str) -> Result<()> {
        if self.source_start >= self.source_end
            || body.get(self.source_start..self.source_end).is_none()
            || self.text_start >= self.text_end
            || self.text_end > MAX_BODY_BYTES * 4
            || self.quote.trim().is_empty()
            || self.quote.len() > 8192
            || self.quote.encode_utf16().count() != self.text_end - self.text_start
        {
            return Err(Error::InvalidInput(
                "invalid rendered-text selection or UTF-8 source range".into(),
            ));
        }
        Ok(())
    }
}

fn require_annotations(connection: &Connection) -> Result<()> {
    if connection.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 5 {
        return Err(Error::MigrationRequired);
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnnotationAction {
    CreateSelection {
        document_id: String,
        document_revision: i64,
        proposal_id: Option<String>,
        selection: TextSelection,
        body: String,
    },
    Create {
        document_id: String,
        document_revision: i64,
        quote: Option<String>,
        body: String,
    },
    Reply {
        body: String,
        changes: Vec<DocumentReference>,
    },
    Resolve,
    Reopen,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnnotationMutation {
    pub thread_id: String,
    pub expected_revision: i64,
    #[serde(flatten)]
    pub action: AnnotationAction,
}

impl<'de> Deserialize<'de> for AnnotationMutation {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
        enum Input {
            CreateSelection {
                thread_id: String,
                expected_revision: i64,
                document_id: String,
                document_revision: i64,
                proposal_id: Option<String>,
                selection: TextSelection,
                body: String,
            },
            Create {
                thread_id: String,
                expected_revision: i64,
                document_id: String,
                document_revision: i64,
                quote: Option<String>,
                body: String,
            },
            Reply {
                thread_id: String,
                expected_revision: i64,
                body: String,
                changes: Vec<DocumentReference>,
            },
            Resolve {
                thread_id: String,
                expected_revision: i64,
            },
            Reopen {
                thread_id: String,
                expected_revision: i64,
            },
        }
        let (thread_id, expected_revision, action) = match Input::deserialize(deserializer)? {
            Input::CreateSelection {
                thread_id,
                expected_revision,
                document_id,
                document_revision,
                proposal_id,
                selection,
                body,
            } => (
                thread_id,
                expected_revision,
                AnnotationAction::CreateSelection {
                    document_id,
                    document_revision,
                    proposal_id,
                    selection,
                    body,
                },
            ),
            Input::Create {
                thread_id,
                expected_revision,
                document_id,
                document_revision,
                quote,
                body,
            } => (
                thread_id,
                expected_revision,
                AnnotationAction::Create {
                    document_id,
                    document_revision,
                    quote,
                    body,
                },
            ),
            Input::Reply {
                thread_id,
                expected_revision,
                body,
                changes,
            } => (
                thread_id,
                expected_revision,
                AnnotationAction::Reply { body, changes },
            ),
            Input::Resolve {
                thread_id,
                expected_revision,
            } => (thread_id, expected_revision, AnnotationAction::Resolve),
            Input::Reopen {
                thread_id,
                expected_revision,
            } => (thread_id, expected_revision, AnnotationAction::Reopen),
        };
        Ok(Self {
            thread_id,
            expected_revision,
            action,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotationThread {
    pub thread_id: String,
    pub document_id: String,
    pub document_revision: i64,
    pub quote: Option<String>,
    pub status: String,
    pub revision: i64,
    pub updated_sequence: i64,
    pub subject: String,
    pub proposal_id: Option<String>,
    pub selection: Option<TextSelection>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationListRequest {
    pub document_id: Option<String>,
    pub proposal_id: Option<String>,
    pub status: Option<String>,
    pub since_sequence: Option<i64>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    project_id: String,
    sequence: i64,
    document_id: Option<String>,
    #[serde(default)]
    proposal_id: Option<String>,
    status: Option<String>,
    since: i64,
    after_sequence: i64,
    after_id: String,
}

fn read_thread(connection: &Connection, id: &str) -> Result<AnnotationThread> {
    let extra = selection_columns(connection)?;
    connection.query_row(
        &format!("SELECT id,document_id,document_revision,quote,status,current_revision,updated_sequence,COALESCE((SELECT substr(body,1,120) FROM annotation_entries WHERE thread_id=annotation_threads.id AND revision=1),''),{extra} FROM annotation_threads WHERE id=?1"),
        [id], thread_row,
    ).optional()?.ok_or(Error::NotFound)
}

fn selection_columns(connection: &Connection) -> Result<&'static str> {
    Ok(
        if connection.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? >= 7 {
            "proposal_id,selection"
        } else {
            "NULL,NULL"
        },
    )
}

fn thread_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AnnotationThread> {
    Ok(AnnotationThread {
        thread_id: row.get(0)?,
        document_id: row.get(1)?,
        document_revision: row.get(2)?,
        quote: row.get(3)?,
        status: row.get(4)?,
        revision: row.get(5)?,
        updated_sequence: row.get(6)?,
        subject: row.get(7)?,
        proposal_id: row.get(8)?,
        selection: row
            .get::<_, Option<String>>(9)?
            .map(|text| {
                serde_json::from_str(&text).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        9,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })
            })
            .transpose()?,
    })
}

impl Store {
    pub fn annotation_list(&self, request: &AnnotationListRequest) -> Result<Value> {
        let limit = request.limit.unwrap_or(30);
        let since = request.since_sequence.unwrap_or(0);
        if !(1..=100).contains(&limit)
            || since < 0
            || request
                .status
                .as_deref()
                .is_some_and(|s| !["open", "resolved"].contains(&s))
            || request.cursor.as_ref().is_some_and(|s| s.len() > 2048)
        {
            return Err(Error::InvalidInput(
                "invalid annotation filters, cursor or limit".into(),
            ));
        }
        if let Some(id) = &request.document_id {
            validate_id(id)?;
        }
        if let Some(id) = &request.proposal_id {
            validate_id(id)?;
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        require_annotations(&tx)?;
        let sequence: i64 = tx.query_row("SELECT sequence FROM project", [], |r| r.get(0))?;
        let (after_sequence, after_id) = if let Some(encoded) = &request.cursor {
            let cursor: Cursor = serde_json::from_str(encoded)?;
            if cursor.project_id != self.project_id
                || cursor.document_id != request.document_id
                || cursor.proposal_id != request.proposal_id
                || cursor.status != request.status
                || cursor.since != since
            {
                return Err(Error::InvalidInput(
                    "annotation cursor does not match scope or filters".into(),
                ));
            }
            if cursor.sequence != sequence {
                return Err(Error::SequenceConflict {
                    expected: cursor.sequence,
                    current: sequence,
                });
            }
            (cursor.after_sequence, cursor.after_id)
        } else {
            (since, String::new())
        };
        let extra = selection_columns(&tx)?;
        let proposal_column = if extra == "NULL,NULL" {
            "NULL"
        } else {
            "proposal_id"
        };
        let proposal_filter = if request.proposal_id.is_some() {
            format!("{proposal_column}=?7")
        } else {
            "?7 IS NULL".into()
        };
        let document_filter = if request.document_id.is_some() {
            "document_id=?2"
        } else {
            "?2 IS NULL"
        };
        let status_filter = if request.status.is_some() {
            "status=?3"
        } else {
            "?3 IS NULL"
        };
        let mut statement = tx.prepare(&format!(
            "SELECT id,document_id,document_revision,quote,status,current_revision,updated_sequence,COALESCE((SELECT substr(body,1,120) FROM annotation_entries WHERE thread_id=annotation_threads.id AND revision=1),''),{extra} FROM annotation_threads WHERE updated_sequence>?1 AND ({document_filter}) AND ({status_filter}) AND (updated_sequence>?4 OR (updated_sequence=?4 AND id>?5)) AND ({proposal_filter}) ORDER BY updated_sequence,id LIMIT ?6"
        ))?;
        let mut items = statement
            .query_map(
                params![
                    since,
                    request.document_id,
                    request.status,
                    after_sequence,
                    after_id,
                    (limit + 1) as i64,
                    request.proposal_id
                ],
                thread_row,
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let has_more = items.len() > limit;
        items.truncate(limit);
        let next_cursor = if has_more {
            let last = items.last().expect("nonempty page");
            Some(serde_json::to_string(&Cursor {
                project_id: self.project_id.clone(),
                sequence,
                document_id: request.document_id.clone(),
                proposal_id: request.proposal_id.clone(),
                status: request.status.clone(),
                since,
                after_sequence: last.updated_sequence,
                after_id: last.thread_id.clone(),
            })?)
        } else {
            None
        };
        Ok(
            json!({"project_sequence":sequence,"items":items,"has_more":has_more,"next_cursor":next_cursor}),
        )
    }

    pub fn annotation_get(&self, id: &str, after_revision: i64, limit: usize) -> Result<Value> {
        validate_id(id)?;
        if after_revision < 0 || !(1..=100).contains(&limit) {
            return Err(Error::InvalidInput(
                "invalid annotation revision or limit".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        require_annotations(&tx)?;
        let thread = read_thread(&tx, id)?;
        let (source_body, source_citation) = self.annotation_source(&tx, &thread)?;
        let current_revision: i64 = tx
            .query_row(
                "SELECT current_revision FROM documents WHERE id=?1",
                [&thread.document_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let mut statement = tx.prepare("SELECT revision,kind,body,changes,actor,origin,project_sequence,created_at FROM annotation_entries WHERE thread_id=?1 AND revision>?2 ORDER BY revision LIMIT ?3")?;
        let entries = statement.query_map(params![id, after_revision, limit as i64], |row| {
            Ok((row.get::<_,i64>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,String>(4)?,row.get::<_,String>(5)?,row.get::<_,i64>(6)?,row.get::<_,i64>(7)?))
        })?.map(|row| -> Result<Value> {
            let (revision,kind,body,changes,actor,origin,sequence,created_at) = row?;
            let changes: Vec<DocumentReference> = serde_json::from_str(&changes)?;
            Ok(json!({"revision":revision,"kind":kind,"body":body,"changes":changes,"actor":actor,"origin":origin,"project_sequence":sequence,"created_at":created_at}))
        }).collect::<Result<Vec<_>>>()?;
        let next_revision = entries
            .last()
            .and_then(|entry| entry["revision"].as_i64())
            .unwrap_or(after_revision);
        let anchor_state = if thread.proposal_id.is_some() {
            "candidate"
        } else if thread.document_revision != current_revision {
            "revision_changed"
        } else if thread.selection.is_none()
            && thread
                .quote
                .as_ref()
                .is_some_and(|quote| source_body.match_indices(quote).count() > 1)
        {
            "ambiguous"
        } else {
            "current"
        };
        Ok(
            json!({"thread":thread,"entries":entries,"has_more":next_revision<thread.revision,
            "next_revision":next_revision,"anchor_state":anchor_state,"current_document_revision":current_revision,
            "source_citation":source_citation,
            "warning":"Discussion and linked revisions are not authorization, approval or verified execution. Original anchors are never relocated automatically."}),
        )
    }

    pub(super) fn write_annotation_on(
        &self,
        tx: &Connection,
        change: &AnnotationMutation,
        actor: &str,
        sequence: i64,
    ) -> Result<Value> {
        require_annotations(tx)?;
        validate_id(&change.thread_id)?;
        if !(0..i64::MAX).contains(&change.expected_revision) {
            return Err(Error::InvalidInput("invalid annotation revision".into()));
        }
        let previous = match read_thread(tx, &change.thread_id) {
            Ok(thread) => Some(thread),
            Err(Error::NotFound) => None,
            Err(error) => return Err(error),
        };
        let current_revision = previous.as_ref().map_or(0, |t| t.revision);
        if current_revision != change.expected_revision {
            return Err(Error::RevisionConflict {
                expected: change.expected_revision,
                current: current_revision,
            });
        }
        let revision = current_revision + 1;
        let (kind, body, changes) = match &change.action {
            AnnotationAction::CreateSelection {
                document_id,
                document_revision,
                proposal_id,
                selection,
                body,
            } => {
                if selection_columns(tx)? == "NULL,NULL" {
                    return Err(Error::MigrationRequired);
                }
                if previous.is_some() {
                    return Err(Error::InvalidInput("annotation already exists".into()));
                }
                validate_id(document_id)?;
                let source_body = if let Some(id) = proposal_id {
                    validate_id(id)?;
                    let status: String = tx
                        .query_row("SELECT status FROM proposals WHERE id=?1", [id], |r| {
                            r.get(0)
                        })
                        .optional()?
                        .ok_or(Error::NotFound)?;
                    if status != "pending" {
                        return Err(Error::InvalidInput(
                            "only pending proposals accept new selection annotations".into(),
                        ));
                    }
                    self.proposal_annotation_source(tx, id, document_id, *document_revision)?
                } else {
                    self.get_on(tx, document_id, Some(*document_revision))?.body
                };
                selection.validate(&source_body)?;
                validate_message(body)?;
                tx.execute("INSERT INTO annotation_threads(id,document_id,document_revision,quote,status,current_revision,updated_sequence,proposal_id,selection) VALUES(?1,?2,?3,?4,'open',?5,?6,?7,?8)", params![change.thread_id,document_id,document_revision,selection.quote,revision,sequence,proposal_id,serde_json::to_string(selection)?])?;
                ("create", body.as_str(), Vec::new())
            }
            AnnotationAction::Create {
                document_id,
                document_revision,
                quote,
                body,
            } => {
                if previous.is_some() {
                    return Err(Error::InvalidInput("annotation already exists".into()));
                }
                let source = self.get_on(tx, document_id, Some(*document_revision))?;
                if quote.as_ref().is_some_and(|text| {
                    text.trim().is_empty() || text.len() > 8192 || !source.body.contains(text)
                }) {
                    return Err(Error::InvalidInput("annotation quote must be an exact nonempty excerpt of its source revision (at most 8192 bytes)".into()));
                }
                validate_message(body)?;
                tx.execute("INSERT INTO annotation_threads(id,document_id,document_revision,quote,status,current_revision,updated_sequence) VALUES(?1,?2,?3,?4,'open',?5,?6)", params![change.thread_id,document_id,document_revision,quote,revision,sequence])?;
                ("create", body.as_str(), Vec::new())
            }
            AnnotationAction::Reply { body, changes } => {
                let thread = previous.as_ref().ok_or(Error::NotFound)?;
                if thread.status != "open" {
                    return Err(Error::InvalidInput(
                        "reopen the annotation before replying".into(),
                    ));
                }
                validate_message(body)?;
                if changes.len() > 16 {
                    return Err(Error::InvalidInput("at most 16 linked revisions".into()));
                }
                let mut seen = HashSet::new();
                for reference in changes {
                    self.get_on(tx, &reference.document_id, Some(reference.revision))?;
                    if !seen.insert((&reference.document_id, reference.revision)) {
                        return Err(Error::InvalidInput("duplicate linked revision".into()));
                    }
                }
                ("reply", body.as_str(), changes.clone())
            }
            AnnotationAction::Resolve | AnnotationAction::Reopen => {
                if self.access != Access::LocalReview {
                    return Err(Error::ReviewRequired);
                }
                let thread = previous.as_ref().ok_or(Error::NotFound)?;
                let resolve = matches!(&change.action, AnnotationAction::Resolve);
                let status = if resolve { "resolved" } else { "open" };
                if thread.status == status {
                    return Err(Error::InvalidInput(
                        "annotation is already in that state".into(),
                    ));
                }
                tx.execute(
                    "UPDATE annotation_threads SET status=?1 WHERE id=?2",
                    params![status, change.thread_id],
                )?;
                (if resolve { "resolve" } else { "reopen" }, "", Vec::new())
            }
        };
        tx.execute(
            "UPDATE annotation_threads SET current_revision=?1,updated_sequence=?2 WHERE id=?3",
            params![revision, sequence, change.thread_id],
        )?;
        let origin = if self.access == Access::LocalReview {
            "local_review"
        } else {
            "agent"
        };
        tx.execute("INSERT INTO annotation_entries(thread_id,revision,kind,body,changes,actor,origin,project_sequence,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![change.thread_id,revision,kind,body,serde_json::to_string(&changes)?,actor,origin,sequence,now()])?;
        Ok(
            json!({"thread_id":change.thread_id,"revision":revision,"project_sequence":sequence,"origin":origin,"kind":kind}),
        )
    }

    fn annotation_source(
        &self,
        connection: &Connection,
        thread: &AnnotationThread,
    ) -> Result<(String, Value)> {
        if let Some(proposal_id) = &thread.proposal_id {
            let body = self.proposal_annotation_source(
                connection,
                proposal_id,
                &thread.document_id,
                thread.document_revision,
            )?;
            let citation = json!({"proposal_id":proposal_id,"document_id":thread.document_id,"revision":thread.document_revision,
                "content_hash":hash(body.as_bytes()),"uri":format!("plan://project/{}/proposal/{proposal_id}/document/{}",self.project_id,thread.document_id)});
            Ok((body, citation))
        } else {
            let source = self.get_on(
                connection,
                &thread.document_id,
                Some(thread.document_revision),
            )?;
            Ok((source.body, serde_json::to_value(source.citation)?))
        }
    }
}

fn validate_message(body: &str) -> Result<()> {
    if body.trim().is_empty() || body.len() > 16384 {
        return Err(Error::InvalidInput(
            "annotation message must be 1–16384 bytes".into(),
        ));
    }
    Ok(())
}

pub(super) fn audit_annotations(
    store: &Store,
    connection: &Connection,
    report: &mut IntegrityReport,
) -> Result<()> {
    let mut statement = connection.prepare("SELECT id FROM annotation_threads ORDER BY id")?;
    let ids = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for id in ids {
        let thread = read_thread(connection, &id)?;
        let (source_body, _) = store.annotation_source(connection, &thread)?;
        let mut valid = if let Some(selection) = &thread.selection {
            selection.validate(&source_body).is_ok()
                && thread.quote.as_ref() == Some(&selection.quote)
        } else {
            thread
                .quote
                .as_ref()
                .is_none_or(|quote| !quote.trim().is_empty() && source_body.contains(quote))
        };
        let mut entries = connection.prepare("SELECT revision,kind,body,changes,origin,project_sequence FROM annotation_entries WHERE thread_id=?1 ORDER BY revision")?;
        let mut rows = entries.query([&id])?;
        let mut expected = 1;
        let mut status = "open";
        let mut last_sequence = 0;
        while let Some(row) = rows.next()? {
            let revision: i64 = row.get(0)?;
            let kind: String = row.get(1)?;
            let body: String = row.get(2)?;
            let changes: String = row.get(3)?;
            let origin: String = row.get(4)?;
            let sequence: i64 = row.get(5)?;
            valid &= revision == expected
                && sequence > last_sequence
                && ["agent", "local_review"].contains(&origin.as_str());
            match kind.as_str() {
                "create" => valid &= revision == 1 && validate_message(&body).is_ok(),
                "reply" => {
                    valid &= revision > 1 && status == "open" && validate_message(&body).is_ok()
                }
                "resolve" => {
                    valid &= status == "open" && origin == "local_review" && body.is_empty();
                    status = "resolved";
                }
                "reopen" => {
                    valid &= status == "resolved" && origin == "local_review" && body.is_empty();
                    status = "open";
                }
                _ => valid = false,
            }
            if revision == 1 && kind != "create" {
                valid = false;
            }
            match serde_json::from_str::<Vec<DocumentReference>>(&changes) {
                Ok(references) => {
                    valid &= references.len() <= 16 && (kind == "reply" || references.is_empty());
                    for reference in references {
                        valid &= connection.query_row("SELECT EXISTS(SELECT 1 FROM document_revisions WHERE document_id=?1 AND revision=?2)", params![reference.document_id,reference.revision], |row| row.get::<_,bool>(0))?;
                    }
                }
                Err(_) => valid = false,
            }
            expected += 1;
            last_sequence = sequence;
        }
        valid &= expected - 1 == thread.revision
            && status == thread.status
            && last_sequence == thread.updated_sequence;
        if !valid {
            report.corrupt.push(format!("annotation:{id}"));
        }
    }
    Ok(())
}
