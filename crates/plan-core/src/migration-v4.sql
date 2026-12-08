CREATE TABLE rag_settings (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    revision INTEGER NOT NULL DEFAULT 0,
    desired_generation TEXT,
    active_generation TEXT
);
INSERT INTO rag_settings(singleton) VALUES(1);
CREATE TABLE rag_generations (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL,
    config TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('building','active','retired')),
    created_at INTEGER NOT NULL
);
CREATE TABLE rag_chunks (
    document_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    chunk_id TEXT NOT NULL,
    section_id TEXT NOT NULL,
    payload TEXT NOT NULL,
    text_hash TEXT NOT NULL,
    PRIMARY KEY(document_id,revision,chunk_id),
    FOREIGN KEY(document_id,revision) REFERENCES document_revisions(document_id,revision)
);
CREATE VIRTUAL TABLE rag_fts USING fts5(document_id UNINDEXED, revision UNINDEXED, chunk_id UNINDEXED, tokens);
CREATE TABLE rag_coverage (
    document_id TEXT PRIMARY KEY REFERENCES documents(id),
    revision INTEGER NOT NULL,
    chunker TEXT NOT NULL
);
CREATE TABLE rag_jobs (
    generation_id TEXT NOT NULL REFERENCES rag_generations(id),
    document_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('pending','running','done','failed','stale')),
    lease_token TEXT,
    lease_until INTEGER,
    attempts INTEGER NOT NULL DEFAULT 0,
    error_code TEXT,
    PRIMARY KEY(generation_id,document_id,revision),
    FOREIGN KEY(document_id,revision) REFERENCES document_revisions(document_id,revision)
);
CREATE TABLE rag_vectors (
    generation_id TEXT NOT NULL REFERENCES rag_generations(id),
    document_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    chunk_id TEXT NOT NULL,
    embedding BLOB NOT NULL,
    PRIMARY KEY(generation_id,document_id,revision,chunk_id),
    FOREIGN KEY(document_id,revision,chunk_id) REFERENCES rag_chunks(document_id,revision,chunk_id)
);
CREATE TABLE rag_cache (
    fingerprint TEXT NOT NULL,
    text_hash TEXT NOT NULL,
    embedding BLOB NOT NULL,
    PRIMARY KEY(fingerprint,text_hash)
);
PRAGMA user_version=4;
