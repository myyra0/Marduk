-- Additive review seal per physical deployment plan. Idempotent so a catalog
-- gains the table on open without a layout-version change. The seal is the
-- canonical digest of the admitted archive patch set; Apply recomputes it from
-- live inputs before any effect.
CREATE TABLE IF NOT EXISTS archive_reviews (
    plan_id INTEGER PRIMARY KEY CHECK (plan_id > 0),
    seal BLOB NOT NULL CHECK (length(seal) = 32)
) STRICT;
