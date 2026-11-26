-- C01 reviewed file-edit journal: durable applied prefix and pre-images for
-- per-file mod-folder edits. Rows exist only while a batch is recoverable.

CREATE TABLE file_edit_batches (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
    profile_id INTEGER NOT NULL REFERENCES profiles(id),
    committed INTEGER NOT NULL DEFAULT 0 CHECK (committed IN (0, 1))
) STRICT;

CREATE TABLE file_edit_steps (
    batch_id INTEGER NOT NULL REFERENCES file_edit_batches (id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    -- NULL denotes the owning profile's fixed file-rules document.
    mod_id INTEGER REFERENCES mods(id),
    source TEXT NOT NULL,
    parent_identity BLOB NOT NULL,
    original_identity BLOB,
    original_sha BLOB CHECK (length(original_sha) = 32),
    replacement_sha BLOB NOT NULL CHECK (length(replacement_sha) = 32),
    retained_slot TEXT NOT NULL,
    staged_identity BLOB,
    status TEXT NOT NULL CHECK (status IN ('ready', 'attempting', 'applied')),
    CHECK ((original_identity IS NULL) = (original_sha IS NULL)),
    PRIMARY KEY (batch_id, ordinal)
) STRICT;
