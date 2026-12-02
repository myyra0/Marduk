# Phase 4: Bethesda, FromSoftware, Larian BG3, and Proton Tool Execution Parity

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Achieve full legacy parity across Bethesda (`BethesdaBehaviour` + `starfield`, `fallout76`, `enderal`/`enderalse`, classic `Plugins.txt` / `Timestamps` / `DummyBsa` / `Fallout76Custom.ini` / script extenders), FromSoftware (`fromsoftware_me3` + `fromsoftware_loose`, Soulsborne catalogue JSONs, `.me3` generation, EML proxy routing, `me3 launch`), Larian BG3 (`larian_bg3`, `baldursgate3.json`, `LSPK` v15/v16/v18 reader, mixed-root routing, `modsettings.lsx`), and running Windows/native tools through the game's Proton prefix from the workspace & UI Tools panel.

**Architecture:** All game/format logic stays pure in `crates/games` (and `crates/archive` for LSPK), OS/Proton/prefix discovery & Wine path translation stay in `crates/platform`, SQLite persistence stays in `crates/storage`, transactional orchestration lives in `crates/workspace`, and the Tauri/React UI wires the Tools panel directly to `crates/workspace`.

**Tech Stack:** Rust (`marduk-archive` adding `ruzstd` for LSPK zstd chunks, `marduk-games`, `marduk-platform`, `marduk-storage`, `marduk-workspace`), Tauri 2 (`app/src-tauri`), React/TypeScript (`app/src`).

---

### Task 1: Full Bethesda Parity (`crates/games`, `crates/platform`, `crates/workspace`)

**Files:**
- Modify: `crates/games/catalogue/{starfield,fallout76}.json` (reclassify from `data_only` to `bethesda_modern`; `starfield` `folder: "Starfield"`, `fallout76` `folder: "Fallout76"`)
- Modify: `crates/games/src/behaviour.rs` (expand `BethesdaBehaviour` to handle `starfield`, `fallout76`, `enderal`, `enderalse`; remove `starfield` from `DataOnlyBehaviour`; implement `BethesdaBehaviour::plan_deploy` for script extender `GameRoot` loaders/DLLs, `CharGen/Presets/*.jslot`, `DummyBsa` archive invalidation files, `StarfieldCustom.ini` `[Archive]`, `Fallout76Custom.ini` `[Archive] sResourceArchive2List`, `enblocal.ini` `LinuxVersion=true`)
- Modify: `crates/games/src/features/{layout,bethesda,plugins_txt}.rs` (expand `KNOWN_DATA_DIRECTORIES` + Bethesda conflict ignores; enable `live_text_lane` & `PluginHeaderKind` / `PluginText` / `OrderSource` helpers for all reviewed `PluginsTxt` Bethesda titles while preserving ESL flag edits strictly for ESL-capable titles; support Starfield Blueprint prefix/stripping and game-specific implicit masters)
- Modify: `crates/platform/src/{steam,linux,windows}.rs` (add GOG `AppData/Local/<Game> GOG` / `My Games/<Game> GOG` lookup fallback in `steam::settings_paths` and `order_timestamps` mtime helper for `OrderSource::Timestamps`)
- Modify: `crates/workspace/src/{settings,deploy,launch}.rs` (wire per-title `PluginText`, `OrderSource`, `PluginHeader`, `CccSource::{Install, DocumentsThenInstall}`, `DummyBsa` / `Fallout76Custom.ini` / `StarfieldCustom.ini` / `[Bethesda.net] bEnablePlatform=0` invalidation/INI updates, FO4 read-only `Plugins.txt`, `Timestamps` mtime stamping)
- Test: `crates/games/tests/bethesda_parity.rs` & `crates/workspace/tests/bethesda_deploy_parity.rs` (plus align `crates/workspace/tests/title_dispatch.rs::a_non_live_plugin_lane_refuses_before_the_profile_write` to assert refusal on a non-`PluginsTxt` title, and keep `a_non_se_text_lane_does_not_open_the_se_flag_edit` untouched; align `app/src/transport/fixtures/games.json` if capabilities change)

- [x] **Step 1: Write failing tests in `crates/games/tests/bethesda_parity.rs` and `crates/workspace/tests/bethesda_deploy_parity.rs`**
  - Verify `starfield` (`bethesda_modern`: `Starred`, `Ba2Only`, `Starfield*.ini`, `DocumentsThenInstall` `Starfield.ccc`, `sfse_loader.exe` -> `GameRoot`, Blueprint stripping in `Plugins.txt`), `fallout76` (`bethesda_modern`: `Plugins::None`, `Ba2Only`, `Fallout76Custom.ini` `sResourceArchive2List` + `bInvalidateOlderFiles=1`, no profile saves), `enderal`/`enderalse` settings dirs, `oblivion` (`ActiveOnly`, `Timestamps`, `ClassicTes4`, `Oblivion - Invalidation.bsa`), `falloutnv`/`fallout3` (`DummyBsa`, `sTestFile` / `Timestamps`), and script extender `GameRoot` routing.
