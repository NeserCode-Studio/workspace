CREATE TABLE retrieval_purposes (
    document_id TEXT PRIMARY KEY REFERENCES documents(id),
    purpose TEXT NOT NULL CHECK(purpose IN ('knowledge','execution_record','evaluation')),
    revision INTEGER NOT NULL CHECK(revision > 0),
    document_revision INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    FOREIGN KEY(document_id,document_revision) REFERENCES document_revisions(document_id,revision)
);
CREATE INDEX retrieval_purposes_scope ON retrieval_purposes(purpose,document_id);
PRAGMA user_version=8;
