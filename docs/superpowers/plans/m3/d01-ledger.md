# D01 local saves: packet ledger

Progress, rulings and adapted behaviour only. Proof lives in the frozen tests;
capability availability is not claimed here.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| D01.1 | Accepted (`194f172`; DeepSeek part review no blockers) | `8c491a0` | `0c014cd` `test: freeze local save locations` sha256 `44949082…`; `crates/games/tests/saves.rs` | `opencode-go/deepseek-v4.1-flash#high` | saves 6/6, skyrim_se 2/2, settings_binding 2/2; full suite 838+ green |
| D01.2 | Accepted (`fd49837`, `6a6b34b`; DeepSeek part review accept, accepted with the residuals below) | D01.1 | `crates/workspace/tests/isolated_saves.rs` sha256 frozen `dc97f0a8…`, post-fix `746bed9f…`; `crates/workspace/tests/recovery_route.rs` sha256 `43ed2cd8…` | `opencode-go/deepseek-v4.1-flash#high` | schema v14; `isolated_saves` 14/14, `recovery_route` 8 passed/2 ignored; full suite `cargo test --locked --no-fail-fast` 858 passed/0 failed/89 ignored; `cargo fmt --all -- --check` clean |
| D01.3 | Implemented (`8c51073` oracle, `3d681fd` screen, `7b9fb3d` root seam, `fix: derive desktop save roots and keep retries`, `fix: never guess a save root for a Windows target`); independent review pending | D01.2 | `crates/workspace/tests/isolated_saves.rs` sha256 `80176e6d…`; `app/src/desktop/screens/SavesScreen.test.tsx` sha256 `37ecdd40…` | `opencode-go/deepseek-v4.1-flash#high` | `isolated_saves` 15/15, `recovery_route` 8 passed/2 ignored; platform `steam::tests` 2/2, `settings_binding` 2/2; `tsc` clean; targeted app 8/8; full app 258/258; Tauri 8/8; `cargo fmt --all -- --check` clean |

## Frozen interface

```rust
pub fn save_locations(request: &SaveLocationRequest<'_>) -> Vec<SaveLocation>;
pub fn save_entries(location: &SaveLocation) -> Result<Vec<SaveEntry>, SaveEntryError>;
pub fn save_path_records(
    game_key: &str,
    store: StoreKind,
) -> impl Iterator<Item = &'static SavePathRecord> + '_;
pub fn save_path_data_digest() -> String;

impl SaveRoot {
    pub const fn new(
        relative: &'static str,
        extensions: &'static [&'static str],
    ) -> Result<Self, SaveRootError>;
    pub fn validate(&self) -> Result<(), SaveRootError>;
    pub fn location_identity(&self, kind: SaveLocationKind) -> SaveLocationId;
}
```

`SaveLocationRequest` carries `game_key`, `store`, optional `native_documents`,
`prefix_documents`, `profile` and `manual`. The caller supplies Documents roots
from platform discovery; the games layer never guesses a user directory.

### D01.2 workspace interface (frozen this commit)

```rust
// crates/workspace/src/saves.rs — handlers behind the four wire ops.
pub(crate) fn save_locations(&mut self, scope: SaveScope)
    -> Result<SaveLocationsView, WireError>;
pub(crate) fn save_entries(&mut self, args: SaveEntriesRequest)
    -> Result<SaveEntriesView, WireError>;
pub(crate) fn save_change_preview(&mut self, args: SaveChangePreviewRequest)
    -> Result<SaveChangePreview, WireError>;
pub(crate) fn save_change_apply(&mut self, args: SaveChangeApplyRequest)
    -> Result<SaveChangeApplied, WireError>;
```

`SaveScope` is `{installationId, profileId, store, nativeDocuments?,
prefixDocuments?, manual?}`. `store` is a typed token (`steam|gog|epic|xbox|
manual`): a path-only Setup carries no store identity, so the client names the
installation's store and only that store's bundled record can be selected.
Roots locate inventory; they are never write authority.

