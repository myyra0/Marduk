# P22 — RE Engine catalogue oracle

Source-derived acceptance evidence, 2026-11-30. `declared` means catalogue metadata; `fixture` means a synthetic oracle, not a native result; `blocked` means the route stays off. The live registry and `games` response contain 30 entries with `not_evaluated` wire availability.

## Bases and fixtures

The [P13 reference table](game-family-re-engine.md#pinned-local-references) pins all 12 concrete handlers and their executable/Steam identities. Both family bases return the game path from `get_mod_data_path`, so the Windows binary and data root are at the install root, not at `natives/` or `Data/`. MO2's [released](https://github.com/ModOrganizer2/modorganizer-basic_games/blob/e88d2d2d1546619cd2e6f17d071cdb50bab99866/games/game_monsterhunterrise.py) and [source](https://github.com/ModOrganizer2/modorganizer-basic_games/blob/f1207d6398fbb4adda281f2bd5c563105391baaf/games/game_monsterhunterrise.py) Rise descriptors are the same blob (`e63ed101c76a76ce2ad7a27f956beef3084a7e10`): `%GAME_PATH%`, `MonsterHunterRise.exe`, `1446780`, no quest mapping. The two pinned Basic Games inventories contain neither the other 11 titles nor alternate rows for them; Dragon's Dogma: Dark Arisen and Monster Hunter: World are different games. The pinned MO2 core and Bethesda game reference have no title implementation for these 12. No code, fixtures or game assets were reused.

Each row declares the retail Steam app as the sole store and the title's regular executable basename as an install-root marker. Manual selection is off: layout alone cannot distinguish every same-name demo, alternate build or non-Steam copy. The marker fixture in `crates/games/tests/re_catalogue.rs` binds the selected root and refuses a sibling title's executable, shared engine files, the expected executable under `Data/`, and a directory named like the executable. Neither a marker nor Steam registration proves the executable bytes, edition or DLC. INI names are install-relative candidates from the [P13 settings sources](game-family-re-engine.md#independent-evidence), not extra markers or a resolved settings target.

| Key | Base evidence | P13 planning lane and distinguishing blocker |
|---|---|---|
| `devil_may_cry_5` | `declared`, `fixture` | Hybrid invalidation planning; retain `natives/x64`, no RE2/3/7 RT remap. PC Vergil DLC is not Special Edition. |
| `dragons_dogma_2` | `declared`, `fixture` | Hybrid planning describes the inherited route, not permission to patch. Live archive edits and build-specific loader/PAK support `blocked`; no FirstNatives fallback. |
| `resident_evil_2` | `declared`, `fixture` | Hybrid with RT/non-RT remap planning; branch/manifest and TEX conversion `blocked`. |
| `resident_evil_3` | `declared`, `fixture` | Same typed split with independent branch/archive review; Resistance and RE2 are not substitutes. Branch/TEX effects `blocked`. |
| `resident_evil_4` | `declared`, `fixture` | Hybrid without RT remap. Chainsaw Demo is not retail; Separate Ways needs its own DLC/build witness. |
| `resident_evil_7` | `declared`, `fixture` | Hybrid with RT/non-RT remap planning. Branch/TEX effects and the Microsoft release/store save binding `blocked`. |
| `resident_evil_village` | `declared`, `fixture` | Hybrid without RT remap; Winters' Expansion is DLC. |
| `street_fighter_6` | `declared`, `fixture` | Hybrid and build-qualified framework-loose planning. Family effects and native qualification `blocked`; no demo substitution or online/protection workaround. |
| `monster_hunter_rise` | `declared`, `fixture` | Framework loose files and standalone Lua planning plus numbered native-patch **input recognition**; no hybrid, free-slot assignment or PAK apply. Dedicated quest routing `blocked` under [G02 — RE structured quests](game-roster.md#feature-gates-before-catalogue-dispatch). |
| `monster_hunter_wilds` | `declared`, `fixture` | Framework loose/Lua and framework-directory PAK input planning. No Rise quest/native slot policy; benchmark/demo and `sub` archive semantics need independent evidence. |
| `pragmata` | `declared`, `fixture` | Framework loose/Lua and framework-directory PAK input planning. Demo and Collection admission `blocked`; no hybrid fallback. |
| `resident_evil_requiem` | `declared`, `fixture` | Framework loose/Lua and framework-directory PAK input planning. Exact loader/build and PAK activation `blocked`; no hybrid fallback. |

## Capability boundaries

- All 12 descriptors declare generic file Deploy and managed Play using their install marker as the in-root executable. This slice consumes already-structured paths as [generic file inputs](../contracts/m2-deployment-and-launch.md); placement does not establish that a game or loader consumes a mod. Settings, plugins, packed reads, saves, tools and installer routes stay off. A REFramework plugin is a package member, not a game-facing plugin list.
- Next RE adapter work: selected package roots and family routing (including root `.pak` to `pak_mods`), natives invalidation/hash patching and TEX conversion, loader provisioning, REFramework/Fluffy modes, and family user roots. [P13](game-family-re-engine.md#frozen-decisions) owns the build, DLC, loader, archive-drift and recovery gates for those routes. Rise/Sunbreak's separate [G02 quest route](game-roster.md#feature-gates-before-catalogue-dispatch) remains off; Sunbreak `1880360` is DLC, not a selectable base.
- No native Windows, real Steam/Proton, loader, game/build, or package-byte evidence for this slice. Native qualification remains with P29.

## Structured file slice witness

`crates/workspace/tests/re_engine_adapter.rs` uses a synthetic retail RE4 Steam install on Linux. It scans and binds the root, imports exact `natives`, `pak_mods` and `reframework` paths, deploys through the physical journal, reopens the catalog and restores the displaced original and absent files. The official PAK is unchanged. A fake Steam Linux Runtime records the managed Play command's exact argv; no original executable, loader or actual Proton process runs. The demo app ID with the same executable basename, a different title's executable, a missing registered executable and a mod path in the deployment marker namespace are checked refusals. The same-root Play fixture also checks private overlay and capture with no settings roles. No outside code or assets were adapted.

At `5d21faf`, the descriptor and three new workspace assertions failed on the inert Deploy and Play capabilities; the Steam decoys already refused. Enabling the descriptors exposed the private-view settings and child-root assumptions and a successful preview for a path below the deployment marker.

On Linux tmpfs, the five adapter witnesses passed, along with the three `games_catalog` and 16 `title_dispatch` tests. The games crate passed 315 tests; the full workspace run passed 1420 (91 ignored). TypeScript, 369 frontend tests and Rust formatting passed. Windows cross-check was blocked by missing MSVC `lib.exe` for SQLite and LZ4; Windows-native verification was not run.

## Original catalogue freeze verification

Linux, based on `2b8a4b8`: with the registry unchanged, the games and workspace suites compiled and reported five expected assertion failures (two RE tests, registry order, wire key order and wire fixture equality). `--no-fail-fast` confirmed 312 other games checks and all 16 title-dispatch checks passed. The schema loader accepts the draft. In a disposable source copy with only the JSON registered, the RE descriptor and marker fixtures, registry golden, Bethesda tests and `games` wire golden passed. TypeScript, 369 frontend tests and the Rust format check passed with the frozen goldens.