- [x] **Step 2: Run RED test check**
  - Run: `cargo test -p marduk-games --test bethesda_parity && cargo test -p marduk-workspace --test bethesda_deploy_parity` -> FAIL.
- [x] **Step 3: Implement Bethesda parity across `crates/games`, `crates/platform`, `crates/workspace`**
- [x] **Step 4: Verify GREEN**
  - Run: `TMPDIR=/dev/shm cargo test -p marduk-games -p marduk-platform -p marduk-workspace --locked && cargo fmt --all -- --check`
- [x] **Step 5: Commit**
  - Commit explicitly with `feat(bethesda): complete Bethesda plugin, invalidation, extender, and Starfield/FO76 parity`.

---

### Task 2: Full FromSoftware Parity (`fromsoftware_me3`, `fromsoftware_loose`, Soulsborne JSONs, `me3` Launch) (`crates/games`, `crates/workspace`)

**Files:**
- Create: `crates/games/catalogue/{armored_core_6,dark_souls_3,dark_souls_2,dark_souls_2_sotfs,dark_souls_remastered}.json` (and align `sekiro.json` behaviour with legacy `me3` support)
- Modify: `crates/games/src/behaviour.rs` & `crates/games/src/features/fromsoftware.rs` (replace `FamilyAdapterBehaviour` for `fromsoftware_me3` & `fromsoftware_loose` with `FromSoftwareBehaviour`: 21 DVDBND dirs + `regulation.bin` depth-4 wrapper strip, all 6 `.dcx` flat routings, clutter ignore, EML `dinput8.dll`/`mod_loader_config.ini` + `Game/mods/*.dll` `GameRoot` deploy, `skipped_targets` keeping normal `me3` packs out of `Game/`, TOML `.me3` generation with reversed lowest-first `[[packages]]` + `load_after` chain + `[[natives]]` + explicit `mem_patch`/`start_online`/`disable_arxan`/`savefile`, and `fromsoftware_loose` routing; add `saves` support)
- Modify: `crates/workspace/src/{launch,external_launch,re_engine,deploy}.rs` (wire `me3` CLI/payload discovery `~/.local/bin/me3` & Proton `me3 launch -g <game> -p <marduk.me3>` or clean `ExternalProgram`/`BehaviourLaunch` execution + `.me3` path generation beside `mods/`)
- Test: `crates/games/tests/fromsoftware_family.rs` & `crates/workspace/tests/fromsoftware_parity.rs`

- [x] **Step 1: Write failing tests in `crates/games/tests/fromsoftware_family.rs` (append) and `crates/workspace/tests/fromsoftware_parity.rs`**
  - Verify all 9 FromSoftware titles exist in catalogue, `elden_ring`/`nightreign`/`armored_core_6`/`sekiro`/`dark_souls_3` plan import/deploy with EML vs `me3` separation and reversed `load_after` `.me3` TOML output, and workspace deploys EML proxy + writes `marduk.me3` while keeping DVDBND folders out of `Game/`.
- [x] **Step 2: Run RED tests -> FAIL**
- [x] **Step 3: Implement FromSoftware plugs, JSONs, and workspace `me3` launch/profile support**
- [x] **Step 4: Run GREEN checks (`cargo test -p marduk-games -p marduk-workspace --locked && cargo fmt --all -- --check`)**
- [x] **Step 5: Commit (`feat(fromsoftware): wire me3 profile generation, EML proxy routing, and Soulsborne titles`)**

---

### Task 3: LSPK `.pak` Reader & Full `larian_bg3` Behaviour (`crates/archive`, `crates/games`)

**Files:**
- Modify: `crates/archive/Cargo.toml` & `Cargo.lock` (add `ruzstd` for pure-Rust Zstd decompression in LSPK chunks)
- Create: `crates/archive/src/game_archives/lspk.rs` & modify `crates/archive/src/game_archives/mod.rs` (LSPK v15/v16/v18 header + entry table reader, uncompressed/zlib/resilient-LZ4/Zstd chunk decoder, `Mods/<Folder>/meta.lsx` chooser, `ScriptExtender/Config.json` reader)
- Create: `crates/games/catalogue/baldursgate3.json`
- Modify: `crates/games/src/features/larian.rs` & `crates/games/src/behaviour.rs` (replace `FamilyAdapterBehaviour` on `larian_bg3` with `LarianBehaviour`, `wine_dll_overrides = &[("DWrite", "native,builtin")]`, mixed-root routing for `.pak` -> UserData `Mods/<basename>.pak`, loose `Generated/`/`Public/`/`Video/`/`Cursors/`/non-pak `Mods/` -> `Data/...`, `bin/`/`NativeMods/`/`DWrite.dll`/`ScriptExtenderSettings.json` -> `GameRoot`, plus Patch 6/7/8 `modsettings.lsx` XML serializer excluding `_BUILTIN_FOLDERS` override paks)
- Test: `crates/archive/tests/lspk.rs` & `crates/games/tests/larian_family.rs` (append)

