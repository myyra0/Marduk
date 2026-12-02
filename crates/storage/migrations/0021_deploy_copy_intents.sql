ALTER TABLE plan_intents RENAME TO plan_intents_v21;
CREATE TABLE plan_intents (
    plan_id INTEGER NOT NULL REFERENCES deployment_plans (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    role TEXT NOT NULL CHECK (role IN ('data', 'plugin_settings', 'game_ini', 'game_root', 'user_data')),
    path TEXT NOT NULL,
    parent BLOB NOT NULL,
    leaf TEXT NOT NULL,
    source_id INTEGER REFERENCES mods (id) CHECK (source_id IS NULL OR source_id > 0),
    source_path TEXT,
    source_identity BLOB,
    source_sha BLOB CHECK (source_sha IS NULL OR length(source_sha) = 32),
    source_len INTEGER CHECK (source_len IS NULL OR source_len >= 0),
    payload BLOB,
    original BLOB NOT NULL,
    read_only INTEGER NOT NULL DEFAULT 0 CHECK (read_only IN (0, 1)),
    unix_mtime INTEGER CHECK (unix_mtime >= 0),
    PRIMARY KEY (plan_id, ordinal),
    UNIQUE (plan_id, role, path),
    CHECK (read_only = 0 OR (role = 'plugin_settings' AND payload IS NOT NULL)),
    CHECK (unix_mtime IS NULL OR (role = 'data' AND payload IS NULL)),
    CHECK (
        (role IN ('data', 'game_root', 'user_data')
            AND source_id IS NOT NULL AND source_path IS NOT NULL AND source_identity IS NOT NULL
            AND source_sha IS NOT NULL AND source_len IS NOT NULL AND payload IS NULL)
        OR
        (source_id IS NULL AND source_path IS NULL AND source_identity IS NULL
            AND source_sha IS NULL AND source_len IS NULL
            AND (payload IS NOT NULL OR unix_mtime IS NOT NULL))
    )
) STRICT;
INSERT INTO plan_intents (rowid, plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
    source_identity, source_sha, source_len, payload, original)
SELECT rowid, plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
    source_identity, source_sha, source_len, payload, original FROM plan_intents_v21;
DROP TABLE plan_intents_v21;
CREATE UNIQUE INDEX plan_intents_folded_path ON plan_intents (plan_id, role, lower(path));
