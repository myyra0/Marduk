# Unreal & Unity/BepInEx Full Parity Implementation Plan (Phase 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Wire full legacy parity for all Unity/BepInEx games (`bepinex`, `bepinex_valheim`) and Unreal/UE5 games (`ue5`, `oblivion_remastered`, `marvel_rivals`, `voices_of_the_void`), reclassify misplaced `data_only`/`plain_files` catalogue entries, and support Thunderstore `meta.ini` package-ID namespacing, native Linux BepInEx launch wrapping, and multi-root UE5 routing.

**Architecture:** `crates/games` implements the pure `bepinex` and `ue5` / `oblivion_remastered` / `marvel_rivals` / `voices_of_the_void` `GameBehaviour` plugs (using `crates/games/src/features/{unity_bepinex,unreal}.rs` and legacy routing rules). `crates/workspace` passes mod `meta.ini` package IDs (when present) into `DeployContext`, executes `route_overrides` (supporting both `RootRole::Data` and `RootRole::GameRoot`), injects `wine_dll_overrides`, and wraps native Linux BepInEx launches when `run_bepinex.sh` / `start_game_bepinex.sh` is present.

**Tech Stack:** Rust 2024 (`marduk-games`, `marduk-core`, `marduk-platform`, `marduk-workspace`).

**Spec:** [2026-12-02-game-behaviour-socket-plug-design.md](../specs/2026-12-02-game-behaviour-socket-plug-design.md)  
**Prerequisite:** [2026-12-02-socket-plug-core-refactor.md](2026-12-02-socket-plug-core-refactor.md)

## Global Constraints

- `crates/games` performs zero `std::fs` writes or OS process calls; `crates/platform` knows zero game-specific rules.
- Windows deployment remains USVFS-only (`docs/adr/0013-windows-deployment-is-usvfs-only.md`).
- GPL-3.0-only; never mention the legacy app name in code, comments, UI, strings, or commit messages.
- No central `match game_key` branching in `crates/workspace`, `crates/core`, or `crates/platform`.

## Review Focus

