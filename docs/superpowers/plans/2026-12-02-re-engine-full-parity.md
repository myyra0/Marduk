# RE Engine Full Parity Implementation Plan (Phase 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver 1:1 legacy parity for all 12 RE Engine games (`REEngineInvalidationBase` and `REEngineLooseLoadingBase`) using the Phase 1 `GameBehaviour` socket-and-plug system, including PAK v2/v4 hash invalidation, TEX v10→v34 conversion, Steam `dx11_non-rt` auto-detection, Fluffy `modinfo.ini` bundles, LooseLoading routing, USVFS/private-view session patching & cleanup, and the `re_pak_restore` repair tool.

**Architecture:** `crates/games` houses the pure RE Engine codecs (`pak.rs`, `tex.rs`, `bundle.rs`) and the `re_engine_invalidation` / `re_engine_loose` `GameBehaviour` plugs (`crates/games/src/features/re_engine/`). `crates/workspace` reads bounded inputs (Steam `appmanifest_<id>.acf`, vanilla `.pak` headers/hashes, staging textures), journals pre-images in `marduk-storage` before patching `.pak` entries, stages converted `.tex.34` files, runs session-scoped patch/cleanup in `launch.rs` (for Windows USVFS and Linux private-view) and persistent patch/restore in `deploy.rs` (for Linux Hardlink), and exposes `re_pak_restore` in tools.

**Tech Stack:** Rust 2024 (`marduk-games`, `marduk-archive`, `marduk-storage`, `marduk-platform`, `marduk-workspace`).

**Spec:** [2026-12-02-game-behaviour-socket-plug-design.md](../specs/2026-12-02-game-behaviour-socket-plug-design.md)  
**Prerequisite:** [2026-12-02-socket-plug-core-refactor.md](2026-12-02-socket-plug-core-refactor.md)

## Global Constraints

- `crates/games` performs zero `std::fs` writes or OS process execution; `crates/workspace` performs all bounded disk reads/writes under the operation journal.
- Every physical `.pak` hash invalidation MUST persist pre-image bytes (`pak_path`, `expected_sha256`, `offset`, `original_8_bytes`) in the workspace journal and append to the failsafe `.mm_pak_restore.json` manifest before writing a single zero byte.
- Windows uses USVFS session-scoped patching at `launch_apply` and restoration at `launch_cleanup` / crash recovery (`ADR 0013`).
- Never mention the legacy app name in code, comments, UI, strings, or commit messages.

## Review Focus

- **Truncated or corrupted `.pak` / `.tex` files:** A non-`KPKA` header, unsupported PAK version (not 2 or 4), truncated entry table, or invalid `.tex` mip offset table must return a typed refusal/skip error without panicking or corrupting game archives. (Tested in Task 1)
- **Steam `dx11_non-rt` vs RT branch switching:** RE2, RE3, and RE7 on the `dx11_non-rt` Steam beta branch (`appmanifest_<id>.acf`) must keep `natives/x64/` and `.tex.10` untouched; default RT branch must remap `natives/x64/` -> `natives/STM/`, convert `.tex.10` -> `.tex.34`, and invalidate the `natives/stm/...` PAK hash. (Tested in Task 3 & 4)
- **Non-default profile PAK restore & crash recovery:** Patching a `.pak` under a non-default profile or crashing mid-launch before `launch_cleanup` must still restore every zeroed PAK entry via the journal / `.mm_pak_restore.json` failsafe. (Tested in Task 4)
- **Fluffy `modinfo.ini` bundle edge cases:** `modinfo.ini` files lacking a `[section]` header and carrying trailing whitespace/tabs (`nameasbundle`, `AddonFor`, `Dummymod=True`) must parse cleanly, skip `Dummymod=True` content-less folders, and apply standalone optionals after base/group options. (Tested in Task 2)
- **MHRise & LooseLoading wrapper stripping:** Archives with nested wrapper folders (e.g. `MyMod/natives/...`, `MyMod/pak_mods/mod.pak`, `MyMod/quests/q.json`, or root `.lua`/`.pak`/`.patch_metadata.json`/`dinput8.dll`) must strip wrappers cleanly and route `dinput8.dll` to `GameRoot` while ignoring `modinfo.ini`/`*.png`/`*.jpg`/`*.txt` conflict noise. (Tested in Task 3 & 5)

