-- Additive selected-definition records. Kept out of the version-gated layout so
-- a schema-20 catalog gains only an unused table and older builds ignore it.
-- The pin is the definition identity; the locator is only revalidation input and
-- the document is the admitted bytes retained for a source that later drifts or
-- disappears.
CREATE TABLE IF NOT EXISTS installation_definitions (
    installation_id INTEGER PRIMARY KEY REFERENCES installations (id) ON DELETE CASCADE,
    source TEXT NOT NULL CHECK (source IN ('built_in', 'user_local', 'verified_cache')),
    key TEXT NOT NULL,
    sha256 BLOB NOT NULL CHECK (length(sha256) = 32),
    locator BLOB,
    document BLOB
) STRICT;
