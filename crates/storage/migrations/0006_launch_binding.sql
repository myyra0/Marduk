-- The live library binding reviewed at Preview: each overlay row's durable
-- identity, length and SHA-256. Apply re-reads the same library bytes and
-- refuses with `StalePlan` when any fingerprint moved between Preview and
-- Apply. A NULL row predates the binding and is never launchable.

ALTER TABLE private_views ADD COLUMN binding BLOB;