---

### Task 1: Pure RE Engine PAK v2/v4 & TEX v10→v34 Binary Codecs (`crates/games`)

**Files:**
- Create: `crates/games/src/features/re_engine/pak.rs`
- Create: `crates/games/src/features/re_engine/tex.rs`
- Modify: `crates/games/src/features/re_engine.rs` (convert to `crates/games/src/features/re_engine/mod.rs`)
- Test: `crates/games/tests/re_engine_codecs.rs`

**Interfaces:**
- Produces in `marduk_games::features::re_engine::pak`:
  - `pub fn murmur3_32(data: &[u8], seed: u32) -> u32`
  - `pub fn hash_filepath(rel_path: &str) -> (u32, u32)` (UTF-16LE lower & upper)
  - `pub enum PakVersion { V2, V4 }`
  - `pub struct PakMatch { pub entry_index: usize, pub hash_offset: u64, pub original_bytes: [u8; 8] }`
  - `pub fn scan_pak_matches(pak_bytes: &[u8], target_hashes: &[(u32, u32)]) -> Result<Vec<PakMatch>, PakError>`
- Produces in `marduk_games::features::re_engine::tex`:
  - `pub fn tex_needs_conversion(header: &[u8]) -> bool`
  - `pub fn convert_tex_v10_to_v34(bytes: &[u8]) -> Result<Vec<u8>, TexError>`

- [ ] **Step 1: Write the failing tests**

Create `crates/games/tests/re_engine_codecs.rs` asserting:
1. `hash_filepath("natives/stm/player.mesh.2109148288")` matches exact `murmur3_32` UTF-16LE lower/upper values (`seed = 0xFFFFFFFF`).
2. `scan_pak_matches` on synthetic PAK v2 (magic `KPKA`, v2, 24B entry, hash at +16) and PAK v4 (48B entry, hash at +0) finds exact `hash_offset` and `original_bytes`, and refuses truncated/bad-magic buffers with `PakError`.
3. `convert_tex_v10_to_v34` converts a synthetic 32-byte v10 TEX (`extension = 10`, `mip_count = 2`, `img_count = 1`, 2 mip headers + payload) into a 40-byte v34 header (`extension = 34`, swapped `img_count=1`, `mip_count=32`, mip offsets shifted by `+8`, identical pixel payload), and rejects truncated buffers.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p marduk-games --test re_engine_codecs`
Expected: FAIL (modules `pak` and `tex` do not exist).

- [ ] **Step 3: Implement `pak.rs` and `tex.rs` porting `$LEGACY_PATH/src/Utils/re_engine/{pak.py,tex.py}`**

Implement exact PAK v2/v4 header & entry-table parsing (stream/slice-based, validating bounds before indexing; workspace passes only header+entry-table slice so 30 GB `.pak` files are never read into RAM!) and TEX v10→v34 header + mip-offset conversion.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p marduk-games --test re_engine_codecs`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/features/re_engine/ crates/games/tests/re_engine_codecs.rs
git commit -m "feat(games): port RE Engine PAK v2/v4 scanner and TEX v10->v34 converter"
```

---

### Task 2: Fluffy `modinfo.ini` Bundle Parser & Selection (`crates/games`)

**Files:**
- Create: `crates/games/src/features/re_engine/bundle.rs`
- Modify: `crates/games/src/features/re_engine/mod.rs`
- Test: `crates/games/tests/re_engine_bundles.rs`

**Interfaces:**
- Produces in `marduk_games::features::re_engine::bundle`:
  - `pub struct ModInfo { pub name: String, pub version: Option<String>, pub category: Option<String>, pub name_as_bundle: Option<String>, pub addon_for: Option<String>, pub dummy_mod: bool }`
  - `pub fn parse_modinfo(bytes: &[u8]) -> Option<ModInfo>`
  - `pub struct BundleGroup { pub name: String, pub exclusive: bool, pub options: Vec<BundleOption> }`
  - `pub struct BundleLayout { pub name: String, pub groups: Vec<BundleGroup> }`
  - `pub fn detect_bundle(modinfos: &[(&str, &[u8])]) -> Option<BundleLayout>`
  - `pub fn resolve_bundle_selection(layout: &BundleLayout, selected_dirs: &[&str], entries: &[RelativePath]) -> Vec<(usize, RelativePath)>`

- [ ] **Step 1: Write the failing tests**

Create `crates/games/tests/re_engine_bundles.rs` covering:
1. `parse_modinfo` parses sectionless INI with trailing tabs/spaces (`Dummymod=True\t `, `AddonFor=Root`).
2. `detect_bundle` recognizes both `nameasbundle` flat exclusive bundles and `AddonFor` nested groups (`Dummymod=True` group headers + standalone optional addons).
3. `resolve_bundle_selection` skips unselected variants and `Dummymod` headers, strips each selected variant's prefix, and orders standalone optionals after base/group options.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p marduk-games --test re_engine_bundles`
Expected: FAIL (`bundle` module missing).

