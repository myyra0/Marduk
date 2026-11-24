-- The reviewed settings choice is durable with the plan. Assets-only plans are
-- the only ones a current client can create; `full` is recorded for a future
-- qualified settings route and is never inferred from the mode or live files.
-- The default keeps pre-existing rows readable; no deployed catalog exists.

ALTER TABLE deployment_plans
    ADD COLUMN settings TEXT NOT NULL DEFAULT 'assets_only'
    CHECK (settings IN ('full', 'assets_only'));
