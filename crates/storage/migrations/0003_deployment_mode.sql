-- The reviewed publication mode is durable with the plan and with the
-- operation that executes it. A catalog created before this migration holds
-- copy plans and copy operations only, so the default is the recorded truth for
-- those rows. A plan or operation is never re-interpreted from live files.

ALTER TABLE deployment_plans
    ADD COLUMN mode TEXT NOT NULL DEFAULT 'copy'
    CHECK (mode IN ('copy', 'linux_hardlink'));

ALTER TABLE operations
    ADD COLUMN mode TEXT NOT NULL DEFAULT 'copy'
    CHECK (mode IN ('copy', 'linux_hardlink'));

-- The reviewed pre-state and the actual step pre-image are distinct for a
-- hardlink restore whose public name was edited in place after publication:
-- the recorded object authorizes the step, while the step pre-image records
-- what was on disk when the effect started. Copy rows leave this NULL and use
-- the step pre-image, which is exact.
ALTER TABLE operation_steps ADD COLUMN spec_pre BLOB;
