-- M2-H01 settings roles.
--
-- The reviewed settings choice now has durable role tokens, reviewed payload
-- bytes, verified root identities and save-back capture records. A catalog at
-- version 9 is refused by `schema.rs`; this script runs only while creating a
-- fresh catalog.

-- One reviewed intent: a library source or a reviewed settings payload. A
-- settings row has no mod source; a library row has no payload.
ALTER TABLE plan_intents RENAME TO plan_intents_v9;

CREATE TABLE plan_intents (
    plan_id INTEGER NOT NULL REFERENCES deployment_plans (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    role TEXT NOT NULL CHECK (role IN ('data', 'plugin_settings', 'game_ini')),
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
        (role = 'data'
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
    (plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
     source_identity, source_sha, source_len, payload, original)
SELECT plan_id, ordinal, role, path, parent, leaf, source_id, source_path,
       source_identity, source_sha, source_len, NULL, original
FROM plan_intents_v9;

DROP TABLE plan_intents_v9;

CREATE UNIQUE INDEX plan_intents_folded_path
    ON plan_intents (plan_id, role, lower(path));

-- Verified settings directory identities, durable with the plan, operation and
-- generation. A NULL pair is an assets-only record.
ALTER TABLE deployment_plans ADD COLUMN plugins_root BLOB;
ALTER TABLE deployment_plans ADD COLUMN ini_root BLOB;
ALTER TABLE deployment_plans ADD COLUMN settings_seal BLOB CHECK (settings_seal IS NULL OR length(settings_seal) = 32);

ALTER TABLE operations ADD COLUMN plugins_root BLOB;
ALTER TABLE operations ADD COLUMN ini_root BLOB;

ALTER TABLE generations ADD COLUMN plugins_root BLOB;
ALTER TABLE generations ADD COLUMN ini_root BLOB;

-- Save-back of one touched live settings leaf into the deployed profile. The
-- primary key makes a retry update exactly one row.
CREATE TABLE operation_captures (
    operation_id INTEGER NOT NULL REFERENCES operations (id),
    role TEXT NOT NULL CHECK (role IN ('plugin_settings', 'game_ini')),
    leaf TEXT NOT NULL,
    phase TEXT NOT NULL CHECK (phase IN ('attempting', 'done', 'absent', 'failed')),
    source_sha256 BLOB CHECK (source_sha256 IS NULL OR length(source_sha256) = 32),
    source_len INTEGER CHECK (source_len IS NULL OR source_len >= 0),
    source_identity BLOB,
    retained TEXT,
    PRIMARY KEY (operation_id, role, leaf)
) STRICT;
