CREATE TABLE plan_preview_parents (
    plan_id INTEGER NOT NULL REFERENCES deployment_plans (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role = 'data'),
    path TEXT NOT NULL CHECK (length(path) > 0),
    identity BLOB NOT NULL,
    PRIMARY KEY (plan_id, role, path)
) STRICT;
