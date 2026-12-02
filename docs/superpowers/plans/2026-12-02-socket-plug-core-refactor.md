# Socket-and-Plug Core Refactor Implementation Plan (Phase 1)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace Marduk's dual game schemas (`Preset` + `import_layout` + `GameDefinitionDocument`) with one slim JSON socket schema and a unified `GameBehaviour` plug registry in `crates/games`, wire it into `crates/workspace`, unblock `RootRole::GameRoot` in `launch_overlay`, and admit user `<app-data>/games/*.json` titles into playable dispatch.

**Architecture:** `crates/games` owns the `SocketDocument` JSON parser, the pure `GameBehaviour` trait, and the static `&'static dyn GameBehaviour` registry keyed by `behaviour` tag. `crates/workspace` delegates import layout, deploy/launch planning, and capability projection through `title.behaviour()` without title-key switches, while `crates/platform` (`windows_usvfs` and `linux_view`) maps both `Data` and `GameRoot` overlay targets.

**Tech Stack:** Rust 2024 (`marduk-core`, `marduk-games`, `marduk-platform`, `marduk-storage`, `marduk-workspace`), `serde`/`serde_json`, `sha2`.

**Spec:** [2026-12-02-game-behaviour-socket-plug-design.md](../specs/2026-12-02-game-behaviour-socket-plug-design.md)

## Global Constraints

- Dependency direction (`docs/architecture.md`): `crates/core` has zero OS/UI/game types; `crates/games` performs zero `std::fs` writes or OS process calls; `crates/platform` knows zero game-specific rules; `crates/workspace` journals all mutations before publication.
- Windows deployment remains USVFS-only (`docs/adr/0013-windows-deployment-is-usvfs-only.md`); `deploy_preview`/`deploy_apply` stay disabled on Windows.
- GPL-3.0-only; never mention the legacy app's product name in code, comments, UI, strings, config, or docs (a `commit-msg` hook rejects violations).
- Keep `GameCapabilities` wire DTO enum variants backward-compatible in Phase 1 so the frontend does not break.
- Remove `Preset`, `import_layout`, per-title JSON capability overrides (`launch`, `plugins`, `settings`, `archives`), and `GameDefinitionDocument` (`roles`, `routing`, `blacklist`).

## Review Focus

- **Malformed or colliding user `<app-data>/games/*.json`:** Unknown fields, `null` `steam`, unknown `behaviour` tag, filename/ID mismatch, or case-insensitive collision with a bundled ID must populate `catalogueIssues` without hiding valid bundled or user titles. (Tested in Task 2)
- **User-supplied JSON playability:** A user `<app-data>/games/<id>.json` binding a built-in `behaviour` tag (e.g. `"plain_files"` or `"ue5"`) must admit selection, import, and deploy/launch as a playable game rather than refusing with `TargetUnavailable`. (Tested in Task 3)
- **Post-strip FOMOD & case-folded target collisions:** Wrapper stripping in `plan_import` must reject a nested `Wrapper/fomod/ModuleConfig.xml` and must reject `Start.lua` + `start.LUA` collisions after retargeting. (Tested in Task 4)
- **Legacy `StoredDefinition` compatibility:** Re-opening a workspace database containing a pre-refactor `GameDefinitionDocument` blob must return a typed refusal (`Code::TargetUnavailable` or `Code::InvalidPath`), never panic or silently reinterpret stale `roles`/`routing`. (Tested in Task 3)
- **`GameRoot` vs `Data` isolation in `launch_overlay`:** `GameRoot` files (e.g. `dinput8.dll`) and `Data` files must resolve to distinct targets in `windows_usvfs` and `linux_view` overlays, while `PluginSettings`/`GameIni` targets in `resolved.entries` are still rejected with `Code::UnsupportedTarget`. (Tested in Task 5)

---

### Task 1: `GameBehaviour` Trait, Plug Registry, and Socket Capabilities (`crates/games`)

**Files:**
- Create: `crates/games/src/behaviour.rs`
- Modify: `crates/games/src/lib.rs:1-31`
- Modify: `crates/games/src/title.rs:1-304`
- Test: `crates/games/tests/behaviour_registry.rs`

