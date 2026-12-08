CREATE TABLE relations_v9 (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES documents(id),
    target_id TEXT NOT NULL REFERENCES documents(id),
    kind TEXT NOT NULL CHECK (kind IN ('depends_on','contains','implements','supports','relates_to','constrains','supersedes')),
    active INTEGER NOT NULL CHECK (active IN (0,1)),
    current_revision INTEGER NOT NULL CHECK (current_revision > 0),
    CHECK (source_id <> target_id)
);
INSERT INTO relations_v9 SELECT * FROM relations;
DROP TABLE relations;
ALTER TABLE relations_v9 RENAME TO relations;
CREATE UNIQUE INDEX unique_active_relation ON relations(source_id,target_id,kind) WHERE active=1;
-- Nonunique so legacy reverse duplicates survive for explicit conflict resolution.
CREATE INDEX relation_canonical_pair ON relations(kind,
    CASE WHEN source_id<target_id THEN source_id ELSE target_id END,
    CASE WHEN source_id<target_id THEN target_id ELSE source_id END) WHERE active=1;

CREATE TABLE IF NOT EXISTS relation_context (
    relation_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    source_revision INTEGER NOT NULL,
    target_revision INTEGER NOT NULL,
    source_hash TEXT NOT NULL,
    target_hash TEXT NOT NULL,
    reason TEXT NOT NULL,
    origin TEXT NOT NULL,
    PRIMARY KEY (relation_id, revision),
    FOREIGN KEY (relation_id, revision) REFERENCES relation_revisions(relation_id, revision)
);
CREATE TABLE IF NOT EXISTS document_reviews (
    document_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    reviewed_at INTEGER NOT NULL,
    origin TEXT NOT NULL,
    PRIMARY KEY (document_id, revision),
    FOREIGN KEY (document_id, revision) REFERENCES document_revisions(document_id, revision)
);
CREATE TABLE IF NOT EXISTS operation_policy (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    revision INTEGER NOT NULL CHECK (revision>0),
    config TEXT NOT NULL
);
INSERT OR IGNORE INTO operation_policy VALUES (1, 1,
    '{"write_paused":false,"document_limit":20,"relation_limit":50,"percentage":25,"document_floor":5,"relation_floor":10}');
CREATE TABLE IF NOT EXISTS document_protection (
    document_id TEXT PRIMARY KEY REFERENCES documents(id),
    revision INTEGER NOT NULL CHECK (revision>0),
    enabled INTEGER NOT NULL CHECK (enabled IN (0,1)),
    reason TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS operation_intents (
    id TEXT PRIMARY KEY,
    principal_id TEXT NOT NULL,
    authorization_revision INTEGER NOT NULL,
    policy_revision INTEGER NOT NULL,
    request_key TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    payload TEXT NOT NULL,
    baseline TEXT NOT NULL,
    impact TEXT NOT NULL,
    risk INTEGER NOT NULL CHECK (risk BETWEEN 1 AND 3),
    state TEXT NOT NULL CHECK (state IN ('prepared','pending','approved','applied','rejected','expired','invalidated')),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    approved_until INTEGER,
    decision_note TEXT,
    receipt TEXT,
    UNIQUE (principal_id,request_key)
);
CREATE INDEX IF NOT EXISTS operation_intents_recent ON operation_intents(principal_id,created_at);
CREATE INDEX IF NOT EXISTS operation_intents_state ON operation_intents(state,created_at);
PRAGMA user_version=9;