`SaveEntryRef` is `{location, relative, revision}`. Revision is an opaque token
derived from the observed `(relative, bytes, mtime)`. The review identity is the
enclosing `(installation, profile)` plus this ref. `SaveChange` is `{kind:
copy|move|remove, source: SaveEntryRef, destination?: locationId}`; Copy/Move
require a destination location id, Remove refuses one. `SaveChangeApplied`
returns one `SaveChangeOutcome` per reviewed entry with
`status: applied|cleanup_pending` and an optional `reason:
source_changed|cleanup_failed|target_unavailable`.

Apply semantics frozen by the oracle:

- Preview resolves both locations from the same scope, requires them
  `available`, and refuses an alias whose real path equals the source or lies
  under another registered profile root (`InvalidPath`).
- Source entry must still match its revision; a changed destination directory
  identity refuses the plan (`StalePlan`). Any refusal happens before a write.
- Only entries named in the review are touched. Duplicate/replayed plans are
  `StalePlan` and repeat nothing.
- Copy/Move stage privately in the destination directory, verify bytes, publish
  the leaf without replacement, then sync. A verified target is the durable
  commit; source removal is a later journal step. Phase A publishes and confirms
  every target in the batch; phase B performs source cleanup in review order.
  The `after_target_confirmed:<n>` cut is still in phase A, so no source has
  been removed when it fires.
- A live source-cleanup failure returns `Ok` with that entry
  `cleanup_pending`, never rolls the target back. Re-applying the retained plan
  skips applied entries and revalidates only cleanup; it never re-copies.
- Remove renames the exact reviewed entry to a journal-owned sibling slot,
  syncs, then deletes the slot. A failure before the rename leaves the source.
- Source revalidation for cleanup compares recorded object identity and
  SHA-256, not mtime: restoring the reviewed bytes makes the retained cleanup
  eligible again without a re-copy.

### D01.2 journal design (implemented in schema v14)

Add migration `crates/storage/migrations/0013_save_changes.sql` (schema version
14) and `crates/storage/src/operation_journal/save_changes.rs`:

```sql
CREATE TABLE save_change_batches (
  id INTEGER PRIMARY KEY,
  installation_id INTEGER NOT NULL,
  profile_id INTEGER NOT NULL,
  created INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE save_change_steps (
  batch_id INTEGER NOT NULL,
  ordinal INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('copy','move','remove')),
  source_directory BLOB NOT NULL,          -- absolute spelling of the reviewed parent
  source_parent_identity BLOB NOT NULL,    -- directory identity at review
  source_leaf TEXT NOT NULL,
  source_identity BLOB NOT NULL,           -- object identity at review
  source_sha256 BLOB NOT NULL,
  destination_directory BLOB,              -- null for remove
  destination_parent_identity BLOB,
  destination_leaf TEXT,
  stage_slot TEXT,                         -- journal-owned staging name
  published_identity BLOB,
  published_sha256 BLOB,
  removed_slot TEXT,                       -- journal-owned source cleanup name
  status TEXT NOT NULL,
  PRIMARY KEY (batch_id, ordinal)
);
```

Statuses: `ready`, `target_staged`, `target_confirmed`, `source_removing`,
`done`, `cleanup_pending`. Batches are deleted when no step remains.

Recovery on `Workspace::open` (before any command is served, beside
`recover_file_edits`):

1. Reopen the recorded source/destination directories and compare
   `directory_identity` before touching either path. A
   `target_confirmed`/`source_removing`/`cleanup_pending` step whose required
   revalidated parents no longer match is settled as `cleanup_pending` (a Copy
   requires only its destination parent); a
   `ready`/`target_staged` step whose parents no longer match is left untouched
   for a later open. Neither branch writes a path.
2. `ready`/`target_staged`: when both recorded parent identities still match,
   discard only the journal-owned staging name, then drop the step. Sources are
   untouched.
