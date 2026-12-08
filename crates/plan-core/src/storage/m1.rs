use super::*;

pub(super) fn migrate(connection: &mut Connection) -> Result<()> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if (2..=9).contains(&version) {
        return Ok(());
    }
    if version != 1 {
        return Err(Error::UnsupportedFormat(version));
    }
    connection.pragma_update(None, "foreign_keys", false)?;
    let result = (|| -> Result<()> {
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another process may have completed migration while this connection waited.
        let current: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if current == 1 {
            tx.execute_batch(include_str!("../migration-v2.sql"))?;
            if tx
                .prepare("PRAGMA foreign_key_check")?
                .query([])?
                .next()?
                .is_some()
            {
                return Err(Error::Integrity(
                    "migration foreign key check failed".into(),
                ));
            }
        } else if !(2..=9).contains(&current) {
            return Err(Error::UnsupportedFormat(current));
        }
        tx.commit()?;
        Ok(())
    })();
    connection.pragma_update(None, "foreign_keys", true)?;
    result
}

#[derive(Debug, Serialize)]
pub struct ProjectSummary {
    pub project_id: String,
    pub name: String,
    pub schema_version: i64,
}

#[derive(Debug, Serialize)]
pub struct DocumentSummary {
    pub document_id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub revision: i64,
}

