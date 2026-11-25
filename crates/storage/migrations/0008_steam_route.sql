-- The reviewed Steam Play route for a Windows game target. Preview records the
-- resolved custom tool, runtime and environment roots; Apply re-verifies this
-- record instead of re-reading a Steam mapping that may have changed. A native
-- Linux route leaves it NULL.

ALTER TABLE private_views ADD COLUMN steam_route BLOB;