3. `target_confirmed`/`source_removing`/`cleanup_pending`: re-verify the
   published target and its destination parent by identity and SHA-256 (Remove
   has no target to verify). Only then clean the source. A missing or changed
   target or parent settles the step `cleanup_pending`; the live
   `target_unavailable` reason is in-memory only and is not stored. A Copy is
   settled and dropped once its target verifies: the source is never a cleanup
   candidate, so every `copy`/`move` recovery shares target verification but
   only Move (and Remove) reaches source cleanup.
4. Source cleanup: if the live source matches the recorded identity and hash,
   rename it to the journal-owned slot, sync, then delete the slot
   (`source_removing` covers a crash inside that pair). A changed source is
   retained with `source_changed`.
5. `done`: drop the step. Unresolved `cleanup_pending` rows survive and are
   revalidated on every open; no client list route exists in this packet (see
   residuals).

Crash cut seam for witnesses: `MARDUK_TEST_SAVE_CUT_POINT` supports
`after_target_published:<n>`, `after_target_confirmed:<n>`,
`before_source_remove:<n>` and `after_source_removed:<n>` and exits 42, matching
the existing file-edit cut pattern. The live failure seam is
`Proof::fail_next_save_source_removal(entry)` and is inert in production.

### D01.3 desktop save roots and retry handling

- Oracle: `8c51073` froze the desktop save screen; `crates/workspace/tests/isolated_saves.rs`
  sha256 `80176e6d8400a69eb6e96094550edbd7b293f262190e336b135c8f64d60b37dc` and
  `app/src/desktop/screens/SavesScreen.test.tsx` sha256
  `37ecdd40a68931f0c7deb24edf0b9242e0c442d1b42596ca3ac59f7bf2775c7a`. The
  root-derivation witness and its seam landed in `7b9fb3d`; the fix is
  `fix: derive desktop save roots and keep retries`.
- Root derivation: `resolve_save_scope` fills absent `nativeDocuments` /
  `prefixDocuments` from `Proof::set_save_document_roots(installation_id,
  native, prefix)` when the proof lane set them, otherwise from
  `marduk_platform::steam::save_document_roots(selected.steamapps,
  game.steam_app_id, target)`. A scope-supplied root keeps precedence. The
  platform helper returns `(native, prefix)`: Linux with a Windows target and a
  recorded `steamapps` yields prefix Documents under
  `compatdata/<app_id>/pfx/drive_c/users/steamuser/Documents` and no native root;
  a Windows target with no recorded `steamapps` yields `(None, None)`, because
  the host's own Documents folder is not the Windows user's and is never
  substituted; Windows yields the known-folder Documents root; a native Linux
  target yields the host's Documents root. The proof seam is inert in production
  and carries no authority; discovery still creates nothing and an absent root is
  reported `Missing`.
- No-guess rule witness: `crates/platform/src/steam.rs` unit tests assert the
  Windows-target prefix path, `(None, None)` without a recorded library, and the
  native route's empty prefix without reading `HOME`; the home-to-Documents
  mapping is witnessed through `host_documents` instead.
- Desktop retry: an Apply error keeps the reviewed plan rendered and Apply
  enabled; the review clears only when every returned outcome is `applied`.
  Preview responses carry a request token and are ignored after any input,
  location or scope change; review/apply inputs and the store or refresh
  controls are disabled while a request is in flight. The frozen
  `SavesScreen.test.tsx` oracle stays at sha256 `37ecdd40…`: its failed-apply case
  already asserts the review region survives, and a `cleanup_pending` review
  assertion cannot be added without changing the pinned oracle.
- DeepSeek review: an independent reviewer could not be dispatched from this
  implementation session (nested subagent depth limit), so this row is not
  accepted here; the orchestrator's independent DeepSeek pass remains required.
  No writer approval is claimed.

Residuals for D01.3:

- The desktop store defaults to `steam` because an installation records no
  store identity; a mismatch only changes which bundled relative root is shown,
  never the root path or write authority.
- There is no manual folder picker. `SaveScope.manual` remains wire-only and the
  desktop never supplies it.
- A post-restart `cleanup_pending` row still has no client list route, so the
  desktop can observe only the complete target and retained source.