#[derive(Debug, Serialize)]
pub struct RevisionSummary {
    pub revision: i64,
    pub title: String,
    pub status: String,
    pub content_hash: String,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
pub struct RevisionDiff {
    pub before: Document,
    pub after: Document,
    pub common_prefix_lines: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub common_suffix_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutRelation {
    pub relation_id: String,
    pub expected_revision: i64,
    pub source_id: String,
    pub target_id: String,
    pub kind: String,
    pub active: bool,
    pub idempotency_key: String,
}

#[derive(Debug, Serialize)]
pub struct Relation {
    pub relation_id: String,
    pub source_id: String,
    pub target_id: String,
    pub kind: String,
    pub active: bool,
    pub revision: i64,
    pub context: Option<RelationContext>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationReceipt {
    pub project_id: String,
    pub relation_id: String,
    pub revision: i64,
    pub project_sequence: i64,
}

#[derive(Debug, Serialize)]
pub struct MarkdownPreview {
    pub source: String,
    pub title: String,
    pub body: String,
    pub content_hash: String,
    pub suggested_id: String,
    pub expected_revision: i64,
    pub current_document: Option<Document>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectLink {
    pub format_version: i64,
    pub vault_id: String,
    pub vault_path: PathBuf,
    pub project_id: String,
}

pub fn preview_markdown(path: impl AsRef<Path>) -> Result<MarkdownPreview> {
    let path = path.as_ref().canonicalize()?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(Error::InvalidInput("select a UTF-8 .md file".into()));
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)?
        .take((MAX_BODY_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BODY_BYTES {
        return Err(Error::InvalidInput("Markdown exceeds 256 KiB".into()));
    }
    let body = String::from_utf8(bytes)
        .map_err(|_| Error::InvalidInput("Markdown must be UTF-8".into()))?;
    let body = body.trim_start_matches('\u{feff}').to_owned();
    let title = body
        .lines()
        .find_map(|line| line.strip_prefix("# "))
        .unwrap_or("导入文档")
        .trim()
        .to_owned();
    if title.is_empty() || title.len() > 256 {
        return Err(Error::InvalidInput(
            "import title exceeds 256 bytes or is empty".into(),
        ));
    }
    let source = path.to_string_lossy().into_owned();
    if source.len() > 1024 {
        return Err(Error::InvalidInput("source path exceeds 1024 bytes".into()));
    }
    Ok(MarkdownPreview {
        expected_revision: 0,
        current_document: None,
        suggested_id: format!("import-{}", &hash(source.as_bytes())[..24]),
        source,
        title,
        content_hash: hash(body.as_bytes()),
        body,
    })
}

impl Store {
    pub fn rename_project(&self, expected_sequence: i64, name: &str) -> Result<serde_json::Value> {
        if self.access != Access::LocalReview {
            return Err(Error::ReviewRequired);
        }
        if name.trim().is_empty() || name.len() > 256 {
            return Err(Error::InvalidInput(
                "project name must be 1–256 bytes".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: i64 = tx.query_row("SELECT sequence FROM project", [], |r| r.get(0))?;
        if current != expected_sequence {
            return Err(Error::RevisionConflict {
                expected: expected_sequence,
                current,
            });
        }
        tx.execute(
            "UPDATE project SET name=?1,sequence=sequence+1",
            [name.trim()],
        )?;
        let result = serde_json::json!({"project_id":self.project_id,"name":name.trim(),"project_sequence":current+1});
        tx.execute("INSERT INTO events(sequence,request_key,payload_hash,receipt,created_at) VALUES(?1,?2,?3,?4,?5)",params![current+1,format!("rename-{}",Uuid::new_v4()),hash(name.trim().as_bytes()),serde_json::to_string(&result)?,now()])?;
        tx.commit()?;
        Ok(result)
    }

    pub fn prepare_import(&self, path: impl AsRef<Path>) -> Result<MarkdownPreview> {
        let mut preview = preview_markdown(path)?;
        preview.current_document = match self.get_document(&preview.suggested_id, None) {
            Ok(doc) => Some(doc),
            Err(Error::NotFound) => None,
            Err(error) => return Err(error),
        };
        preview.expected_revision = preview
            .current_document
            .as_ref()
            .map_or(0, |doc| doc.revision);
        Ok(preview)
    }
    pub fn open_repository(repository: impl AsRef<Path>, access: Access) -> Result<Self> {
        let repository = repository.as_ref().canonicalize()?;
        let link: ProjectLink = serde_json::from_slice(&fs::read(contained(
            &repository.join(".agent/project-link.json"),
            &repository,
        )?)?)?;
        if link.format_version != 1 {
            return Err(Error::UnsupportedFormat(link.format_version));
        }
        let marker: VaultInfo =
            serde_json::from_slice(&fs::read(link.vault_path.join("vault.json"))?)?;
        if marker.vault_id != link.vault_id {
            return Err(Error::ScopeDenied);
        }
        Self::open(link.vault_path, &link.project_id, access)
    }

    pub fn events(&self, before_sequence: i64, limit: usize) -> Result<Vec<serde_json::Value>> {
        if before_sequence <= 0 || limit == 0 || limit > 200 {
            return Err(Error::InvalidInput("invalid event page".into()));
        }
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT sequence,request_key,receipt,created_at FROM events WHERE sequence < ?1 ORDER BY sequence DESC LIMIT ?2")?;
        let rows = statement
            .query_map(params![before_sequence, limit as i64], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().map(|(sequence,key,receipt,created)| Ok(serde_json::json!({"sequence":sequence,"request_key":key,"receipt":serde_json::from_str::<serde_json::Value>(&receipt)?,"created_at":created}))).collect()
    }

    pub fn relation_history(&self, id: &str, offset: usize, limit: usize) -> Result<Vec<Relation>> {
        validate_id(id)?;
        if limit == 0 || limit > 200 || offset > i64::MAX as usize {
            return Err(Error::InvalidInput("invalid history page".into()));
        }
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT relation_id,source_id,target_id,kind,active,revision FROM relation_revisions WHERE relation_id=?1 ORDER BY revision DESC LIMIT ?2 OFFSET ?3")?;
        let rows = statement
            .query_map(params![id, limit as i64, offset as i64], |r| {
                Ok(Relation {
                    relation_id: r.get(0)?,
                    source_id: r.get(1)?,
                    target_id: r.get(2)?,
                    kind: r.get(3)?,
                    active: r.get(4)?,
                    revision: r.get(5)?,
                    context: None,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|mut relation| {
                relation.context = self.relation_context_on(
                    &connection,
                    &relation.relation_id,
                    relation.revision,
                )?;
                Ok(relation)
            })
            .collect()
    }

    pub fn list_projects(vault: impl AsRef<Path>) -> Result<Vec<ProjectSummary>> {
        let vault = vault.as_ref().canonicalize()?;
        let marker: VaultInfo =
            serde_json::from_slice(&fs::read(contained(&vault.join("vault.json"), &vault)?)?)?;
        if marker.format_version != FORMAT {
            return Err(Error::UnsupportedFormat(marker.format_version));
        }
        let mut result = Vec::new();
        for entry in fs::read_dir(contained(&vault.join("projects"), &vault)?)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().into_owned();
            let store = Self::open(&vault, &id, Access::ReadOnly)?;
            let info = store.bootstrap()?;
            result.push(ProjectSummary {
                project_id: id,
                name: info["name"].as_str().unwrap_or_default().into(),
                schema_version: info["schema_version"].as_i64().unwrap_or(1),
            });
        }
        result.sort_by(|a, b| a.project_id.cmp(&b.project_id));
        Ok(result)
    }

    pub fn list_documents(&self, offset: usize, limit: usize) -> Result<Vec<DocumentSummary>> {
        if limit == 0 || limit > 200 || offset > i64::MAX as usize {
            return Err(Error::InvalidInput("invalid document page".into()));
        }
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT id,title,kind,status,current_revision FROM documents ORDER BY id LIMIT ?1 OFFSET ?2")?;
        let rows = statement
            .query_map(params![limit as i64, offset as i64], |r| {
                Ok(DocumentSummary {
                    document_id: r.get(0)?,
                    title: r.get(1)?,
                    kind: r.get(2)?,
                    status: r.get(3)?,
                    revision: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn history(&self, id: &str, offset: usize, limit: usize) -> Result<Vec<RevisionSummary>> {
        validate_id(id)?;
        if limit == 0 || limit > 200 || offset > i64::MAX as usize {
            return Err(Error::InvalidInput("invalid history page".into()));
        }
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT revision,title,status,content_hash,created_at FROM document_revisions WHERE document_id=?1 ORDER BY revision DESC LIMIT ?2 OFFSET ?3")?;
        let rows = statement
            .query_map(params![id, limit as i64, offset as i64], |r| {
                Ok(RevisionSummary {
                    revision: r.get(0)?,
                    title: r.get(1)?,
                    status: r.get(2)?,
                    content_hash: r.get(3)?,
                    created_at: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn revision_diff(&self, id: &str, before: i64, after: i64) -> Result<RevisionDiff> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let before = self.get_on(&tx, id, Some(before))?;
        let after = self.get_on(&tx, id, Some(after))?;
        // Keep terminators so a final newline change remains visible. This is a changed block, not a minimal edit script.
        let a: Vec<_> = before.body.split_inclusive('\n').collect();
        let b: Vec<_> = after.body.split_inclusive('\n').collect();
        let prefix = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        let suffix = a[prefix..]
            .iter()
            .rev()
            .zip(b[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let removed = a[prefix..a.len() - suffix]
            .iter()
            .map(|s| (*s).into())
            .collect();
        let added = b[prefix..b.len() - suffix]
            .iter()
            .map(|s| (*s).into())
            .collect();
        Ok(RevisionDiff {
            before,
            after,
            common_prefix_lines: prefix,
            removed,
            added,
            common_suffix_lines: suffix,
        })
    }

    pub fn import_markdown(&self, preview: &MarkdownPreview) -> Result<Document> {
        self.import_markdown_reviewed(preview, false)
    }

    pub fn import_markdown_reviewed(
        &self,
        preview: &MarkdownPreview,
        confirm_replace: bool,
    ) -> Result<Document> {
        self.require_write()?;
        if preview.content_hash != hash(preview.body.as_bytes()) {
            return Err(Error::Integrity("import preview changed".into()));
        }
        let id = format!("import-{}", &hash(preview.source.as_bytes())[..24]);
        let current = match self.get_document(&id, None) {
            Ok(doc) => Some(doc),
            Err(Error::NotFound) => None,
            Err(e) => return Err(e),
        };
        if let Some(doc) = current.as_ref() {
            if doc.source.as_deref() != Some(&preview.source) {
                return Err(Error::Integrity("import ID collision".into()));
            }
            if doc.citation.content_hash == preview.content_hash {
                return self.get_document(&id, None);
            }
            // Imported updates must be reviewed as a draft, even on the local review connection.
            if !["draft", "proposed"].contains(&doc.status.as_str()) {
                return Err(Error::ReviewRequired);
            }
        }
        let current_revision = current.as_ref().map_or(0, |doc| doc.revision);
        if current_revision != preview.expected_revision {
            return Err(Error::RevisionConflict {
                expected: preview.expected_revision,
                current: current_revision,
            });
        }
        if current.is_some() && (!confirm_replace || self.access != Access::LocalReview) {
            return Err(Error::ReviewRequired);
        }
        self.put_document(&PutDocument {
            document_id: id.clone(),
            expected_revision: preview.expected_revision,
            title: preview.title.clone(),
            kind: current
                .as_ref()
                .map_or_else(|| "design".into(), |doc| doc.kind.clone()),
            status: "draft".into(),
            body: preview.body.clone(),
            source: Some(preview.source.clone()),
            idempotency_key: format!("import-{}", Uuid::new_v4()),
        })?;
        self.get_document(&id, None)
    }

    pub fn relations(&self, include_inactive: bool) -> Result<Vec<Relation>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare("SELECT id,source_id,target_id,kind,active,current_revision FROM relations WHERE active=1 OR ?1 ORDER BY id LIMIT 2001")?;
        let rows = statement
            .query_map([include_inactive], |r| {
                Ok(Relation {
                    relation_id: r.get(0)?,
                    source_id: r.get(1)?,
                    target_id: r.get(2)?,
                    kind: r.get(3)?,
                    active: r.get(4)?,
                    revision: r.get(5)?,
                    context: None,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if rows.len() > 2000 {
            return Err(Error::InvalidInput(
                "relationship list exceeds M1 limit (2000); narrow graph access is planned in M2"
                    .into(),
            ));
        }
        rows.into_iter()
            .map(|mut relation| {
                relation.context = self.relation_context_on(
                    &connection,
                    &relation.relation_id,
                    relation.revision,
                )?;
                Ok(relation)
            })
            .collect()
    }

    pub fn put_relation(&self, request: &PutRelation) -> Result<RelationReceipt> {
        self.require_write()?;
        // Relations can affect accepted baselines. M1 exposes edits only to the desktop review connection.
        if self.access != Access::LocalReview {
            return Err(Error::ReviewRequired);
        }
        let payload_hash = hash(&serde_json::to_vec(request)?);
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let replay: Option<(String, String)> = tx
            .query_row(
                "SELECT payload_hash,receipt FROM events WHERE request_key=?1",
                [&request.idempotency_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((previous, receipt)) = replay {
            if previous != payload_hash {
                return Err(Error::IdempotencyConflict);
            }
            return Ok(serde_json::from_str(&receipt)?);
        }
        let sequence = tx.query_row("SELECT sequence+1 FROM project", [], |r| r.get(0))?;
        let receipt = self.write_relation_on(&tx, request, sequence)?;
        tx.execute("UPDATE project SET sequence=?1", [sequence])?;
        tx.execute("INSERT INTO events(sequence,request_key,payload_hash,receipt,created_at) VALUES(?1,?2,?3,?4,?5)",params![sequence,request.idempotency_key,payload_hash,serde_json::to_string(&receipt)?,now()])?;
        tx.commit()?;
        Ok(receipt)
    }

    pub(super) fn write_relation_on(
        &self,
        tx: &Connection,
        request: &PutRelation,
        sequence: i64,
    ) -> Result<RelationReceipt> {
        for id in [&request.relation_id, &request.source_id, &request.target_id] {
            validate_id(id)?;
        }
        if request.source_id == request.target_id
            || !(0..i64::MAX).contains(&request.expected_revision)
            || request.idempotency_key.is_empty()
            || request.idempotency_key.len() > 128
            || ![
                "depends_on",
                "contains",
                "implements",
                "supports",
                "relates_to",
                "constrains",
                "supersedes",
            ]
            .contains(&request.kind.as_str())
        {
            return Err(Error::InvalidInput("invalid relation".into()));
        }
        let current: i64 = tx
            .query_row(
                "SELECT current_revision FROM relations WHERE id=?1",
                [&request.relation_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if current != request.expected_revision {
            return Err(Error::RevisionConflict {
                expected: request.expected_revision,
                current,
            });
        }
        if current > 0 {
            let original: (String, String, String) = tx.query_row(
                "SELECT source_id,target_id,kind FROM relations WHERE id=?1",
                [&request.relation_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if original
                != (
                    request.source_id.clone(),
                    request.target_id.clone(),
                    request.kind.clone(),
                )
            {
                return Err(Error::InvalidInput("relation endpoints and kind are immutable; deactivate and create a new relation".into()));
            }
        }
        for id in [&request.source_id, &request.target_id] {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1)",
                [id],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(Error::NotFound);
            }
        }
        if request.active {
            if self.execution_origin.is_some() {
                let source = self.get_on(tx, &request.source_id, None)?;
                let target = self.get_on(tx, &request.target_id, None)?;
                let valid = match request.kind.as_str() {
                    "constrains" => source.kind == "constraint",
                    "implements" => {
                        ["task", "module", "design"].contains(&source.kind.as_str())
                            && ["requirement", "design"].contains(&target.kind.as_str())
                    }
                    "depends_on" => (source.kind == "task") == (target.kind == "task"),
                    "supersedes" => source.kind == target.kind,
                    _ => true,
                };
                if !valid {
                    return Err(Error::InvalidInput(
                        "relation endpoint types do not match its semantics".into(),
                    ));
                }
                if ["archived", "superseded", "rejected"].contains(&source.status.as_str())
                    || (request.kind != "supersedes"
                        && ["archived", "superseded", "rejected"].contains(&target.status.as_str()))
                {
                    return Err(Error::InvalidInput(
                        "active relation requires active endpoints".into(),
                    ));
                }
            }
            let duplicate: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM relations WHERE ((source_id=?1 AND target_id=?2) OR (?3='relates_to' AND source_id=?2 AND target_id=?1)) AND kind=?3 AND active=1 AND id<>?4)",params![request.source_id,request.target_id,request.kind,request.relation_id],|r|r.get(0))?;
            if duplicate {
                return Err(Error::InvalidInput("duplicate active relation".into()));
            }
            if ["depends_on", "contains", "supersedes"].contains(&request.kind.as_str()) {
                let cycle: bool = tx.query_row("WITH RECURSIVE reachable(id) AS (SELECT ?1 UNION SELECT r.target_id FROM relations r JOIN reachable p ON r.source_id=p.id WHERE r.active=1 AND r.kind=?2 AND r.id<>?3) SELECT EXISTS(SELECT 1 FROM reachable WHERE id=?4)",params![request.target_id,request.kind,request.relation_id,request.source_id],|r|r.get(0))?;
                if cycle {
                    return Err(Error::InvalidInput("relation would create a cycle".into()));
                }
            }
        }
        let revision = current + 1;
        tx.execute("INSERT INTO relations(id,source_id,target_id,kind,active,current_revision) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET source_id=excluded.source_id,target_id=excluded.target_id,kind=excluded.kind,active=excluded.active,current_revision=excluded.current_revision",params![request.relation_id,request.source_id,request.target_id,request.kind,request.active,revision])?;
        tx.execute("INSERT INTO relation_revisions(relation_id,revision,source_id,target_id,kind,active,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![request.relation_id,revision,request.source_id,request.target_id,request.kind,request.active,now()])?;
        self.record_relation_context_on(tx, request, revision)?;
        let receipt = RelationReceipt {
            project_id: self.project_id.clone(),
            relation_id: request.relation_id.clone(),
            revision,
            project_sequence: sequence,
        };
        Ok(receipt)
    }

    pub fn bind_repository(
        &self,
        repository: impl AsRef<Path>,
        replace_existing: bool,
    ) -> Result<ProjectLink> {
        if self.access != Access::LocalReview {
            return Err(Error::ReviewRequired);
        }
        let repository = repository.as_ref().canonicalize()?;
        let top = std::process::Command::new("git")
            .args(["rev-parse", "--show-toplevel"])
            .current_dir(&repository)
            .output()?;
        if !top.status.success()
            || Path::new(String::from_utf8_lossy(&top.stdout).trim()).canonicalize()? != repository
        {
            return Err(Error::InvalidInput(
                "select the Git working tree root".into(),
            ));
        }
        let ignored = std::process::Command::new("git")
            .args([
                "check-ignore",
                "--no-index",
                "-q",
                ".agent/project-link.json",
            ])
            .current_dir(&repository)
            .status()?;
        if !ignored.success() {
            return Err(Error::InvalidInput(
                "ignore .agent/ in the repository before binding".into(),
            ));
        }
        let directory = repository.join(".agent");
        fs::create_dir_all(&directory)?;
        contained(&directory, &repository)?;
        let path = directory.join("project-link.json");
        let marker: VaultInfo = serde_json::from_slice(&fs::read(self.vault.join("vault.json"))?)?;
        let link = ProjectLink {
            format_version: 1,
            vault_id: marker.vault_id,
            vault_path: self.vault.clone(),
            project_id: self.project_id.clone(),
        };
        if path.exists() {
            contained(&path, &repository)?;
            let old: ProjectLink = serde_json::from_slice(&fs::read(&path)?)?;
            if !replace_existing
                && (old.vault_id != link.vault_id
                    || old.project_id != link.project_id
                    || old.vault_path != link.vault_path)
            {
                return Err(Error::InvalidInput(
                    "existing binding differs; explicit rebind required".into(),
                ));
            }
        }
        if replace_existing {
            let temporary = directory.join(format!(".link-{}.tmp", Uuid::new_v4()));
            publish(&temporary, &serde_json::to_vec_pretty(&link)?)?;
            if let Err(error) = fs::rename(&temporary, &path) {
                let _ = fs::remove_file(&temporary);
                return Err(error.into());
            }
        } else {
            publish(&path, &serde_json::to_vec_pretty(&link)?)?;
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO bindings(repository,created_at) VALUES(?1,?2) ON CONFLICT(repository) DO UPDATE SET created_at=excluded.created_at",params![repository.to_string_lossy(),now()])?;
        tx.execute("UPDATE project SET sequence=sequence+1", [])?;
        let sequence: i64 = tx.query_row("SELECT sequence FROM project", [], |r| r.get(0))?;
        tx.execute("INSERT INTO events(sequence,request_key,payload_hash,receipt,created_at) VALUES(?1,?2,?3,?4,?5)",params![sequence,format!("binding-{}",Uuid::new_v4()),hash(&serde_json::to_vec(&link)?),serde_json::to_string(&link)?,now()])?;
        tx.commit()?;
        Ok(link)
    }

    pub fn bindings(&self) -> Result<Vec<String>> {
        let connection = self.connect()?;
        let mut statement =
            connection.prepare("SELECT repository FROM bindings ORDER BY repository")?;
        let rows = statement
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Restore by creating a separate verified vault; existing live databases are never replaced.
    pub fn restore(
        snapshot: impl AsRef<Path>,
        project_id: &str,
        output: impl AsRef<Path>,
    ) -> Result<serde_json::Value> {
        let snapshot = snapshot.as_ref().canonicalize()?;
        let manifest: serde_json::Value = serde_json::from_slice(&fs::read(contained(
            &snapshot.join("backup-manifest.json"),
            &snapshot,
        )?)?)?;
        let source = Self::open(&snapshot, project_id, Access::ReadOnly)?;
        if manifest["format_version"] != FORMAT
            || manifest["project_id"] != project_id
            || manifest["project_sequence"] != source.bootstrap()?["project_sequence"]
        {
            return Err(Error::Integrity("backup manifest mismatch".into()));
        }
        let audit = source.audit()?;
        if !audit.database_ok || !audit.missing.is_empty() || !audit.corrupt.is_empty() {
            return Err(Error::Integrity("backup integrity check failed".into()));
        }
        let receipt = source.backup(output.as_ref())?;
        let restored = Self::open(output.as_ref(), project_id, Access::ReadOnly)?;
        let audit = restored.audit()?;
        if !audit.database_ok || !audit.missing.is_empty() || !audit.corrupt.is_empty() {
            let _ = fs::remove_file(output.as_ref().join("vault.json"));
            return Err(Error::Integrity(
                "restored vault integrity check failed".into(),
            ));
        }
        Ok(receipt)
    }
}