**Interfaces:**
- Produces in `marduk_games::behaviour`:
  - `pub struct SocketMeta<'a> { pub id: &'a str, pub name: &'a str, pub folder: &'a str, pub exe: Option<&'a str>, pub data: Option<&'a str>, pub steam: Option<u32> }`
  - `pub struct BehaviourCapabilities { pub target: GameTarget, pub deploy: DeployCapability, pub launch: LaunchCapability, pub plugins: PluginCapability, pub settings: SettingsCapability, pub settings_directory: &'static str, pub archives: ArchiveCapability, pub tools: &'static [ToolKind], pub installers: &'static [InstallerKind], pub default_data_root: &'static str, pub wine_dll_overrides: &'static [(&'static str, &'static str)] }`
  - `pub struct ImportOutcome { pub mapping: LayoutMapping, pub files: Vec<MappedFile>, pub ignored: Vec<usize> }`
  - `pub struct BinaryPatch { pub path: RelativePath, pub expected_sha256: [u8; 32], pub offset: u64, pub original: Vec<u8>, pub replacement: Vec<u8> }`
  - `pub struct FileWrite { pub root: RootRole, pub path: RelativePath, pub bytes: Vec<u8> }`
  - `pub struct TransformedPayload { pub target_root: RootRole, pub target_path: RelativePath, pub source_package: String, pub source_relative: RelativePath, pub bytes: Vec<u8> }`
  - `pub struct BehaviourDeployPlan { pub transforms: Vec<TransformedPayload>, pub file_writes: Vec<FileWrite>, pub binary_patches: Vec<BinaryPatch>, pub warnings: Vec<String> }`
  - `pub enum BehaviourBlocker { MissingTool(String), UnsupportedVariant(String), IncompleteCompanion(String), UnrecoverableDrift(String) }`
  - `pub trait GameBehaviour: Sync { fn tag(&self) -> &'static str; fn capabilities(&self, socket: &SocketMeta<'_>, interner: &mut dyn FnMut(&str) -> &'static str) -> BehaviourCapabilities; fn plan_import(&self, socket: &SocketMeta<'_>, entries: &[RelativePath], data_root_override: Option<&str>) -> Result<ImportOutcome, LayoutError>; fn plan_deploy(&self, _socket: &SocketMeta<'_>) -> Result<BehaviourDeployPlan, BehaviourBlocker> { Ok(BehaviourDeployPlan::default()) } }`
  - `pub fn lookup_behaviour(tag: &str) -> Option<&'static dyn GameBehaviour>`
  - `pub fn registered_behaviour_tags() -> &'static [&'static str]`

- [ ] **Step 1: Write the failing test**

Create `crates/games/tests/behaviour_registry.rs`:
```rust
use marduk_games::behaviour::{lookup_behaviour, registered_behaviour_tags, SocketMeta};

#[test]
fn registry_exposes_all_phase1_and_family_plug_tags() {
    let tags = registered_behaviour_tags();
    for required in [
        "plain_files",
        "data_only",
        "bethesda_classic",
        "bethesda_modern",
        "openmw",
        "re_engine_invalidation",
        "re_engine_loose",
        "bepinex",
        "ue5",
        "fromsoftware_me3",
        "larian_bg3",
    ] {
        assert!(tags.contains(&required), "missing behaviour tag {required}");
        assert!(lookup_behaviour(required).is_some());
    }
    assert!(lookup_behaviour("unknown_plug").is_none());
}

#[test]
fn plain_files_plug_derives_capabilities_from_socket_exe_and_data() {
    let plug = lookup_behaviour("plain_files").unwrap();
    let socket = SocketMeta {
        id: "mhw",
        name: "Monster Hunter World",
        folder: "Monster Hunter World",
        exe: Some("MonsterHunterWorld.exe"),
        data: Some("nativePC"),
        steam: Some(582010),
    };
    let caps = plug.capabilities(&socket, &mut |s| Box::leak(s.to_owned().into_boxed_str()));
    assert_eq!(caps.default_data_root, "nativePC");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p marduk-games --test behaviour_registry`
Expected: FAIL with unresolved module `marduk_games::behaviour`.

- [ ] **Step 3: Implement `crates/games/src/behaviour.rs` and wire into `title.rs` / `lib.rs`**