- The Windows native Documents derivation from the known folder has no runtime
  evidence yet; it is not `available` on Windows until the Windows VM matrix
  records it.
- The profile `Saves` root stays `Missing` and is not created by any read; it
  remains absent until a write path creates it.
- A Windows-target installation with no recorded `steamapps` library has no
  derivable save root, so its native and prefix locations both stay `Missing`
  until the installation records the owning library. This is deliberate: the
  host Documents folder is never offered as the Windows user's.

## Dependency decision

`marduk-games` adds `sha2 = 0.11.1` with default features off, already locked by
`marduk-core` and `marduk-platform`. The lock file gains only the `marduk-games`
dependency edge; no package or version is added. The canonical save-path digest
needs the same SHA-256 implementation the rest of the workspace uses.

## Legacy behaviour adapted

- Legacy resolves save folders from a bundled manifest by effective store ID
  first and normalized title second, expands Windows-shaped tokens against a
  Wine prefix or native user folders, filters by store, and folds aliases with
  `realpath`. D01.1 keeps store/edition-keyed records, host-supplied Documents
  roots and alias folding, but removes title matching entirely: a sibling that
  shares a display name cannot become a location.
- Legacy distinguishes Skyrim SE Steam (`Skyrim Special Edition/Saves`), SE GOG
  (`Skyrim Special Edition GOG/Saves`) and VR (`Skyrim VR/Saves`). D01.1 keeps
  those three reviewed relative roots as versioned data with provenance, and
  selects by stable game key plus store rather than by installed Galaxy markers
  or a title.
- Legacy puts a manual override first, keeps other discovered locations, and
  prepends a profile-local folder while deduplicating physical paths. D01.1
  keeps that order (manual, profile, bundled) and the one-row-per-real-path
  rule, including a missing manual/profile row that remains visible.
- Legacy marks an expected-but-absent root (`exists = False`) when its parent
  exists, creates profile save folders during deploy, and creates link targets
  during profile-save deployment. D01.1 reports `Missing` and creates nothing on
  read; deploy-side creation remains D01.2's separately reviewed effect.
- Legacy lists a whole save folder or manifest globs and would show unrelated
  files. D01.1 claims reviewed extensions (`ess`, `skse` for SE; `ess` for VR),
  lists only regular files at the top level, and ignores directories, symlinks
  and unrelated extensions.
- Legacy runtime save redirection writes INI keys and links. D01.1 is inventory
  only: no INI edit, no link, no write authority.

### D01.2 additions

- Legacy profile-save apply records the previous INI value and the applied
  value, and Restore reverts a key only while it still equals the applied value;
  an external edit survives. D01.2 applies the same rule to files: a change is
  authorised only while the source still matches the reviewed object, and a
  changed source is retained, never overwritten or deleted.
- Legacy removes a profile saves link only when it still resolves to the exact
  recorded target, and refuses a pre-existing unrelated link rather than
  adopting it. D01.2 requires exact recorded directory and object identity
  before publishing or cleaning up; an alias of profile state is refused
  (`InvalidPath`) instead of being treated as another save location.
- Legacy moves a profile save folder by link/rename and restores a legacy backup
  by `rename`. D01.2 never assumes a cross-volume rename: it copies to an owned
  stage in the destination directory, verifies and publishes the target, and
  only then journals source removal. A failure between the two keeps the
  complete target and reports pending cleanup.
- Legacy recovers an invalid/missing profile-save state by removing only the
  override values that still match and preserving the invalid state aside.
  D01.2 keeps a journal row only for cleanup it can still prove, and leaves an
  edited source in place with `source_changed` rather than guessing.
- Legacy's `deploy_profile_saves` creates profile save folders and links during
  deploy. D01.2 does not implement runtime redirection or deploy-side creation;
  this packet is local Copy/Move/Remove of reviewed entries only.

## Red oracle at freeze

Five D01.1 cases are assertion-red because discovery and entry bodies are
skeletons:

- `save_discovery_distinguishes_missing_profile_and_live_location`
- `decoy_title_does_not_authorize_a_save_location`
- `manual_native_alias_is_listed_once`
- `save_read_never_creates_a_missing_root`
- `bundled_save_path_data_is_versioned_with_provenance_and_hash`

