# M2-H01 settings/plugin transfer: frozen oracle

**Status:** implemented and accepted at `5961b28`; the residuals below remain, including the Windows
Workspace/client composed capture/restore route that is still `not run` (the core engine and journal
executed at `de6b43c`). Sol-authored oracle, source-checked
against legacy `08fe1a481`, libloadorder `c9ea87f`, MO2 `4ba22f0` and the repo contracts. Worker:
`opencode-go/deepseek-v4.1-flash#high`; independent risk review by Sol.

**Scope:** physical `linux_hardlink` Deploy/Restore with `settings: full`. Adds the reviewed
`plugins.txt` and Skyrim INI roles, the profile plugin view/edit route, INI save-back and the two
recovery cuts. No UI, no real game write, no Copy mode, no new engine.

**Predecessors:** H01 accepted `958dd59`, P01 accepted `ce37672`, I01 accepted `9489a6f`, B00
accepted. G01 settings paths are implemented; the real prefix exists on the test host.

## Source basis

Tags: **L** verified in legacy, **U** verified in current upstream, **R** repo contract/decision,
**N** not verified (typed refusal; never guessed).

| Source | Pin | Used for |
|---|---|---|
| Legacy `src/Utils/plugins/__init__.py` | L `08fe1a481` | asterisk grammar, LF/trailing newline, CP1252 intent, bare `loadorder.txt` |
| Legacy `src/Utils/plugins/state.py` | L | master block, ESL-is-not-master, vanilla exclusion, full loadorder |
| Legacy `src/Utils/plugins/parser.py` | L | TES4 header flags at bytes 8–11 (`MASTER 0x1`, `ESL 0x200`) and `MAST` subrecords |
| Legacy `src/Games/Bethesda/bethesda_base.py`, `skyrim_se.py` | L | effect order, target dirs, base/CCC set, primary order |
| libloadorder `asterisk_based.rs`, `mutable.rs`, `game_settings.rs` | U `c9ea87f` | strict CP1252, `loads_early`, master-before-dependent, `Skyrim.ccc` |
| MO2 `pluginlist.cpp`, `creationgameplugins.cpp`, `gameskyrimse.cpp` | U `4ba22f0` | implicit exclusion, `*`/bare, ESL grouping |
| [D01](d01-copy.md#skyrim-settings), [M2 contract](../../contracts/m2-deployment-and-launch.md), [M1 recovery](../../contracts/m1-recovery.md) | R | behaviour, journal, capture, refusals |
| Skyrim engine force-load/strip behaviour | N | not relied on; we only skip writing implicit entries |

Rejected legacy behaviour: UTF-8 live writes, unlink-then-write publication, INI symlink plus `.bak`
replacement (no save-back), automatic pruning/hoisting, and the audit wizard's `0x800` ESL test.

## Rules

### Authority and view

- `profiles/<id>/loadorder.txt` is the single plugin authority: one plugin per line, `*Name`
  explicitly on, bare `Name` explicitly off, blank/`#` ignored, order = priority. No profile
  `plugins.txt`. A new profile has an empty file; Copy copies it byte-for-byte.
- Identity is ASCII-case-insensitive; first occurrence wins. Duplicate names or conflicting flags
  are `InvalidOrder`.
- `plugin_view {installationId, profileId}` returns `{at, profile, live}`; `at` is the lowercase
  SHA-256 of the exact `loadorder.txt` bytes. `profile` rows are implicit entries first
  (`enabled: true, implicit: true`), then the managed inventory in effective order, then
  loadorder-only stale names. `live` is a CP1252 read of the live `plugins.txt`; absent is
  `absent: true`. The view writes nothing.
- `plugin_edit {installationId, profileId, at, entries}` writes only `loadorder.txt` through the
  checked sibling replacement, checks the P01 lock, and accepts a complete order-preserving
  permutation of every non-implicit name. It never touches the live file. Explicit off survives a
  mod toggle or replacement.

### Managed and implicit sets

- Managed = top-level `.esm/.esp/.esl` winners of enabled mod rows in the reviewed inventory.
- Implicit = Skyrim SE base masters `Skyrim.esm`, `Update.esm`, `Dawnguard.esm`, `HearthFires.esm`,
  `Dragonborn.esm` plus non-empty lines of `<installation>/Skyrim.ccc` (UTF-8, BOM and CR stripped,
  case-insensitive dedupe). Unreadable ccc is `Io`; an invalid line is `UnsupportedTarget`.
- Implicit entries are never written to `plugins.txt`, are always shown `implicit: true`, cannot be
  disabled or edited, and live lines naming them are dropped and reported as `ignoredLiveEntries`.
- Master group = `.esm` extension or `.esl` extension or TES4 master flag `0x1`. The ESL flag
  `0x200` alone does not enter the master group.

### Generation

1. Parse `loadorder.txt`; duplicate names or flags → `InvalidOrder`.
2. Read managed plugin facts (TES4 flags and `MAST` list); unreadable/corrupt plugin →
   `UnsupportedTarget` naming it, no writes.
3. `enabled(name)` = the explicit loadorder value, else true. New managed names are appended at the
   end of their group in stable topological order (masters before dependents; ties by inventory
   order).
4. Partition managed stably into A (masters) then B (non-masters).
5. Unrelated live entries = every live line that is not implicit, not managed, and not named in
   `loadorder.txt`, preserving live order, spelling and `*` bit; group `.esm/.esl` into A and the
   rest into B. A load-order-known name is profile-controlled even when its mod is disabled or
   removed, so its live line is dropped instead of preserved.
6. Output per group: unrelated entries in order, then managed entries in partition order with their
   enabled/disabled bit.
7. Legality over enabled managed entries: every declared master that is managed must appear
   earlier; an absent or explicitly disabled master is `MissingPrerequisite`; a later master or a
   cycle is `InvalidOrder`. No auto-hoist, no auto-sort of unrelated entries.
8. Emit `*Name\n` for enabled and `Name\n` for disabled, LF, trailing newline, zero bytes for an
   empty list. Encode CP1252; an unrepresentable name is `UnsupportedTarget`.
9. Publish through the journaled checked copy replacement, never a temp-then-rename in the game
   directory. Displaced live bytes are retained and reported.

> **Correction 2026-11-26 (step 5):** A plugin still listed in `loadorder.txt` but no longer managed
> (its mod was disabled or removed) is profile-controlled. Preserving its live line would silently
> re-enable it, so the live line is dropped. Truly unrelated live entries keep their order, spelling
> and bit. The view and edit route is lenient: missing-master, late-master and cycle enforcement
> stays in generation so a broken profile can still be repaired.

### INIs

- The set is `Skyrim.ini`, `SkyrimPrefs.ini`, `SkyrimCustom.ini` under
  `Documents/My Games/Skyrim Special Edition`.
- Deploy binds only profile INIs present at Preview; absent profile files produce no intent and no
  live write. No parsing, synthesis or baseline borrowing.
- Apply writes only the reviewed bytes and roots. A profile INI, `loadorder.txt` or ccc change after
  Preview is `StalePlan`.
- Restore per touched INI: read live (bytes or absence); durably write it whole into the recorded
  deployed profile through the checked sibling replacement, retaining the previous profile copy;
  only after all captures are durable, restore the original live bytes/absence. The live state
  wins. A deleted live INI is captured as absence for the profile.
- A failed capture blocks the Restore before any live write, leaves the game bytes live and records
  `failed`; `recover` retries once the capture is fixed. After any live write starts, the recorded
  `done` capture is authoritative and is never repeated from the restored original.
- A live change after the capture observation is displaced and retained by the restore step, never
  discarded.

### Restore of `plugins.txt`

- Restore puts back the recorded original bytes or original absence.
- If live differs from the deployed bytes, the restore step is tolerant for settings roles: its pre
  is the just-observed live fingerprint, the effect retains the whole displaced file, and status
  reports its role/path. No refusal, merge or truncation.
- A later change between observation and effect is `RecoveryConflict` with both the new edit and the
  original retained. A Deploy rolled back before commit captures nothing.

### Roots, sharing and order

- Both settings roots are verified by native identity at Preview, Apply and Recover. Missing,
  moved, linked, reparse-point or multi-spelling roots are `UnsupportedTarget` (preview) or
  `TargetUnavailable` (apply/recover). No parent creation in settings roots.
- If another registration resolves to the same plugin directory identity or the same INI directory
  identity, a `full` Preview/Apply is `Busy` naming its label, before writes. Assets-only is offered
  explicitly, never substituted. Recorded recovery work proceeds.
- Deploy order: Data, `PluginSettings`, `GameIni`, each role by path. Restore: INI capture,
  `plugins.txt` restore, INIs, Data. One operation, one generation, existing phases.
- `plugins.txt` and INIs are copied even in `linux_hardlink`; they are never linked to the profile or
  a stage and never share an inode with the profile.

## Seams

Core:
- `targets.rs`: `RootRole { Data, PluginSettings, GameIni }` plus `as_str`/`from_token`
  (`data`, `plugin_settings`, `game_ini`).
- `deployment.rs`: `SettingsRoots`, `SettingsFile`, `SettingsInputs`, `DeploymentPlan
  { settings_roots, settings_seal }`, `IntentPayload::{Library, Settings}`,
  `StepOutput::Settings(SettingsDigest)`; `DeploymentInputs::{verify_settings, read_settings,
  write_profile_setting}`; new `preview_deployment_with_settings`; `Full` without settings
  roots is `UnsupportedTarget`; `DeployError::{InvalidOrder, MissingPrerequisite}`.
- `recovery.rs`: settings output, generation settings, `Claim::Restore { settings }`,
  `Journal::{operation_settings, record_capture, captures, has_settings}`, capture-before-restore
  recovery branch. A settings restore step whose live state already equals the recorded original is
  skipped.

Storage (`MIGRATION_VERSION` 9 → 10, `migrations/0009_settings_roles.sql`):
- rebuild `plan_intents`: `role IN ('data','plugin_settings','game_ini')`, nullable `source_id` for
  settings, `payload BLOB` for settings, keep uniqueness/folded index;
- `deployment_plans`, `operations`, `generations` gain `plugins_root` and `ini_root`;
- new `operation_captures(op, role, leaf, phase IN ('attempting','done','absent','failed'),
  source_sha256, source_len, source_identity, retained, PRIMARY KEY(op, role, leaf))`;
- `native_effects` holds a settings binding, writes settings payloads to an operation-owned slot
  beside the settings root, publishes copy-only with checked replacement, and captures through
  `profile_files` into the recorded profile.

Platform / games / workspace:
- `platform::settings`: `SettingsBinding`, `bind_settings`, `resolve_leaf` (one ordinary component,
  one existing spelling); reuse `steam::settings_paths`.
- `games::skyrim_se`: pure `implicit_plugins`, `parse_loadorder`, `render_loadorder`,
  `parse_plugins_txt`, `generate_plugins_txt`, `read_plugin_facts` (TES4 flags/`MAST`).
- `workspace`: accept `full`; resolve/verify settings, compute payloads and seal, check sharing,
  extend `Preview` with `{plugins, ini[], ignoredLiveEntries}`; recheck at Apply; report `captures`
  and retained role/path at Restore; add `plugin_view`/`plugin_edit`; wire `Role` tokens and
  `Code::MissingPrerequisite`; `deploy_settings("full")` no longer refuses.

No new general backend trait, no separate settings engine, no UI.

## Frozen acceptance tests

New `crates/workspace/tests/m2_settings.rs`; native cases appended to
`crates/storage/tests/native_effects.rs`; keep `recovery_route.rs` green.

| Test | Distinguishing assertion |
|---|---|
| `settings_selection_cannot_redirect_old_effect` | Preview A, select B, Apply A's plan → `StalePlan`; A/B bytes unchanged. Wrong displayed ID refuses, recorded ID works, replay returns the receipt. |
| `settings_shared_root_refuses_second_full` | Same plugin or INI identity in two registrations → second full preview/apply `Busy` with owner label, zero writes; assets-only is not automatic; distinct roots deploy and restore. |
| `settings_roots_survive_one_installation_moved` | Moved A is `TargetUnavailable`; B remains readable/restorable; no stale plan redirected. |
| `plugins_bytes_match_captured_fixture` | Generated bytes equal the 253-byte fixture exactly. |
| `implicit_and_ccc_entries_not_written` | Base five and ccc lines absent from output; live implicit lines dropped/reported; view marks them implicit; edit refuses them. |
| `master_flag_and_esl_grouping` | `.esl` and master-flagged `.esp` precede non-masters; ESL-flagged `.esp` stays non-master; group order follows loadorder. |
| `new_plugin_defaults_enabled_in_group` | Unlisted managed plugin appears enabled at the end of its group; a new master precedes a new dependent. |
| `unrelated_live_plugins_preserved` | `Other.esp` and `UnrelatedDisable.esp` keep order, spelling and bit before managed non-masters; live comments are dropped/reported. |
| `missing_master_refuses_without_writes` | Absent or disabled master → `MissingPrerequisite`, no plan, no writes. |
| `impossible_order_refuses_without_writes` | Non-master above its master, master depending on a non-master, and a cycle → `InvalidOrder`, no writes, no hoist. |
| `cp1252_names_and_unencodable_refusal` | `Café.esp` becomes exact `*Caf\xe9.esp\n`; a non-CP1252 name is `UnsupportedTarget`, no writes. |
| `plugin_view_reads_only_and_edit_writes_loadorder` | View changes nothing; stale `at` → `StalePlan`, locked → `ProfileLocked`, non-permutation/duplicate → `InvalidOrder`; live untouched; loadorder re-rendered. |
| `settings_apply_stale_after_loadorder_edit` | Loadorder or profile INI edit after Preview → Apply `StalePlan`, live unchanged. |
| `apply_uses_recorded_settings_identities` | Replace/move a settings directory after Preview → `TargetUnavailable`; no write in the replacement; restart Recover reopens recorded identities. |
| `restore_copies_live_ini_then_returns_original` | Profile `profile\n` over live `original\n`; live becomes `game\n`; Restore with B selected stores `game\n` in A, live `original\n`, uninvolved untouched; second Restore is `NoActiveDeployment`. |
| `restore_failed_ini_capture_keeps_live` | Injected capture failure: op blocked `Io`, live `game\n`, capture `failed`; retry captures once then restores; exactly one row. |
| `restore_deleted_live_ini_records_absence` | Deleted touched live INI captures absence, original live state restored, uninvolved files untouched. |
| `restore_keeps_edited_plugins_as_one_file` | Edit live after Deploy; Restore returns originals and reports retained exact edited bytes with role `plugin_settings`; no merge/truncation. |
| `restore_plugin_byte_change_after_observation_is_retained` | Change live after observation before effect → `RecoveryConflict`, new edit and original retained. |
| `settings_deploy_cut_after_data_before_settings` | Kill after Data publication before settings: reopen → Deploy `rolled_back`, Data/settings originals, no generation, no captures. |
| `settings_restore_cut_after_capture_and_one_write` | Kill before the third restore effect (plugin and one INI already written): reopen → Restore `completed`, remaining steps finish, one capture per touched INI, Data unchanged, repeat recover no-op. |
| `settings_recover_is_noop_when_settled` | After terminal work, `recover` is `null` and mutates nothing. |
| `settings_copy_not_link_in_hardlink_mode` | Deployed settings inode differs from the profile/stage inode; a live edit does not change the profile file. |
| Native ignored `settings_same_volume_btrfs_roundtrip` | Real Btrfs full Deploy/Restore with capture and retained edited file; exact bytes. |
| Native ignored `settings_windows_two_volumes` | Windows C: settings/app data and D: game: deploy/restore with the stage and retain beside the settings root, the published object is the prepared stage identity, and the stage is vacated. Native INI read and checked profile-write primitives: replace-and-retain over a seeded profile copy, absence, and a refused write that leaves the profile leaf and retained sibling byte-identical; recorded `431969b`. The core preview/commit/restore + journal capture path passed at `de6b43c`/`061faaf`; the Workspace/client route remains `not run`. |

## Byte fixtures

Format witness rendered with legacy's `write_plugins` grammar at `08fe1a481` (503 hex chars, 253
bytes, LF, trailing newline, no header):