Create `crates/games/src/behaviour.rs` defining `GameBehaviour`, `SocketMeta`, `BehaviourCapabilities`, `ImportOutcome`, `BehaviourDeployPlan`, `BehaviourBlocker`, and initial `Static` plug structs (`PlainFilesBehaviour`, `DataOnlyBehaviour`, `BethesdaBehaviour` for classic/modern, `OpenMwBehaviour`, plus initial Phase-1 family adapters for `re_engine_invalidation`, `re_engine_loose`, `bepinex`, `ue5`, `fromsoftware_me3`, `larian_bg3` delegating `plan_import` to `layout::map_layout_named`). Add `pub(crate) behaviour: &'static dyn GameBehaviour` and `pub fn behaviour(&self) -> &'static dyn GameBehaviour` on `Title` in `crates/games/src/title.rs` (keeping `Title` `Debug` via a manual `Debug` impl or printing `self.behaviour.tag()`). Export `pub mod behaviour;` in `crates/games/src/lib.rs`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p marduk-games --test behaviour_registry`
Expected: PASS (2 passed).

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/behaviour.rs crates/games/src/lib.rs crates/games/src/title.rs crates/games/tests/behaviour_registry.rs
git commit -m "feat(games): add GameBehaviour trait and plug registry"
```

---

### Task 2: Slim Socket Catalogue Schema, Migration of 144 JSONs, and Removal of `Preset` / `import_layout` (`crates/games`)

**Files:**
- Delete: `crates/games/src/features/import_layout.rs`
- Modify: `crates/games/src/features/mod.rs`
- Modify: `crates/games/src/features/re_engine.rs:10-15` (remove `import_layout::RootSuffix` dependency)
- Modify: `crates/games/src/features/unity_bepinex.rs` (keep `route_explicit_plugins` independent of `import_layout`)
- Modify: `crates/games/src/titles/catalogue.rs:1-928`
- Modify: `crates/games/src/titles/mod.rs:1-176`
- Modify: `crates/games/src/titles/catalogue_tests.rs`
- Modify: `crates/games/catalogue/README.md`
- Modify: all 144 `crates/games/catalogue/*.json` files (via migration script run once and verified)
- Modify: `crates/games/tests/catalogue_v2.rs`, `crates/games/tests/title_capabilities.rs`, `crates/games/tests/bethesda_catalogue.rs`

**Interfaces:**
- Consumes: `marduk_games::behaviour::{lookup_behaviour, SocketMeta}`
- Produces in `marduk_games::titles::catalogue`:
  - Strict `SocketDocument` fields: `id`, `name`, `behaviour`, `folder`, optional `exe`, optional `alt_exes`, optional `markers`, optional `steam`, optional `alt_steam_ids`, optional `stores` (`steam`, `gog`, `epic`, `xbox`, `manual`), optional `data`, optional `saves` (`documents` or `game_relative`). `#[serde(deny_unknown_fields)]`.
  - Rejects `null` values on optional fields (`steam: null`, `data: null`, etc.) and rejects unknown `behaviour` tags.

- [ ] **Step 1: Write the failing test**

