-- Managed private launches. One row records the reviewed launch intent, the
-- durable reservation that precedes the spawn, the prepared view manifest used
-- by capture, and the separately reported launch and cleanup states. The row is
-- bound to the launching installation/profile/revision; a later selection change
-- never re-binds it. The view root and output role are recorded paths, so a
-- restart can capture and clean up without the live client selection.

CREATE TABLE private_views (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    installation_id INTEGER NOT NULL REFERENCES installations (id),
    location BLOB NOT NULL,
    installation BLOB NOT NULL,
    data BLOB NOT NULL,
    game_key TEXT NOT NULL,
    profile_id INTEGER NOT NULL REFERENCES profiles (id),
    revision BLOB NOT NULL CHECK (length(revision) = 32),
    mode TEXT NOT NULL CHECK (mode = 'linux_private_view'),
    executable_kind TEXT NOT NULL CHECK (executable_kind IN ('game', 'tool')),
    executable BLOB NOT NULL,
    working_directory BLOB NOT NULL,
    game_root BLOB NOT NULL,
    data_root BLOB NOT NULL,
    view_root BLOB,
    output_directory BLOB NOT NULL,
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
    CHECK (spawn_state = 'spawned' OR started_at IS NULL)
) STRICT;

CREATE TABLE private_view_settings (
    launch_id INTEGER NOT NULL REFERENCES private_views (id),
    role TEXT NOT NULL,
    source BLOB NOT NULL,
    view BLOB NOT NULL,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    PRIMARY KEY (launch_id, role),
    UNIQUE (launch_id, ordinal)
) STRICT;