```
2a4f746865722e6573700a556e72656c6174656444697361626c652e6573700a
4c616e7465726e73204f6620536b7972696d2049492e65736d0a2a4d6173746572
466c61676765642e6573700a2a576153202d204d61737465722e65736d0a2a556e
6f6666696369616c20536b7972696d205370656369616c2045646974696f6e2050
617463682e6573700a2a576561706f6e732041726d6f7220436c6f7468696e6720
2620436c6f746865732e6573700a2a416c7465726e617465205374617274202d20
4c69766520416e6f74686572204c6966652e6573700a44697361626c6564204d6f
642e6573700a2a576153202d2050617463682e6573700a
```

Non-ASCII witness: `*Caf\xe9.esp\n` = `2a436166e92e6573700a` (CP1252, not UTF-8).

Full rule fixture, inputs: ccc = base five + `ccBGSSSE001-Fish.esm`, `ccQDRSSE001-SurvivalMode.esl`,
`ccBGSSSE037-Curios.esl`, `ccBGSSSE025-AdvDSGS.esm`, `_ResourcePack.esl`; live pre-image
`# manual list\n*Other.esp\nUnrelatedDisable.esp\n`; `MasterFlagged.esp` master flag `0x1`;
`WaS - Patch.esp` masters `WaS - Master.esm, Update.esm`; loadorder:

```
*Unofficial Skyrim Special Edition Patch.esp
Lanterns Of Skyrim II.esm
*Weapons Armor Clothing & Clothes.esp
*MasterFlagged.esp
*Alternate Start - Live Another Life.esp
*WaS - Master.esm
Disabled Mod.esp
*WaS - Patch.esp
```

Expected bytes, 253 bytes:

```
Lanterns Of Skyrim II.esm
*MasterFlagged.esp
*WaS - Master.esm
*Other.esp
UnrelatedDisable.esp
*Unofficial Skyrim Special Edition Patch.esp
*Weapons Armor Clothing & Clothes.esp
*Alternate Start - Live Another Life.esp
Disabled Mod.esp
*WaS - Patch.esp
```

## Refusals

| Condition | Code |
|---|---|
| `full` without verified settings, missing/moved dir, link/reparse/multi-spelling, invalid ccc, unreadable header, non-CP1252 name | `UnsupportedTarget` preview / `TargetUnavailable` apply/recover |
| Another registration shares either settings directory | `Busy` preview/apply only |
| Missing/malformed `loadorder.txt` | `InvalidProfileFile` |
| Duplicate/conflicting loadorder, cycle, late master, non-permutation edit | `InvalidOrder` |
| Enabled plugin with absent/disabled master or missing plugin file | `MissingPrerequisite` |
| Loadorder/INI/ccc changed after Preview, selection/revision changed | `StalePlan` |
| Live settings changed after Preview | `RecoveryConflict` |
| Capture write/flush failure, unreadable ccc/plugin | `Io` |
| Case-variant duplicate settings leaf | `InvalidPath` |
| Locked profile / stale view token | `ProfileLocked` / `StalePlan` |

Residuals: no running-game check; live comments/whitespace normalize away (entries, spelling, order
and bits are preserved); unrelated entries are not header-validated; an absent capture keeps the
removed profile INI under a profile `retain` spelling until profile removal; operation-owned slots
beside a settings root may remain after a cut; the apply seal recheck protects the reviewed payload
bytes, not a second derivation.

## Commands

```
cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage
cargo test --locked -p marduk-workspace --test m2_settings --test recovery_route --test physical_hardlink
cargo test --locked -p marduk-workspace --test m2_settings -- --ignored --test-threads=1  (native, named scratch)
cargo fmt --all --check
git diff --check
```

Windows: compile and run the Windows-native cases before claiming the cross-volume row. No real
`SkyrimSE.exe` write or launch in this packet. Record executed names and results in
`docs/research/m2-native-results.md`; `not run` stays `not run`.
