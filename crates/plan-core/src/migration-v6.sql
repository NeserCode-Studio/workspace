CREATE TABLE proposals (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    payload TEXT NOT NULL,
    payload_hash TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('pending','approved','returned')),
    revision INTEGER NOT NULL CHECK(revision IN (1,2)),
    actor TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('agent','local_review')),
    supersedes TEXT REFERENCES proposals(id),
    created_sequence INTEGER NOT NULL,
    updated_sequence INTEGER NOT NULL,
    feedback TEXT,
    reviewed_at INTEGER,
    created_at INTEGER NOT NULL
);
CREATE INDEX proposals_updated ON proposals(updated_sequence,id);
CREATE INDEX proposals_status_updated ON proposals(status,updated_sequence,id);
CREATE TABLE proposal_bodies (
    proposal_id TEXT NOT NULL REFERENCES proposals(id),
    document_id TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    PRIMARY KEY(proposal_id,document_id)
);
PRAGMA user_version = 6;
