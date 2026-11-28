# D01 local saves: packet ledger

Progress, rulings and adapted behaviour only. Proof lives in the frozen tests;
capability availability is not claimed here.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| D01.1 | Oracle and skeleton frozen | `8c491a0` | `crates/games/tests/saves.rs` (6 cases, 5 red) | `opencode-go/deepseek-v4.1-flash#high` | `cargo test -p marduk-games --locked --test saves`; `cargo test -p marduk-games --locked --test skyrim_se`; `cargo test -p marduk-platform --locked --test settings_binding`; `cargo fmt --all -- --check` |
| D01.2 | Not started | D01.1 | `crates/workspace/tests/isolated_saves.rs` | unassigned | — |
| D01.3 | Not started | D01.2 | desktop save screen | unassigned | — |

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

## Red oracle at freeze

Five cases are assertion-red because discovery and entry bodies are skeletons:

- `save_discovery_distinguishes_missing_profile_and_live_location`
- `decoy_title_does_not_authorize_a_save_location`
- `manual_native_alias_is_listed_once`
- `save_read_never_creates_a_missing_root`
- `bundled_save_path_data_is_versioned_with_provenance_and_hash`

`definition_save_roots_are_data_only_and_reject_unportable_values` is green: it
freezes the typed declaration and its refusal vocabulary, not discovery
behaviour.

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