- [ ] **Step 3: Implement `bundle.rs` porting `$LEGACY_PATH/src/Utils/re_engine/bundle.py` detection & materialization rules**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p marduk-games --test re_engine_bundles`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/features/re_engine/bundle.rs crates/games/src/features/re_engine/mod.rs crates/games/tests/re_engine_bundles.rs
git commit -m "feat(games): port RE Engine Fluffy modinfo.ini bundle parser"
```

---

### Task 3: `re_engine_invalidation` & `re_engine_loose` Plugs + `appmanifest` Auto-Detection (`crates/games`)

**Files:**
- Modify: `crates/games/src/features/re_engine/mod.rs` (drop old pre-enrolled `Build` SHA-256 / `LoaderReview` lockouts; add `detect_non_rt_branch(appmanifest_acf: &[u8]) -> bool`, full `plan_import` wrapper stripping & routing rules, RT path/ext remap, `dinput8=native,builtin`, `re_pak_restore` tool)
- Modify: `crates/games/src/behaviour.rs` (wire `re_engine_invalidation` and `re_engine_loose` plugs completely)
- Test: `crates/games/tests/re_engine_family.rs`

**Interfaces:**
- Consumes: `pak`, `tex`, `bundle` from Tasks 1–2.
- Produces on `re_engine_invalidation` and `re_engine_loose` plugs:
  - `plan_import`:
    - Conflict ignore filter: `modinfo.ini`, `readme.txt`, `*.png`, `*.jpg` (and `*.txt` for LooseLoading).
    - Auto-strip leading wrapper segments until matching `{"reframework", "natives"}` (Invalidation) or `{"reframework", "natives", "pak_mods"}` (LooseLoading), else install as-is.
    - LooseLoading routing: `dinput8.dll` -> `RootRole::GameRoot` (`"dinput8.dll"`), `.pak` / `.patch_metadata.json` -> `Data` `"pak_mods/<name>"` (flattened), `.lua` -> `Data` `"reframework/autorun/<stem>.lua"` (flattened), plus MHRise (`socket.id == "monster_hunter_rise"`) `quests/` / `.json` -> `"reframework/quests/..."`.
    - Invalidation routing: `dinput8.dll` -> `RootRole::GameRoot` (`"dinput8.dll"`), root `.lua` -> `"reframework/autorun/<stem>.lua"`, `natives/...` & `reframework/...` kept under `Data` (install root).
  - `plan_deploy` (Invalidation): for RE2/RE3/RE7 when `dx11_non-rt` is NOT detected in `appmanifest_<steam>.acf`, remap `natives/x64/...` -> `natives/STM/...` and convert `.tex.10` -> `.tex.34` via `tex::convert_tex_v10_to_v34`; compute `(u32, u32)` PAK hashes for all deployed `natives/...` paths and emit `BinaryPatch` entries for matching PAK entries in `re_chunk_*.pak` / DLC `.pak`s.

- [ ] **Step 1: Write the failing tests**

