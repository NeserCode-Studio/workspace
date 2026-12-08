CREATE TABLE project (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    project_id TEXT NOT NULL,
    name TEXT NOT NULL,
    sequence INTEGER NOT NULL DEFAULT 0,
    allow_cloud INTEGER NOT NULL DEFAULT 0 CHECK (allow_cloud IN (0, 1))
);
CREATE TABLE documents (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('design', 'constraint', 'decision')),
    status TEXT NOT NULL CHECK (status IN ('draft', 'proposed', 'accepted', 'superseded', 'archived', 'rejected')),
    current_revision INTEGER NOT NULL CHECK (current_revision > 0)
);
CREATE TABLE document_revisions (
    document_id TEXT NOT NULL REFERENCES documents(id),
    revision INTEGER NOT NULL CHECK (revision > 0),
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    source TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (document_id, revision)
);
CREATE TABLE events (
    sequence INTEGER PRIMARY KEY,
    request_key TEXT UNIQUE NOT NULL,
    payload_hash TEXT NOT NULL,
    receipt TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE VIRTUAL TABLE document_fts USING fts5(document_id UNINDEXED, revision UNINDEXED, tokens);
CREATE TABLE embedding_generations (
    id TEXT PRIMARY KEY,
    space TEXT NOT NULL
);
CREATE TABLE vectors (
    generation_id TEXT NOT NULL REFERENCES embedding_generations(id),
    document_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    embedding BLOB NOT NULL,
    PRIMARY KEY (generation_id, document_id, revision),
    FOREIGN KEY (document_id, revision) REFERENCES document_revisions(document_id, revision)
);
PRAGMA user_version = 1;
