CREATE TABLE openmw_config_bindings (
    installation_id INTEGER PRIMARY KEY REFERENCES installations (id) ON DELETE CASCADE,
    destination BLOB NOT NULL,
    parent_identity BLOB NOT NULL
) STRICT;
