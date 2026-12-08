CREATE TABLE annotation_threads (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    document_revision INTEGER NOT NULL,
    quote TEXT,
    status TEXT NOT NULL CHECK(status IN ('open', 'resolved')),
    current_revision INTEGER NOT NULL CHECK(current_revision > 0),
    updated_sequence INTEGER NOT NULL,
    FOREIGN KEY(document_id, document_revision) REFERENCES document_revisions(document_id, revision)
);
CREATE INDEX annotation_document ON annotation_threads(document_id, updated_sequence, id);
CREATE INDEX annotation_updates ON annotation_threads(updated_sequence, id);
CREATE TABLE annotation_entries (
    thread_id TEXT NOT NULL REFERENCES annotation_threads(id),
    revision INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('create', 'reply', 'resolve', 'reopen')),
    body TEXT NOT NULL,
    changes TEXT NOT NULL,
    actor TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('local_review', 'agent')),
    project_sequence INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(thread_id, revision)
);
PRAGMA user_version = 5;
