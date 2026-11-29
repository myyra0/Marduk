# G02 data-only definitions: packet ledger

Progress and rulings only. Proof lives in the frozen tests and the linked
`docs/research/` rows, never in this ledger.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| G02.1 | Accepted (`2883e0a` review fixes; `704ff7e` empty-executable fix) | `0dbd9f4` | `579a979` `test: freeze local game definitions` sha256 `28d5c274…f280fcff`; `576f05c` `test: pin strict definition refusals`; `a5e91f3` `test: cover definition route and token edges` sha256 `5dca38f7…2fbce91` | `opencode-go/deepseek-v4.1-flash#high` (`a43fa8a` implementation, `2883e0a` review fixes, `704ff7e` closure) | `crates/games/tests/local_definitions.rs`; `crates/games/tests/local_definitions_strict.rs` |
| G02.2 | Accepted (`197fe26` implementation; `cedea06` hardening; `99d9f87` close; `ff94be6` rebind diagnosis) | `97e643a` | `aae4928` `test: freeze installation reconfiguration` sha256 `7e75010e…`; `9805c66` safety oracle; `5a49b54` Steam witness; `4a01d01` serialized fixtures sha256 `e98d925c…` | `openai/gpt-6.2-sol#high` (implementation/close) and `opencode-go/deepseek-v4.1-flash#high` (serialization/final part review); Sol reserved for final whole-branch review | `local_reconfigure` 12; `local_reconfigure_safety` 10; `m2_discovery` 9; `m3_multi_root` 5; full suite 838 passed, three consecutive runs |
| G02.3 | Accepted at `96ef989` (final Sol review no blockers) | G02.2 | `2a23b84`, `d86e3abd`, `3329f912`; `App/src/desktop/dialogs/ReconfigureDialog.test.tsx`; `local_reconfigure_safety.rs` | `opencode-go.deepseek-v4.1-flash#high` (oracle/implementation/refinements); Sol final review | reconfigure 13, safety 16, UI 24, app 282, Tauri 8, full Rust 893; fmt 0 |
| D-17 replace moved Steam registration | Accepted at `13bb97e` (Sol final) | G02.3 | `d82ddc6`; `local_reconfigure_replace.rs` `4ff90502…`; `ReconfigureDialog.test.tsx` `ca606456…` | `openai/gpt-6.2-sol#high` oracle; `opencode-go.deepseek-v4.1-flash#high` implementation/fixes; Sol final | replace 5, replace_safety 5, reconfigure 13, safety 16, dialogs 28, app 302, Tauri 9; full Rust 999 |

## G02.1 review outcome and residuals

- Review fixes in `2883e0a`: executable name policy runs before absolute-path
  refusal, so an absolute interpreter reports `EmbeddedCommand`; declared paths
  delegate to `RelativePath::parse`; store IDs are identity tokens; a local key
  may not shadow a built-in; a refused document leaves the registry unchanged.
- Follow-up fix: an empty final executable component (`""`, `" "`, `"bin/"`,
  `"."`) is `InvalidPath` before the Windows `.exe` rule, so a malformed path is
  not mislabelled as an embedded command.
- Oracle hash: see the table above. This ledger stays progress and rulings only;
  the frozen tests are the proof.
- Store-id residual: `...` and leading/trailing dots are accepted as identity
  tokens. They only become a filesystem concern if a consumer uses an ID as a
  filename; no G02.1 consumer does.
- Native limitation: a bare interpreter name such as `bash` is allowed because a
  definition carries no argv channel to pass it a payload. The native route
  refuses known interpreter names and script/library extensions, not the
  absence of arguments.
- Native limitation: only the executable's final component is normalized and
  checked. Non-final components are not `RelativePath`-validated. No resolver
  consumes the executable yet; a future launch path must resolve it beneath the
  installation root.
- Accepted after independent review (closure review: no blocking findings).

## G02.1 dependency decision
`marduk-games` uses the versions already locked by `marduk-workspace`:
`serde = 1.0.229` with `derive` and `serde_json = 1.0.154`. The lock file gains
only `marduk-games` dependency edges; no package or version is added. A strict
schema is not trustworthy when written as ad hoc string parsing, and the
workspace already ships this stack for typed wire data.

## Legacy behaviour adapted

- The legacy custom-game JSON loader declares a display name, stable game ID,
  relative executable/data paths, a deployment-layout kind, store identifiers
  and optional routing rules from one local document. G02.1 keeps that as
  data-only typed input, but adds a mandatory schema revision, refuses unknown
  fields and never loads a class, dialog or module from the document.
- Legacy identity separates a stable handler/definition ID from the concrete
  installation path and from optional store IDs. G02.1 keeps a stable game key
  and a per-store installation identity, and keeps the definition revision out
  of that identity, so two store variants of one title cannot collapse and a
  document revision cannot rename an installation.
