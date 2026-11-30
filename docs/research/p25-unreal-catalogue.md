# P25 — Unreal catalogue oracle

2026-11-30, Linux, parent `f2ddf9a`. The 37 draft v2 documents stand outside the compiled catalogue in `crates/games/tests/fixtures/p25/`. Registering them is not part of this freeze. The wire fixture has 87 rows; every row remains `not_evaluated`.

## Source and scope

Read all 52 [pinned definitions](first-run-catalog.md#52-data-only-game-definitions). The 31 P25 definitions supply the executable spelling, data path and Steam ID. The six other rows use the three compiled identities in [P16](game-family-unreal.md#pinned-legacy-sources) and `game_gta-3-de.py`, `game_gta-san-andreas-de.py` and `game_gta-vice-city-de.py` from [MO2's released dependency pin](https://github.com/ModOrganizer2/modorganizer-basic_games/tree/e88d2d2d1546619cd2e6f17d071cdb50bab99866/games). The three GTA roster tokens replace `/` with `_` in Marduk keys, not aliases. Voices has no Steam ID; its manual folder is a hint. Outer Steam folder hints are `config.installdir` from [Steam app info](https://api.steamcmd.net/v1/info/1378990) by AppID, not the nested project's name. The three GTA hints use the same metadata without admitting the candidate Steam IDs. No external implementation, binaries or assets were reused.

`unreal@1` means generic file placement under the declared data root. A project-relative structured package with `Binaries/…` and `Content/…` preserves those paths under the project; a row with `data: install` expects outer-install-relative paths. An already scoped Pak destination uses the generic file lane, not Pak detection or rerouting. The data root must already exist. `in_root` is declared only for Crash Bandicoot 4, Kingdom Hearts III and The Blood of Dawnwalker (nested executables named in Steam launch metadata), plus the three GTA editions' direct MO2 executables on manual targets. The other shipping markers bind layout, not a launch route; Steam launch metadata points to a wrapper, a different path, or requires separate store/build evidence.

## Blocked or limited

| Title or group | Limit |
|---|---|
| Marvel Rivals; Halo: Campaign Evolved | Identity only. No Deploy or Play; publisher-permitted, revision-scoped routes and Halo's offline package consumer are not established. See [G07](game-roster.md#feature-gates-before-catalogue-dispatch). |
| Voices of the Void | Identity only. The `WindowsNoEditor/VotV` tree is not evidence for direct UE4SS or the separate Shimloader launch, projected roots and `mods.yml`. |
| Oblivion Remastered | Identity only for the legacy executable layout, not an `Altar` or WinGDK alias. The Bethesda data and plugin-order lane, OBSE64 handoff, movies and scoped Restore remain unwitnessed; don't infer from Skyrim presets. |
| Ready or Not | Retains the declared outer marker and direct `ReadyOrNot/Content/Paks` path. No Deploy or Play until UE4 and UE5 builds are distinguished. |
| FFVII Remake Intergrade; FFVII Rebirth | Distinct executables in `End`; generic structured files only. No Play, FFVIIHook, Pak order or rename, IoStore routing, Reunion `.uplugin` activation or Blueprint gating ([G08/G09](game-roster.md#feature-gates-before-catalogue-dispatch)). |
| GTA III, San Andreas, Vice City Definitive Edition | Manual, exact edition exe and pre-existing `Gameface/Content/Paks/~mods`. No directory creation, checked profile INIs, DX12 option or Steam admission ([G17](game-roster.md#feature-gates-before-catalogue-dispatch)). |
| Hogwarts Legacy, Palworld, The First Berserker: Khazan | Generic structured files only. No Play or loader path, authored Blueprint/plugin activation, PalSchema/SwapJSON routing, dedicated server or Simple Loader readiness. |
| Other file rows | No package classification, automatic placement, load ordering, loader bootstrapping, `mods.txt` changes, or Blueprint/LogicMods effects. Treat StarRupture's `mods`, The Last Caretaker's direct `Content/Paks` and Stellar Blade's audio route as distinct evidence, not generic `~mods` defaults. |

No saves, settings, plugin lists, archive inspection, tools or installers are enabled. LocalAppData and Saved Games differ from Documents; FFVII account paths and WGS volumes are not generic save roots. A `WinGDK` or `WinGRTS` config declaration does not admit a different store. Marker checks do not establish executable bytes or revision, mounted package behavior, or runtime compatibility. No native game, Windows/NTFS, Linux player or actual Steam/Proton route was run; installed qualification remains with P29.

## Synthetic witnesses

`crates/games/tests/unreal_catalogue.rs` compares the 37 literals with the real documents, registered capabilities and admitted layouts. A misplaced executable, sibling executable, loader file or directory at the expected executable path cannot substitute for a regular executable marker.

`crates/workspace/tests/unreal_adapter.rs` uses a synthetic Crash Bandicoot 4 Steam installation and opaque project-relative archive files. It checks the planned targets, published bytes, active generation after reopen, and Restore of displaced bytes and removal of added files. Play after Restore stages the enabled files in a private view and passes exactly the nested shipping path to an argv-recording runtime stand-in; the loader file is inert. A wrong AppID and lookalike paths refuse.

## Freeze verification

After cleaning the games and workspace packages, Rust built the skeleton. The games suite has 318 passing tests and four intended reds: the v2 file count, registry order, P25 document/descriptor comparison and exact-layout witnesses. The targeted workspace suite plus the P22–P24 adapters has 33 passes and four intended reds: the built-in count, wire golden and two adapter scans for the unregistered title. TypeScript, 374 frontend tests and Rust formatting passed.

In a disposable copy of the source, placing the 37 drafts in the bundled catalogue made all 34 targeted tests and the standalone wire fixture check pass without production code changes.
