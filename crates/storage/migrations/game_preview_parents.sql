-- Additive preview-parent records for GameRoot directories created during preview.
CREATE TABLE IF NOT EXISTS plan_game_preview_parents (
    plan_id INTEGER NOT NULL REFERENCES deployment_plans (id) ON DELETE CASCADE,
    path TEXT NOT NULL CHECK (length(path) > 0),
    identity BLOB NOT NULL,
    PRIMARY KEY (plan_id, path)
) STRICT;
