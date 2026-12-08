CREATE TABLE tasks (
    task_id TEXT PRIMARY KEY REFERENCES documents(id),
    current_revision INTEGER NOT NULL CHECK (current_revision > 0)
);
CREATE TABLE task_revisions (
    task_id TEXT NOT NULL REFERENCES tasks(task_id),
    revision INTEGER NOT NULL CHECK (revision > 0),
    document_revision INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('todo','in_progress','blocked','ready_for_review','done','cancelled')),
    payload TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (task_id, revision),
    FOREIGN KEY (task_id, document_revision) REFERENCES document_revisions(document_id, revision)
);
CREATE INDEX task_status ON task_revisions(status,task_id,revision);
CREATE TABLE handoffs (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    document_revision INTEGER NOT NULL,
    base_sequence INTEGER NOT NULL CHECK (base_sequence >= 0),
    sequence INTEGER NOT NULL,
    payload TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (document_id, document_revision) REFERENCES document_revisions(document_id, revision)
);
PRAGMA user_version=3;