Update `crates/games/tests/catalogue_v2.rs` (or add tests in `crates/games/src/titles/catalogue_tests.rs`) asserting:
1. Every bundled JSON under `crates/games/catalogue/*.json` uses `"behaviour"` and has **no** `"preset"`, `"import_layout"`, `"plugins"`, `"settings"`, `"archives"`, or `"launch"` keys.
2. `load_user_catalogue` refuses a JSON with unknown `"behaviour": "does_not_exist"`, unknown fields, `steam: null`, or a case-folded ID colliding with a bundled game, reporting it in `issues()` while returning valid user titles.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p marduk-games --test catalogue_v2`
Expected: FAIL because current catalogue JSONs still use `"preset"` and `catalogue.rs` requires `Preset`.

- [ ] **Step 3: Implement Socket parser in `catalogue.rs`, delete `import_layout.rs` / `Preset`, and migrate all 144 JSONs**

1. Remove `crates/games/src/features/import_layout.rs` and its `pub(crate) mod import_layout;` export from `crates/games/src/features/mod.rs`. Update `re_engine.rs` / `unity_bepinex.rs` so neither imports `import_layout`.
2. Replace `Document`, `Preset`, `Launch`, `Plugins`, `Settings`, `Archives`, and `ImportLayoutDocument` in `crates/games/src/titles/catalogue.rs` with `SocketDocument`. When expanding a `SocketDocument` into `Title`, look up `behaviour = lookup_behaviour(&doc.behaviour)`, call `behaviour.capabilities(&socket_meta, &mut |s| interner.intern(s))`, and store `behaviour` on `Title`.
3. Migrate all 144 `crates/games/catalogue/*.json` files mapping old presets to behaviour tags:
   - `bethesda-classic@1` -> `"bethesda_classic"` (preserving `morrowind` `data: "Data Files"`)
   - `bethesda-modern@1` -> `"bethesda_modern"`
   - `openmw@1` -> `"openmw"`
   - `re-engine@1` -> `"re_engine_invalidation"` (8 invalidation titles) or `"re_engine_loose"` (`monster_hunter_rise`, `monster_hunter_wilds`, `pragmata`, `resident_evil_requiem`)
   - `unity-bepinex@1` -> `"bepinex"`
   - `fromsoftware@1` -> `"fromsoftware_me3"` (`elden_ring`, `nightreign`) or `"fromsoftware_loose"` (`darksouls`, `sekiro`)
   - `unreal@1` -> `"ue5"` (preserving `data` project root)
   - `plain-files@1` -> `"plain_files"` (preserving `data` target path)
   - `data-only@1` -> `"data_only"` (preserving `data` root)
   - Remove `"import_layout"`, `"launch"`, `"plugins"`, `"settings"`, `"archives"` keys from all JSONs (`skyrim_se.json` etc. keep `id`, `name`, `behaviour`, `folder`, `exe`, `steam`, `saves`, `markers`, `stores` as needed; Bethesda INI/plugin specs move into `bethesda_classic`/`bethesda_modern` plug tables indexed by `socket.id` / behaviour config).
4. Update `crates/games/catalogue/README.md` to document the new socket schema.
5. Update `crates/games/src/titles/mod.rs` (`bundled_definition_digest` to hash `title.behaviour().tag()` instead of removed `Preset`/override details) and fix `crates/games/tests/{title_capabilities,bethesda_catalogue}.rs` expectations.

- [ ] **Step 4: Run `crates/games` tests**

Run: `cargo test -p marduk-games --locked`
Expected: PASS (all `marduk-games` unit and integration tests pass).

- [ ] **Step 5: Commit**

```bash
git add -A crates/games/
git commit -m "refactor(games): replace preset/import_layout with socket schema and behaviour plugs"
```

---

### Task 3: Unify `definitions.rs` into Socket Schema & Admit User `<app-data>/games/*.json` (`crates/games`, `crates/workspace`, docs)

**Files:**
- Modify: `crates/games/src/definitions.rs:1-692`
- Modify: `crates/games/src/lib.rs`
- Modify: `crates/workspace/src/lib.rs:169-200, 374-415`
- Modify: `crates/workspace/src/selected_definitions.rs:1-541`
- Modify: `crates/workspace/tests/p10_definitions.rs`
- Modify: `crates/workspace/tests/games_catalog.rs`
- Create: `docs/adr/0021-game-behaviour-socket-and-plug.md` (superseding ADR 0020)
- Modify: `docs/contracts/game-capabilities-catalog.md`

**Interfaces:**
- Consumes: `marduk_games::titles::catalogue::parse_socket_document` (extracted helper from Task 2)
- Produces in `marduk_games::definitions`:
  - `load_definition(source: DefinitionSource, bytes: &[u8]) -> Result<LoadedDefinition, DefinitionError>` parsing the exact unified socket schema (`SocketDocument`), rejecting pre-refactor `GameDefinitionDocument` blobs (`schema`/`roles`/`routing`/`blacklist`).
  - `cached_title_from_document(...)` expanding the socket document via `behaviour.capabilities(...)`.
- Produces in `marduk_workspace::Workspace`:
  - `game_catalog_at(&self.app_data)` exposes user `<app-data>/games/*.json` titles; `Workspace::open` loads valid user catalogue titles into `self.definitions` so `self.game(key)` resolves both built-in and user socket titles, and `admits_manual_selection()` defaults to `true` when `stores` omits explicit store-only lockouts.

- [ ] **Step 1: Write the failing tests**

Update `crates/workspace/tests/p10_definitions.rs` and `crates/workspace/tests/games_catalog.rs`:
1. `user_socket_json_in_app_data_binds_behaviour_and_allows_setup_and_import`: write a `<app-data>/games/custom_ue5.json` with `{"id":"custom_ue5","name":"Custom UE5","behaviour":"ue5","folder":"CustomUE5","exe":"CustomUE5.exe","data":"CustomUE5"}`, open `Workspace`, verify `games()` returns it with `source: "user"`, `setup` / `remember_selection_for` accepts it, and `import_preview` routes files via its `"ue5"` plug.
2. `legacy_definition_document_shape_is_refused`: feeding old `{"schema":1,"key":...,"roles":...}` bytes to `load_definition` returns `Err(DefinitionError::InvalidDocument)` (or `WireError` `TargetUnavailable`/`InvalidPath` when loaded from storage).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p marduk-workspace --test p10_definitions --test games_catalog`
Expected: FAIL (`GameDefinitionDocument` rejects `"behaviour"` / user titles are refused from selection).

- [ ] **Step 3: Unify `definitions.rs`, enable user socket titles in `workspace`, write ADR 0021 & update contract**

1. Refactor `crates/games/src/definitions.rs` to wrap the unified `SocketDocument` parser and `LoadedDefinition` digest pin (`Sha256` of validated bytes), removing `GameDefinitionDocument`, `RoleBinding`, `RoutingRule`, `BlacklistRule`.
2. Update `crates/workspace/src/selected_definitions.rs` and `crates/workspace/src/lib.rs` so valid `<app-data>/games/*.json` user socket files register into `self.definitions` (never shadowing built-in IDs) and `selected_import_layout` passes `title` + `data_root` cleanly.
3. Write `docs/adr/0021-game-behaviour-socket-and-plug.md` superseding `ADR 0020` and update `docs/contracts/game-capabilities-catalog.md` to record that user socket rows can select any built-in `behaviour` plug and run installations.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p marduk-workspace --locked --test p10_definitions --test games_catalog --test title_dispatch`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/definitions.rs crates/games/src/lib.rs crates/workspace/src/lib.rs crates/workspace/src/selected_definitions.rs crates/workspace/tests/p10_definitions.rs crates/workspace/tests/games_catalog.rs docs/adr/0021-game-behaviour-socket-and-plug.md docs/contracts/game-capabilities-catalog.md
git commit -m "refactor: unify definitions schema with socket JSON and admit user game plugs"
```

---

### Task 4: Wire `GameBehaviour::plan_import` and `plan_deploy` into `crates/workspace`

**Files:**
- Modify: `crates/games/src/title.rs` (`Title::map_import_layout` delegates to `self.behaviour.plan_import`, preserving post-strip FOMOD & case-folded collision checks)
- Modify: `crates/workspace/src/installations.rs:1570-1603`
- Modify: `crates/workspace/src/deploy.rs:200-350` (add `behaviour.plan_deploy` hook invocation so transforms/file_writes/binary_patches warnings surface in `Preview` and execute cleanly)
- Test: `crates/workspace/tests/behaviour_dispatch.rs`

**Interfaces:**
- Consumes: `Title::behaviour() -> &'static dyn GameBehaviour`
- Produces: `crates/workspace/src/installations.rs::map_import` calls `title.behaviour().plan_import(&title.socket_meta(), entries, data_root)` directly (removing `map_import_layout` intermediate wrapper if unused, or delegating through it consistently).

- [ ] **Step 1: Write the failing tests**

Create `crates/workspace/tests/behaviour_dispatch.rs`:
1. `post_strip_fomod_is_refused_through_behaviour_import`: importing `Wrapper/fomod/ModuleConfig.xml` returns `ImportError::UnsupportedInstaller`.
2. `post_retarget_case_collision_is_refused`: importing `Start.lua` + `start.LUA` under a plug that lowercases/retargets refuses cleanly without staging.
3. `deploy_preview_surfaces_behaviour_warnings_without_mutating_disk`: verifies `deploy_preview` invokes `behaviour.plan_deploy`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p marduk-workspace --test behaviour_dispatch`
Expected: FAIL (new test assertions fail / missing wiring).

- [ ] **Step 3: Wire `plan_import` and `plan_deploy` in `crates/games` & `crates/workspace`**

Update `crates/games/src/title.rs` and `crates/workspace/src/{installations.rs,deploy.rs}` so `map_import` calls `title.behaviour().plan_import(...)` and `deploy_preview` invokes `title.behaviour().plan_deploy(...)`. Ensure post-strip FOMOD checks and case-folded collision checks run on the final mapped targets.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p marduk-workspace --test behaviour_dispatch`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/games/src/title.rs crates/workspace/src/installations.rs crates/workspace/src/deploy.rs crates/workspace/tests/behaviour_dispatch.rs
git commit -m "feat(workspace): wire GameBehaviour plan_import and plan_deploy hooks"
```

---

### Task 5: Unblock `RootRole::GameRoot` in `launch_overlay` (`crates/platform`, `crates/storage`, `crates/workspace`)

**Files:**
- Modify: `crates/platform/src/windows_usvfs.rs:152-160, 1255-1310` (`OverlayRoot` + `overlay_target`)
- Modify: `crates/platform/src/linux_view.rs:102-115, 200-270` (`OverlayRoot` + shadow path target)
- Modify: `crates/storage/src/private_views.rs` (store `root: StoredOverlayRoot` on `LaunchBinding`)
- Modify: `crates/workspace/src/launch.rs:630-675, 895-905`
- Test: `crates/workspace/tests/launch_gameroot_overlay.rs`

**Interfaces:**
- Produces in `marduk_platform::{windows_usvfs, linux_view}`:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum OverlayRoot { Data, GameRoot }`
  - `OverlayFile` gains `pub root: OverlayRoot`
  - `overlay_target(plan: &ViewPlan, overlay: &OverlayFile)` resolves `OverlayRoot::Data` against `data_root` and `OverlayRoot::GameRoot` against `plan.game_root`.

- [ ] **Step 1: Write the failing test**

Create `crates/workspace/tests/launch_gameroot_overlay.rs`:
1. Stage one mod file with `RootRole::Data` (`Data/example.esp` or `natives/x64/test.pak`) and one mod file with `RootRole::GameRoot` (`dinput8.dll`).
2. Call `launch_preview` and `launch_apply` (on Linux shadow view) and assert `dinput8.dll` is linked at `<view_root>/dinput8.dll` (the game root) while the `Data` file is linked under `<data_root>` inside the view.
3. Assert a `RootRole::PluginSettings` target in `resolved.entries` still refuses with `Code::UnsupportedTarget`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p marduk-workspace --test launch_gameroot_overlay`
Expected: FAIL with `Code::UnsupportedTarget` at `crates/workspace/src/launch.rs:651`.

- [ ] **Step 3: Implement `OverlayRoot` across `platform`, `storage`, and `workspace/launch.rs`**

1. Add `OverlayRoot { Data, GameRoot }` to `OverlayFile` in both `crates/platform/src/windows_usvfs.rs` and `crates/platform/src/linux_view.rs`; update `overlay_target` / shadow target join to mount `OverlayRoot::GameRoot` directly under `plan.game_root` / `view_root` and `OverlayRoot::Data` under `data_name`.
2. Persist `OverlayRoot` on `LaunchBinding` in `crates/storage/src/private_views.rs` (with safe default `Data` for existing rows).
3. Update `crates/workspace/src/launch.rs:650` to map `RootRole::Data => OverlayRoot::Data`, `RootRole::GameRoot => OverlayRoot::GameRoot`, and reject only `PluginSettings` / `GameIni`.

- [ ] **Step 4: Run test and full Linux workspace check**

Run: `cargo test -p marduk-workspace --test launch_gameroot_overlay && cargo test -p marduk-games -p marduk-platform -p marduk-workspace --locked`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/platform/src/windows_usvfs.rs crates/platform/src/linux_view.rs crates/storage/src/private_views.rs crates/workspace/src/launch.rs crates/workspace/tests/launch_gameroot_overlay.rs
git commit -m "feat(launch): support RootRole::GameRoot in USVFS and Linux private-view overlays"
```

---

## Self-Review Check (Phase 1)

- Spec coverage: Socket schema (§5.1) -> Tasks 2–3; `GameBehaviour` trait & registry (§5.2) -> Task 1 & 4; `GameRoot` USVFS/private-view (§3, §5.3) -> Task 5; ADR/contract update -> Task 3.
- All Phase 2–5 legacy behaviour ports live in focused follow-up plans (starting immediately with [2026-12-02-re-engine-full-parity.md](2026-12-02-re-engine-full-parity.md)).
- No `TBD`, no invented symbols without an owning task, and all Review Focus items have dedicated tests.
