# P20 — Bethesda/Gamebryo catalogue oracle

This is a source-derived acceptance matrix, not a list of supported installs. `declared` records metadata only; `fixture` adds a synthetic positive root and lookalike refusal in `crates/games/tests/bethesda_catalogue.rs`; `blocked` names an unproved identity or a route outside P11. A `fixture` row is an oracle, not a passing result: the missing descriptors are inert and the two new tests are intentionally red. A marker file stands for a basename in a checked root, not a valid binary, entitlement or engine load. The live registry is unchanged.

References: the [roster pins](game-roster.md#scope-and-census) and [P11 family analysis](game-family-bethesda.md). For the table, legacy handler paths are under `src/Games/Bethesda/` unless stated; native source paths are under MO2 `modorganizer-game_bethesda/src/games/`. MO2 `basic_games/games/` has no P20 registration at the roster pin; `game_oblivion_remaster.py` supplies the classic Oblivion decoy. The references informed the expected values; no source code, binaries or game assets were copied.

| Canonical key | Evidence for base descriptor | Source and title-specific gap |
|---|---|---|
| `morrowind` | `declared`, `fixture`; game-facing mod list `blocked` | Legacy `src/Games/Morrowind/morrowind.py`; MO2 `morrowind/{gamemorrowind,morrowindgameplugins}.cpp`: install-relative `Morrowind.ini` and `Saves`, `Data Files`, `[Game Files]` rather than `plugins.txt`. **TES3 activation**: journal game-file INI activation and timestamp order together; MGE XE/MCP are separate reviewed tool routes. A stock root with `Morrowind.exe` can also supply OpenMW assets; G01 owns same-root refusal, not the marker fixture. |
| `oblivion` | `declared`, `fixture` | Legacy `oblivion.py`, MO2 `oblivion/gameoblivion.cpp`: classic executable/master, active-only text and timestamp order, My Games INIs. Basic-games remaster uses a different executable and nested Data. OBSE launch and classic invalidation/backdating need their scoped G22 proof. |
| `nehrim` | `declared`, `fixture`; launcher/switcher `blocked` | No legacy handler; MO2 `nehrim/gamenehrim.cpp`: requires conversion master and its own launcher, Oblivion binary/INI format. **Nehrim launch/restore**: prove the selected conversion and Oblivion roots, launch, any directory swap, and rollback. `22330` alone is the parent game, not Nehrim discovery. |
| `skyrim` | `declared`, `fixture` | Legacy `skyrim.py`, MO2 `skyrim/gameskyrim.cpp`: `TESV.exe`, active-only text in text order; neither SE nor VR loads this lane. SKSE classic needs a versioned loader packet. |
| `enderal` | `declared`, `fixture`; extender launch/swap `blocked` | Legacy `enderal.py`, MO2 `enderal/gameenderal.cpp`: shared Enderal master and launcher, classic marker `skse_loader.exe` versus SE's 64-bit loader, classic INIs and unstarred text. **Enderal classic launch**: reviewed versioned SKSE plus owned launcher swap/restore, if required. A loader basename is not permission to run it. |
| `enderalse` | `declared`, `fixture`; extender and settings compatibility `blocked` | Legacy `enderal_se.py`, MO2 `enderalse/gameenderalse.cpp`: `skse64_loader.exe`, starred text. The oracle names the MO2 conversion INIs (`Enderal.ini`, `EnderalPrefs.ini`); the legacy profile accepts both Enderal and Skyrim INI aliases and its invalidation path names Skyrim INIs. **Enderal SE route**: verify consumed INIs per build/store and select only a matching exact-version extender; no Skyrim SE tool fallback. |
| `skyrim_se` | `declared`, `fixture` | Existing descriptor unchanged; legacy `skyrim_se.py`, MO2 `skyrimse/gameskyrimse.cpp`. Current launcher-or-binary layout fixture is not edition/content proof. |
| `skyrimvr` | `declared`, `fixture`; VR extender/light-plugin route `blocked` | Legacy `skyrim_vr.py`, MO2 `skyrimvr/{gameskyrimvr,skyrimvrgameplugins}.cpp`: VR executable/master and `SkyrimVR.ini`, not the legacy archive-invalidation property that names `Skyrim.ini`. **Skyrim VR loader**: matching SKSEVR build and independent light-plugin capability evidence; no SE eligibility fallback. |
| `fallout3` | `declared`, `fixture`; regular manual identity `blocked` | Legacy `fallout_3.py`, MO2 `fallout3/gamefallout3.cpp`: regular Steam `22300` plus normal executable/launcher, not low-violence `Fallout3ng.exe`. **Fallout 3 edition admission**: a proven store/edition witness where both editions can have the five DLC; no regular-manual fallback and no DLC-absence test. |
| `fallout3goty` | `declared`, `fixture`; non-Steam edition proof `blocked` | Legacy `fallout_3_goty.py` and inherited settings; MO2 `fallout3/gamefallout3.cpp` supplies GOTY `22370`, all five DLC masters and store launcher names. Partial DLC is the lookalike. Matching all five does not itself prove a manual store edition; the edition admission packet above must resolve that ambiguity. FOSE/downgrade needs a separate checked tool route for the chosen edition. |
| `falloutnv` | `declared`, `fixture`; patched launch `blocked` | Legacy `fallout_nv.py`, MO2 `falloutnv/gamefalloutnv.cpp`: `22380`/`22490`, `FalloutNV.exe`, active text plus timestamps. **NV runtime tools**: exact store/build xNVSE and 4 GB patch intent/undo. An NV base is not proof of TTW or New California. |
| `falloutnc` | `declared`, `fixture`; GOG ownership and installer `blocked` | Legacy `fallout_nv.py::Fallout_NC` and `src/Utils/bethesda/new_california.py`; no MO2 registration. `NewCalifornia.esm` distinguishes direction of admission from TTW. **New California capture**: check GOG NV ownership and the versioned installer, capture profile/install/INI outputs, restore originals. |
| `ttw` | `declared`, `fixture`; dual-source installer `blocked` | MO2 `ttw/gamefalloutttw.cpp`; legacy `src/Utils/bethesda/ttw.py` is a tool, not a TTW registration. Require conversion and Fallout 3 masters in the selected NV Data, not a source FO3 install elsewhere. **TTW capture**: bind language/build-checked FO3 and NV source roots, version and scope installer outputs, prove rollback. Neither NV Steam ID is conversion discovery. |
| `fallout4` | `declared`, `fixture`; next-gen tool/format choice `blocked` | Legacy `fallout_4.py`, MO2 `fallout4/gamefallout4.cpp`: non-VR executable, BA2 only, FO4 settings; P11 normal starred text/INI override distinction. **FO4 runtime/BA2**: exact build-matched F4SE and archive reader/restore witnesses (G22). |
| `fallout4vr` | `declared`, `fixture`; VR tool/format choice `blocked` | Legacy `fallout_4vr.py`, MO2 `fallout4vr/gamefallout4vr.cpp`: VR executable/master, own My Games folder with FO4-named settings; BA2 only. **FO4VR runtime/BA2**: independent F4SEVR and owned prefix/archive tests, not flat FO4 fallback. |
| `fallout76` | `declared`, `fixture`; Deploy and Play `blocked` | Legacy `fallout_76.py`, MO2 `fallout76/gamefallout76.cpp`: `SeventySix.esm` is a stock marker, not a user-plugin route. BA2 only; no local saves. **Fallout 76 permitted archive route**: confirm a permitted mode, journal owned `Fallout76Custom.ini` archive-list changes and restore unrelated entries; no generic loose Deploy, Play or injector fallback. |
| `starfield` | `declared`, `fixture`; routed deployment/edits `blocked` | Legacy `starfield.py`, MO2 `starfield/{gamestarfield,starfieldgameplugins}.cpp`: install `Data/Starfield.esm`, BA2 only, `.sfs` save root. Fixture refuses a Documents-only data lookalike. **Starfield routed Data**: match build, Documents versus install Data roles and CCC precedence; resolve `sTestFile*`, Starfield plugin grades and checked exact Restore before enabling special effects. |

## Variant evidence gaps

The [P20 variant rows](game-roster.md#variant-rows) remain separate evidence entries below. A base layout fixture does not qualify any of these variants.

| Title | Variant | P20 evidence |
|---|---|---|
| `morrowind` | Steam GOTY | `declared`; require installed `Tribunal.esm` and `Bloodmoon.esm` for the GOTY observation. |
| `morrowind` | GOG | `blocked`; exact GOTY install and native INI/runtime witness. |
| `oblivion` | GOTY/Deluxe | `declared`; installed DLC and optional content not attested by `22330`. |
| `oblivion` | GOG | `declared`; selected store user root and timestamp probe not run. |
| `nehrim` | Steam `1014940` | `blocked`; conversion depot and ownership, not fallback to `22330`. |
| `enderalse` | GOG | `declared`; distinct Documents root from the handler and MO2; GOG extender/INI compatibility blocked as above. |
| `skyrim` | Legendary | `declared`; require actual classic DLC and ownership, not SE executable. |
| `skyrim_se` | AE/runtime revisions | `declared`; runtime/SKSE and Creation ownership need exact evidence. |
| `skyrim_se` | GOG | `declared`; owned GOG path and exact runtime need evidence. |
| `skyrim_se` | Epic | `blocked`; source variant is not released-target or runtime proof. |
| `fallout3` | GOG regular | `blocked`; overlapping alias, no clean edition witness. |
| `fallout3goty` | GOG GOTY | `declared`, `fixture` for launcher/DLC shape; store/edition proof blocked as above. |
| `fallout3goty` | Epic | `declared`, `fixture` for launcher/DLC shape; store/edition proof blocked as above. |
| `fallout3` | Low violence | `blocked`; test uses `Fallout3ng.exe` as a refusal, not a supported build. |
| `falloutnv` | Ultimate/regional Steam `22490` | `declared`; regional route and DLC require install witness. MO2 uses the `enplczru` path, not a different canonical title. |
| `falloutnv` | GOG | `declared`; same base marker, separate root/4 GB-policy evidence required. |
| `falloutnv` | Epic | `declared`; distinct MO2 Documents candidate, no Heroic alias-to-region inference. |
| `ttw` | GOG base | `declared`; the conversion fixture does not qualify the GOG base or prefix. |
| `ttw` | Epic base | `declared`; the conversion fixture does not qualify the Epic base or prefix. |
| `fallout4` | GOTY/next-gen | `declared`; installed DLC/BA2 and build-exact runtime not run. |
| `fallout4` | GOG | `declared`; separate Documents candidate, build/route not run. |

`Manual` is a selection mode, not GOG/Epic proof. G01 governs overlapping positive-only layouts (classic/OpenMW, NV/conversions, regular FO3/GOTY). The fixtures do not establish native or compatibility launch, actual plugin or archive precedence, store attribution, simultaneous registrations, or import/apply/Restore. The coarse live `ArchiveCapability` enum does not express BA2-only admission; the batch checks the exact P11 `ArchiveFormat` instead and does not extend the wire API.
