# Game Behaviour Socket-and-Plug Design

**Date:** 2026-12-02  
**Status:** Ready for owner approval (builder check resolved)  
**References:** `docs/architecture.md`, `docs/contracts/game-capabilities-catalog.md`, `$LEGACY_PATH/src/Games/`, `$LEGACY_PATH/src/Utils/`

---

## 1. Intent and Why

Marduk's current game subsystem is split across overlapping abstractions that leave most game and engine behaviours unwired:

1. **Dual JSON schemas:** `crates/games/src/titles/catalogue.rs` uses `Preset` + optional capability overrides + `import_layout`, while `crates/games/src/definitions.rs` defines a second `GameDefinitionDocument` schema with `roles`, `routing`, and `blacklist`.
2. **Broken `import_layout` workaround:** Only a single `root_suffix` rule (`.lua` -> `reframework/autorun/<stem>.lua`) for RE Engine and `bepinex_plugins` for two Unity titles reach runtime in `crates/workspace/src/installations.rs`.
3. **Unwired pure planners:** ~10.4k lines across `crates/games/src/features/{unreal,fromsoftware,larian,re_engine,unity_bepinex}.rs` and all 16 modules under `crates/games/src/features/local/` are tested in isolation and never called by `crates/workspace`.
4. **Misclassified / missing games:** Legacy-supported titles like `starfield`, `fallout76`, `oblivion_remastered`, `marvel_rivals`, `Voices_Of_The_Void`, `graveyard_keeper_2`, and `daggerfall_unity` are parked in `data-only@1` (cannot deploy or launch) or `plain-files@1`, while standalone handlers (BG3, Cyberpunk 2077, Witcher 3, Stardew Valley, RimWorld, Sims 3/4, KCD2, Project Zomboid, etc.) have no catalogue entries or runtime dispatch.
5. **Blocked USVFS / private-view game-root targets:** `crates/workspace/src/launch.rs` (`launch_overlay`) currently rejects any target outside `RootRole::Data`, blocking game-root DLL proxies/loaders (`dinput8.dll`, `winhttp.dll`, `skse64_loader.exe`) during managed Play.

The goal is a clean **socket-and-plug** architecture:

- **Socket (JSON):** Every game is a minimal JSON file describing identity, paths, and **one `behaviour` tag** (plus an optional simple mod target like `data` for straightforward file-drop games).
- **Plug (Rust `GameBehaviour`):** That single `behaviour` tag selects an internal Rust implementation that owns the game's or engine family's complete behaviour — ported from legacy (`$LEGACY_PATH/src/Games/` and `$LEGACY_PATH/src/Utils/`) and executed through Marduk's transactional, journaled workspace/platform layer.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Replace `Preset`, `import_layout`, per-title JSON capability overrides, and the duplicate `GameDefinitionDocument` schema with one unified socket JSON schema keyed by a single `behaviour` tag.
- Allow user-supplied `<app-data>/games/*.json` files to bind any built-in `behaviour` plug as a real, selectable, playable game (removing the metadata-only restriction).
- Introduce a `GameBehaviour` trait and static behaviour registry in `crates/games`, wired end-to-end into `crates/workspace` (import/staging layout, deploy/launch planning & side effects, restore reversal, plugin/config/save handling, launch environment/overrides, and tool intents).
- Replace extra pre-enrolled build-fingerprint SHA-256 / `LoaderReview` gates with legacy-style automatic inspection (e.g., Steam `appmanifest_*.acf`, installed framework DLLs, `.pak` headers) surfaced in Preview/Apply.
- Unblock `GameRoot` targets in `launch_overlay` (Windows USVFS and Linux private-view) and run session-scoped physical mutations (such as RE Engine `.pak` hash invalidation) with journaled cleanup on game exit.
- Auto-resolve bundled tools (`redMod.exe`, `start_game_bepinex.sh`, etc.) and run Windows tools inside the game's Proton prefix on Linux, surfaced in the UI tools section.
- Port and wire all missing legacy game/engine behaviours for supported games and families, reclassifying misclassified `data-only@1` / `plain-files@1` entries and adding missing legacy-supported titles.

### Non-Goals
- Preserving `import_layout`, `Preset`, or `GameDefinitionDocument` (`roles`/`routing`/`blacklist`) backwards compatibility.
- Preserving legacy's Python plugin/script API or legacy config/file formats (`filemap.txt`, legacy `.ini` path files).
- Weakening Marduk's recovery guarantees: legacy's raw `os`/`shutil` writes are **not** copied directly; every filesystem/binary mutation is expressed as a typed, journaled effect executed by `crates/workspace` + `crates/platform`.

