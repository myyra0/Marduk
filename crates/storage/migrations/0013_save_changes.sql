-- D01.2 local save-change journal. A batch records the reviewed children and
-- the exact source/destination identities; a step is deleted only once its
-- effect is complete. Absolute parent spellings are stored as locator blobs,
-- never as display text.

CREATE TABLE save_change_batches (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    installation_id INTEGER NOT NULL REFERENCES installations (id),
    profile_id INTEGER NOT NULL REFERENCES profiles (id),
    created INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE save_change_steps (
    batch_id INTEGER NOT NULL REFERENCES save_change_batches (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    kind TEXT NOT NULL CHECK (kind IN ('copy', 'move', 'remove')),
    source_directory BLOB NOT NULL,
    source_parent_identity BLOB NOT NULL,
    source_leaf TEXT NOT NULL,
    source_identity BLOB NOT NULL,
    source_sha256 BLOB NOT NULL CHECK (length(source_sha256) = 32),
    destination_directory BLOB,
    destination_parent_identity BLOB,
    destination_leaf TEXT,
    stage_slot TEXT NOT NULL,
    published_identity BLOB,
    published_sha256 BLOB CHECK (
        published_sha256 IS NULL OR length(published_sha256) = 32
    ),
    removed_slot TEXT NOT NULL,
    status TEXT NOT NULL CHECK (
        status IN (
            'ready',
            'target_staged',
            'target_confirmed',
            'source_removing',
            'done',
            'cleanup_pending'
        )
    ),
    PRIMARY KEY (batch_id, ordinal)
) STRICT;
