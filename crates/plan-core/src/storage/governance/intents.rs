use super::*;

const PENDING_SECONDS: i64 = 7 * 24 * 60 * 60;
const APPROVAL_SECONDS: i64 = 15 * 60;
const AGGREGATION_SECONDS: i64 = 5 * 60;

/// Constructed by a trusted transport after authentication, never deserialized from an Agent request.
#[derive(Debug, Clone)]
pub struct WriteIdentity {
    vault_id: String,
    project_id: String,
    principal_id: String,
    authorization_revision: i64,
    allowed_operations: BTreeSet<String>,
}

impl WriteIdentity {
    pub fn new(
        vault_id: &str,
        project_id: &str,
        principal_id: &str,
        authorization_revision: i64,
        allowed_operations: &[&str],
    ) -> Result<Self> {
        validate_id(project_id)?;
        validate_id(principal_id)?;
        if vault_id.is_empty()
            || authorization_revision < 1
            || allowed_operations.iter().any(|name| {
                ![
                    "document",
                    "task",
                    "relation",
                    "annotation",
                    "proposal",
                    "handoff",
                ]
                .contains(name)
            })
        {
            return Err(Error::InvalidInput("invalid trusted write identity".into()));
        }
        Ok(Self {
            vault_id: vault_id.into(),
            project_id: project_id.into(),
            principal_id: principal_id.into(),
            authorization_revision,
            allowed_operations: allowed_operations.iter().map(|s| s.to_string()).collect(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationRequest {
    pub reason: String,
    pub changes: ChangeSet,
    #[serde(default)]
    pub relation_bases: BTreeMap<String, RelationBasis>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationPolicy {
    pub write_paused: bool,
    pub document_limit: usize,
    pub relation_limit: usize,
    pub percentage: usize,
    pub document_floor: usize,
    pub relation_floor: usize,
}

impl Default for OperationPolicy {
    fn default() -> Self {
        Self {
            write_paused: false,
            document_limit: 20,
            relation_limit: 50,
            percentage: 25,
            document_floor: 5,
            relation_floor: 10,
        }
    }
}

impl OperationPolicy {
    fn validate(&self) -> Result<()> {
        if !(1..=100).contains(&self.percentage)
            || [
                self.document_limit,
                self.relation_limit,
                self.document_floor,
                self.relation_floor,
            ]
            .iter()
            .any(|n| !(1..=100_000).contains(n))
        {
            return Err(Error::InvalidInput(
                "invalid operation policy thresholds".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Baseline {
    kind: String,
    id: String,
    revision: i64,
    hash: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OperationImpact {
    pub documents: BTreeSet<String>,
    pub destructive_documents: BTreeSet<String>,
    pub destructive_relations: BTreeSet<String>,
    pub protected_documents: BTreeSet<String>,
    pub reasons: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationIntent {
    pub intent_id: String,
    pub principal_id: String,
    pub payload_hash: String,
    pub policy_revision: i64,
    pub risk: u8,
    pub state: String,
    pub reason: String,
    pub impact: OperationImpact,
    pub created_at: i64,
    pub expires_at: i64,
    pub approved_until: Option<i64>,
    pub decision_note: Option<String>,
    pub receipt: Option<ChangeSetReceipt>,
}

struct StoredIntent {
    view: OperationIntent,
    authorization_revision: i64,
    request: OperationRequest,
    baseline: Vec<Baseline>,
}

impl Store {
    fn require_local_operation(&self) -> Result<()> {
        if self.access != Access::LocalReview || self.execution_origin.is_some() {
            return Err(Error::ReviewRequired);
        }
        Ok(())
    }

    fn check_write_identity(
        &self,
        identity: &WriteIdentity,
        request: &OperationRequest,
    ) -> Result<()> {
        if identity.project_id != self.project_id || identity.vault_id != self.vault_id {
            return Err(Error::ScopeDenied);
        }
        for operation in &request.changes.operations {
            let name = match operation {
                AgentChange::Document { .. }
                | AgentChange::ClassifiedDocument { .. }
                | AgentChange::RetrievalPurpose { .. } => "document",
                AgentChange::Task { .. } => "task",
                AgentChange::Relation { .. } => "relation",
                AgentChange::Annotation { change } => {
                    if matches!(
                        change.action,
                        AnnotationAction::Resolve | AnnotationAction::Reopen
                    ) {
                        return Err(Error::ReviewRequired);
                    }
                    "annotation"
                }
                AgentChange::Proposal { change } => {
                    if matches!(change, ProposalMutation::Review { .. }) {
                        return Err(Error::ReviewRequired);
                    }
                    "proposal"
                }
                AgentChange::Handoff { .. } => "handoff",
            };
            if !identity.allowed_operations.contains(name) {
                return Err(Error::OperationDenied {
                    operation: name.into(),
                });
            }
        }
        Ok(())
    }

    fn governed(&self, identity: &WriteIdentity, request: &OperationRequest) -> Self {
        let mut store = self.clone();
        store.access = Access::DraftWrite;
        store.execution_origin = Some(ExecutionOrigin {
            principal_id: identity.principal_id.clone(),
            reason: request.reason.clone(),
            relation_bases: request.relation_bases.clone(),
            staged_bodies: None,
        });
        store
    }

    pub fn operation_policy(&self) -> Result<Value> {
        let connection = self.connect()?;
        let (revision, config) = policy_on(&connection)?;
        let mut statement = connection.prepare("SELECT document_id,revision,enabled,reason FROM document_protection ORDER BY document_id LIMIT 1000")?;
        let protections = statement.query_map([], |r| Ok(json!({"document_id":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,"enabled":r.get::<_,bool>(2)?,"reason":r.get::<_,String>(3)?})))?.collect::<std::result::Result<Vec<_>,_>>()?;
        Ok(json!({"revision":revision,"config":config,"protections":protections}))
    }

    pub fn set_operation_policy(
        &self,
        expected_revision: i64,
        policy: &OperationPolicy,
    ) -> Result<Value> {
        self.require_local_operation()?;
        policy.validate()?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (current, _) = policy_on(&tx)?;
        if current != expected_revision {
            return Err(Error::RevisionConflict {
                expected: expected_revision,
                current,
            });
        }
        let revision = current
            .checked_add(1)
            .ok_or_else(|| Error::Integrity("policy revision overflow".into()))?;
        tx.execute(
            "UPDATE operation_policy SET revision=?1,config=?2 WHERE singleton=1",
            params![revision, serde_json::to_string(policy)?],
        )?;
        let result = json!({"revision":revision,"config":policy});
        control_event_on(&tx, "operation_policy", &result)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn set_document_protection(
        &self,
        document_id: &str,
        expected_revision: i64,
        enabled: bool,
        reason: &str,
    ) -> Result<Value> {
        self.require_local_operation()?;
        validate_id(document_id)?;
        validate_reason(reason)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (policy_revision, _) = policy_on(&tx)?;
        self.get_on(&tx, document_id, None)?;
        let current = tx
            .query_row(
                "SELECT revision FROM document_protection WHERE document_id=?1",
                [document_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0);
        if current != expected_revision {
            return Err(Error::RevisionConflict {
                expected: expected_revision,
                current,
            });
        }
        let revision = current + 1;
        tx.execute("INSERT INTO document_protection VALUES(?1,?2,?3,?4,?5) ON CONFLICT(document_id) DO UPDATE SET revision=excluded.revision,enabled=excluded.enabled,reason=excluded.reason,updated_at=excluded.updated_at",
            params![document_id,revision,enabled,reason,now()])?;
        tx.execute(
            "UPDATE operation_policy SET revision=?1 WHERE singleton=1",
            [policy_revision + 1],
        )?;
        let result = json!({"document_id":document_id,"revision":revision,"enabled":enabled,"reason":reason});
        control_event_on(&tx, "document_protection", &result)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn prepare_operation(
        &self,
        identity: &WriteIdentity,
        request: &OperationRequest,
    ) -> Result<OperationIntent> {
        self.require_write()?;
        self.check_write_identity(identity, request)?;
        validate_request(request)?;
        let bytes = serde_json::to_vec(request)?;
        let payload_hash = hash(&bytes);
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (policy_revision, policy) = policy_on(&tx)?;
        if policy.write_paused {
            return Err(Error::WritesPaused);
        }
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM operation_intents WHERE principal_id=?1 AND request_key=?2",
                params![identity.principal_id, request.changes.idempotency_key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            let stored = load_on(&tx, &id)?;
            if stored.view.payload_hash != payload_hash {
                return Err(Error::IdempotencyConflict);
            }
            if stored.authorization_revision != identity.authorization_revision {
                return Err(Error::ApprovalInvalidated);
            }
            return Ok(stored.view);
        }
        if let Some(expected) = request.changes.expected_sequence {
            let current = m2::sequence(&tx)?;
            if current != expected {
                return Err(Error::SequenceConflict { expected, current });
            }
        }
        let (baseline, mut impact) = self.preflight_on(&tx, identity, request)?;
        let risk = risk_on(&tx, &identity.principal_id, &policy, &mut impact, None)?;
        let id = Uuid::new_v4().to_string();
        let created = now();
        let state = if risk == 3 { "pending" } else { "prepared" };
        tx.execute("INSERT INTO operation_intents(id,principal_id,authorization_revision,policy_revision,request_key,payload_hash,payload,baseline,impact,risk,state,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![id,identity.principal_id,identity.authorization_revision,policy_revision,request.changes.idempotency_key,payload_hash,
                String::from_utf8(bytes).map_err(|_|Error::InvalidInput("invalid payload encoding".into()))?,serde_json::to_string(&baseline)?,serde_json::to_string(&impact)?,risk,state,created,created+PENDING_SECONDS])?;
        let result = load_on(&tx, &id)?.view;
        tx.commit()?;
        Ok(result)
    }

    pub fn operation_get(&self, identity: &WriteIdentity, id: &str) -> Result<OperationIntent> {
        let connection = self.connect()?;
        let stored = load_on(&connection, id)?;
        self.check_intent_identity(identity, &stored)?;
        Ok(stored.view)
    }

    pub fn operation_list(&self, before: Option<i64>, limit: usize) -> Result<Value> {
        self.require_local_operation()?;
        if !(1..=100).contains(&limit) {
            return Err(Error::InvalidInput(
                "operation list limit must be 1–100".into(),
            ));
        }
        let connection = self.connect()?;
        require_governance(&connection)?;
        let mut statement = connection.prepare(
            "SELECT rowid,id FROM operation_intents WHERE rowid<?1 ORDER BY rowid DESC LIMIT ?2",
        )?;
        let rows = statement
            .query_map(
                params![before.unwrap_or(i64::MAX), (limit + 1) as i64],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let has_more = rows.len() > limit;
        let cursor = rows.iter().take(limit).next_back().map(|r| r.0);
        let items = rows
            .into_iter()
            .take(limit)
            .map(|(_, id)| load_on(&connection, &id).map(|s| s.view))
            .collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"items":items,"has_more":has_more,"next_cursor":if has_more {cursor} else {None}}),
        )
    }

    pub fn operation_detail(&self, id: &str) -> Result<Value> {
        self.require_local_operation()?;
        let connection = self.connect()?;
        let stored = load_on(&connection, id)?;
        Ok(json!({"intent":stored.view,"request":stored.request,"baseline":stored.baseline}))
    }

    pub fn review_operation(&self, id: &str, approve: bool, note: &str) -> Result<OperationIntent> {
        self.require_local_operation()?;
        validate_reason(note)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored = load_on(&tx, id)?;
        if stored.view.state == "expired" {
            tx.execute(
                "UPDATE operation_intents SET state='expired' WHERE id=?1",
                [id],
            )?;
            tx.commit()?;
            return Err(Error::ApprovalExpired);
        }
        if stored.view.state != "pending" {
            return Err(Error::InvalidInput(
                "only a pending operation can be reviewed".into(),
            ));
        }
        let (revision, _) = policy_on(&tx)?;
        if revision != stored.view.policy_revision || !baseline_matches(&tx, &stored.baseline)? {
            tx.execute(
                "UPDATE operation_intents SET state='invalidated' WHERE id=?1",
                [id],
            )?;
            tx.commit()?;
            return Err(Error::ApprovalInvalidated);
        }
        tx.execute(
            "UPDATE operation_intents SET state=?1,approved_until=?2,decision_note=?3 WHERE id=?4",
            params![
                if approve { "approved" } else { "rejected" },
                if approve {
                    Some(now() + APPROVAL_SECONDS)
                } else {
                    None
                },
                note,
                id
            ],
        )?;
        control_event_on(
            &tx,
            "operation_review",
            &json!({"intent_id":id,"approved":approve,"note":note,"payload_hash":stored.view.payload_hash}),
        )?;
        let result = load_on(&tx, id)?.view;
        tx.commit()?;
        Ok(result)
    }

    fn check_intent_identity(&self, identity: &WriteIdentity, stored: &StoredIntent) -> Result<()> {
        if identity.principal_id != stored.view.principal_id {
            return Err(Error::ScopeDenied);
        }
        self.check_write_identity(identity, &stored.request)?;
        if identity.authorization_revision != stored.authorization_revision {
            return Err(Error::ApprovalInvalidated);
        }
        Ok(())
    }

    pub fn execute_operation(
        &self,
        identity: &WriteIdentity,
        id: &str,
    ) -> Result<ChangeSetReceipt> {
        self.require_write()?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored = load_on(&tx, id)?;
        self.check_intent_identity(identity, &stored)?;
        let (revision, policy) = policy_on(&tx)?;
        if policy.write_paused {
            return Err(Error::WritesPaused);
        }
        if stored.view.state == "applied" {
            return stored.view.receipt.ok_or_else(|| {
                Error::Integrity("applied operation is missing its receipt".into())
            });
        }
        if stored.view.state == "expired" {
            tx.execute(
                "UPDATE operation_intents SET state='expired' WHERE id=?1",
                [id],
            )?;
            tx.commit()?;
            return Err(Error::ApprovalExpired);
        }
        if stored.view.state == "pending" {
            return Err(Error::ApprovalRequired {
                intent_id: id.into(),
            });
        }
        if !["prepared", "approved"].contains(&stored.view.state.as_str()) {
            return Err(Error::ApprovalInvalidated);
        }
        if revision != stored.view.policy_revision || !baseline_matches(&tx, &stored.baseline)? {
            tx.execute(
                "UPDATE operation_intents SET state='invalidated' WHERE id=?1",
                [id],
            )?;
            tx.commit()?;
            return Err(Error::ApprovalInvalidated);
        }
        let mut impact = stored.view.impact.clone();
        let risk = risk_on(&tx, &identity.principal_id, &policy, &mut impact, Some(id))?;
        if risk == 3 && stored.view.state != "approved" {
            tx.execute(
                "UPDATE operation_intents SET state='pending',risk=3,impact=?1 WHERE id=?2",
                params![serde_json::to_string(&impact)?, id],
            )?;
            tx.commit()?;
            return Err(Error::ApprovalRequired {
                intent_id: id.into(),
            });
        }
        let base_sequence = m2::sequence(&tx)?;
        let next_sequence = base_sequence
            .checked_add(1)
            .ok_or_else(|| Error::Integrity("project sequence overflow".into()))?;
        let mut changes = stored.request.changes.clone();
        changes.idempotency_key = format!("intent-{id}");
        changes.expected_sequence = None;
        let governed = self.governed(identity, &stored.request);
        let results = governed.apply_operations_on(&tx, &changes, base_sequence, next_sequence)?;
        let receipt = ChangeSetReceipt {
            project_id: self.project_id.clone(),
            project_sequence: next_sequence,
            results,
        };
        let receipt_json = serde_json::to_string(&receipt)?;
        tx.execute("UPDATE project SET sequence=?1", [next_sequence])?;
        tx.execute("INSERT INTO events(sequence,request_key,payload_hash,receipt,created_at) VALUES(?1,?2,?3,?4,?5)",
            params![next_sequence,changes.idempotency_key,stored.view.payload_hash,receipt_json,now()])?;
        tx.execute(
            "UPDATE operation_intents SET state='applied',receipt=?1 WHERE id=?2",
            params![receipt_json, id],
        )?;
        tx.commit()?;
        Ok(receipt)
    }

    fn preflight_on(
        &self,
        tx: &Connection,
        identity: &WriteIdentity,
        request: &OperationRequest,
    ) -> Result<(Vec<Baseline>, OperationImpact)> {
        let mut targets = BTreeSet::<(String, String)>::new();
        let mut impact = OperationImpact::default();
        for operation in &request.changes.operations {
            match operation {
                AgentChange::Document { change }
                | AgentChange::ClassifiedDocument { change, .. } => {
                    targets.insert(("document".into(), change.document_id.clone()));
                    targets.insert(("purpose".into(), change.document_id.clone()));
                    impact.documents.insert(change.document_id.clone());
                    if change.expected_revision > 0 {
                        self.governed(identity, request).check_document_version_on(
                            tx,
                            &change.request(&request.changes.idempotency_key),
                        )?;
                        let previous = self.get_on(tx, &change.document_id, None)?;
                        if ["archived", "superseded", "rejected"].contains(&change.status.as_str())
                            || replaces_body(&previous.body, &change.body)
                        {
                            impact
                                .destructive_documents
                                .insert(change.document_id.clone());
                        }
                        if protected_on(tx, &change.document_id)? {
                            impact
                                .protected_documents
                                .insert(change.document_id.clone());
                        }
                    }
                }
                AgentChange::RetrievalPurpose { change } => {
                    targets.insert(("document".into(), change.document_id.clone()));
                    targets.insert(("purpose".into(), change.document_id.clone()));
                    if protected_on(tx, &change.document_id)? {
                        impact
                            .protected_documents
                            .insert(change.document_id.clone());
                    }
                }
                AgentChange::Relation { change } => {
                    targets.insert(("relation".into(), change.relation_id.clone()));
                    for id in [&change.source_id, &change.target_id] {
                        targets.insert(("document".into(), id.clone()));
                        targets.insert(("task".into(), id.clone()));
                        if protected_on(tx, id)? {
                            impact.protected_documents.insert(id.clone());
                        }
                    }
                    if !change.active {
                        impact
                            .destructive_relations
                            .insert(change.relation_id.clone());
                    }
                    if change.active
                        && change.kind == "supports"
                        && !request.relation_bases.contains_key(&change.relation_id)
                    {
                        return Err(Error::InvalidInput(
                            "supports requires pinned source and target revisions".into(),
                        ));
                    }
                }
                AgentChange::Task { change } => {
                    targets.insert(("task".into(), change.task_id.clone()));
                    targets.insert(("document".into(), change.task_id.clone()));
                    for result in &change.results {
                        targets.insert(("document".into(), result.evidence.document_id.clone()));
                    }
                }
                AgentChange::Handoff { change } => {
                    targets.insert(("handoff".into(), change.handoff_id.clone()));
                    for task in &change.tasks {
                        targets.insert(("task".into(), task.task_id.clone()));
                        targets.insert(("document".into(), task.task_id.clone()));
                    }
                    for evidence in &change.evidence {
                        targets.insert(("document".into(), evidence.document_id.clone()));
                    }
                }
                AgentChange::Annotation { change } => {
                    targets.insert(("annotation".into(), change.thread_id.clone()));
                    match &change.action {
                        AnnotationAction::Create { document_id, .. }
                        | AnnotationAction::CreateSelection { document_id, .. } => {
                            targets.insert(("document".into(), document_id.clone()));
                        }
                        AnnotationAction::Reply { changes, .. } => {
                            for item in changes {
                                targets.insert(("document".into(), item.document_id.clone()));
                            }
                        }
                        _ => (),
                    }
                }
                AgentChange::Proposal { change } => {
                    targets.insert(("proposal".into(), change.id().into()));
                    if let ProposalMutation::Submit {
                        documents,
                        relations,
                        annotations,
                        supersedes,
                        ..
                    } = change
                    {
                        for doc in documents {
                            targets.insert(("document".into(), doc.document_id.clone()));
                        }
                        for edge in relations {
                            targets.insert(("relation".into(), edge.relation_id.clone()));
                            targets.insert(("document".into(), edge.source_id.clone()));
                            targets.insert(("document".into(), edge.target_id.clone()));
                        }
                        for item in annotations {
                            targets.insert(("annotation".into(), item.thread_id.clone()));
                        }
                        if let Some(id) = supersedes {
                            targets.insert(("proposal".into(), id.clone()));
                        }
                    }
                }
            }
        }
        let document_ids: Vec<_> = targets
            .iter()
            .filter(|(kind, _)| kind == "document")
            .map(|(_, id)| id.clone())
            .collect();
        for id in document_ids {
            targets.insert(("adjacency".into(), id.clone()));
            targets.insert(("task".into(), id.clone()));
            let mut statement=tx.prepare("WITH RECURSIVE dependencies(id) AS (SELECT ?1 UNION SELECT r.target_id FROM relations r JOIN dependencies d ON r.source_id=d.id WHERE r.active=1 AND r.kind='depends_on') SELECT id FROM dependencies")?;
            for row in statement.query_map([&id], |r| r.get::<_, String>(0))? {
                let dependency = row?;
                targets.insert(("document".into(), dependency.clone()));
                targets.insert(("task".into(), dependency.clone()));
                targets.insert(("adjacency".into(), dependency));
            }
        }
        let baseline = targets
            .into_iter()
            .map(|(kind, id)| snapshot_on(tx, &kind, &id))
            .collect::<Result<Vec<_>>>()?;
        // Use the actual write validators against a savepoint, so preflight and execution share semantics.
        // Candidate bodies stay in memory; neither files nor SQL facts survive preflight.
        tx.execute_batch("SAVEPOINT operation_preflight")?;
        let sequence = m2::sequence(tx)?;
        let mut governed = self.governed(identity, request);
        governed.execution_origin.as_mut().unwrap().staged_bodies =
            Some(Arc::new(Mutex::new(BTreeMap::new())));
        let result = governed.apply_operations_on(tx, &request.changes, sequence, sequence + 1);
        tx.execute_batch("ROLLBACK TO operation_preflight; RELEASE operation_preflight")?;
        result?;
        Ok((baseline, impact))
    }
}

fn validate_reason(reason: &str) -> Result<()> {
    if reason.trim().is_empty() || reason.len() > 4096 {
        return Err(Error::InvalidInput(
            "reason must contain 1–4096 bytes".into(),
        ));
    }
    Ok(())
}

// Conservative text replacement signal: appends and metadata-only edits do not count as overwrites.
fn replaces_body(before: &str, after: &str) -> bool {
    let before: Vec<_> = before.chars().collect();
    let after: Vec<_> = after.chars().collect();
    if before.is_empty() || before == after {
        return false;
    }
    let prefix = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = before.len() - prefix - suffix;
    removed.saturating_mul(2) >= before.len()
}

fn validate_request(request: &OperationRequest) -> Result<()> {
    validate_reason(&request.reason)?;
    let changes = &request.changes;
    if changes.idempotency_key.trim().is_empty()
        || changes.idempotency_key.len() > 128
        || changes.actor.trim().is_empty()
        || changes.actor.len() > 128
        || changes.operations.is_empty()
        || changes.operations.len() > 16
        || changes.expected_sequence.is_some_and(|s| s < 0)
        || serde_json::to_vec(request)?.len() > 1024 * 1024
    {
        return Err(Error::InvalidInput(
            "operation requires a bounded 1–16 item changeset".into(),
        ));
    }
    for (id, basis) in &request.relation_bases {
        validate_id(id)?;
        if basis.source_revision < 1
            || basis.target_revision < 1
            || !changes
                .operations
                .iter()
                .any(|op| matches!(op,AgentChange::Relation {change} if change.relation_id==*id))
        {
            return Err(Error::InvalidInput(
                "relation basis must identify a relation in this operation".into(),
            ));
        }
    }
    Ok(())
}

fn policy_on(connection: &Connection) -> Result<(i64, OperationPolicy)> {
    require_governance(connection)?;
    let (revision, config): (i64, String) = connection.query_row(
        "SELECT revision,config FROM operation_policy WHERE singleton=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((revision, serde_json::from_str(&config)?))
}

fn control_event_on(tx: &Connection, kind: &str, result: &Value) -> Result<()> {
    let sequence = m2::sequence(tx)? + 1;
    let key = format!("{kind}-{}", Uuid::new_v4());
    let payload = serde_json::to_string(result)?;
    tx.execute("UPDATE project SET sequence=?1", [sequence])?;
    tx.execute(
        "INSERT INTO events VALUES(?1,?2,?3,?4,?5)",
        params![sequence, key, hash(payload.as_bytes()), payload, now()],
    )?;
    Ok(())
}

fn load_on(connection: &Connection, id: &str) -> Result<StoredIntent> {
    validate_id(id)?;
    require_governance(connection)?;
    let row=connection.query_row("SELECT principal_id,authorization_revision,policy_revision,payload_hash,payload,baseline,impact,risk,state,created_at,expires_at,approved_until,decision_note,receipt FROM operation_intents WHERE id=?1",[id],|r|{
        Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,
            r.get::<_,String>(6)?,r.get::<_,u8>(7)?,r.get::<_,String>(8)?,r.get::<_,i64>(9)?,r.get::<_,i64>(10)?,r.get::<_,Option<i64>>(11)?,r.get::<_,Option<String>>(12)?,r.get::<_,Option<String>>(13)?))
    }).optional()?.ok_or(Error::NotFound)?;
    let request: OperationRequest = serde_json::from_str(&row.4)?;
    if hash(row.4.as_bytes()) != row.3 {
        return Err(Error::Integrity("operation payload hash mismatch".into()));
    }
    let expired = matches!(row.8.as_str(), "pending" | "prepared" | "approved")
        && (row.10 <= now() || (row.8 == "approved" && row.11.is_none_or(|until| until <= now())));
    Ok(StoredIntent {
        view: OperationIntent {
            intent_id: id.into(),
            principal_id: row.0,
            payload_hash: row.3,
            policy_revision: row.2,
            risk: row.7,
            state: if expired { "expired".into() } else { row.8 },
            reason: request.reason.clone(),
            impact: serde_json::from_str(&row.6)?,
            created_at: row.9,
            expires_at: row.10,
            approved_until: row.11,
            decision_note: row.12,
            receipt: row.13.map(|s| serde_json::from_str(&s)).transpose()?,
        },
        authorization_revision: row.1,
        request,
        baseline: serde_json::from_str(&row.5)?,
    })
}

fn snapshot_on(connection: &Connection, kind: &str, id: &str) -> Result<Baseline> {
    validate_id(id)?;
    if kind == "adjacency" {
        let mut statement=connection.prepare("SELECT id,current_revision,source_id,target_id,kind,active FROM relations WHERE source_id=?1 OR target_id=?1 ORDER BY id")?;
        let rows = statement
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, bool>(5)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        return Ok(Baseline {
            kind: kind.into(),
            id: id.into(),
            revision: 0,
            hash: Some(hash(&serde_json::to_vec(&rows)?)),
        });
    }
    let query=match kind {
        "document"=>"SELECT d.current_revision,r.content_hash FROM documents d JOIN document_revisions r ON r.document_id=d.id AND r.revision=d.current_revision WHERE d.id=?1",
        "relation"=>"SELECT current_revision,NULL FROM relations WHERE id=?1",
        "task"=>"SELECT current_revision,NULL FROM tasks WHERE task_id=?1",
        "purpose"=>"SELECT revision,NULL FROM retrieval_purposes WHERE document_id=?1",
        "annotation"=>"SELECT current_revision,NULL FROM annotation_threads WHERE id=?1",
        "proposal"=>"SELECT revision,NULL FROM proposals WHERE id=?1",
        "handoff"=>"SELECT sequence,NULL FROM handoffs WHERE id=?1",
        _=>return Err(Error::InvalidInput("invalid baseline kind".into())),
    };
    let row: Option<(i64, Option<String>)> = connection
        .query_row(query, [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let (revision, hash) = row.unwrap_or((0, None));
    Ok(Baseline {
        kind: kind.into(),
        id: id.into(),
        revision,
        hash,
    })
}

fn baseline_matches(connection: &Connection, baseline: &[Baseline]) -> Result<bool> {
    for item in baseline {
        if snapshot_on(connection, &item.kind, &item.id)? != *item {
            return Ok(false);
        }
    }
    Ok(true)
}

fn protected_on(connection: &Connection, id: &str) -> Result<bool> {
    let explicit: Option<bool> = connection
        .query_row(
            "SELECT enabled FROM document_protection WHERE document_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let baseline=connection.query_row("SELECT EXISTS(SELECT 1 FROM document_revisions WHERE document_id=?1 AND kind IN ('constraint','decision') AND status='accepted')",[id],|r|r.get(0))?;
    let mut protected = explicit.unwrap_or(baseline);
    let task:Option<String>=connection.query_row("SELECT r.payload FROM tasks t JOIN task_revisions r ON r.task_id=t.task_id AND r.revision=t.current_revision WHERE t.task_id=?1",[id],|r|r.get(0)).optional()?;
    if let Some(task) = task {
        let task: TaskSnapshot = serde_json::from_str(&task)?;
        protected |= task.user_reviewed || task.acceptance.iter().any(|item| item.requires_user);
    }
    let constrained:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM relations r LEFT JOIN document_protection p ON p.document_id=r.source_id WHERE r.target_id=?1 AND r.kind='constrains' AND r.active=1 AND COALESCE(p.enabled,EXISTS(SELECT 1 FROM document_revisions d WHERE d.document_id=r.source_id AND d.kind IN ('constraint','decision') AND d.status='accepted')))",[id],|r|r.get(0))?;
    Ok(protected || constrained)
}

fn risk_on(
    connection: &Connection,
    principal: &str,
    policy: &OperationPolicy,
    impact: &mut OperationImpact,
    exclude: Option<&str>,
) -> Result<u8> {
    let mut docs = impact.destructive_documents.clone();
    let mut edges = impact.destructive_relations.clone();
    let mut query=connection.prepare("SELECT impact FROM operation_intents WHERE principal_id=?1 AND created_at>=?2 AND (?3 IS NULL OR id<>?3)")?;
    let rows = query.query_map(
        params![principal, now() - AGGREGATION_SECONDS, exclude],
        |r| r.get::<_, String>(0),
    )?;
    for row in rows {
        let previous: OperationImpact = serde_json::from_str(&row?)?;
        docs.extend(previous.destructive_documents);
        edges.extend(previous.destructive_relations);
    }
    let doc_total = connection.query_row(
        "SELECT COUNT(*) FROM documents WHERE status NOT IN ('archived','superseded','rejected')",
        [],
        |r| r.get::<_, i64>(0),
    )? as usize;
    let edge_total =
        connection.query_row("SELECT COUNT(*) FROM relations WHERE active=1", [], |r| {
            r.get::<_, i64>(0)
        })? as usize;
    if !impact.destructive_documents.is_empty()
        && (docs.len() >= policy.document_limit
            || (docs.len() >= policy.document_floor
                && docs.len().saturating_mul(100) >= doc_total.saturating_mul(policy.percentage)))
    {
        impact.reasons.insert("bulk_document_replacement".into());
    }
    if !impact.destructive_relations.is_empty()
        && (edges.len() >= policy.relation_limit
            || (edges.len() >= policy.relation_floor
                && edges.len().saturating_mul(100) >= edge_total.saturating_mul(policy.percentage)))
    {
        impact.reasons.insert("bulk_relation_deactivation".into());
    }
    if !impact.protected_documents.is_empty() {
        impact.reasons.insert("protected_baseline".into());
    }
    Ok(if !impact.reasons.is_empty() {
        3
    } else if !impact.destructive_relations.is_empty() || !impact.destructive_documents.is_empty() {
        2
    } else {
        1
    })
}
