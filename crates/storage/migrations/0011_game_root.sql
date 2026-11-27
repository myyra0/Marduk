ALTER TABLE plan_intents RENAME TO plan_intents_v11;

CREATE TABLE plan_intents (
    plan_id INTEGER NOT NULL REFERENCES deployment_plans (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    role TEXT NOT NULL CHECK (role IN ('data', 'plugin_settings', 'game_ini', 'game_root')),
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
        (role IN ('data', 'game_root')
            AND source_id IS NOT NULL
            AND source_path IS NOT NULL
            AND source_identity IS NOT NULL
            AND source_sha IS NOT NULL
            AND source_len IS NOT NULL
            AND payload IS NULL)
        OR
        (role IN ('plugin_settings', 'game_ini')
            AND source_id IS NULL
            AND source_path IS NULL
            AND source_identity IS NULL
            AND source_sha IS NULL
            AND source_len IS NULL
            AND payload IS NOT NULL)
    )
) STRICT;

INSERT INTO plan_intents
    (rowid, plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
     source_identity, source_sha, source_len, payload, original)
SELECT rowid, plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
       source_identity, source_sha, source_len, payload, original
FROM plan_intents_v11;

DROP TABLE plan_intents_v11;

CREATE UNIQUE INDEX plan_intents_folded_path
    ON plan_intents (plan_id, role, lower(path));

-- Project the role byte from encode_bound without rewriting sealed steps or
-- rebuilding the table referenced by recovery proofs.
ALTER TABLE operation_steps ADD COLUMN role TEXT GENERATED ALWAYS AS (
    CASE substr(target, 1, 1)
        WHEN x'00' THEN 'data'
        WHEN x'01' THEN 'plugin_settings'
        WHEN x'02' THEN 'game_ini'
        WHEN x'03' THEN 'game_root'
    END
) VIRTUAL NOT NULL;

CREATE TABLE settings_root_locators (
    plugins_root BLOB NOT NULL,
    ini_root BLOB NOT NULL,
    plugins_location BLOB NOT NULL,
    ini_location BLOB NOT NULL,
    PRIMARY KEY (plugins_root, ini_root)
) STRICT;

ALTER TABLE operations ADD COLUMN plugins_location BLOB;
ALTER TABLE operations ADD COLUMN ini_location BLOB CHECK (
    (plugins_location IS NULL) = (ini_location IS NULL)
    AND (ini_location IS NULL OR (plugins_root IS NOT NULL AND ini_root IS NOT NULL))
);
