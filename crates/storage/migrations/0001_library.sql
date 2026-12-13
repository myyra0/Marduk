-- M2 library catalog: profile and mod registrations, plus import receipts.
--
-- Current profile and mod state lives in the editable documents under
-- `profiles/<id>/` and the folders under `mods/<id>/`. SQLite registers the
-- stable identities, allocations, bindings and immutable receipts only; it is
-- never a mirror of editable membership, order, names or enabled bits.

-- A profile is registered before its directory becomes visible. `directory_identity`
-- is the checked native identity of the directory that was published.
CREATE TABLE profiles (
    id INTEGER PRIMARY KEY CHECK (id > 0),
    installation_id INTEGER NOT NULL REFERENCES installations (id),
    directory_identity BLOB NOT NULL,
    is_default INTEGER NOT NULL CHECK (is_default IN (0, 1)),
    removed INTEGER NOT NULL CHECK (removed IN (0, 1))
) STRICT;

CREATE UNIQUE INDEX profiles_directory_identity ON profiles (directory_identity);
CREATE UNIQUE INDEX profiles_one_default
    ON profiles (installation_id) WHERE is_default = 1 AND removed = 0;

-- One selected profile per installation. Selection is not deployment.
CREATE TABLE profile_selections (
    installation_id INTEGER PRIMARY KEY REFERENCES installations (id),
    profile_id INTEGER NOT NULL REFERENCES profiles (id)
) STRICT;

-- A shared editable payload folder. Registered independently of any import.
CREATE TABLE mods (
    id INTEGER PRIMARY KEY CHECK (id > 0),
    directory_identity BLOB NOT NULL
) STRICT;

CREATE UNIQUE INDEX mods_directory_identity ON mods (directory_identity);

-- Committed high-water marks for app allocations. A failed allocation is burned
-- so a removed or never-registered row identity is not reused.
CREATE TABLE id_allocator (
    name TEXT PRIMARY KEY CHECK (name IN ('profile', 'mod', 'member')),
    high_water INTEGER NOT NULL CHECK (high_water >= 0)
) STRICT;

INSERT INTO id_allocator (name, high_water)
    VALUES ('profile', 0), ('mod', 0), ('member', 0);

-- One archive publication attempt. The row is the private-stage ownership
-- authority and, after publication, the immutable success receipt.
CREATE TABLE imports (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    profile_id INTEGER NOT NULL REFERENCES profiles (id),
    expected_revision BLOB NOT NULL CHECK (length(expected_revision) = 32),
    target TEXT NOT NULL CHECK (target IN ('append', 'insert_before', 'replace')),
    display_name TEXT,
    member_id INTEGER CHECK (member_id IS NULL OR member_id > 0),
    state TEXT NOT NULL CHECK (state IN ('writing', 'prepared', 'committed', 'discarded')),
    publication TEXT NOT NULL DEFAULT 'none' CHECK (publication IN ('none', 'intended')),
    owner BLOB,
    archive_sha BLOB CHECK (archive_sha IS NULL OR length(archive_sha) = 32),
    mod_id INTEGER CHECK (mod_id IS NULL OR mod_id > 0),
    result_revision BLOB CHECK (result_revision IS NULL OR length(result_revision) = 32),
    CHECK (
        (target = 'append' AND display_name IS NOT NULL AND member_id IS NULL)
        OR (target = 'insert_before' AND display_name IS NOT NULL AND member_id IS NOT NULL)
        OR (target = 'replace' AND member_id IS NOT NULL AND display_name IS NULL)
    ),
    CHECK (
        state NOT IN ('prepared', 'committed')
        OR (owner IS NOT NULL AND archive_sha IS NOT NULL)
    ),
    CHECK ((state = 'committed') = (result_revision IS NOT NULL)),
    CHECK (state != 'committed' OR mod_id IS NOT NULL)
) STRICT;

CREATE TABLE staged_files (
    import_id INTEGER NOT NULL REFERENCES imports (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    role TEXT NOT NULL CHECK (role = 'data'),
    path TEXT NOT NULL,
    len INTEGER NOT NULL CHECK (len >= 0),
    sha BLOB NOT NULL CHECK (length(sha) = 32),
    PRIMARY KEY (import_id, role, path),
    UNIQUE (import_id, ordinal)
) STRICT;

CREATE UNIQUE INDEX staged_files_folded_path
    ON staged_files (import_id, role, lower(path));

-- The profile membership recorded at the publication that this receipt names.
-- It is evidence for replay, never a current-state source.
CREATE TABLE import_result_members (
    import_id INTEGER NOT NULL REFERENCES imports (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    member_id INTEGER NOT NULL CHECK (member_id > 0),
    mod_id INTEGER NOT NULL CHECK (mod_id > 0),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    display_name TEXT NOT NULL,
    PRIMARY KEY (import_id, ordinal),
    UNIQUE (import_id, member_id)
) STRICT;
