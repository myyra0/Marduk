-- Additive journaled records for behaviour-generated Data/GameRoot file writes.
-- Idempotent so schema-20 catalogs gain the table on open without a layout-version change.
CREATE TABLE IF NOT EXISTS deployed_file_writes (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    operation_id INTEGER NOT NULL CHECK (operation_id > 0),
    role TEXT NOT NULL CHECK (role IN ('data', 'game_root')),
    path TEXT NOT NULL,
    original_bytes BLOB,
    written_sha256 BLOB NOT NULL CHECK (length(written_sha256) = 32),
    UNIQUE (operation_id, role, path)
) STRICT;

CREATE INDEX IF NOT EXISTS deployed_file_writes_op
    ON deployed_file_writes (operation_id, id);
