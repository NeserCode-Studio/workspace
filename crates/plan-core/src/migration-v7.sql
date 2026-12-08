CREATE TABLE annotation_threads_v7 (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL,
    document_revision INTEGER NOT NULL,
    quote TEXT,
    status TEXT NOT NULL CHECK(status IN ('open', 'resolved')),
    current_revision INTEGER NOT NULL CHECK(current_revision > 0),
    updated_sequence INTEGER NOT NULL,
    proposal_id TEXT REFERENCES proposals(id),
    selection TEXT
);
INSERT INTO annotation_threads_v7(id,document_id,document_revision,quote,status,current_revision,updated_sequence)
SELECT id,document_id,document_revision,quote,status,current_revision,updated_sequence FROM annotation_threads;
CREATE TABLE annotation_entries_v7 (
    thread_id TEXT NOT NULL REFERENCES annotation_threads_v7(id),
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
INSERT INTO annotation_entries_v7 SELECT * FROM annotation_entries;
DROP TABLE annotation_entries;
DROP TABLE annotation_threads;
ALTER TABLE annotation_threads_v7 RENAME TO annotation_threads;
ALTER TABLE annotation_entries_v7 RENAME TO annotation_entries;
CREATE INDEX annotation_document ON annotation_threads(document_id, updated_sequence, id);
CREATE INDEX annotation_updates ON annotation_threads(updated_sequence, id);
CREATE INDEX annotation_proposal ON annotation_threads(proposal_id, updated_sequence, id);
PRAGMA user_version = 7;