- **Direct-Pak UE5 titles (`Kingdom_Hearts_3`, `grandtheftautothetrilogy_*`) vs project-root UE5 titles (`Palworld`, `Stalker_2`, etc.):** A project-root title (`data: "Pal"`) must route `.pak`/`.utoc`/`.ucas` to `Content/Paks/~mods/` relative to `Pal`, whereas a direct-Pak title (`data: "KINGDOM HEARTS III/Content/Paks/~mods"`) must NOT double-nest `Content/Paks/~mods/Content/Paks/~mods/...` and must route `Binaries/` / `ue4ss/` relative to the outer project root via `GameRoot`. (Tested in Task 3 & 5)
- **IoStore companion validation (`.pak` / `.utoc` / `.ucas`):** An orphan `.utoc` without its `.ucas` (or vice versa) must surface a clear `BehaviourDeployPlan.warnings` diagnostic without crashing deploy/launch. (Tested in Task 3)
- **Thunderstore package-ID safety (`BepInEx` & `Voices Of The Void`):** Unsafe `meta.ini` `package_id` values (`.`, `..`, containing `/`, `\`, `\0`, whitespace/control chars) must be ignored/rejected rather than allowing path traversal under `BepInEx/plugins/`. (Tested in Task 1 & 2)
- **BepInEx native Linux wrapper injection:** Wrapping `/bin/sh <launcher> <exe>` must only trigger for native Linux executables (never `.exe` Proton launches) and must preserve existing launcher wrapper prefixes (`gamemoderun`, etc.) by inserting immediately before the Unity player binary. (Tested in Task 2)
- **Oblivion Remastered `.esp`/`.esm` + `Plugins.txt` hybrid:** `.esp`/`.esm` files must route to `Content/Dev/ObvData/Data/` while `.pak`/`.ucas`/`.utoc` go to `Content/Paks/~mods/` and `obse64_*` / `ue4ss` go to `Binaries/Win64/`, without `Plugins.txt` requiring a `*` prefix. (Tested in Task 4)

---

### Task 1: Full `bepinex` Plug (`plan_import` + `plan_deploy` Routing, Thunderstore Namespacing, DLL Overrides) (`crates/games`)

**Files:**
- Modify: `crates/games/src/behaviour.rs` (add `package_id: Option<&'a str>` on `DeployInputFile<'a>`, `native_launch_wrappers: &'static [&'static str]` on `BehaviourCapabilities`, wire `bepinex` plug to `features::unity_bepinex`)
- Modify: `crates/games/src/features/unity_bepinex.rs` (add legacy-parity `plan_import_bepinex`, `plan_deploy_bepinex`, conflict-ignore list, `extra_strip_prefixes` for `Valheim`/`Inscryption`/`V Rising`, root loader routing, `BepInEx/{config,core,patchers,plugins,monomod}`, `.mm.dll`, `Tobey/`, `qmods/`/`doorstop_libs/`/`dotnet/`, Thunderstore `package_id` namespacing, `winhttp`/`version` overrides)
- Test: `crates/games/tests/unity_bepinex_family.rs`

**Interfaces:**
- Produces on `DeployInputFile<'a>` (`crates/games/src/behaviour.rs`): `pub package_id: Option<&'a str>` (default `None` in existing constructors/tests).
- Produces on `BehaviourCapabilities`: `pub native_launch_wrappers: &'static [&'static str]`.

- [ ] **Step 1: Write failing tests in `crates/games/tests/unity_bepinex_family.rs`**

Add tests covering:
1. Conflict-ignore filtering (`*.md`, `icon.png`, `manifest.json`, `LocalizationExample.zip`, `*read*.txt`, `changelog*.txt`, `steam_appid.txt`, `license*`) and wrapper stripping (`BepInExPack/`, `BepInExPack_Valheim/`, `BepInExPack_Inscryption/`, `BepInExPack_V_Rising/`, `plugins/`).
2. `plan_deploy` routing: `winhttp.dll`/`run_bepinex.sh`/`start_game_bepinex.sh`/`doorstop_config.ini`/`qmods/` -> `RootRole::GameRoot`; `core/`, `config/`, `patchers/`, `monomod/` -> `BepInEx/<folder>/...`; `.mm.dll` -> `BepInEx/monomod/...`; `Tobey/...` -> `BepInEx/plugins/Tobey/...`; regular plugin DLLs with `package_id = Some("Author-Mod")` -> `BepInEx/plugins/Author-Mod/...`; unsafe `package_id` (`"../evil"`, `"a/b"`) is skipped with a warning.
3. `wine_dll_overrides` contains `("winhttp", "native,builtin")` and `("version", "native,builtin")`; `Valheim` exposes `native_launch_wrappers = &["start_game_bepinex.sh", "run_bepinex.sh"]`.

- [ ] **Step 2: Run tests to verify RED**

Run: `cargo test -p marduk-games --test unity_bepinex_family`
Expected: FAIL.

- [ ] **Step 3: Implement `bepinex` parity in `unity_bepinex.rs` and `behaviour.rs`**

- [ ] **Step 4: Run tests to verify GREEN**

Run: `cargo test -p marduk-games --locked && cargo fmt --all -- --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/behaviour.rs crates/games/src/features/unity_bepinex.rs crates/games/tests/unity_bepinex_family.rs
git commit -m "feat(games): implement full BepInEx import, routing, and Thunderstore namespacing"
```

---

### Task 2: Wire `bepinex` Deployment, `meta.ini` `package_id` Extraction, Native Launch Wrapper, and Reclassify Unity JSONs (`crates/platform`, `crates/workspace`, `crates/games`)

**Files:**
- Modify: `crates/workspace/src/re_engine.rs` / rename or generalize shared deploy-context & `route_overrides` runner (`crates/workspace/src/behaviour_runtime.rs` or extend existing helpers in `deploy.rs` + `launch.rs` so `package_id` from `mods/<mod_id>/meta.ini` is passed in `DeployContext` for ALL plugs!)
- Modify: `crates/platform/src/linux_view.rs` & `crates/workspace/src/launch.rs` (support `native_launch_wrappers`: if target is `GameTarget::Native` and a declared wrapper script exists in `<view_root>/root/<script>`, ensure `+x` or invoke `/bin/sh <script>` immediately before the native binary; pass `wine_dll_overrides` for Proton)
- Modify: `crates/games/catalogue/{graveyard_keeper_2,Green_Hell,Infection_Free_Zone,Tainted_Grail_The_Fall_of_Avalon,Ultrakill}.json` (reclassify to `"behaviour": "bepinex"`, removing `"data": "BepInEx/plugins"`)
- Test: `crates/workspace/tests/bepinex_parity.rs`

- [ ] **Step 1: Write failing integration test `crates/workspace/tests/bepinex_parity.rs`**

Test:
1. `Lethal_Company`, `Valheim`, `graveyard_keeper_2`, and `Ultrakill` all resolve `"bepinex"` behaviour.
2. Importing a Thunderstore-style zip with `BepInExPack_Valheim/BepInEx/core/BepInEx.dll`, `start_game_bepinex.sh`, `manifest.json`, `icon.png`, and a second mod with `meta.ini` (`package_id=Author-CoolMod`) + `CoolMod.dll`:
   - `manifest.json` & `icon.png` are ignored; `start_game_bepinex.sh` deploys to `GameRoot`; `BepInEx/core/BepInEx.dll` deploys to `BepInEx/core/BepInEx.dll`; `CoolMod.dll` deploys to `BepInEx/plugins/Author-CoolMod/CoolMod.dll`.
3. `Valheim` native launch view detects `start_game_bepinex.sh` and constructs the `/bin/sh .../start_game_bepinex.sh` wrapper command.

- [ ] **Step 2: Run test to verify RED**

Run: `cargo test -p marduk-workspace --test bepinex_parity`
Expected: FAIL.

- [ ] **Step 3: Implement workspace `meta.ini` `package_id` extraction, `bepinex` deploy/launch wiring, native wrapper execution, and JSON reclassifications**

- [ ] **Step 4: Run tests to verify GREEN**

Run: `cargo test -p marduk-games -p marduk-platform -p marduk-workspace --locked --test bepinex_parity --test unity_family_policy --test title_dispatch --test games_catalog && cargo fmt --all -- --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/catalogue/ crates/platform/src/linux_view.rs crates/workspace/
git commit -m "feat(bepinex): wire BepInEx routing, Thunderstore namespacing, and native launch wrappers"
```

---

### Task 3: Full Generic `ue5` Plug (`plan_import` + `plan_deploy` Multi-Rule Routing & IoStore Companion Checks) (`crates/games`)

**Files:**
- Modify: `crates/games/src/features/unreal.rs` (implement legacy `UE5Game` ordered routing: `LogicMods`, `.pak`/`.utoc`/`.ucas`/`.sig` -> `Content/Paks/~mods` with prefix stripping, `Content/Paks/~Mods` casing normalization, `Binaries/Win64/UE4SS` & `ue4ss/` -> `Binaries/Win64/ue4ss`, `Binaries/` & `Content/` passthrough, IoStore `.utoc`/`.ucas` companion completeness warnings, and direct-Pak `socket.data` handling where `socket.data` ends with `Content/Paks/~mods` so `.pak` stays under `Data` while `Binaries/`/`ue4ss/` route to `GameRoot`)
- Modify: `crates/games/src/behaviour.rs` (wire `Ue5Behaviour` to `unreal::plan_import_ue5` and `unreal::plan_deploy_ue5`)
- Test: `crates/games/tests/unreal_family.rs`

- [ ] **Step 1: Write failing tests in `crates/games/tests/unreal_family.rs`**

Test:
1. Project-root UE5 title (`Palworld`, `data: "Pal"`): `LogicMods/Mod/a.pak` -> `Content/Paks/LogicMods/Mod/a.pak`, `Mod/Paks/x.pak` + `x.utoc` + `x.ucas` -> `Content/Paks/~mods/x.{pak,utoc,ucas}`, `UE4SS/Mods/Test/main.lua` -> `Binaries/Win64/ue4ss/Mods/Test/main.lua`, `Binaries/Win64/proxy.dll` passthrough.
2. Direct-Pak UE5 title (`Kingdom_Hearts_3`, `data: "KINGDOM HEARTS III/Content/Paks/~mods"`): `a.pak` -> `Data:a.pak`, while `ue4ss/UE4SS.dll` routes to `GameRoot:KINGDOM HEARTS III/Binaries/Win64/ue4ss/UE4SS.dll`.
3. Orphan `.utoc` without `.ucas` emits a clear warning in `BehaviourDeployPlan.warnings`.

- [ ] **Step 2: Run test to verify RED**

Run: `cargo test -p marduk-games --test unreal_family`
Expected: FAIL.

- [ ] **Step 3: Implement `ue5` parity in `unreal.rs` and `behaviour.rs`**

- [ ] **Step 4: Run test to verify GREEN**

Run: `cargo test -p marduk-games --locked && cargo fmt --all -- --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/features/unreal.rs crates/games/src/behaviour.rs crates/games/tests/unreal_family.rs
git commit -m "feat(games): implement full UE5 multi-rule routing and IoStore companion checks"
```

---

### Task 4: Specialized UE5 Plugs (`oblivion_remastered`, `marvel_rivals`, `voices_of_the_void`) & Catalogue Reclassification (`crates/games`)

**Files:**
- Modify: `crates/games/src/features/unreal.rs` (implement specialized rules for `oblivion_remastered`, `marvel_rivals`, `voices_of_the_void`)
- Modify: `crates/games/src/behaviour.rs` (register `"oblivion_remastered"`, `"marvel_rivals"`, `"voices_of_the_void"`; expose `oblivion_remastered` `PluginsTxt(ActiveOnly, Text)` + `SupportsBain` + `dwmapi`/`winmm` DLL overrides; `marvel_rivals` `dsound` override; `voices_of_the_void` `dwmapi` override + shimloader launch args)
- Modify: `crates/games/catalogue/{oblivion_remastered,marvel_rivals,Voices_Of_The_Void}.json` (reclassify from `"data_only"` to their specialized plugs; fix `data` roots as needed: `OblivionRemastered`, `MarvelGame/Marvel`, `WindowsNoEditor/VotV`)
- Test: `crates/games/tests/unreal_catalogue.rs`

- [ ] **Step 1: Write failing tests in `crates/games/tests/unreal_catalogue.rs`**

Test:
1. `oblivion_remastered`: `PluginsTxt(ActiveOnly, Text)`, `Bain` + `Fomod`, `dwmapi`/`winmm` overrides; `.esp`/`.esm`/`bashtags/`/`sound/` -> `Content/Dev/ObvData/Data/...`, `.bk2` -> `Content/Movies/Modern/...`, `*obse64_*` / `ue4ss` / `obse` -> `Binaries/Win64/...`, `.pak`/`.utoc`/`.ucas` -> `Content/Paks/~mods/...`, `Unused` (`wingdk`, `Altar.ini`, root `.txt`) ignored.
2. `marvel_rivals`: `dsound` override; `.lua`/`.ini`/`.json`/`enabled.txt` -> `Binaries/Win64/ue4ss/Mods/...`, `.dll`/`.pdb` -> `Binaries/Win64/...`, `.asi` -> `Binaries/Win64/plugins/...`, `Engine.ini`/`Scalability.ini` flagged cleanly.
3. `Voices_Of_The_Void`: `dwmapi` override; `.asi`/`.ini` -> `Binaries/Win64/...`, `Mods/`/`scripts/`/`dlls/`/`enabled.txt`/`mods.txt` -> `Binaries/Win64/Mods/...`, Thunderstore shimloader `mod/`/`pak/`/`cfg/`/`overlay/` -> `Marduk/shimloader/<kind>/...` + `--mod-dir`/`--pak-dir`/`--cfg-dir`/`--overlay-dir` args.

- [ ] **Step 2: Run test to verify RED**

Run: `cargo test -p marduk-games --test unreal_catalogue`
Expected: FAIL.

- [ ] **Step 3: Implement specialized UE5 plugs and update the 3 catalogue JSONs**

- [ ] **Step 4: Run tests to verify GREEN**

Run: `cargo test -p marduk-games --locked && cargo fmt --all -- --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/
git commit -m "feat(games): add specialized Oblivion Remastered, Marvel Rivals, and VotV UE5 plugs"
```

---

### Task 5: End-to-End Unreal Workspace Parity Verification (`crates/workspace`)

**Files:**
- Modify: `crates/workspace/src/launch.rs` (ensure `default_launch_args` from `GameBehaviour` / `BehaviourCapabilities` pass through to `ViewPlan` / spawn for `Voices_Of_The_Void` shimloader etc.; ensure `apply_overrides_and_stage_transforms` + `merge_retargeted` runs generically for ALL `GameBehaviour` plugs — not just RE Engine!)
- Test: `crates/workspace/tests/unreal_parity.rs`

- [ ] **Step 1: Write failing integration test `crates/workspace/tests/unreal_parity.rs`**

Test:
1. `Palworld`: import zip with `.pak`/`.utoc`/`.ucas` + `UE4SS/Mods/Test/main.lua`, deploy on Linux Hardlink (and private-view launch), verify files land at `Pal/Content/Paks/~mods/...` and `Pal/Binaries/Win64/ue4ss/Mods/Test/main.lua` and `Restore` cleans all up.
2. `oblivion_remastered`: import `.esp` + `.pak` + `.bk2` + `obse64_loader.exe`, verify deploy/launch routing (`Content/Dev/ObvData/Data/`, `Content/Paks/~mods/`, `Content/Movies/Modern/`, `Binaries/Win64/`) and `Plugins.txt` management.
3. `Kingdom_Hearts_3` (direct-Pak) & `marvel_rivals`: verify `.pak` under `Content/Paks/~mods` and `.asi` under `Binaries/Win64/plugins/`.

- [ ] **Step 2: Run test to verify RED**

Run: `cargo test -p marduk-workspace --test unreal_parity`
Expected: FAIL.

- [ ] **Step 3: Generalize `deploy.rs` / `launch.rs` `BehaviourDeployPlan` execution & launch args for all plugs**

- [ ] **Step 4: Run full Linux regression suite**

Run: `cargo test -p marduk-games -p marduk-platform -p marduk-workspace --locked && cargo fmt --all -- --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/workspace/ crates/platform/ crates/games/
git commit -m "feat(workspace): generalize behaviour deploy/launch routing across Unreal and BepInEx"
```