### Anti-Goals
- Putting routing rule DSLs, extension maps, strip-prefix lists, or arbitrary expressions back into JSON.
- Central `match game_key` branching inside `crates/core`, `crates/platform`, `crates/workspace`, or `app/`.
- Leaving "pure planner" modules in `crates/games` disconnected from `crates/workspace`.

---

## 3. Constraints

- **Dependency direction (`docs/architecture.md`):**
  - `crates/core`: no UI, OS, or game-specific types.
  - `crates/games`: pure domain/behaviour logic only — no `std::fs` writes, no OS process spawning, no platform-specific types in its public API. Bounded file/archive inspection runs via inputs supplied by `crates/workspace`, `crates/platform`, or `crates/archive`.
  - `crates/platform`: OS primitives, root verification, link/copy/USVFS/private-view/Proton mechanics; never knows about specific games.
  - `crates/workspace`: composes `games` + `platform` + `storage` + `archive` + `core`; journals every external mutation before publication so `Restore`, launch cleanup, and crash recovery always work.
- **Windows USVFS & Linux modes (`docs/adr/0013-windows-deployment-is-usvfs-only.md`):**
  - Windows remains USVFS-only for mod placement (`deploy_preview`/`deploy_apply` stay disabled for Windows physical file drops).
  - During managed Play (`launch_preview`/`launch_apply`/`launch_cleanup`), USVFS mounts **both** `Data` and `GameRoot` files (plus staged `transforms` like `.tex.34` and generated files like `plugins.txt` / `modsettings.lsx`), so the game sees everything as natively deployed without touching the real game folder.
  - For games requiring in-place binary patching of huge vanilla archives that cannot practically be copied into a virtual layer (RE Engine `.pak` hash zeroing), `launch_apply` applies the journaled `binary_patches` before launching and `launch_cleanup` (plus crash recovery) restores the exact original bytes when the game exits.
  - On Linux, Hardlink Deploy executes `plan_deploy` effects persistently (reversed by `Restore`), while Play private-view uses the same session-scoped mount + cleanup flow as Windows USVFS.
- **Branding & licensing:** Marduk is GPL-3.0-only. Ported legacy logic is adapted to Marduk's architecture without weaker replacement semantics (no delete-then-rename) and without naming the legacy app in code, UI, strings, config, or docs.

---

## 4. Approaches Considered

1. **Approach A — Slim JSON socket + unified `GameBehaviour` plug in Rust (Selected)**
   - Delete `Preset`, `import_layout`, per-field capability overrides, and the duplicate `GameDefinitionDocument` schema.
   - Replace with one minimal JSON schema + one `behaviour` tag mapped to `&'static dyn GameBehaviour` in `crates/games`, wired directly into `crates/workspace`.
   - **Tradeoff:** Updates `crates/games`, `crates/workspace` dispatch seams, and affected tests/contracts in one clean cut, but eliminates split-brain schemas and scales cleanly to every legacy game handler.
2. **Approach B — Keep `Preset` + `Title` capability enums, wire family handlers piecemeal (Rejected)**
   - Smaller initial diff, but retains `Preset` + `import_layout` + `definitions.rs` complexity and forces awkward workarounds whenever a game needs custom deploy effects.
3. **Approach C — Expanded JSON rule DSL + generic Rust runner (Rejected)**
   - Moves per-game rules back into JSON and still cannot express binary/format logic (RE PAK/TEX, Bethesda BSA/plugins, BG3 LSPK/XML, Witcher 3 script merging).

---

## 5. Architecture & Detailed Design

### 5.1 Socket Schema (`crates/games/catalogue/*.json` and user `<app-data>/games/*.json`)

One unified JSON schema used by both bundled titles and user-supplied game files. User files in `<app-data>/games/` (and `UserLocal`/`VerifiedCache` definition inputs) resolve through the exact same parser and behaviour registry, allowing any built-in `behaviour` plug to run as a playable game (with an updated ADR/contract replacing the metadata-only rule in `docs/contracts/game-capabilities-catalog.md`).