Update `crates/games/tests/re_engine_family.rs`:
1. Wrapper stripping: `CoolMod/natives/x64/a.tex.10` strips `CoolMod/` -> `natives/x64/a.tex.10`; `CoolMod/pak_mods/m.pak` strips `CoolMod/` -> `pak_mods/m.pak`.
2. LooseLoading routing: `nested/sub/mod.pak` + `nested/sub/mod.patch_metadata.json` + `nested/dinput8.dll` + `nested/script.LUA` route to `Data:pak_mods/mod.pak`, `Data:pak_mods/mod.patch_metadata.json`, `GameRoot:dinput8.dll`, `Data:reframework/autorun/script.lua`. MHRise routes `quests/custom.json` -> `reframework/quests/custom.json`.
3. `detect_non_rt_branch`: VDF `appmanifest` with `"BetaKey" "dx11_non-rt"` skips `natives/x64` -> `natives/STM` and `.tex.10` -> `.tex.34`; absent `BetaKey` applies both remaps and generates `.tex.34` `TransformedPayload` + `natives/stm/...` PAK `BinaryPatch`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p marduk-games --test re_engine_family`
Expected: FAIL (new plug methods and `detect_non_rt_branch` assertions fail).

- [ ] **Step 3: Implement full RE Engine plugs in `crates/games/src/features/re_engine/mod.rs` and `behaviour.rs`**

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p marduk-games --test re_engine_family`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/features/re_engine/ crates/games/src/behaviour.rs crates/games/tests/re_engine_family.rs
git commit -m "feat(games): implement RE Engine invalidation and loose-loading behaviour plugs"
```

---

### Task 4: Workspace Journaled PAK Patching, TEX Transform Staging, Launch Cleanup, and `re_pak_restore` Tool (`crates/storage`, `crates/workspace`)

**Files:**
- Modify: `crates/storage/src/operation_journal.rs` (add `BinaryPatchRecord` table/helpers for PAK offset + 8-byte original/replacement + expected file SHA-256)
- Modify: `crates/workspace/src/deploy.rs` (apply & journal `TransformedPayload` + `BinaryPatch` on Linux Hardlink Deploy, restore on `Restore`, write failsafe `.mm_pak_restore.json`)
- Modify: `crates/workspace/src/launch.rs` (mount staged `TransformedPayload` in overlay, apply & journal `BinaryPatch` on `launch_apply`, restore original 8-byte PAK hashes on `launch_cleanup` and crash `reconcile`, inject `WINEDLLOVERRIDES` `dinput8=n,b` for Proton/Wine)
- Modify: `crates/workspace/src/tools.rs` (expose `re_pak_restore` tool action reading `.mm_pak_restore.json` + journal backups to heal stranded PAKs)
- Test: `crates/workspace/tests/re_engine_parity.rs`

**Interfaces:**
- Consumes: `BehaviourDeployPlan` (`transforms`, `binary_patches`) from Task 3, `OverlayRoot::GameRoot` from Phase 1 Task 5.
- Produces:
  - Bounded PAK reader in `crates/workspace`: reads only header (16B) + entry table (`entry_count * entry_size`), never loads full PAK file into memory.
  - Journaled byte-range write/restore helper using `fs::OpenOptions` + `seek` + `sync_data` after persisting `BinaryPatchRecord` in SQLite and updating `.mm_pak_restore.json`.

- [ ] **Step 1: Write the failing integration tests**

Create `crates/workspace/tests/re_engine_parity.rs`:
1. Synthetic RE2 RT install with `re_chunk_000.pak` (v2/v4) containing a valid `(hash_lower, hash_upper)` entry for `natives/stm/test.tex.34` and no `dx11_non-rt` branch:
   - Import zip with `Mod/natives/x64/test.tex.10` (valid v10 TEX bytes) + `dinput8.dll` + `autorun.LUA`.
   - On Linux Hardlink `deploy_apply`: verify `natives/STM/test.tex.34` is deployed with converted v34 header, `dinput8.dll` is at game root, `reframework/autorun/autorun.lua` is deployed, and the 8-byte hash pair in `re_chunk_000.pak` is zeroed. Run `restore`: verify all mod files are removed AND `re_chunk_000.pak` exact original 8 bytes are restored.
   - On private-view `launch_apply` -> `launch_cleanup`: verify view mounts `dinput8.dll` at root + `natives/STM/test.tex.34`, PAK is zeroed during active launch, and `launch_cleanup` restores exact PAK bytes.
   - Simulate stranded zeroed PAK + `.mm_pak_restore.json` -> run `re_pak_restore` tool action -> verify PAK bytes restored.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p marduk-workspace --test re_engine_parity`
