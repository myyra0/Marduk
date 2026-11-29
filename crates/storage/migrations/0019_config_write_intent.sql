-- A config write records its destination-side siblings before it creates them,
-- so an interrupted stage or publication never leaves an unjournaled sibling.
-- `staged` separates the pre-stage intent row (output fields still describe the
-- rendered target while `output_identity` is a placeholder) from the row whose
-- staged object has been observed. Existing rows were always recorded after
-- staging, so they start staged.
ALTER TABLE openmw_config_writes
    ADD COLUMN staged INTEGER NOT NULL DEFAULT 1 CHECK (staged IN (0, 1));

ALTER TABLE openmw_config_writes ADD COLUMN staged_path BLOB;

-- The retained sibling's own identity. On Linux it is the exchanged original
-- object; on Windows it is the flushed copy, whose file ID differs from the
-- live original used for reconciliation.
ALTER TABLE openmw_config_writes ADD COLUMN retained_identity BLOB;
ALTER TABLE openmw_config_writes ADD COLUMN retained_len INTEGER;
ALTER TABLE openmw_config_writes ADD COLUMN retained_sha256 BLOB;
