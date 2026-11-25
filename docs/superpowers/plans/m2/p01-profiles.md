# M2-P01 worker brief: editable profiles

**Status:** Accepted 2026-11-25 (`ce37672`); evidence in [M2 native results](../../../research/m2-native-results.md#p01--file-backed-profiles-and-mod-folders).

**Executed.** The [dated cutover ruling](../../../adr/0011-m2-file-backed-resolution.md) records the delivered authority, tokens, write boundary and publication route.

**Dispatch gate:** G01 green; the [2026-11-25 reconciliation](p01-reconciliation.md) supersedes this brief's blanket refusal of old import/deploy mutations. Planner freezes the wire acceptance tests and the TOML dependency pin before dispatch; the reconciliation authorizes fixture/plumbing migration in the named existing test files while preserving their assertions. P01 owns current profile data, not archive readers, public effects, or React. Read the [M2 design](../../specs/2026-11-23-m2-desktop-essentials-design.md).

## Files and authority

Add `crates/storage/src/profile_files.rs` and `crates/workspace/src/profiles.rs`. Modify `crates/{storage,workspace}/src/lib.rs`, `crates/storage/{Cargo.toml,src/schema.rs,migrations/0001_library.sql}`, and `crates/core/src/{profiles.rs,ids.rs}` if the existing IDs cannot represent the new references without ambiguity. Add `crates/workspace/tests/m2_profiles.rs`. Keep document parser and safe write tests next to `profile_files.rs`. Reuse existing file publication and path validation helpers; use Serde and TOML, not a new parser. Leave unrelated M1 journal queries alone.

Use `<catalog>/profiles/<id>/` for profiles and `<catalog>/mods/<id>/` for mod folders. The DB registers IDs, owning installation for profiles, selected profile, Default, and directory bindings; remove SQL as an authority for current membership. Stable allocated IDs are positive SQLite integers; write decimal strings on the wire. ID allocation must not reuse removed IDs. A removed profile is absent from the active list; keep rows referenced by the journal. No automatic directory or payload reclamation in P01. Do not maintain a mirror of editable state to keep old M1 import/deploy working during this packet: route those mutations to `UnsupportedTarget` until their owning packet reconnects them. The controller names affected old client tests before dispatch and moves their workflow assertions to I01/D01/A01, not to a permanent ignored lane. Keep unrelated journal/recovery tests green.

## Document contract

UTF-8, absent optional fields mean their defaults, unknown app fields report `InvalidProfileFile` rather than being dropped on save. Missing registered documents report that code with a display path; no reseed after registration.

```toml
# profile.toml
name = "Default"
hidden = false
locked = false
```

```toml
# modlist.toml
[[rows]]
kind = "mod"
member_id = 12
mod_id = 3
name = "Textures"
enabled = true
notes = ""
url = ""

[[rows]]
kind = "separator"
member_id = 13
name = "Meshes"
locked = true
```

An empty list is `rows = []`. Optional `properties` is a TOML table of string keys and values, not executable configuration. The first row is lowest priority. Unique member IDs, registered mod IDs, nonempty trimmed name, no filesystem paths inferred from names. Lines in `loadorder.txt` are a bare plugin name for explicitly off, `*name` for explicitly on; ignore blank and `#` lines. P01 creates/copies this text and does not generate it from mod membership; D01 owns plugin actions. Do not rewrite a document just because it was read. Compute `at` as lowercase hex SHA-256 of the exact editable document bytes; compare it when a UI operation writes that document. A valid hand edit is current state even if it changes a locked row. App lock disables app edits; it is not an OS lock.

Use `profile_files::read_profile`, `read_modlist`, `write_profile`, and `write_modlist` with checked registered directories and existing storage error mapping. Read returns `(document, at)`; write accepts `(expected_at, next_document)` and returns the new token. One complete document per edit. Protect the existing copy on write failure; do not use delete-then-rename. Do not implement a cross-document transaction. Creation and Copy stage a complete directory before its registration becomes visible.

## Workspace requests

Existing `Request`/`Envelope`; op names snake_case and argument fields camelCase. Unknown fields, malformed IDs, unknown installations or profiles, or cross-install selection return `InvalidRequest`. Stale content token returns `StalePlan`. Use `ProfileLocked` for app edits denied by lock and `ProfileInUse` for removal blocked by a deployed or pending operation. Application lock does not prevent unlocking through `edit_profile`; unlocking is a separate request. Profile results use `ProfileHeader {id, installationId, name, hidden, locked, isDefault, at}` and `ProfileView {profile, modlistAt, rows}`. Result IDs are strings; row keys use `memberId`, `modId`, and the same remaining fields as the TOML row.

| Request | Result / exact mutation |
|---|---|
| `list_profiles {installationId}` | Headers in ascending ID, including hidden. Client filters hidden except the selected profile. |
| `profile_view {profileId}` | `ProfileView`, reread documents; Refresh calls this again. |
| `select_profile {installationId, profileId}` | `ProfileView`; changes that installation's selection only. |
| `create_profile {installationId, name}` | New `ProfileView`, no members, empty `loadorder.txt`, any known baseline INIs; does not select. |
| `copy_profile {profileId, name}` | New `ProfileView`, new row IDs, same mod IDs, same row order and metadata, source plugins/INIs; name as supplied, unlocked and visible. Does not select. |
| `edit_profile {profileId, at, patch}` | `ProfileHeader`; patch permits `name`, `hidden`, `locked`; reject hiding Default. No directory rename. |
| `remove_profile {profileId, at}` | `{removedProfileId, selectedProfileId}`; refuse Default or in-use/locked profile. Removing the selected profile selects Default. No auto-Restore. |
| `edit_modlist {profileId, at, edit}` | `ProfileView`; tagged operations below. |

`edit.kind`: `set_member {memberId, patch}` (only `name`, `enabled`, `notes`, `url`, `properties`); `set_enabled {memberIds, enabled}`; `remove {memberIds}`; `create_empty {name}` (append at highest priority); `add_separator {name}` (append unlocked); `set_separator {memberId, patch}` (`name`, `locked`); `remove_separator {memberId}`; `reorder {memberIds}` (complete permutation of current rows). Reject missing or duplicate IDs; batch enable/remove only accepts mod rows, not separators. A locked separator stays at its index and the set of row IDs before it stays the same during reorder; otherwise return `InvalidOrder`. No separate grouping tree. Collapse, filters and saved views live in A01 and send no mutation.

Each installation starts with a Default on its first profile initialization. For a verified unowned settings binding, copy existing named INIs once to `<catalog>/profiles/baselines/<installation-id>/` before seeding profiles. Do not recapture on each New and do not seed from another deployed profile. If settings first become identifiable later, capture on explicit profile initialization/creation with no current profile overwrite; existing profile INIs remain as-is. Leave missing INIs absent. No INI parsing or sync.

## Tests and verification

- [x] `profile_edits_persist_without_sql_mirroring`: create A, hand-edit its name, toggle a mod in `modlist.toml`, refresh, and reopen. The returned values match disk; SQL supplies the same IDs. A stale `at` sees `StalePlan`; a malformed document survives intact with its path in the error.
- [x] `copies_keep_shared_mods_but_independent_rows`: order `[A enabled, B disabled]`; copy preserving order and enabled bits with new IDs. Rename, toggle and remove in the copy; original unchanged. Deleting that membership leaves payload bytes intact. Creating an empty mod publishes an empty directory.
- [x] `profile_lifecycle_is_local_to_installation`: two Default profiles and independent selections. Default cannot be hidden or removed. Hiding selected A does not switch it; lock denies an edit but permits separate unlock. Removing active/pending A is refused without recovery or file writes. Removal of selected unused A selects its own Default, not the second installation.
- [x] `ordered_rows_respect_locked_separators`: start `[A, B, S locked, C]`; `[B, A, S, C]` succeeds; `[C, A, S, B]` and a duplicate ID fail unchanged. Batch edits affect submitted rows only.
- [x] `copies_inis_as_opaque_files`: baseline `SkyrimPrefs.ini = baseline\n`; New has `baseline\n`; Copy A with `changed\n` has `changed\n`; absent `SkyrimCustom.ini` remains absent. No live writes.
- [x] Run `cargo test --locked -p marduk-storage` and `cargo test --locked -p marduk-workspace --test m2_profiles`. `cargo test --locked -p marduk-core --test priority` remains green. Record any planned M1 test replacements in the planner's red run; never remove an unrelated recovery assertion to make P01 pass.


## Reconciliation (2026-11-25)

[Dispatch basis and decisions](p01-reconciliation.md). It supersedes the sentence above that routes old import/deploy mutations to `UnsupportedTarget`: the accepted deployment lane already reads membership, so P01 reconnects ZIP Append publication and the retained `order` route to `modlist.toml`. Mod identity is registered independently of installed revisions; payload is `mods/<modId>/<relative>`; deploy and launch review live folders and bind exact reviewed bytes. Existing test assertions stay; fixture and plumbing changes are authorized and are reviewed against the reconciliation table.
