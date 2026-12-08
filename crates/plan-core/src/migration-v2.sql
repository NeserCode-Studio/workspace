CREATE TABLE documents_v2 (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('design','constraint','decision','requirement','module','milestone','task','evidence')),
    status TEXT NOT NULL CHECK (status IN ('draft','proposed','accepted','superseded','archived','rejected')),
    current_revision INTEGER NOT NULL CHECK (current_revision > 0)
);
INSERT INTO documents_v2 SELECT * FROM documents;
DROP TABLE documents;
ALTER TABLE documents_v2 RENAME TO documents;
CREATE TABLE relations (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES documents(id),
    target_id TEXT NOT NULL REFERENCES documents(id),
    kind TEXT NOT NULL CHECK (kind IN ('depends_on','contains','implements','supports','relates_to')),
    active INTEGER NOT NULL CHECK (active IN (0,1)),
    current_revision INTEGER NOT NULL CHECK (current_revision > 0),
    CHECK (source_id <> target_id)
);
CREATE UNIQUE INDEX unique_active_relation ON relations(source_id,target_id,kind) WHERE active=1;
CREATE TABLE relation_revisions (
    relation_id TEXT NOT NULL REFERENCES relations(id),
    revision INTEGER NOT NULL,
    source_id TEXT NOT NULL REFERENCES documents(id),
    target_id TEXT NOT NULL REFERENCES documents(id),
    kind TEXT NOT NULL,
    active INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (relation_id,revision)
);
CREATE TABLE bindings (
    repository TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL
);
PRAGMA user_version=2;
