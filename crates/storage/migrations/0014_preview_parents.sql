CREATE TABLE plan_preview_parents (
    plan_id INTEGER NOT NULL REFERENCES deployment_plans (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role = 'data'),
    path TEXT NOT NULL CHECK (length(path) > 0),
    identity BLOB NOT NULL,
    PRIMARY KEY (plan_id, role, path)
) STRICT;

-- A stale plan that a refused Apply discarded. Its creation records are gone,
-- but it must also stop vetoing another plan's cleanup because it can never be
-- applied. Claimed plans are never discarded here.
CREATE TABLE plan_preview_discards (
    plan_id INTEGER PRIMARY KEY REFERENCES deployment_plans (id) ON DELETE CASCADE
) STRICT;