Fields:
- `id` (required): ASCII `[a-zA-Z0-9_-]+`, matches `<id>.json`.
- `name` (required): display name.
- `behaviour` (required): single plug tag string resolved against `crates/games`'s behaviour registry (e.g. `"plain_files"`, `"data_only"`, `"bethesda_classic"`, `"bethesda_modern"`, `"openmw"`, `"re_engine_invalidation"`, `"re_engine_loose"`, `"bepinex"`, `"ue5"`, `"fromsoftware_me3"`, `"larian_bg3"`, `"cyberpunk_2077"`, etc.).
- `folder` (required): expected install directory name (discovery hint, not identity proof).
- `exe` (optional if `markers` supplied): primary relative executable path (e.g. `"Game/eldenring.exe"`).
- `alt_exes` (optional): additional candidate executables relative to install root.
- `markers` (optional): explicit `[{ "root": "install" | "data", "any_of": [...] }]` when exe alone isn't sufficient.
- `steam` (optional): primary numeric Steam AppID; `alt_steam_ids` (optional) for regional variants.
- `stores` (optional, builder call): explicit store entries (`steam`, `gog`, `epic`, `xbox`, `manual`); defaults to `manual` admission allowed when omitted or when no store ID is declared, so user JSONs and standalone installs work without extra boilerplate.
- `data` (optional): simple relative mod destination path (e.g. `"nativePC"`, `"Mods"`, `"Pal/Content/Paks/~mods"`, or `"install"`). Used by generic/parameterized plugs (`plain_files`, `ue5` project root, etc.).
- `saves` (optional): simple declarative save roots (`documents` or `game_relative`) for games whose behaviour doesn't compute dynamic/account-scoped save paths.

**Removed from JSON:** `preset`, `import_layout`, `launch`, `plugins`, `settings`, `archives`. All of those capabilities are supplied directly by the `behaviour` plug in Rust.

**Retiring `definitions.rs` dual schema (builder call):** Replace `GameDefinitionDocument` (`schema`, `target`, `stores`, `roles`, `routing`, `blacklist`) with the unified socket parser so `selected_definitions.rs` pins SHA-256 digests of socket JSONs directly. Update `crates/workspace/tests/p10_definitions.rs` to exercise the unified socket schema.

### 5.2 Plug Interface (`GameBehaviour` in `crates/games`)

`Title` stores the parsed socket metadata plus `behaviour: &'static dyn GameBehaviour`.

`GameBehaviour` is a pure trait organized around the lifecycle seams `crates/workspace` drives:

1. **Capabilities & Identity Derivation:**
   - `capabilities(&self, socket: &Socket) -> BehaviourCapabilities` — derives `GameTarget` (`Native`/`Windows` from socket `exe`/rules), `DeployCapability`, `LaunchCapability`, `PluginCapability`, `SettingsCapability`, `SaveCapability`, `ArchiveCapability`, `Tools`, `Installers` (`Fomod`, `Bain`), and `default_data_root`.
   - **Builder call on wire DTOs:** Keep `GameCapabilities` (`crates/workspace/src/wire.rs`) coarse enum surface stable in Phase 1 so the frontend works without immediate TypeScript breaking churn; extend DTOs in later phases only when UI exposes new tool/plugin/profile views.
2. **Import / Staging Layout (`plan_import`):**
   - Takes archive entry paths (`&[RelativePath]`), optional bounded archive metadata/headers requested by the plug (e.g., BG3 `.pak` LSPK header, Fluffy `modinfo.ini`, Thunderstore `meta.ini`), and socket context.
   - Performs behaviour-owned:
     - Conflict/documentation ignore filtering (`readme.txt`, `modinfo.ini`, `manifest.json`, `icon.png`, etc.).
     - Wrapper auto-stripping (`required_top_level_folders`, `auto_strip_until_required`, `install_as_is_if_no_match`, `strip_prefixes`).
     - Destination retargeting & companion validation (Unreal `.pak`/`.utoc`/`.ucas`/`.sig` grouping, RE LooseLoading `pak_mods/` & `reframework/autorun/`, RE Invalidation `natives/` & `reframework/` & Fluffy bundles, BepInEx core vs `BepInEx/plugins`, BG3 `.pak` vs loose, etc.).
     - Preserves FOMOD/BAIN detection and collision refusal invariants.
3. **Deploy / Session Planning & File Transforms (`plan_deploy`):**
   - Uses automatic scoped installation inspection passed by `workspace` (Steam `appmanifest_<id>.acf` branch detection, installed framework DLLs, vanilla archive headers/entries, existing baseline files like `openmw.cfg`, `modsettings.lsx`, `plugins.txt`, INIs) — no pre-enrolled build SHA-256 or `LoaderReview` lockouts.
   - Emits a pure **`BehaviourDeployPlan`**:
     - `placements`: final `(RootRole, RelativePath)` targets (`Data`, `GameRoot`, `PluginSettings`, `GameIni`, and `UserData` / `Saves` once expanded in Phases 3–5).
     - `transforms`: pure byte-level payload transforms staged before linking/mounting (e.g., RE Engine `.tex.10` -> `.tex.34` conversion; `natives/x64/` -> `natives/STM/` path remap on RT branches).
     - `binary_patches` / `file_writes`: typed, reversible mutations against installation or user files (e.g., RE Engine PAK v2/v4 hash zeroing with exact `(pak_path, expected_sha256, hash_offsets, original_bytes)`, `openmw.cfg`, `amethyst.me3`, `modsettings.lsx`, `mods.settings`, `plugins.txt` / `loadorder.txt`, INI invalidation entries, dummy BSA).
     - `warnings` / `refusals`: actionable blockers (e.g., missing REDmod DLC, incomplete IoStore companion set).