- Legacy discovery loads built-in handlers first and only fills gaps from user
  definitions. G02.1 freezes the same precedence as a static table whose first
  entry is the existing Skyrim SE definition; an unknown key is never
  substituted and a refused local revision leaves the built-in callable and
  unchanged.
- Legacy validation was permissive: an unrecognised deploy type defaulted to
  standard, unknown rule fields were ignored and a malformed handler was
  silently skipped. G02.1 deliberately refuses instead: unknown schema, unknown
  fields, duplicate keys, absolute or `..` paths, embedded commands/scripts or
  dynamic libraries, remote transports and inherited definitions. Refusal keeps
  the previous active definition; it is not a fallback or a partial load.
- The legacy share-code encoder and repository loader are not part of G02.1;
  G02.1 accepts only a typed local document. Remote catalogs remain M4-G01 and
  share codes are not carried into the new format.

## G02.2 frozen oracle

- `crates/workspace/tests/local_reconfigure.rs` freezes the public routes
  `game_reconfigure_preview` / `game_reconfigure_apply` through
  `crates/workspace/src/installations.rs`, `wire.rs` and `requests.rs`.
- A reviewed plan binds the recorded installation revision (`at`, the
  `revision` token on `list_installations`) and the destination role
  identities. A rebind must resolve to the same game/data identities and never
  moves bytes; a relocation resolves to a new owned destination. The stable
  installation ID survives both.
- `config_only_rebind_keeps_stable_id`, `relocate_keeps_stable_id_and_preserves_source`,
  `reconfigure_refuses_active_restore_binding`,
  `reconfigure_refuses_unfinished_recovery`,
  `reconfigure_refuses_unresolved_launch`, `default_path_changes_future_only`,
  `apply_refuses_work_recorded_after_preview`, `stale_plan_writes_nothing`,
  `rebind_refuses_a_different_installation`,
  `relocate_refuses_an_existing_target`,
  `purpose_installations_are_still_bound_by_picker` and
  `invalid_reconfigure_shapes_are_invalid_request`.
- Refusal order frozen by the oracle: an active deployment is
  `ActiveDeployment` and its message contains `Recorded Restore`; a pending
  operation or unresolved launch is `Busy`, and the message contains `Recover`
  or `launch`. A changed record or destination identity is `StalePlan`; a
  rebind to a different physical installation is `TargetUnavailable`; a
  non-empty relocation destination is `TargetCollision`. No refusal writes.
- A relocation stages an exact manifest (`files`, `bytes`, `sha256`), copies
  into the destination, verifies the destination manifest, and updates the one
  `installations` row last. The source is kept (`sourceKept: true`); a cut after
  the copy leaves the recorded source usable and the destination is never
  adopted or renamed by recovery.
- A no-op rebind to the recorded root is a valid review and keeps the revision.
  The destination is a client-named path for a relocation (it does not exist
  yet) and a path or installation picker handle for a rebind.
- Storage adds the installation revision token and an
  `installation_revision(id)` read. No schema migration: the token hashes the
  exact stored binding columns and excludes the selection bit.

## G02.2 legacy behaviour adapted

- The legacy instance record keeps per-instance game, prefix and staging paths
  in a `paths.json` document, separate from a single stable instance identity;
  G02.2 keeps the stable ID and makes every path change a reviewed plan against
  that record instead of an in-place settings edit.
- Legacy reconfigure refuses while a deployment is active and asks for the
  recorded restore first; G02.2 freezes the same refusal for an active
  generation, a pending recovery and an unresolved launch.
- Legacy stages a configuration/migration copy, validates the target root
  (symlink, overlap and availability checks), then writes the path setting.
  G02.2 adapts that to a checked copy of the installation tree, an exact
  manifest comparison, and one durable pointer update last; the old source is
  kept.
- `config_paths.py` keeps a default staging root for newly added games while an
  existing game keeps its recorded root. G02.2 freezes the same rule for
  discovery: a changed default/discovery path only changes future candidates
  and never rewrites a registered installation.

## G02.2 residuals and worker notes

- Explicit source cleanup after a successful relocation is not in this packet:
  apply reports `sourceKept: true` and leaves the old tree. A cleanup request
  needs its own review and ownership proof.
- The relocation copy must not publish an owner marker copied from the source;
  an inactive or stale marker is not permission to adopt the destination.
- The worker must add the transactional journal update (revision check plus
  pending/active lease check in one immediate transaction) and the private-view
  query for unresolved launches. A failed or cut relocation leaves any partial
  destination unadopted; a fresh preview against it is `TargetCollision`.
- `list_installations` still exposes no locator: tests prove the recorded root
  through availability and the display label only, per the existing locator
  wire rule.
- Discovery roots are a client input in G02.2 (the proof seam supplies them).
  Persisting a user default belongs to the G02.3 onboarding/settings task.

## G02.2 implementation

