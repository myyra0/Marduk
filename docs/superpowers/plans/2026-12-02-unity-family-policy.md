# Import policy seam, RE autorun and Unity plugins implementation plan

> **For agentic workers:** Use `subagent-driven-development` after owner approval. Freeze the acceptance tests before product changes; steps use checkboxes.

**Status:** Tasks 1–4 landed (`b01e81d`/`12e1271`, `1a2e593`, `782cdd3`, `b1425e0`/`cab5e30`/`292c07b`/`5cd27aa`). Unity oracle frozen at `cfee89a`, corrected at `109129a`; implementation `1f0c916`. Do not replay landed tasks.

**Goal:** Keep the catalogue's validated import-policy seam, then prove the registered Unity plugin-subtree transform on two real titles.

**Architecture:** A bundled title's `import_layout` object carries either a data rule or a named transform. The data rule's values are interned from JSON; the named transform is one registered function with its preset, Data root and label. `Title::map_import_layout` retains the generic mapping and delegates indexed retargeting; one validator checks the changed output tree. Workspace, Import Apply, deploy and Restore have no family knowledge.

**Tech stack:** Rust workspace, bundled JSON, existing TypeScript wire decoder; synthetic classic ZIP, Linux tmpfs and Windows NTFS staging.

**Spec:** [Family import policy program](2026-12-01-family-policy-program.md), [verified RE sources](2026-12-01-family-policy-program.md#re-opt-in-evidence), [ADR 0019](../../adr/0019-reframework-lua-import-policy.md) (baseline; supersede the import decision in Task 5), [M2 local archive contract](../../contracts/m2-local-archives.md), [P15](../../research/game-family-unity-bepinex.md) and [P24](../../research/p24-unity-catalogue.md).

## Global constraints

- Keep the program invariants, title-dispatch guard, wire goldens and generated parsers unchanged. No workspace production, CLI, deployment, persistence, new dependencies or import API change. The landed RE expectations stay frozen; add only the Unity witnesses below.
- Work in an authorized execution checkout. Each completed oracle or implementation subagent task gets its own commit; no push, amend or switch. The Unity oracle commit precedes implementation dispatch. Use exact project `#high` bindings; independent per-task and Sol final review follow the project cycle/escalation caps.
- `family_layout` is already in the desktop decoder. No new wire token is expected. Windows NTFS staging is separate from Windows CI and deployment; do not claim runtime readiness or availability.

## Landed interface

- `import_layout` is a strict bundled object. Omission is generic. User declarations, unknown fields or labels, nulls, arrays and mixed forms refuse at catalogue load.
- Data rule: `{"rule":"root_suffix","suffix":".cfg","directory":"config","lowercase":false,"label":"family_layout"}`. All twelve RE rows carry `{suffix:".lua", directory:"reframework/autorun", lowercase:true, label:"reframework_lua"}`. `reframework_lua` is reserved for exactly those values and effective Data root `install`.
- Named transform: `{"transform":"bepinex_plugins"}`. The registration in `crates/games/src/features/import_layout.rs` supplies `Preset::UnityBepInEx`, required Data root `install`, label `family_layout`, and `unity_bepinex::route_explicit_plugins`. There is no `Transform` enum and no `PLUGIN_IMPORT` label.
- `Title` stores `Option<ImportLayout>`. `ImportLayout::apply` runs only on generic `LayoutMapping::None`; a named transform returns source indexes and destinations, and the shared mapper rejects repeated, absent or colliding targets before setting the label.
- Unity's route acts only when at least one original path has a nonempty subtree under a first component ASCII-equal to `plugins`, and **every** entry is in that form, an explicit `BepInEx/plugins/<nonempty subtree>` (ASCII-insensitive prefix), or recognized top-level metadata. It reuses `classify_one(None, ...)` for loose plugin targets. Explicit paths, including their authored spelling, and metadata stay unchanged. Other archives keep the complete generic result, including a loose plugin tree mixed with core, bootstrap, config, bare DLLs, unrelated paths or outer wrappers. This is an explicit layout normalization, not the full P15 install planner or a new refusal on the unrelated generic lane.

## Frozen acceptance matrix / review focus

| Witness | Required result |
|---|---|
| `declared_lua_policy_changes_prepared_targets` | After Task 2: original four scan, review and publish `start.LUA` → `reframework/autorun/start.lua` with `reframework_lua`. **Dungeon Siege** (`dungeonsiege1`, `39190`, `DungeonSiege.exe`) stays `none` / `start.LUA`; same archive, install-root file lane, no RE policy. After Task 3: all **12 routed + 1 generic**. Scan each using its exact Steam identity/marker below; verify unchanged payload bytes and no install/profile mutation before Apply. RE4 becomes positive, not a control. |
| `lua_routing_does_not_infer_a_package_root` | Keep all existing decoys and FOMOD refusal. Add `Download/Start.LUA` and explicit `reframework/autorun/Start.LUA` unchanged (`none`), and `Data/Start.LUA` → `Start.LUA` (`data`). Canonicalization applies only to routed entries. |
| `archive_lua_case_aliases_refuse_before_mapping` | On Rise and Dungeon Siege, same ZIP with `start.LUA = b"first\n"` and `start.lua = b"second\n"` refuses `ConflictingNames` during admission. No `Prepared`, profile/revision/published payload/installation change. The mapper does not get a chance to pick a winner. |
| `lua_mapping_conflicts_refuse_before_publication` | Keep the five existing pairs and add original `start.LUA` plus `reframework/autorun/start.lua`. Dungeon Siege prepares/discards each exact ZIP; Rise refuses `InvalidPath` after mapping, with prior payload and install intact. `lua_routing_refuses_conflicting_claims` also pins the synthetic exact mapped alias. Do not loosen the shared portable checks or change the archive diagnostic. |
| Existing `mapped_lua_reinstall_binds_exact_source` / `routed_lua_deploys_as_a_profile_winner_and_restores` | Keep bytes, winners, Restore and exact-source drift assertions; only the routed target changes to `reframework/autorun/start.lua`. Use that path for the explicit lower-priority file and stock fixture before deploy. Assert spelling from reviewed paths, not case-only `exists()` comparisons on NTFS. |
| `import_layout_resolves_re_from_bundled_json` / `named_transform_resolves_from_bundled_json` | Synthetic bundled documents with fresh IDs/markers, no per-ID setup: `daffy_re`/`ReFixture.exe` maps `Start.LuA` → `reframework/autorun/Start.lua`; `daffy_unity`/`UnityFixture.exe` with `{"transform":"bepinex_plugins"}` maps `Plugins/Fixture/Example.dll` → `BepInEx/plugins/Fixture/Example.dll` with `family_layout`. Same-preset omission and unrelated preset omission stay generic. `import_layout_refuses_bad_declarations` covers unknown fields, unknown/case-changed transforms, malformed data rules and a known object in a non-shadowing user document. User metadata without `import_layout` still loads. |
| `bundled_unity_rows_carry_the_registered_transform` | For exactly `riskofrain2` and `Lethal_Company`, the bundled document has `import_layout == {"transform":"bepinex_plugins"}` and routes `Plugins/Fixture/Example.dll` to `BepInEx/plugins/Fixture/Example.dll` with label `family_layout`. PEAK and Dungeon Siege omit the field. |
| `bundled_re_engine_definition_pins_stay_stable` | Keep the existing twelve hash expectations. Routing changes the destination spelling, not the expanded title definition hash. |
| `bundled_unity_definition_pins_stay_stable` | Baseline digests observed from `bundled_definition_digest`: `riskofrain2` `2da48d7263f24e889583742ac0c912032f2c2be177795f7de966c059ba7447ce`, `Lethal_Company` `9113af6dffcc5f47953ab6d8faa6399d0d01146106517a91950cddfd4c0a676e`. Pin exactly before either row opts in. |
| `declared_plugin_route_changes_targets_and_preserves_bytes` | Use ZIP with `Plugins/Fixture/Example.DLL = b"plugin\n"`, `Plugins/Fixture/config/keep.txt = b"companion\n"`, `README.md = b"readme\n"`. Scan `riskofrain2` (`632360`, `Risk of Rain 2.exe`) and `Lethal_Company` (`1966720`, `Lethal Company.exe`): `family_layout`, paths `BepInEx/plugins/Fixture/Example.DLL`, `BepInEx/plugins/Fixture/config/keep.txt`, `README.md`. Use the same ZIP for `peak` (same preset) and `dungeonsiege1` (plain-files); `none` and authored paths. Preview does not add a profile member or write game files. Apply to the two routed titles pairs each path with its own bytes in the library, not the install. |
| `plugin_route_does_not_reinterpret_other_packages` | Separate ZIPs: structured `BepInEx/core/BepInEx.dll` + `BepInEx/plugins/Fixture.dll`; `BepInExPack/plugins/Fixture.dll`; `Fixture.dll`; `winhttp.dll` + `plugins/Fixture.dll`; `config/fixture.cfg` + `plugins/Fixture.dll`; `Data/plugins/Fixture.dll`; `Download/plugins/Fixture.dll`; and `plugins/Fixture.dll` + unrelated `notes.txt`. Preserve generic results; only `Data/` strips with label `data`. `plugins/Fixture.dll` plus `fomod/ModuleConfig.xml` refuses `UnsupportedInstaller`; `00 Base/textures/base.dds` plus `01 Optional/textures/bonus.dds` also refuses `UnsupportedInstaller` as BAIN. `Data/plugins/Fixture.dll` plus `plugins/Other.dll` refuses `InvalidPath` from generic mixed-Data detection. |
| `mapped_plugin_claims_refuse_before_publication` | ZIP pairs: loose `plugins/Fixture/Example.DLL` plus, separately, `BepInEx/plugins/Fixture/EXAMPLE.dll`, `BepInEx/plugins/Fixture/EXAMPLE.dll/note.txt`, `BepInEx/plugins/fixture/Other.dll`, or `bepinex/plugins/Fixture/Other.dll`. All pairs pass source admission. Each refuses mapped `InvalidPath`; no `Prepared`, profile/revision/payload/install change, or marker. A subsequent positive route works. |
| `routed_plugin_reinstall_keeps_exact_source_binding` | Routed ZIP published once; reinstall exact bytes yields same reviewed targets and a new mod revision with same member, position and enabled state. Reinstall different same-name/length DLL bytes → `StageChanged`; current member, digest-bound revision, bytes and original archive remain. |
| `routed_plugin_deploys_and_restores` | Linux only, Risk of Rain 2. Preseed authored destination `BepInEx/plugins/Fixture/Example.DLL = b"stock\n"`, original core and exe. Import a low-priority explicit plugin at that destination, then a winning loose `plugins/Fixture/Example.DLL = b"winner\n"` with `plugins/Fixture/Extra.dll = b"extra\n"`. Preview `linux_hardlink`/`assets_only`: two Data targets only; exact winner, backup flag true for Example, false for Extra. Apply exact bytes, reopen, Restore puts back stock, removes Extra, clears active generation/marker and leaves exe/core untouched; no game-root `plugins` or native launch. |
| `parsePrepared` | `reframework_lua` already accepted with `reframework/autorun/start.lua`; `family_layout` already accepted with `BepInEx/plugins/Fixture/Example.dll`. Assert both routed Data targets and an unknown-token refusal. Keep goldens unchanged. |

RE expansion fixtures. Baseline hashes observed through `bundled_definition_digest` at `67dae4f`:

| Key | Steam AppID / marker | Definition digest |
|---|---|---|
| `devil_may_cry_5` | `601150` / `DevilMayCry5.exe` | `0a5060dd52a82f792a34b82fbea0f4b7f86cf719569036db7635b596f21ec6f9` |
| `dragons_dogma_2` | `2054970` / `DD2.exe` | `3e4a9cf66f0c5a8921b0e853afa4cca36c5bcb30e68061fef03eb0a284c3b8eb` |
| `resident_evil_2` | `883710` / `re2.exe` | `2b443a88014c6a3779755703e6b956a367256742dd415da8da942bfb0f9f1a3c` |
| `resident_evil_3` | `952060` / `re3.exe` | `f38e0e2f67809736b8f995427e209c4538c2ce4738aa1695561642fe961dd56a` |
| `resident_evil_4` | `2050650` / `re4.exe` | `2048c2b802f154e26319e843c6dce13c85ec2c646ebd96c878676d8742a0d031` |
| `resident_evil_7` | `418370` / `re7.exe` | `5356e83961b0fabafabe54cad5cb7ed125cf7e6902e6fd05d4447f67a5cc4bcc` |
| `resident_evil_village` | `1196590` / `re8.exe` | `af9098f2acd3db0ab72aca29525d8e089ffac994fef3cd4281dfb10b6d1535fb` |
| `street_fighter_6` | `1364780` / `StreetFighter6.exe` | `d7b0dc5841b48703b84407acab79801c7b3e6ace4f9902f23ed5fc3f17a9023d` |

## Execution tasks

### Task 1: Replace the seam without changing behavior — DeepSeek; Sol review

**Files:** `crates/core/src/targets.rs`, `crates/archive/src/names.rs`, `crates/games/src/features/{mod,re_engine}.rs`, new `crates/games/src/features/import_layout.rs`, `crates/games/src/{title,definitions}.rs`, `crates/games/src/titles/{mod,catalogue}.rs`. Do not edit the catalogue files or existing acceptance tests.

- [ ] Run the existing RE suite explicitly (Task 5 command, omit Unity) and `cargo test --locked -p marduk-games`. Keep the baseline five Linux native cases green.
- [ ] Move the portable claim trie as specified; run `cargo test --locked -p marduk-core -p marduk-archive` before changing planner code. Implement the static RE data-rule registration with suffix preservation, and bind it from the existing validated boolean without a `Title` family match. Share it with the RE classifier and remove the duplicate RE import mapping/collision code. No parser syntax or wire changes in this task.
- [ ] Re-run the baseline checks, including RE pins, aliases and explicit native tests. Commit assigned files; review verifies the same paths, labels, bytes and refusals, including uppercase destinations at this checkpoint.

### Task 2: Migrate four RE rows and canonicalize their suffix — Sol oracle, DeepSeek implementation; independent Sol review

**Oracle files:** `crates/games/src/titles/catalogue_tests.rs`, `crates/games/tests/re_engine_family.rs`, `crates/workspace/tests/family_policy_wiring.rs`, `app/src/transport/wire.test.ts`. **Implementation files:** `crates/games/src/features/{import_layout,re_engine}.rs`, `crates/games/src/titles/catalogue.rs`, and `crates/games/catalogue/{README.md,monster_hunter_rise.json,monster_hunter_wilds.json,pragmata.json,resident_evil_requiem.json}`.

- [ ] Sol freezes the RE syntax, case and collision amendments: remove RE4 from the generic loop, use Dungeon Siege also for every mapped-collision bypass control, set `AUTORUN` to the lowercase target, add the source-alias refusal on both titles and the exact post-map alias. Keep all old behavior assertions except the explicitly changed paths/encoding. Test `Start.LuA` in the classifier and synthetic descriptor to pin stem preservation. Before implementation run `cargo test --locked -p marduk-games --lib` and `cargo test --locked -p marduk-games --test re_engine_family`, the explicit RE suite from Task 5, and `npm --prefix app test -- src/transport/wire.test.ts`. Observe descriptor/target reds, case-alias admission green and pins unchanged; commit oracle alone. Keep the new alias case explicitly ignored with the same volume message as the other portable cases.
- [ ] Switch the four existing rows to the `root_suffix` object (`suffix: ".lua"`, `directory: "reframework/autorun"`, `lowercase: true`, `label: "reframework_lua"`) and remove the old boolean binding. Change the RE data constant to write `.lua`, not the stem. Amend the catalogue README. No changes to the digest implementation, final portable claims, `Prepared` shape, generic defaults or already recorded targets.
- [ ] Re-run the oracle commands and archive regression tests; all green. Commit assigned files. Review before any new RE row is opted in.

### Task 3: Opt in the remaining eight RE titles by JSON only — Sol oracle, DeepSeek implementation; independent review

**Oracle files:** `crates/workspace/tests/family_policy_wiring.rs`, `crates/games/src/titles/catalogue_tests.rs`. **Implementation files:** `crates/games/catalogue/{devil_may_cry_5,dragons_dogma_2,resident_evil_2,resident_evil_3,resident_evil_4,resident_evil_7,resident_evil_village,street_fighter_6}.json`.

- [ ] Sol adds the eight exact positive targets and baseline pins from the matrix, leaving Dungeon Siege the only generic control. Freeze the 13-row native witness and update its six-layout comment. Confirm the eight still preview as generic before opt-in, all 12 pin assertions already pass, and no fixture fails during selection.
- [ ] Add the same `root_suffix` object with `label: "reframework_lua"` to those eight documents and nothing else. No Rust production or metadata/capability changes; DD2/SF6 residuals are not exceptions to the Data-root rule.
- [ ] Re-run `cargo test --locked -p marduk-games --lib bundled_re_engine_definition_pins_stay_stable`, `cargo test --locked -p marduk-games --test re_catalogue`, and the explicit RE suite from Task 5. Require twelve routed layouts and one generic. Commit the eight catalogue files in a separate data-only diff.

### Task 4: Freeze and implement the Unity route — Sol oracle, DeepSeek implementation; independent review

**Oracle files:** `crates/games/src/titles/catalogue_tests.rs`, `app/src/transport/wire.test.ts`, new `crates/workspace/tests/unity_family_policy.rs`. Reuse `family_policy_wiring.rs`'s native setup pattern and `ClassicZip` (`crates/archive/tests/fixtures/mod.rs`); do not edit the existing RE tests or shared fixtures.

**Implementation files:** `crates/games/catalogue/{riskofrain2,Lethal_Company}.json` only. Registration and the decoder label already exist.

- [ ] **Oracle:** freeze the two bundled rows' object, positive targets and pins; PEAK and Dungeon Siege controls; five native witnesses; portable ignored cases; collision/refusal cases; codec row. Run `cargo test --locked -p marduk-games --lib`, `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test unity_family_policy -- --ignored --test-threads=1`, and `npm --prefix app test -- src/transport/wire.test.ts`. Expect the Unity rows to select and stage but review the generic layout (`none`), not fixture/selection/installer failures; the codec row is green because `family_layout` already exists. Commit the oracle alone with `test: freeze the Unity plugin route`.
- [ ] **Implementation:** add `"import_layout": {"transform":"bepinex_plugins"}` to exactly the two bundled rows. No Rust, decoder or schema change. Re-run the oracle commands; all green, including both Unity pins and all twelve RE pins.
- [ ] Run `cargo test --locked -p marduk-games`, both explicit suites from Task 5, `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test unity_adapter --test title_dispatch --test m2_install --test p10_definitions --test wire_fixtures`, and the desktop parser command. Commit the two catalogue rows alone.

### Task 5: Record evidence and review — orchestration, independent Sol final review

**Files:** New `docs/adr/0020-catalogue-import-layout.md` (check next unused number) and `docs/research/catalogue-import-layout-results.md`; no edits to the previous plan or ADR. Record broader program backlog entries at issue integration.

- [ ] On Linux run `cargo fmt --all -- --check`, `cargo build --workspace --locked`, `TMPDIR=/dev/shm cargo test --workspace --locked`, both explicit suites, `npm --prefix app test` and `npm --prefix app run build`. Explicit suites: `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test family_policy_wiring --test unity_family_policy -- --ignored --test-threads=1`. Confirm **6 RE + 5 Unity** named outcomes, not default ignored counts.
- [ ] Sync the exact product commit to `win10-ltsc` via the documented VM procedure. Run `cargo test --locked -p marduk-games`, the frozen `title_dispatch` and the two explicit suites with `TEMP`/`TMP` on verified NTFS. Record names and `test result:` lines; expect **5 RE + 4 Unity** native cases. Report hosted CI `not run` without a push. No Windows physical mode.
- [ ] ADR: supersede ADR 0019's suffix and roster decisions; record the object-form migration, the data-rule values and named-transform registry, unchanged pins, and the cost that a new Preview/Reinstall may yield a different path while stored targets are unchanged. ADR and results both record DD2's `%APPDATA%/REFramework/<exe-stem>` fallback (including that no user root is written) and SF6's online Lua disablement. Link the verified upstream sources, distinguish source evidence from real loader/game tests (not run), and report exact test commits, outcomes and limits. Final Sol review checks diagnostic equivalence, both collision gates, unchanged pins/paths, JSON-only expansion, registry-only family dispatch, and Windows evidence. Commit assigned evidence; hand back task SHAs, parents and gaps.

## Acceptance and residual

Require all frozen tests to pass at the exact reported configurations. Task 3 proves title expansion is JSON only; Task 4 proves a new registration leaves dispatch and catalogue schema untouched. None of these tests executes a loader or game. A case-correct RE placement is not proof of execution; DD2 fallback and SF6 online limitations stand. Unity supports explicit plugin subtrees only; protected/unknown files the old generic route accepted are not newly rerouted. BepInEx readiness, standalone DLL recognition, mixed packages, config seeding and game availability remain unverified. Restore is file-level; no retrofit of published mods.
