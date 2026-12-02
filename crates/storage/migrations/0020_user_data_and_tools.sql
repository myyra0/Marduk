ALTER TABLE plan_intents RENAME TO plan_intents_v20;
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
    PRIMARY KEY (plan_id, ordinal),
    UNIQUE (plan_id, role, path),
    CHECK (
        (role IN ('data', 'game_root', 'user_data')
            AND source_id IS NOT NULL AND source_path IS NOT NULL AND source_identity IS NOT NULL
            AND source_sha IS NOT NULL AND source_len IS NOT NULL AND payload IS NULL)
        OR
        (role IN ('plugin_settings', 'game_ini', 'user_data')
            AND source_id IS NULL AND source_path IS NULL AND source_identity IS NULL
            AND source_sha IS NULL AND source_len IS NULL AND payload IS NOT NULL)
    )
) STRICT;
INSERT INTO plan_intents (rowid, plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
    source_identity, source_sha, source_len, payload, original)
SELECT rowid, plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
    source_identity, source_sha, source_len, payload, original FROM plan_intents_v20;
DROP TABLE plan_intents_v20;
CREATE UNIQUE INDEX plan_intents_folded_path ON plan_intents (plan_id, role, lower(path));

ALTER TABLE operation_steps DROP COLUMN role;
ALTER TABLE operation_steps ADD COLUMN role TEXT GENERATED ALWAYS AS (
    CASE substr(target, 1, 1)
        WHEN x'00' THEN 'data'
        WHEN x'01' THEN 'plugin_settings'
        WHEN x'02' THEN 'game_ini'
        WHEN x'03' THEN 'game_root'
        WHEN x'04' THEN 'user_data'
    END
) VIRTUAL NOT NULL;

CREATE TABLE installation_user_data (
    installation_id INTEGER PRIMARY KEY REFERENCES installations (id),
    installation_root BLOB NOT NULL,
    runtime TEXT NOT NULL CHECK (runtime IN ('proton', 'native', 'windows')),
    location BLOB NOT NULL,
    identity BLOB NOT NULL
) STRICT;

CREATE TABLE installation_tools (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    installation_id INTEGER NOT NULL REFERENCES installations (id),
    name TEXT NOT NULL,
    executable BLOB NOT NULL
) STRICT;

ALTER TABLE private_views ADD COLUMN tool_review BLOB;

ALTER TABLE capture_outputs RENAME TO capture_outputs_v20;
CREATE TABLE capture_outputs (
    launch_id INTEGER NOT NULL REFERENCES private_views (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('data', 'plugin_settings', 'game_ini', 'game_root', 'user_data')),
    path TEXT NOT NULL,
    identity BLOB NOT NULL,
    sha256 BLOB NOT NULL CHECK (length(sha256) = 32),
    len INTEGER NOT NULL CHECK (len >= 0),
    PRIMARY KEY (launch_id, role, path)
) STRICT;
INSERT INTO capture_outputs SELECT * FROM capture_outputs_v20;
DROP TABLE capture_outputs_v20;