- `OperationJournal::reconfigure_installation` checks the expected revision and
  the pending/active lease in one immediate transaction, keeps the stable id,
  game key and Steam metadata, and updates locator plus both root identities as
  the single owning pointer. A destination identity already owned by another
  row is refused; no schema migration.
- `PrivateViewStore::unresolved_for_installation` reports prepared, running,
  capture-failed, in-flight-spawn and pending/blocked-cleanup records. Preview
  and Apply also refuse an active generation (`ActiveDeployment` with
  `Recorded Restore`), a pending operation, a failed file-edit recovery and a
  pending profile transfer (`Busy` with `Recover`).
- Preview binds the record revision, kind, destination identity and, for a
  relocation, an ordered manifest (path, length, SHA-256) that excludes the
  root deployment marker and refuses links/special objects. Apply rechecks the
  revision, work state, source identity and manifest, then creates the absent
  destination, copies each file with the checked effect copy, proves the
  destination manifest exactly, syncs the tree and only then publishes the
  pointer. A cut after copy leaves the old record and source; the destination
  is never adopted by recovery.
- A picker-bound rebind consumes the one-use installation handle and uses the
  identities bound at pick time; Apply re-proves the path still resolves to
  those identities. A no-op rebind keeps the revision; a changed locator
  changes it.
- Legacy adaptation implemented as recorded above: per-instance stable
  identity with reviewed path changes, active-deploy refusal, staged copy plus
  target validation, and a default/staging root that only affects future
  discovery.
- Verification: `local_reconfigure` 12/12, `m2_discovery` 9/9, `m3_multi_root`
  5/5, `m2_settings` 35/35; full `cargo test --locked --no-fail-fast` 828
  passed, 0 failed, 89 ignored; `cargo fmt --all -- --check` clean.
- Residuals: a failed or cut relocation leaves a partial destination that a
  fresh review treats as `TargetCollision`; success does not delete the source.
  The copy cost is proportional to the installation tree. The wire fixture
  `app/src/transport/fixtures/installations.json` gained the additive
  `revision` field; the desktop parser ignores it until the G02.3 UI task.

## G02.2 relocation-safety fixes

- Manifest keys are built from path components, not by rewriting separators.
  A Linux filename containing a literal backslash is one reviewed file and is
  copied under that same single name; the key spelling is only for stable
  ordering and the digest.
- The reviewed manifest now records every source directory as well as every
  file, and the relocation creates that tree under the destination before the
  file copy. Empty source directories survive; the root ownership marker is
  never part of the reviewed tree or the copy.
- The destination's parent directory entry is flushed after the verified copy
  and before the single owning pointer is published. On Windows this is a
  standard flush, not a power-cut barrier ([ADR 0004](../../../adr/0004-windows-writes-use-standard-flush.md)).
- Destination containment refuses a `..` component as `InvalidPath` before any
  write, and refuses a destination equal to or inside the source or a parent
  whose identity is the source installation/data identity. The checked identity
  walk refuses redirected parents on Linux; the resolved real parent and real
  source are also compared for path-redirected Windows parents. All of these
  are `InvalidPath` with no write.
- `reconfigure_work_state` and the rebind destination (path and picker arms)
  use `Workspace::marker_owner`; a foreign catalog is `ActiveDeployment` naming
  that root, mirroring deploy and launch. An unavailable recorded root is
  simply not readable and does not invent a marker.
- `CopyError::Unsupported` maps to `UnsupportedTarget`; other copy refusals keep
  their existing codes.
- Scope decision: `relocate` refuses a Steam-managed installation
  (`steamapps.is_some()`) with `UnsupportedTarget`. A copied root would no
  longer match Steam's `appmanifest`, so the remedy is to move it through
  Steam, then discover and add the new location. A moved Steam root has a new
  physical identity and cannot be rebound; the old registration remains as an
  unavailable row until an unregister exists (D-17 in
  [backlog-deferred](../../../backlog-deferred.md)). A path-only `rebind` within
  the same physical install is unaffected.
- Residual: a relocation has no progress or cancellation surface. A large
  installation copies synchronously; an interrupted apply leaves the retained
  source and an unadopted partial destination whose unrelated bytes make a
  fresh review `TargetCollision` (a destination equal to or inside the source
  is `InvalidPath`).
- Residual: the unresolved-launch refusal is retained (`Busy`). There is no
  typed recovery and no API enumerates a launch id until G02.3, so a client
  cannot yet show which launch must be cleared. G02.3 owns the typed
  unresolved-launch read usable by `launch_discard`/`launch_cleanup`; until
  then the existing launch request surface is the only way to clear that work.
- Oracle correction: `test: pin backslash relocation name` adds
  `relocate_preserves_a_backslash_filename` to
  `crates/workspace/tests/local_reconfigure_safety.rs`; the other frozen
  assertions and serialization are unchanged. `test: pin Steam relocation
  refusal` adds `relocate_refuses_a_steam_managed_installation` over the
  existing Steam fixture pattern (refusal, no destination write, rebind
  unaffected).
