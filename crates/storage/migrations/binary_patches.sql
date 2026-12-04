-- Additive journaled binary patch records (e.g. RE Engine PAK hash invalidation).
-- Idempotent so schema-20 catalogs gain the table on open without a layout-version change.
CREATE TABLE IF NOT EXISTS binary_patches (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    scope_kind TEXT NOT NULL CHECK (scope_kind IN ('deploy', 'launch')),
    scope_id INTEGER NOT NULL CHECK (scope_id > 0),
    pak_rel TEXT NOT NULL,
    expected_sha256 BLOB NOT NULL CHECK (length(expected_sha256) = 32),
    offset INTEGER NOT NULL CHECK (offset >= 0),
    original BLOB NOT NULL,
    replacement BLOB NOT NULL,
    -- New records pin the reviewed prefix and the live native identity. Legacy
    -- rows leave both NULL and are checked through the engine's PAK adapter.
    reviewed_len INTEGER CHECK (reviewed_len IS NULL OR reviewed_len > 0),
    file_identity BLOB,
    UNIQUE (scope_kind, scope_id, pak_rel, offset)
) STRICT;

CREATE INDEX IF NOT EXISTS binary_patches_scope
    ON binary_patches (scope_kind, scope_id, id);