`definition_save_roots_are_data_only_and_reject_unportable_values` is green: it
freezes the typed declaration and its refusal vocabulary, not discovery
behaviour.

### D01.2 red oracle at freeze

Nine `crates/workspace/tests/isolated_saves.rs` cases are assertion-red because
the four workspace handler bodies are skeletons (`save_locations` answers an
empty view, the other three answer `TargetUnavailable`):

- `save_move_keeps_complete_target_after_partial_source_cleanup` (named)
- `save_batch_does_not_apply_to_unreviewed_children` (named)
- `save_move_reports_cleanup_pending_and_retries_without_recopy`
- `save_change_refuses_a_stale_source_before_writing`
- `save_change_refuses_a_replaced_destination_before_writing`
- `save_remove_writes_nothing_on_a_stale_entry`
- `save_change_refuses_a_cross_profile_path_alias`
- `workspace_save_locations_preserve_missing_profile_and_live_native`
- `save_copy_publishes_only_the_reviewed_entry`

`recovery_route` (8 passed, 2 ignored by volume class), `m2_discovery` 9,
`m2_install` 8, `m2_profiles` 11, `m2_settings` 35 and `file_edit_recovery` 6
stay green at the freeze commit.

## Residuals and decisions

- No `crates/platform/src/settings.rs` seam was added. Native Documents and
  prefix Documents are request inputs; resolving the host path stays with the
  caller that owns platform discovery. This avoids a games-layer assumption
  about Wine user names or Windows known folders.
- The digest constant is frozen
  (`525d1befb1accc85495ec900f9e320f0a47c258d139fc4deb3c529b60a820a08`) while
  `save_path_data_digest` remains the red skeleton. The implementing worker must
  compute the canonical bytes; changing the records without updating the
  constant keeps the test red.
- The typed declaration is on the built-in `GameDefinition`, not the user-local
  definition document. Extending the strict document schema would change a
  frozen revision and is outside this packet's file list.
- Location availability uses a live `metadata` read. A redirected directory is
  reported as available; containment and native identity checks belong to
  D01.2 before any write.
- The requested platform command `cargo test -p marduk-platform --locked --test
  settings` has no target in this checkout; the existing settings suite is
  `settings_binding` and stayed green.
- D01.2 has no recorded installation store, so `SaveScope.store` is a client
  input. The M3 client uses the store it selected the installation from; a
  mismatched token only changes which bundled relative roots are visible, never
  the roots themselves or write authority.
- `cleanup_pending` is reported by the live Apply result. After a restart the
  row is retried on every open, but no client list route exposes it in this
  packet; the desktop can observe the complete target and retained source. A
  listing/recover verb, if parity needs it, is a later reviewed route.
- Copy/Move refuse an existing destination leaf (`TargetCollision`); overwrite
  review and replacement recovery are not part of local Copy/Move/Remove now.
- Remove deletes the reviewed save entry; it is not a recoverable trash.
  Recovery only guarantees that an interrupted Remove either leaves the source
  or completes the deletion it already staged.
- Creating a missing profile/manual destination folder is not part of D01.2;
  a write requires both roots `available`, and a read still creates nothing.
- D01.2 is not run on Windows. Every recovery witness in this packet is Linux
  evidence; the NTFS path needs the Windows VM matrix before it counts as
  available there.
- A recovery error is stored on the workspace and returned by every save command
  until the next `Workspace::open` reconciles the journal. A persistent error
  therefore blocks save listing, preview and apply, with no repair verb in this
  packet. This includes the read-only commands: `save_locations` and
  `save_entries` answer the stored error, so a client cannot inspect saves to
  diagnose the blocking row.
- Remove has no cut between the journaled slot rename and the slot deletion.
  `save_remove_interruption_recovers` reconstructs that crash state by performing
  the rename and status write itself; the `source_removing` branch handles it,
  but no oracle stops the product at the real instruction boundary.