4. **Restore & Post-Restore (`plan_restore`):**
   - Reverses every `file_writes` and `binary_patches` effect from the workspace journal (and for RE Engine, failsafe PAK restore manifest verification) before removing deployed placements and restoring displaced vanilla backups.
5. **Plugin / Config / Save / Tool Hooks:**
   - Exposes behaviour-owned plugin format, INI/config rules, save-root resolution (static socket roots or behaviour-computed Steam/MS/account-scoped roots), and declared wizard/tool descriptors (auto-discoverable from the game install or launchable via UI Tools).
6. **Launch Intents (`plan_launch`):**
   - Supplies primary/preferred exe, default args, Wine/Proton DLL overrides (`dinput8=native,builtin`, `winhttp=native,builtin`, `winmm`, `version`), external/bundled runner resolution (`me3`, `OpenMW`, `SMAPI`, `start_game_bepinex.sh`, script extenders), and Proton wrapping on Linux using the game's configured prefix.

### 5.3 Workspace, Platform, and Core Execution (`crates/workspace`, `crates/platform`, `crates/core`)

- `crates/workspace` delegates strictly to `title.behaviour()` without title-key branching:
  - `installations.rs` (`map_import`): calls `behaviour.plan_import(...)` instead of `title.map_import_layout(...)`.
  - `launch.rs` (`launch_overlay` + `launch_preview`/`launch_apply`/`launch_cleanup`):
    - Allow `RootRole::GameRoot` alongside `RootRole::Data` in Windows USVFS and Linux private-view overlays.
    - Stage `transforms` and `file_writes` into the session overlay; apply and journal `binary_patches` (e.g., RE PAK invalidation) at `launch_apply` and restore them at `launch_cleanup` / crash recovery.
    - Auto-resolve bundled runners and launch Windows tools (`redMod.exe`, `xEdit`, etc.) via Proton using the game's configured prefix on Linux.
  - `deploy.rs`: on Linux Hardlink Deploy, runs `behaviour.plan_deploy(...)`, journals pre-images in `marduk-storage` before mutation, stages `transforms`, applies `binary_patches` / `file_writes` via `marduk-platform`, and reverses on `Restore`.
  - **Builder call on `RootRole` expansion (Phases 3–5):** Expand `RootRole` (`crates/core/src/targets.rs`), `marduk-platform` verified root bindings, and `operation_journal` role tags when wiring `UserData` / `Saves` targets (BG3 AppData `Mods/`, Sims `Documents`, RimWorld, FromSoftware saves) so all writes remain path-verified and recoverable.

---

## 6. Legacy Behaviour Parity Scope (Phased Rollout)

All legacy behaviour modules under `$LEGACY_PATH/src/Games/` and `$LEGACY_PATH/src/Utils/` are ported into `crates/games` plugs and wired in `crates/workspace`:

1. **Phase 1 — Socket & Plug Core Refactor:**
   - Build `GameBehaviour` trait + registry, slim `Socket` schema, allow user `<app-data>/games/*.json` to bind any built-in `behaviour`, unify `definitions.rs` into the socket schema, delete `Preset` and `import_layout.rs`, unblock `GameRoot` in `launch_overlay`, update `p10_definitions.rs` and `crates/workspace` dispatch, migrate all 144 existing JSONs to the new schema, and record an ADR superseding ADR 0020 + updating `docs/contracts/game-capabilities-catalog.md`.
