-- Capture-owned output records. One row is written only when capture has
-- already produced the output file; the role/path identify the recorded file
-- and the identity/digest/length bind the exact bytes promotion reviews. The
-- table is additive: existing private-view, settings and binding encodings are
-- not read or rewritten by this migration.
CREATE TABLE capture_outputs (
    launch_id INTEGER NOT NULL REFERENCES private_views (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('data', 'plugin_settings', 'game_ini', 'game_root')),
    path TEXT NOT NULL,
    identity BLOB NOT NULL,
    sha256 BLOB NOT NULL CHECK (length(sha256) = 32),
    len INTEGER NOT NULL CHECK (len >= 0),
    PRIMARY KEY (launch_id, role, path)
) STRICT;
