CREATE TABLE openmw_config_writes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    installation_id INTEGER NOT NULL REFERENCES installations (id) ON DELETE CASCADE,
    destination BLOB NOT NULL,
    parent_identity BLOB NOT NULL,
    original_identity BLOB,
    original_len INTEGER,
    original_sha256 BLOB,
    output_identity BLOB NOT NULL,
    output_len INTEGER NOT NULL,
    output_sha256 BLOB NOT NULL,
    retained_path BLOB,
    state TEXT NOT NULL
        CHECK (state IN ('pending', 'confirmed', 'not_applied', 'restored')),
    CHECK ((original_identity IS NULL) = (original_len IS NULL)),
    CHECK ((original_identity IS NULL) = (original_sha256 IS NULL))
) STRICT;

CREATE INDEX openmw_config_writes_installation
    ON openmw_config_writes (installation_id, id);