- [ ] **Step 1: Write failing tests for LSPK v15/v16/v18 parsing (`lz4`, `zlib`, `zstd`) + mixed-root BG3 routing + `modsettings.lsx` Patch 6/7/8 XML generation**
- [ ] **Step 2: Run RED tests -> FAIL**
- [ ] **Step 3: Implement `lspk.rs`, `baldursgate3.json`, `LarianBehaviour`, and XML serializer**
- [ ] **Step 4: Run GREEN (`cargo test -p marduk-archive -p marduk-games --locked && cargo fmt --all -- --check`)**
- [ ] **Step 5: Commit (`feat(larian): implement LSPK reader, baldursgate3 socket, and modsettings.lsx serializer`)**

---

### Task 4: BG3 UserData Deployment & Proton Tool Execution (`crates/platform`, `crates/storage`, `crates/workspace`)

**Files:**
- Modify: `crates/core/src/targets.rs` (or `RootRole::PluginSettings` / `UserData` mapping), `crates/platform/src/{steam,linux,linux_view,windows_usvfs,windows}.rs` (resolve Larian `UserData` `Mods/` & `PlayerProfiles/Public/modsettings.lsx` across Proton prefix, native `~/.local/share/Larian Studios/Baldur's Gate 3`, and Windows `%LOCALAPPDATA%`; add Wine `Z:\` path helper for Proton tool & VotV args)
- Modify: `crates/storage/src/` & `crates/workspace/src/{launch,deploy,tools,wire,lib}.rs` (implement `"tool"` role in `launch_preview`/`launch_apply` running arbitrary/bundled executables inside `linux_view` + `proton_command` using the game's Steam Proton prefix & `WINEDLLOVERRIDES` on Linux, or USVFS on Windows; inspect BG3 `.pak` `meta.lsx` during deploy/launch to emit `modsettings.lsx` and deploy `.pak`s to `Mods/` cleanly; persist per-installation custom tools + auto-discover bundled tools `skse64_loader.exe`/`sfse_loader.exe`/`obse64_loader.exe`/`run_bepinex.sh`)
- Test: `crates/workspace/tests/larian_parity.rs` & `crates/workspace/tests/proton_tools.rs`

- [ ] **Step 1: Write failing tests for BG3 end-to-end deploy/launch (`Mods/*.pak`, `Data/`, `bin/`, `modsettings.lsx`, `DWrite`) AND running a Windows `.exe` tool through the game's Proton prefix (`tool_launch` / `launch_preview` `"tool"` + custom tools list + Wine `Z:\` arg conversion)**
- [ ] **Step 2: Run RED tests -> FAIL**
- [ ] **Step 3: Implement BG3 UserData routing + Proton tool execution + custom/bundled tool management**
- [ ] **Step 4: Run GREEN (`TMPDIR=/dev/shm cargo test -p marduk-platform -p marduk-storage -p marduk-workspace --locked && cargo fmt --all -- --check`)**
- [ ] **Step 5: Commit (`feat(workspace): wire BG3 UserData deploy and Proton prefix tool execution`)**

---

### Task 5: Wire Tauri & React UI Tools Panel (`app/src-tauri`, `app/src`)

**Files:**
- Modify: `app/src-tauri/src/{commands,lib}.rs` (register tool discovery/custom-tool/run commands + `re_pak_restore` cleanly in `generate_handler![]`)
- Modify: `app/src/transport/{client,wire.types}.ts`, `app/src/data/transportApi.ts`, `app/src/desktop/DetailPanel.tsx` (populate `data.tools` with discovered + custom installation tools, wire `runTool` to launch inside the game's Proton prefix / USVFS view, wire "Add executable..." picker, wire `re_pak_restore` action cleanly, update tests/fixtures)
- Test: `app/src/**/*.test.ts*`

- [ ] **Step 1: Write failing frontend/transport test for `ToolsPanel` listing and invoking `runTool` / custom tool addition**
- [ ] **Step 2: Run RED (`cd app && npm test -- --run`)**
- [ ] **Step 3: Wire Tauri commands, TS client, `transportApi.ts`, and `DetailPanel.tsx`**
- [ ] **Step 4: Run GREEN (`cd app && npx tsc --noEmit && npm test -- --run`, `cargo check -p marduk-desktop --tests --locked` if Linux GTK deps allow, plus workspace Rust suite)**
- [ ] **Step 5: Commit (`feat(app): wire Proton-aware tools panel and custom executable runner in UI`)**