2. **Phase 2 — RE Engine Full Parity (Proof Slice):**
   - Two plugs: `re_engine_invalidation` (RE2, RE3, RE4, RE7, RE8, DMC5, DD2, SF6) and `re_engine_loose` (MHRise, MHWilds, Pragmata, RE Requiem).
   - Port `Utils/re_engine/pak.py` (PAK v2/v4 reader + hash invalidator + failsafe restore), `Utils/re_engine/tex.py` (TEX v10 -> v34 converter), and `Utils/re_engine/bundle.py` (Fluffy `modinfo.ini` bundle parsing).
   - Port Steam `appmanifest_<id>.acf` `dx11_non-rt` auto-detection (`natives/x64` -> `natives/STM`, `.tex.10` -> `.tex.34`), wrapper stripping (`natives`, `reframework`, `pak_mods`), `LooseLoading` rules (`.pak` + `.patch_metadata.json` -> `pak_mods/`, `.lua` -> `reframework/autorun/`, `dinput8.dll` -> root, MHRise `quests/*.json`), `dinput8=native,builtin` override, and UI tool entry for PAK repair.
3. **Phase 3 — Unreal & Unity/BepInEx:**
   - **Unreal (`ue5` + specialized plugs `oblivion_remastered`, `marvel_rivals`, `voices_of_the_void`):** Wire `ue5_game.py` / `unreal.rs` multi-rule routing (`Content/Paks/~mods`, `ue4ss/Mods`, `.lua`, `.bk2`, LogicMods), IoStore companion grouping (`.pak`/`.utoc`/`.ucas`/`.sig`), and Oblivion Remastered `.esp`/`.esm` + `Plugins.txt` hybrid. Reclassify `oblivion_remastered`, `marvel_rivals`, and `Voices_Of_The_Void` out of `data-only`.
   - **Unity/BepInEx (`bepinex`, `bepinex_valheim`):** Wire `bepinex_base.py` / `unity_bepinex.rs` wrapper stripping (`BepInExPack`, `plugins`, `bepinex`), core vs `BepInEx/plugins`, Thunderstore package-ID namespacing (`meta.ini`), Valheim `start_game_bepinex.sh`, and `winhttp=native,builtin`. Reclassify `graveyard_keeper_2` and the 4 BepInEx titles out of `data-only`/`plain-files`.
4. **Phase 4 — Bethesda Gaps, FromSoftware, Larian/BG3, and Proton Tooling:**
   - **Proton tool execution & UI tools section:** Add Proton prefix execution to `tools.rs` / `external_launch.rs` and auto-resolve game-bundled tools.
   - **Bethesda:** Re-enable `starfield` (`Starfield.ccc`, SFSE routing) and `fallout76` (`sResourceArchive2List`, no `plugins.txt`) out of `data-only`; wire `plan_invalidation` (archive invalidation / dummy BSA), per-title `custom_routing_rules` (script extender loaders/DLLs to root), and `post_deploy` fixes.
   - **FromSoftware (`fromsoftware_me3`, `fromsoftware_loose`):** Wire `elden_ring.py`/`nightreign.py`/`fromsoftware.rs` (`amethyst.me3` generation, `me3 launch`, `mod/parts` & `mod/chr` routing, Elden Mod Loader proxy DLL, `.sl2` save isolation).
   - **Larian (`larian_bg3`):** Wire `baldurs_gate_3.py`/`larian.rs` (LSPK `.pak` inspection, AppData `Mods/` vs game `Data/`/`bin/`, topological sort + `modsettings.lsx` generation/backup/restore, `bg3se`/`bg3le`).
5. **Phase 5 — Remaining Legacy Game Handlers & Custom Games:**
   - Port/wire remaining standalone handlers (`redmod` / Cyberpunk 2077 via Proton `redMod.exe`, `witcher3`, `smapi` / Stardew Valley, `rimworld`, `sims` 3 & 4, `kcd` / KCD2, `zomboid`, `nms`, `lml` / RDR2, `darktide`, `hades` 1 & 2, `ja3`, `seven_days`, `dao`, `shimloader`, `ue_consumers`, `daggerfall_unity`, `morrowind`, `prey`, `mount_and_blade_2_bannerlord`, `mewgenics`, `balatro`, `slay_the_spire_2`, and custom game behaviours `standard_custom`, `root_custom`, `ue5_custom`). Add their catalogue JSONs.

---

## 7. What's Left to the Builder

- Exact Rust trait signatures, module layout inside `crates/games/src/behaviours/`, and error enum factorization.
- Whether `crates/archive` vs `crates/games` houses low-level binary codecs (RE Engine PAK v2/v4, TEX v10->v34, BG3 LSPK, GPAK), keeping dependency direction downward-only and `crates/games` free of OS I/O.
- Concrete `behaviour` tag naming normalization and test fixture migration for `title_dispatch` / `catalogue_v2` / `p10_definitions`.
- Splitting Phases 1–5 into execution packets and verification commands (`cargo test`, Linux + Windows NTFS VM checks per `AGENTS.md`).
