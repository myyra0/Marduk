-- Windows private views reuse the managed-launch records with a second route.
-- SQLite cannot widen a CHECK in place, so both tables are rebuilt and the
-- rows are copied through a temp table that has no foreign key. The
-- `runtime`/`runtime_hash` columns record which USVFS artifact a launch loaded;
-- the Linux route leaves them NULL.

CREATE TEMP TABLE private_view_settings_copy AS
    SELECT launch_id, role, source, view, ordinal FROM private_view_settings;

CREATE TABLE private_views_v5 (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    installation_id INTEGER NOT NULL REFERENCES installations (id),
    location BLOB NOT NULL,
    installation BLOB NOT NULL,
    data BLOB NOT NULL,
    game_key TEXT NOT NULL,
    profile_id INTEGER NOT NULL REFERENCES profiles (id),
    revision BLOB NOT NULL CHECK (length(revision) = 32),
    mode TEXT NOT NULL CHECK (mode IN ('linux_private_view', 'windows_usvfs')),
    executable_kind TEXT NOT NULL CHECK (executable_kind IN ('game', 'tool')),
    executable BLOB NOT NULL,
    working_directory BLOB NOT NULL,
    game_root BLOB NOT NULL,
    data_root BLOB NOT NULL,
    view_root BLOB,
    output_directory BLOB NOT NULL,
    runtime BLOB,
    runtime_hash TEXT,
    launch_state TEXT NOT NULL CHECK (
        launch_state IN ('prepared', 'running', 'exited', 'capture_failed', 'failed')
    ),
    spawn_state TEXT NOT NULL CHECK (
        spawn_state IN ('previewed', 'spawning', 'spawned', 'failed')
    ),
    pid INTEGER CHECK (pid IS NULL OR pid > 0),
    pgid INTEGER CHECK (pgid IS NULL OR pgid > 0),
    started_at TEXT,
    exit_observed INTEGER NOT NULL DEFAULT 0 CHECK (exit_observed IN (0, 1)),
    cleanup_state TEXT NOT NULL CHECK (cleanup_state IN ('pending', 'complete', 'blocked')),
    cleanup_reason TEXT,
    manifest BLOB NOT NULL,
    captured INTEGER NOT NULL DEFAULT 0 CHECK (captured IN (0, 1)),
    created_at TEXT NOT NULL,
    CHECK ((spawn_state = 'spawned') = (pid IS NOT NULL)),
    CHECK ((spawn_state = 'spawned') = (pgid IS NOT NULL)),
    CHECK (spawn_state = 'spawned' OR started_at IS NULL),
    CHECK ((mode = 'windows_usvfs') = (runtime IS NOT NULL)),
    CHECK ((runtime IS NULL) = (runtime_hash IS NULL))
) STRICT;

INSERT INTO private_views_v5 (
    id, installation_id, location, installation, data, game_key, profile_id, revision,
    mode, executable_kind, executable, working_directory, game_root, data_root,
    view_root, output_directory, runtime, runtime_hash, launch_state, spawn_state,
    pid, pgid, started_at, exit_observed, cleanup_state, cleanup_reason, manifest,
    captured, created_at)
SELECT
    id, installation_id, location, installation, data, game_key, profile_id, revision,
    mode, executable_kind, executable, working_directory, game_root, data_root,
    view_root, output_directory, NULL, NULL, launch_state, spawn_state,
    pid, pgid, started_at, exit_observed, cleanup_state, cleanup_reason, manifest,
    captured, created_at
FROM private_views;

DROP TABLE private_view_settings;
DROP TABLE private_views;

ALTER TABLE private_views_v5 RENAME TO private_views;

CREATE TABLE private_view_settings (
    launch_id INTEGER NOT NULL REFERENCES private_views (id),
    role TEXT NOT NULL,
    source BLOB NOT NULL,
    view BLOB NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    PRIMARY KEY (launch_id, role),
    UNIQUE (launch_id, ordinal)
) STRICT;

INSERT INTO private_view_settings (launch_id, role, source, view, ordinal)
    SELECT launch_id, role, source, view, ordinal FROM private_view_settings_copy;

DROP TABLE private_view_settings_copy;