Expected: FAIL (`BinaryPatch` execution and `re_pak_restore` tool not wired yet).

- [ ] **Step 3: Implement journaled PAK patching, TEX transform staging, launch session cleanup, and `re_pak_restore`**

Wire `BehaviourDeployPlan` execution into `crates/storage/src/operation_journal.rs`, `crates/workspace/src/deploy.rs`, `crates/workspace/src/launch.rs`, and `crates/workspace/src/tools.rs`. Ensure `reconcile` heals interrupted `launch_apply` PAK patches automatically.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p marduk-workspace --test re_engine_parity`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/storage/ crates/workspace/src/deploy.rs crates/workspace/src/launch.rs crates/workspace/src/tools.rs crates/workspace/tests/re_engine_parity.rs
git commit -m "feat(workspace): wire RE Engine PAK invalidation, TEX conversion, and restore/cleanup"
```

---

### Task 5: Verify All 12 RE Engine Catalogue Titles & Fluffy Bundle Staging (`crates/games`, `crates/workspace`)

**Files:**
- Verify/Modify: the 12 `crates/games/catalogue/*.json` RE Engine files (`devil_may_cry_5`, `dragons_dogma_2`, `resident_evil_{2,3,4,7,village,requiem}`, `street_fighter_6`, `monster_hunter_{rise,wilds}`, `pragmata`)
- Modify: `crates/workspace/src/installations.rs` (wire Fluffy bundle detection `detect_bundle` during archive import/selection)
- Test: `crates/workspace/tests/re_engine_bundles_e2e.rs`

- [ ] **Step 1: Write the failing test**

Create `crates/workspace/tests/re_engine_bundles_e2e.rs` asserting:
1. All 12 RE Engine catalogue titles resolve to `"re_engine_invalidation"` (8 titles) or `"re_engine_loose"` (4 titles) and pass `re_engine_adapter` / catalogue invariants.
2. Importing a zip containing a `nameasbundle` or `AddonFor` `modinfo.ini` bundle for `resident_evil_village` / `monster_hunter_wilds` detects the bundle options, skips `Dummymod=True` groups, and stages the selected variant's `natives/...` payload cleanly.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p marduk-workspace --test re_engine_bundles_e2e`
Expected: FAIL (`detect_bundle` not wired in `installations.rs`).

- [ ] **Step 3: Wire Fluffy bundle handling into `installations.rs` and verify all 12 RE Engine JSONs**

- [ ] **Step 4: Run full RE Engine + workspace regression suite**

Run: `cargo test -p marduk-games -p marduk-workspace --locked && cargo fmt --all -- --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/catalogue/ crates/workspace/src/installations.rs crates/workspace/tests/re_engine_bundles_e2e.rs
git commit -m "feat(re-engine): wire Fluffy bundles and verify all 12 RE Engine titles"
```

---

## Self-Review Check (Phase 2)

- Legacy parity check against `$LEGACY_PATH/src/Games/RE_Engine_Invalidation/` & `RE_Engine_LooseLoading/` & `Utils/re_engine/`:
  - PAK v2/v4 Murmur3-32 UTF-16LE invalidation + failsafe restore (`pak.py`) -> Tasks 1 & 4.
  - TEX v10→v34 conversion + `natives/x64`→`STM` remap + `dx11_non-rt` Steam branch check (`tex.py`, RE2/RE3/RE7) -> Tasks 1, 3, 4.
  - Fluffy `modinfo.ini` bundles (`bundle.py`) -> Tasks 2 & 5.
  - LooseLoading `.pak` / `.patch_metadata.json` -> `pak_mods/`, `.lua` -> `reframework/autorun/`, `dinput8.dll` -> root, MHRise `quests/*.json` -> Tasks 3 & 5.
  - `dinput8=native,builtin` Wine/Proton override & `re_pak_restore` repair tool -> Tasks 3 & 4.
- Note: Following Phase 2, write matching plans for Phase 3 (Unreal + Unity/BepInEx), Phase 4 (Bethesda gaps + FromSoftware + Larian/BG3 + Proton tooling), and Phase 5 (remaining standalone legacy handlers + Custom games).
