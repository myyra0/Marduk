# P19 game roster and batch map

Source and package inspection, 2026-11-30. This is catalogue scope, not a list of playable Marduk configurations. No app, game, plugin registration, loader or mod was run; no builds were run.

## Scope and census

**Owner ruling.** Take the union of legacy at `08fe1a481747d64278d75a0e1bb36449d158f584` and official MO2 at the pins below. Require release or runtime evidence for a registration; preserve source-only leads as unverified, not supported. Published definition data stays in the definition workflow. Exclude quarantine/community code, installer/LOOT/archive/extractor plugins and BG3 helper plugins. M3 auto-discovery is Steam-only; non-Steam uses manual folder selection. **M4-G02** owns GOG, Epic, Xbox/Microsoft Store, Heroic and Lutris discovery; a launcher, compatibility container or account is not a second title.

| Input and inspection | Count | What the number means |
|---|---:|---|
| Legacy application pin above: Meson `src/Games/**/meson.build`, `src/Utils/games/discovery.py` exclusions, then module-local `BaseGame` descendant classes and ID declarations | 72 | Static built-in candidates in 70 files; KCD I/II and New Vegas/New California each share a file. The 70 files, discovery code and base class match the Linux x86-64 `v2.6.4` AppImage payload byte-for-byte (release commit `6c5d068b904dc0a33f691ab7c847653caff362ea`, SHA-256 `60cd9a4abea624d38b88fd9da2f6d62c56fb57ab5cb8d9757832865943a9fc8a`, `--appimage-extract`, no application launch). “Compiled” here means code-defined/built-in, not 72 binaries. This reads packaging, not successful initialization. One packaged candidate has a contradicted Steam identity. |
| Legacy Resources `99bddd059417c6020cd419858031359c2a81e419`: parse each `Custom Handlers/*.json`, count unique `game_id` and `deploy_type` | 52 | 27 `ue5`, 13 `standard`, 12 `root`; none is a compiled registration. Published snapshot, not an auto-installed catalogue or runtime result. See [definition audit](first-run-catalog.md). |
| MO2 core `4ba22f0d8b6f9e08e44008b8395cd774551b4ebe` at `/home/parth/.cache/modorganizer/` | 0 | Core's `src/plugincontainer.cpp` loads/casts `IPluginGame`; it has no title registrations of its own. `readme.md` points to external plugins. [Official build assembly](https://github.com/ModOrganizer2/mob/tree/5602cba88e01b9220c680309618f9115c1b3a0ba) lists both dependency repositories, not immutable title dependency revisions. |
| [MO2 `basic_games` `f1207d6398fbb4adda281f2bd5c563105391baaf`](https://github.com/ModOrganizer2/modorganizer-basic_games/tree/f1207d6398fbb4adda281f2bd5c563105391baaf) | 76 | Candidate game classes in 75 eligible modules: `createPlugins()` scans top-level `.py`/`.ini`, enumerates visible `BasicGame` subclasses and may instantiate re-exports; no eligible INI or cross-module game-class re-export found. Below Zero derives from Subnautica via a module-qualified import, so it registers separately without re-exporting the base class. Black & White 2 declares two classes in one file; the GTA trilogy's three classes and both Empire at War classes keep distinct launch targets despite shared short names. Recursive `plugins/__init__.py` adds three BG3 `IPluginTool`s, not game registrations. |
| [Official native game dependency reference](https://github.com/ModOrganizer2/modorganizer-game_bethesda/tree/a6a23403134afe08645aa97d6d376aab9d2ba861) (same reference as [P11](game-family-bethesda.md)) | 16 | `CMakeLists.txt` adds `src/games/*`; count concrete Qt game plugin metadata, not base libraries. Supplemental source pin, not a dependency lock for the pinned core. One additional registration, Fallout: London, lacks matching official package/runtime evidence in this audit. |
| [Official MO2 stable `v2.5.2`](https://github.com/ModOrganizer2/modorganizer/releases/tag/v2.5.2): portable `.7z` and published `-commits.txt` | 76 | **61** basic game classes from 60 modules (parse the extracted loader and classes), **15** native `plugins/game_*.dll` matched to named game dependencies in the manifest. Archive SHA-256 `e6376efd87fd5ddd95aee959405e8f067afa526ea6c2c0c5aa03c5108bf4a815`. Manifest core `9c130cbf2fc7225fb2916e46419af50671772aa0`, `basic_games` `e88d2d2d1546619cd2e6f17d071cdb50bab99866` (ancestor of `f1207d6`, 96 commits behind), and 15 separate game repos, not the later consolidated native tree. Package witnesses identities and packaged behaviours, not subsequent feature/store changes or native play. |

MO2 reconciliation: **92** source registrations (76 basic + 16 native reference), of which **76** match the stable package and **16** have no release/runtime witness here (15 basic + London). No stable registration was unmatched by identity in the newer sources. This is not a count of registrations that initialize in either MO2 build: the pinned [core CI artifact](https://github.com/ModOrganizer2/modorganizer/actions/runs/37349483451) is built with the core workflow's dependency list (no title dependencies), and the [basic-games CI artifact](https://github.com/ModOrganizer2/modorganizer-basic_games/actions/runs/37349668313) is separate. Neither metadata record proves an official released package or runtime registration for the newer combination. The separate stable source archive download reset its connection; the binaries and [release manifest](https://github.com/ModOrganizer2/modorganizer/releases/download/v2.5.2/Mod.Organizer-2.5.2-commits.txt) still establish the 15 packaged native identities, not the exact per-store behavior of the later native source. Recover the individual revision from the manifest when that distinction matters.

Legacy loader explicitly excludes `BepInExBase`, `BethesdaBase`, `SimsBase`, both RE bases, the top-level `BaseGame`/`UE5Game`, generic Custom factories (`StandardCustomGame`, `RootCustomGame`, `Ue5CustomGame`), and examples/helpers. Those are outside the 72; imported classes are not registered again. Static inspection does not establish successful constructor execution. Graveyard Keeper 2 is a packaged title candidate, but its declared `1092790` is [Inscryption](https://store.steampowered.com/app/1092790/). The [publisher store ID `4358690`](https://store.steampowered.com/app/4358690/) agrees with `ludusavi_saves.json`, not the handler; this gives a correction candidate, not an observed install or automatic admission. `1488490` [identifies Nivalis Nights](https://store.steampowered.com/app/1488490/), not an alias to collapse or count twice.

## Reading the manifest

The catalogue v2 install-folder metadata for the first 50 bundled titles was
cross-checked against Steam app info (`config.installdir` via
`api.steamcmd.net/v1/info/<appid>`). For Risk of Rain 2 that field was absent;
its folder uses the package name in the P24 synthetic fixture. For manual-only
Fallout: New California and TTW the folder names the Fallout New Vegas base;
Daggerfall Unity names its standalone install. These names are hints, not
discovery or runtime evidence. Nehrim `1014940` and Graveyard Keeper 2 `4358690`
are retained in JSON as Steam identities, distinct from their held admission
routes below. New Vegas retains its reviewed regional `22490` admission in
addition to the primary `22380` identity in JSON.

- Each row names the title, family and owning batch. Code-form key tokens preserve upstream spelling for lookup: `L` resolves that exact token in the [72-row ledger](game-handler-ledger.md); `D` resolves it in `Custom Handlers/<token>.json`. Canonical Marduk keys are the ASCII-lowercase tokens, replacing spaces and `/` with `_` (e.g. `F1 23` → `f1_23`, `starwarsempireatwar/foc` → `starwarsempireatwar_foc`); preserve existing `skyrim_se` and `morrowind_openmw` keys. No ID guessed from the marketing title. `M:<stem>` is `basic_games/games/game_<stem>.py` at both MO2 pins unless marked `?`; `N:<stem>` is the released native game dependency/DLL stem plus its corresponding `src/games/<title>/` folder in the consolidated reference (`falloutNV` case varies). `?` marks unverified source, never the admission basis. `—` means no registration observed, not that the ecosystem has no tools.
- `S <id>` is a source-declared Steam candidate, `Mnl` is manual selection, `W` Windows game binary (Windows native or separately proven Linux compatibility execution), `Lnx` native Linux candidate. Plain `S` defaults to W, not a claim of either route. Store/edition/runtime branches beyond the primary row are in [variant rows](#variant-rows); the family and batch follow the parent. Store IDs and executable alternatives are admission inputs, not sufficient identity or entitlement.
- `reuses family` means the effect fits existing policy; `needs named strategy` requires the explicitly named policy (a numbered **G** is a missing addition or still-unfrozen witness); `data-only` means use P10's definition workflow; `evidence gap` is blocked at the named boundary. A definition can have a data-only baseline and a separate blocked tool/format/variant. Published definitions are included as records even where runtime proof is absent.
- **Every row still needs** package/edition/build/OS/filesystem evidence, one positive scoped admission and one lookalike refusal, ordered import/apply/Play/Restore where applicable, wrong-root/stale and two-install isolation, and applicable crash cuts. Non-Steam needs manual admission, not automatic discovery. The last column is the *additional title-specific* evidence to collect; alongside the common checks, it is the acceptance manifest. P29 owns installed/native results and the Windows USVFS and Linux route matrix. Record a scoped not-applicable action explicitly; no fixture is a native pass.
- Each batch requires **P19 + Stage 5** and its heading's dependencies. Review slices are bounded effect cohorts inside a batch, not extra packets. The pinned union is too large for nine 12-title packets, and OpenMW is one separately selectable engine; don't move titles into unrelated families to meet a count. Never implement a numbered missing effect inside a catalogue batch.

## P20 — Bethesda/Gamebryo (P11)

[Catalogue oracle evidence and blockers](p20-bethesda-catalogue.md) cover all 17 base rows and their store/edition variants.

### Classic assets and conversions

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `morrowind` — Morrowind classic | L | N:morrowind | S 22320 | P11 | reuses family | Classic INI/timestamps, `Data Files`, BAIN; MGE XE/MCP separate from OpenMW. |
| `Oblivion` — Oblivion classic | L | N:oblivion | S 22330 | P11 | reuses family | Invalidation BSA, exact timestamp/INI restoration, remaster decoy. |
| `nehrim` — Nehrim: At Fate's Edge | — | N:nehrim | Mnl W | P11 | reuses family | Conversion masters and own INI/data/launch; MO2's `22330` is underlying Oblivion, not conversion proof. |
| `skyrim` — Skyrim classic | L | N:skyrim | S 72850 | P11 | reuses family | Classic executable, BSA and order/encoding; SE or VR not eligible. |
| `enderal` — Enderal | L | N:enderal | S 933480 | P11 | reuses family | Enderal marker, profile INI, extender and old launcher swap/undo evidence. |
| `enderalse` — Enderal Special Edition | L | N:enderalse | S 976620 | P11 | reuses family | Unlike Enderal, SE INI/masters and matching extender; GOG user root separate. |

### Creation and Fallout editions/conversions

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `skyrim_se` — Skyrim Special Edition | L | N:skyrimse | S 489830 | P11 | reuses family | Starred plugin list, versioned SKSE, direct/launcher/private and licensed Creation content; AE is a variant. |
| `skyrimvr` — Skyrim VR | L | N:skyrimvr | S 611670 | P11 | reuses family | VR executable/extender and independently evidenced light-plugin/runtime marker. |
| `Fallout3` — Fallout 3 regular | L | N:fallout3 | S 22300 | P11 | reuses family | Regular launcher, FOSE and archive/list witness; GOTY/low-violence decoys. |
| `Fallout3GOTY` — Fallout 3 GOTY | L | N:fallout3 (variant) | S 22370 | P11 | reuses family | Distinct legacy key, GOTY DLC markers and local tool choices independent of regular. |
| `FalloutNV` — Fallout: New Vegas | L | N:falloutNV | S 22380 | P11 | reuses family | 4 GB-aware intent and checked patch/undo, casing, inventory; don't match TTW on exe alone. |
| `FalloutNC` — Fallout: New California | L | — | Mnl GOG/W | P11 | reuses family | Distinct conversion marker and tool scope on selected GOG base. |
| `ttw` — Tale of Two Wastelands | — | N:ttw | Mnl W | P11 | reuses family | Require conversion masters on NV base and two-install decoy; no conversion installer inferred. |
| `Fallout4` — Fallout 4 | L | N:fallout4 | S 377160 | P11 | reuses family | BA2 old/new build, runtime-matched F4SE, distinct classic/next-gen and DLC observations. |
| `Fallout4VR` — Fallout 4 VR | L | N:fallout4vr | S 611660 | P11 | reuses family | VR extender/runtime INI and reviewed Linux prefix check; Windows is not Wine. |
| `Fallout76` — Fallout 76 | L | N:fallout76 | S 1151340 | P11 | reuses family | INI-listed archives, not generic plugins; only permitted route, with reversible launcher/adjunct proof if retained. |
| `Starfield` — Starfield | L | N:starfield | S 1716740 | P11 | reuses family | Creations/core files, actual plugin grades, separate Data roots, exact INI/list rollback. |

## P21 — OpenMW (P12; P8 config restoration; same-root ruling)

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `morrowind_openmw` — Morrowind via OpenMW | L | — | S 22320 assets or Mnl; native engine | P12 | reuses family | Engine/config/save identity independent of assets; vanilla-first lists/groundcover/archive drift, launcher vs reviewed engine, exact baseline Restore. Same physical-root dual registration stays refused pending ownership oracle (G01). |

## P22 — RE Engine (P13)

[Catalogue oracle evidence and blockers](p22-re-engine-catalogue.md) cover the 12 base rows. `Pragmata` is the legacy lookup token; the bundled key is `pragmata`.

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `devil_may_cry_5` — Devil May Cry 5 | L | — | S 601150 | P13 | reuses family | Own archive/loose remap; no imported RE2 legacy hash. |
| `dragons_dogma_2` — Dragon's Dogma 2 | L | — | S 2054970 | P13 | reuses family | `DD2.exe` and own archive identity; Dark Arisen is P28. |
| `resident_evil_2` — Resident Evil 2 remake | L | — | S 883710 | P13 | reuses family | Modern vs `dx11_non-rt` path/hash, stale build and second-effect failure. |
| `resident_evil_3` — Resident Evil 3 remake | L | — | S 952060 | P13 | reuses family | Own branch manifest and original archives; RE2 build as decoy. |
| `resident_evil_4` — Resident Evil 4 remake | L | — | S 2050650 | P13 | reuses family | Remake-compatible Pak and DLC/build marker, no RE2/3/7 branch mapping. |
| `resident_evil_7` — Resident Evil 7: Biohazard | L | — | S 418370 | P13 | reuses family | Own modern and `dx11_non-rt` remap/hash and exact originals. |
| `resident_evil_village` — Resident Evil Village | L | — | S 1196590 | P13 | reuses family | `re8.exe`, own archive set; no branch inferred. |
| `street_fighter_6` — Street Fighter 6 | L | — | S 1364780 | P13 | reuses family | Own archive set; prove an allowed use, no protected/online workaround. |
| `monster_hunter_rise` — Monster Hunter Rise | L | M:monsterhunterrise | S 1446780 | P13 | needs named strategy | Loose and Sunbreak build probes plus structured quest JSON/package routing (G02). |
| `monster_hunter_wilds` — Monster Hunter Wilds | L | — | S 2246340 | P13 | reuses family | Loose-only package/winner/capture and original preservation; not Rise quest routing. |
| `Pragmata` — Pragmata | L | — | S 3357650 | P13 | reuses family | Loose roles on authenticated build; own Collection admission, no hybrid fallback. |
| `resident_evil_requiem` — Resident Evil Requiem | L | — | S 3764200 | P13 | reuses family | Own `re9.exe` loose branch, format/refusal and no invalidation fallback. |

## P23 — FromSoftware (P14)

[Catalogue oracle and deferred routes](p23-fromsoftware-catalogue.md) cover the four base rows.

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `darksouls` — Dark Souls: Prepare to Die Edition | — | M:darksouls | S 211420 | P14 | reuses family | Exact `DATA/DARKSOULS.exe` and already-prepared loose `DATA`; no Remastered/ME3 inference. |
| `sekiro` — Sekiro: Shadows Die Twice | — | M:sekiroshadowsdietwice | S 814380 | P14 | reuses family | Verify effective `mods/` consumer; original Mod Engine is a separate retained lane if witnessed (G03). |
| `elden_ring` — Elden Ring | L | — | S 1245620 | P14 | reuses family | Reviewed offline ME3/adjunct/loose, old-vs-current regulation/CSV tools, scoped capture; launcher stub not marker. |
| `nightreign` — Elden Ring Nightreign | L | — | S 2622380 | P14 | reuses family | Own ME3 identity, proxy/lone regulation, and capture; no ER merge. |

## P24 — Unity and loaders (P15; P18 for platform-specific helpers)

[Catalogue oracle and deferred routes](p24-unity-catalogue.md) cover the 16 base rows.

### Native/compatibility and historical loader variants

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `daggerfall_unity` — Daggerfall Unity | L | M:daggerfallunity | Mnl W/Lnx | P15/P18 | needs named strategy | Relocated data/install and private capture; `.dfmod`/mods configuration is not BepInEx (G04). |
| `Hollow_Knight_Silksong` — Hollow Knight: Silksong | L | M:silksong? | S 1030300; W/Lnx | P15 | reuses family | Own native binary/loader and symlink route; MO2 source-only forced load not admitted. |
| `inscryption` — Inscryption | L | — | S 1092790; W/Lnx | P15 | reuses family | Pack wrapper, `.x86_64` vs `.exe`, reject competing legacy ID; no Nexus assumption. |
| `Subnautica` — Subnautica | L | M:subnautica | S 264710 | P15 | needs named strategy | Modern BepInEx vs MO2's historical QMods mapping/capture on exact branch (G05). |
| `Subnautica_Below_Zero` — Subnautica: Below Zero | L | M:subnautica-below-zero | S 848450 | P15 | needs named strategy | Separate Below Zero game/pack marker and QMods/BepInEx branch (G05). |
| `Valheim` — Valheim | L | M:valheim | S 892970; W/Lnx | P15 | needs named strategy | Native wrapper mode and ownership, compatibility load, separate Hexium effect; server not client (G06). |

### Windows-format BepInEx packages

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `dysonsphereprogram` — Dyson Sphere Program | L | — | S 1366540 | P15 | reuses family | `DSPGAME.exe` and its own pack/community. |
| `graveyard_keeper_2` — Graveyard Keeper 2 | L | — | Mnl W; Steam source ID refused | P15 | evidence gap | Reject Inscryption ID/root; verify actual `GraveyardKeeper2.exe`, Mono pack/build and positive publisher-ID manifest before Steam admission. |
| `Lethal_Company` — Lethal Company | L | — | S 1966720 | P15 | reuses family | Symlink recommendation is not a forced method; ordinary/wrapper winners. |
| `nivalis_nights` — Nivalis Nights | L | — | S 1488490 | P15 | reuses family | Exact `Nivalis Nights.exe`, declared pack and repository scope. |
| `peak` — PEAK | L | — | S 3527290 | P15 | reuses family | Strip only checked `BepInExPack_Peak`; wrong pack decoy. |
| `repo` — R.E.P.O. | L | — | S 3241660 | P15 | reuses family | Exact `REPO.exe`, pack role and output ownership. |
| `riskofrain2` — Risk of Rain 2 | L | — | S 632360 | P15 | reuses family | Thunderstore pack/runtime marker; no inferred Nexus scope. |
| `Supermarket_Simulator` — Supermarket Simulator | L | — | S 2670630 | P15 | reuses family | Exact executable and Nexus scope; no inferred Thunderstore source. |
| `TCG_Card_Shop_Simulator` — TCG Card Shop Simulator | L | — | S 3070070 | P15 | reuses family | `Card Shop Simulator.exe` and preferred symlink versus selectable methods. |
| `v_rising` — V Rising | L | — | S 1604030 | P15 | reuses family | Exact client pack wrapper; server shape needs separate identity before any scope claim. |

## P25 — Unreal (P16; P10 for definitions, P11/P18 where noted)

[Catalogue oracle and blocked routes](p25-unreal-catalogue.md) cover these 37 rows.

### Compiled, packaged, and cross-source consumers

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `marvel_rivals` — Marvel Rivals | L | — | S 2767030 | P16 | evidence gap | Nested Marvel project vs user INI; treat modified play as blocked absent an allowed route under the [publisher policy](game-family-unreal.md#upstream-cross-check) (G07). |
| `oblivion_remastered` — Oblivion Remastered | L | M:oblivion_remaster? | S 2623190 | P16 + P11 | reuses family | UE role vs Dev/ObvData plugins/BAIN, movies and scoped OBSE64; Stock Game path and exact dual-effect Restore. |
| `Voices_Of_The_Void` — Voices of the Void | L | — | Mnl W | P16 + P18 | needs named strategy | `WindowsNoEditor/VotV`, direct UE4SS versus P18 Shimloader projections and YAML, four scoped roles. |
| `Final_Fantasy_VII_Remake_Intergrade` — Final Fantasy VII Remake Intergrade | D | M:finalfantasy7remake | S 1462040 | P16 + D | data-only | `End` shipping exe, Pak/`.emov`/FFVIIHook; MO2's priority filename prefix needs a measured equivalent, not a blanket Pak rename (G08). |
| `Final_Fantasy_VII_Rebirth` — Final Fantasy VII Rebirth | D | M:finalfantasy7rebirth? | S 2909400 | P16 + P18 + D | data-only | Rebirth `End` vs Remake, IoStore companions and Reunion `.uplugin` units; G09. |
| `grandtheftautothetrilogy/gta3` — GTA III Definitive Edition | — | M:gta-3-de | Mnl W | P16 | reuses family | `LibertyCity.exe` and `Gameface` edition, not the shared trilogy label; checked profile INIs (G17). |
| `grandtheftautothetrilogy/sanandreas` — GTA: San Andreas Definitive Edition | — | M:gta-san-andreas-de | Mnl W | P16 | reuses family | `SanAndreas.exe` and its own `~mods` tree; same-root sibling refusal and checked INIs (G17). |
| `grandtheftautothetrilogy/vicecity` — GTA: Vice City Definitive Edition | — | M:gta-vice-city-de | Mnl W | P16 | reuses family | `ViceCity.exe`, own tree and checked INIs (G17); no classic trilogy assumption. |
| `Ready_or_Not` — Ready or Not | D | M:readyornot? | S 1144200 | P16 + D | data-only | Direct `ReadyOrNot/Content/Paks`; distinct released UE4/UE5 builds and compatibility evidence. |
| `Kingdom_Hearts_3` — Kingdom Hearts III | D | — | S 2552450 | P16 + D | data-only | Exact nested shipping executable and `Paks/~mods`; don't assume bundled side-title install roots. |
| `SW__Jedi_Fallen_Order` — Star Wars Jedi: Fallen Order | D | — | S 1172380 | P16 + D | data-only | `SwGame` direct Pak role, separately bound `Saved Games/Respawn` path. |
| `The_First_Berserker_Khazan` — The First Berserker: Khazan | D | — | S 2680010 | P16 + D | data-only | `BBQ` root and movies, separate Simple Loader `PluginMods` and proxy identity (G09). |

### Project-root definitions: binary and user routing

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `Abiotic_Factor` — Abiotic Factor | D | — | S 427410 | P16 + D | data-only | `AbioticFactor`, movies/Mods, Local `Saved/Config/Windows` and saves. |
| `Clair_Obscur__Expedition_33` — Clair Obscur: Expedition 33 | D | — | S 1903340 | P16 + D | data-only | `Sandfall`, nested loader binary and Local config. |
| `Crash_Bandicoot_4` — Crash Bandicoot 4 | D | — | S 1378990 | P16 + D | data-only | `Lava` movies/proxy and title-scoped WindowsNoEditor config. |
| `DragonSword__Awakening` — DragonSword: Awakening | D | — | S 4570720 | P16 + D | data-only | `DSClient` and *project*-relative config, not LocalAppData. |
| `Dynasty_Warriors_3__Complete_Edition_Remastered` — Dynasty Warriors 3: Complete Edition Remastered | D | — | S 3841510 | P16 + D | data-only | `DW3CE_RE` shipping marker, Pak vs nested UE4SS. |
| `Final_Fantasy__Resonance` — Final Fantasy Resonance | D | — | S 3259780 | P16 + D | data-only | `FFRS` tree and exact loader/ordinary Pak split. |
| `Gothic_1_Remake` — Gothic 1 Remake | D | — | S 1297900 | P16 + D | data-only | `G1R` Pak/loader and Local save/config. |
| `Grounded` — Grounded | D | — | S 962130 | P16 + D | data-only | `Maine`, WindowsNoEditor; Grounded 2 not a variant. |
| `Grounded_2` — Grounded 2 | D | — | S 2661300 | P16 + D | data-only | `Augusta`, Steam shipping exe vs declared `WinGRTS` config, don't infer Xbox edition. |
| `Halo__Campaign_Evolved` — Halo: Campaign Evolved | D | — | S 2806050 | P16 + D | data-only | `Meteorite`, verify that selected offline build actually consumes package without protected modifications. |
| `Hogwarts_Legacy` — Hogwarts Legacy | D | — | S 990080 | P16 + D | data-only | `Phoenix`, flat UE4SS/ASI vs authored `.uplugin`, runtime-approved loader (G09). |
| `ICARUS` — Icarus | D | — | S 1149460 | P16 + D | data-only | `Icarus` shipping target vs config and loader roles; no server inferred. |

### Project-root definitions: Pak placement and distinct consumers

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `Pacific_Drive` — Pacific Drive | D | — | S 1458140 | P16 + D | data-only | `PenDriverPro`, `~mods` and Local WindowsNoEditor config. |
| `Palworld` — Palworld | D | — | S 1623730 | P16 + P18 + D | data-only | `Pal` Win64, IoStore/sidecars, two distinct PalSchema/SwapJSON consumers, no server/WinGDK fallback (G09). |
| `Pseudoregalia` — Pseudoregalia | D | — | S 2365810 | P16 + D | data-only | Folder/executable spelling, `~mods` and Windows config. |
| `RuneScape__Dragonwilds` — RuneScape: Dragonwilds | D | — | S 1374490 | P16 + D | data-only | `RSDragonwilds` Local config/saves separated from Pak and loader. |
| `Spyro_Reignited_Trilogy` — Spyro Reignited Trilogy | D | — | S 996580 | P16 + D | data-only | `Falcon` binary and title-specific stock vs mod assets. |
| `Stalker_2` — S.T.A.L.K.E.R. 2 | D | — | S 1643320 | P16 + D | data-only | Preserve casing; `WinGDK` config clause is not Xbox detection; not Anomaly. |
| `StarRupture` — StarRupture | D | — | S 1631270 | P16 + D | data-only | `Content/Paks/mods`, **not** `~mods`; exact Steam build. |

### Project-root definitions: explicit loose and loader roles

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `Star_Wars__Zero_Company` — Star Wars Zero Company | D | — | S 2075800 | P16 + D | data-only | `SWZeroCompany` shipping exe and Pak/UE4SS on same actual build. |
| `Stellar_Blade` — Stellar Blade | D | — | S 3489700 | P16 + D | data-only | `SB`, separate LogicMods audio subroute and standard `~mods`. |
| `Subnautica_2` — Subnautica 2 | D | — | S 1962700 | P16 + D | data-only | UE project/LogicMods; neither Unity/BepInEx Subnautica key. |
| `The_Blood_of_Dawnwalker` — The Blood of Dawnwalker | D | — | S 3751260 | P16 + D | data-only | `Dawnwalker` shipping exe, Pak and nested UE4SS. |
| `The_Last_Caretaker` — The Last Caretaker | D | — | S 1783560 | P16 + D | data-only | `VoyageSteam` and direct `Content/Paks`, not `~mods`. |
| `Windrose` — Windrose | D | — | S 3041230 | P16 + D | data-only | `R5` shipping and loader root, direct case/companion/winner witness. |

## P26 — Larian (blocked: needs `modsettings.lsx`/pak metadata) (P17; P3/P8/P18 for non-BG3 roles)

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `baldurs_gate_3` — Baldur's Gate 3 | L | M:baldursgate3? | S 1086940; W/Lnx | P17 | needs named strategy | Patch 6/7/8 LSX/order, native Deck vs Windows/Proton roots, loader readiness; LSPK bytes and multi-effect orchestration remain open (G10). |
| `divinityoriginalsin` — Divinity: Original Sin Classic | — | M:divinityoriginalsin | S 230230 | P18 basic | reuses family | Classic loose `Data` payload and `PlayerProfiles`, not BG3/EE list injection. |
| `divinityoriginalsinenhancededition` — Divinity: Original Sin Enhanced Edition | — | M:divinityoriginalsinee | S 373420 | P18 scoped roles | needs named strategy | Distinct `Data`/user `Mods` via `DOCS_MOD`, no BG3 order inference (G11). |

## P27 — Named strategies (blocked: effect lanes not wired) Named package, order, and tool strategies (P18; P7–P9 for effects)

### Generated profile effects

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `cyberpunk_2077` — Cyberpunk 2077 | L | M:cyberpunk2077 | S 1091500 | P18 `redmod` | needs named strategy | Flat archive order vs REDmod IDs/cache, stale build and deploy-before-launch; separately review forced loader option. |
| `kingdom_come_deliverance` — Kingdom Come: Deliverance | L | M:kingdomcomedeliverance | S 379430 | P18 `kcd` | needs named strategy | I's folder-ID and CryEngine Pak/locale order, no II XML-ID inference. |
| `kingdom_come_deliverance_2` — Kingdom Come: Deliverance II | L | M:kingdomcomedeliverance2? | S 1771300 | P18 `kcd` | needs named strategy | II manifest ID, absent vs authored empty `mod_order.txt` and independently picked Workshop inputs. |
| `darktide` — Warhammer 40,000: Darktide | L | — | S 1361210 | P18 `darktide` | needs named strategy | Mod unit, framework exclusions and exact text order; separate reviewed patcher/update recovery (G12). |
| `dragon_age_origins` — Dragon Age: Origins Ultimate | L | M:dao | S 47810 | P18 `dao` | needs named strategy | UID/DAZIP and override/chargen precedence, byte-exact reversible XML; G12. |
| `Hades` — Hades | L | — | S 1145360 | P18 `hades` | needs named strategy | SGG import and prior content; separately probe x64, x64Vk and x86 paths. |
| `Hades_II` — Hades II | L | — | S 1145350 | P18 `hades` | needs named strategy | Ship vs early Release, SGG importer and separate GUID-scoped ReturnOfModding layouts (G12). |
| `the_sims_3` — The Sims 3 | L | — | S 47890 | P18 `sims` | needs named strategy | Framework `Resource.cfg`, `SavedSims`, Overrides, launcher-only Sims3Pack and selected cache effects (G12). |
| `the_sims_4` — The Sims 4 | L | M:sims4 | S 1222670 | P18 `sims` | needs named strategy | Mods/script depth and flattened Tray companions; no global options edit by placement. |
| `witcher_3` — The Witcher 3: Wild Hunt | L | M:witcher3 | S 292030 | P18 `witcher3` | needs named strategy | Classic/next-gen renderer and list roles, priority zero for merge, manually scoped Script Merger capture (G12). |
| `No_Man_s_Sky` — No Man's Sky | L | M:nomanssky | S 275850 | P18 `nms` | needs named strategy | Modern named units/MXML vs MO2 release's `GAMEDATA/PCBANKS/MODS`; root-owner opt-out and exact prior bytes. |
| `Rimworld` — RimWorld | L | — | S 294100; W/Lnx | P18 `rimworld` | needs named strategy | Remove previous managed IDs only; preserve unmanaged IDs and native-config separation. |

### Local package units, capture and repack

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `7_Days_to_Die` — 7 Days to Die | L | — | S 251570 | P18 `seven_days` | needs named strategy | `ModInfo` subtree grouping, build's user/install Mods choice vs loose Data. |
| `jagged_alliance_3` — Jagged Alliance 3 | L | — | S 1084160 | P18 `ja3` | needs named strategy | Owned user unit vs reviewed unique install `.hpk` replacement and two-root Restore. |
| `Project_Zomboid` — Project Zomboid | L | — | S 108600; W/Lnx | P18 `zomboid` | needs named strategy | Build 41 vs 42/common units and exact `-cachedir` scope. |
| `Stardew_Valley` — Stardew Valley | L | M:stardewvalley | S 413150; W/Lnx | P18 `smapi` | needs named strategy | Manifest identity, Alternative Textures case rules, native SMAPI and orphan capture (G12). |
| `red_dead_redemption_2` — Red Dead Redemption 2 | L | — | S 1174180 | P18 `lml` | needs named strategy | `install.xml`/shared streams and approved loader; `mods.xml` owned order; single-player only. |
| `Balatro` — Balatro | L | — | S 2379780 | P18 scoped roles | reuses family | Selected user Mods and local Steamodded/bootstrap evidence, not install-root Mods. |
| `Mount___Blade_II__Bannerlord` — Mount & Blade II: Bannerlord | L | M:mountandblade2 | S 261550 | P18 scoped roles | reuses family | `Modules` and separate `bin` intent; reviewed launcher, no inferred dependency solver. |
| `Slay_The_Spire_2` — Slay the Spire 2 | L | M:sts2? | S 2868840; W/Lnx | P18 scoped roles | reuses family | Scope install `mods` and exclusion from owned capture; native/client separately. |
| `mewgenics` — Mewgenics | L | — | S 686060 | P18 boundary | needs named strategy | Build-specific `resources.gpak` repack and reopen, original ownership and interruption proof (G13). |
| `Prey_2017` — Prey (2017) | L | — | S 480490 | P18 scoped roles | needs named strategy | Verify store-specific exe roots and content-based Mooncrash Pak routing, not just folder or suffix (G14). |

## P28 — Standard/root definitions and standalone games (P3/P10/P18)

[Catalogue oracle and blocked routes](p28-standard-catalogue.md) cover these 57 rows.

### Definition data and reviewed tool intents

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `Blade_and_Sorcery` — Blade & Sorcery | D | M:bladeandsorcery | S 629730 | D; P15 only if separately witnessed | data-only | `StreamingAssets/Mods` and exact manifest/JSON layout; no Nomad or inferred BepInEx. |
| `Bloons_TD6` — Bloons TD 6 | D | — | S 960090 | D | data-only | Mods DLL vs separate MelonLoader bootstrap and dependency intent (G15). |
| `Green_Hell` — Green Hell | D | — | S 815370 | D | data-only | Explicit BepInEx plugin/root boundaries; dependency activation requires its own build. |
| `Grim_Dawn` — Grim Dawn | D | — | S 219990 | D | data-only | `mods` and same-unit resources; selected x64 marker. |
| `Infection_Free_Zone` — Infection Free Zone | D | — | S 1465460 | D | data-only | Selected plugin and root DLL roles; not authorization to initialize a loader. |
| `MechWarrior_5__Mercenaries` — MechWarrior 5: Mercenaries | D | — | S 784080 | D + P18 boundary | data-only | `MW5Mercs/Mods` native units and order, not the normal UE Pak lane (G16). |
| `Monster_Hunter_World` — Monster Hunter: World | D | M:monsterhunterworld | S 582010 | D | data-only | `nativePC` vs root companion selection, Iceborne identity and Loader prerequisite only where needed (G15). |
| `Planet_Zoo` — Planet Zoo | D | — | S 703080 | D | data-only | Exact `win64/ovldata` folders and unrelated stock files preserved. |
| `Schedule_1` — Schedule I | D | M:schedule1? | S 3164500 | D | data-only | Mods/DLL detection, alternate branch/loader matching and separate dependency intent (G15). |
| `Tainted_Grail_The_Fall_of_Avalon` — Tainted Grail: The Fall of Avalon | D | — | S 1466060 | D | data-only | Exact reviewed BepInEx root/binary and nonmatching DLL refusal. |
| `Ultrakill` — ULTRAKILL | D | — | S 1229490 | D | data-only | Keep bootstrap and plugin placement separate; test render/runtime marker. |

### Root definitions and companion boundaries

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `FF_XII__The_Zodiac_Age` — Final Fantasy XII: The Zodiac Age | D | — | S 595520 | D | data-only | Exact x64 binary and root/proxy rules; no FFVII Pak reuse (G15). |
| `KOTOR` — Star Wars: Knights of the Old Republic | D | — | S 32370 | D | data-only | `Override` flattening, lip vs `.mod` priority; standalone patch installer separate (G15). |
| `Knights_of_the_Old_Republic_II` — Star Wars: Knights of the Old Republic II | D | — | S 208580 | D | data-only | Own `.exe`/Override rules, KOTOR decoy and explicit patch installer gate (G15). |
| `My_Summer_Car` — My Summer Car | D | — | S 516750 | D | data-only | `Mods/Assets` vs DLL/XML, MSCLoader setup separate (G15). |
| `NieR__Automata` — NieR:Automata | D | M:nierautomata | S 524220 | D | data-only | Ordinary `data` vs Special K textures/proxy; no readiness from DLL presence (G15). |
| `Payday_2` — PAYDAY 2 | D | — | S 218620 | D | data-only | SuperBLT/proxy vs authored mod/override roots; scoped intent, not auto-install (G15). |
| `Slime_Rancher` — Slime Rancher | D | — | S 433340 | D | data-only | `SRML/Mods` vs `SlimeRancher_Data`, separately reviewed SRML setup (G15). |
| `Star_Wars__Outlaws` — Star Wars Outlaws | D | — | S 2842040 | D | data-only | Snowdrop root rules and distinct loader/proxy; no Unreal assumption (G15). |
| `The_Witcher` — The Witcher: Enhanced Edition | D | M:witcher1 | S 20900 | D | data-only | `Data/Override`, lowercase/capture exception; MO2 `Data` is outer role, not Witcher 3. |
| `X4__Foundations` — X4: Foundations | D | M:x4? | S 392160 | D | data-only | Exact `extensions`, `ego_dlc*` capture exception and `testandlaunch`, no folder-normalization fallback. |

### Simulation, strategy and standalone mapping

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `ac` — Assetto Corsa | — | M:assettocorsa | S 244210 | P18 basic | reuses family | Root content hierarchy and approved launcher, not Assetto Corsa Competizione. |
| `BW2` — Black & White 2 | — | M:blackandwhite2:BlackAndWhite2Game | Mnl W | P18 scoped roles | needs named strategy | `white.exe`, explicit modded launch and save metadata without write-on-enumeration (G17). |
| `BOTG` — Black & White 2: Battle of the Gods | — | M:blackandwhite2:BOTGGame | Mnl W | P18 scoped roles | needs named strategy | Own binary/assets/saves and modded launch, not the base game's shortcuts (G17). |
| `dungeonsiege1` — Dungeon Siege I | — | M:dungeonsiege1 | S 39190 | P18 basic | reuses family | I executable and Resources/Maps, confused shop ID cannot select II. |
| `dungeonsiegeii` — Dungeon Siege II | — | M:dungeonsiege2 | S 39200 | P18 basic | reuses family | II marker and maps/resources; shared GOG ID is not a positive test. |
| `kerbalspaceprogram` — Kerbal Space Program | — | M:kerbalspaceprogram | S 220200 | P18 basic | reuses family | `GameData` and exact KSP builds/DLC IDs; stock `Squad*` isolation, separate saves. |
| `msfs2020` — Microsoft Flight Simulator 2020 | — | M:msfs2020 | S 1250410 | P18 scoped roles | needs named strategy | Read `UserCfg.opt` installed packages path and explicitly review `Community` only (G18). |
| `railworks` — Train Simulator Classic | — | M:trainsimulator | S 24010 | P18 basic | reuses family | Exact RailWorks binary plus Assets/Content role, not Train Sim World. |
| `stalkeranomaly` — STALKER Anomaly | — | M:stalkeranomaly | Mnl W | P18 scoped roles | needs named strategy | `gamedata` vs `appdata`, explicit renderer/AVX and checked physical sentinel requirement (G19). |
| `starsector` — Starsector | — | M:starsector | Mnl W | P18 basic | reuses family | `mods` and exact executable/standalone revision, not a Steam game or implicit order editor. |
| `starwarsempireatwar/base` — Star Wars: Empire at War | — | M:starwars-empire-at-war | S 32470 | P18 basic | reuses family | `GameData/StarWarsG.exe` and `GameData/Data`; same-ID expansion decoy and shared-root gating. |
| `starwarsempireatwar/foc` — Empire at War: Forces of Corruption | — | M:starwars-empire-at-war-foc | S 32470 | P18 basic | reuses family | `corruption/StarWarsG.exe` and `corruption/Data`, not sibling's data. |

### Package layouts with distinct content and user roles

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `control` — Control Ultimate Edition | — | M:control | S 870780 | P18 scoped roles | needs named strategy | Exact DX11/DX12 consumer and reviewed loose-loader intent; no automatic DLL setup (G20). |
| `dragonage2` — Dragon Age II | — | M:da2 | S 1238040 | P18 scoped roles | reuses family | Exact EA/Steam user `Dragon Age 2/packages/core/override`, not DAO registry. |
| `darkestdungeon` — Darkest Dungeon | — | M:darkestdungeon | S 262060 | P18 basic | reuses family | Root layout, build-specific executable and local vs account cloud saves; read-only slot inspection. |
| `darkmessiahofmightandmagic` — Dark Messiah of Might & Magic | — | M:darkmessiahofmightandmagic | S 2100 | P18 basic | reuses family | `mm.exe`/`mm` data and distinct save path; not a generic root grant. |
| `dragonsdogma` — Dragon's Dogma: Dark Arisen | — | M:dragonsdogmadarkarisen | S 367500 | P18 basic | reuses family | `DDDA.exe/nativePC`; never apply DD2/RE invalidation. |
| `masterduel` — Yu-Gi-Oh! Master Duel | — | M:masterduel | S 1449850 | P18 scoped roles | evidence gap | Select account asset role and separate AssetBundle mapping; first discovered sibling and unreviewed online route refused (G07/G18). |
| `mirrorsedge` — Mirror's Edge | — | M:mirrorsedge | S 17410 | P18 basic | reuses family | `TdGame` and scoped Documents saves; not Catalyst. |
| `thebindingofisaacrebirth` — The Binding of Isaac: Rebirth | — | M:thebindingofisaacrebirth | S 250900 | P18 scoped roles | reuses family | Observe real Afterbirth+/Repentance mod roots and entitlement; do not project MO2's Afterbirth+ default everywhere. |
| `vc1` — Valkyria Chronicles | — | M:valkyriachronicles | S 294860 | P18 basic | reuses family | Exact root patch/asset layout and `Valkyria.exe`, not the sequel. |
| `vampirebloodlines` — Vampire: The Masquerade – Bloodlines | — | M:vampirebloodlines | S 2600 | P18 scoped roles | needs named strategy | `vampire`/selected mod path and scoped missing CFG setup; not silent mutation during profile browse (G17). |
| `witcher2` — The Witcher 2: Assassins of Kings | — | M:witcher2 | S 20920 | P18 basic | reuses family | `CookedPC`, own executable and saves; no Witcher 3 merge. |
| `zeusandposeidon` — Zeus and Poseidon | — | M:zeusandposeidon | S 566050 | P18 basic | reuses family | Complete adventure/scenario companions and explicit edition root. |

### Racing, sports and Master Collection

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Family | Status | Distinguishing evidence still needed |
|---|---|---|---|---|---|---|
| `F1 23` — F1 23 | — | M:f123 | S 2108330 | P18 basic | reuses family | `F1_23.exe`, exact mod package paths and permitted runtime only. |
| `metalgearsolid2mc` — Metal Gear Solid 2: Sons of Liberty (Master Collection) | — | M:metalgearsolid2mc | S 2131640 | P18 basic | reuses family | Exact MGS2 package/resource root; collection launcher not sibling authority. |
| `metalgearsolid3mc` — Metal Gear Solid 3: Snake Eater (Master Collection) | — | M:metalgearsolid3mc | S 2131650 | P18 basic | reuses family | Exact MGS3 package/resource root and binary; not Delta. |
| `nfshs` — Need for Speed: High Stakes | — | M:nfshs | Mnl W | P18 basic | reuses family | `nfshs.exe`, selected retail layout and grouped files. |
| `tdu` — Test Drive Unlimited | — | M:tdu | Mnl W | P18 basic | reuses family | First title executable and stock signed/container file boundaries; no TDU2 launcher fallback. |
| `tdu2` — Test Drive Unlimited 2 | — | M:tdu2 | S 9930 | P18 basic | reuses family | `UpLauncher.exe` and own pak/tree markers; require available reviewed offline/runtime route. |
| `thps3` — Tony Hawk's Pro Skater 3 | — | M:thps3 | Mnl W | P18 basic | reuses family | `Skate3.exe` and `Data`; not the remastered bundle. |
| `thps4` — Tony Hawk's Pro Skater 4 | — | M:thps4 | Mnl W | P18 basic | reuses family | `Skate4.exe` and original game Data role. |
| `thug` — Tony Hawk's Underground | — | M:thug | Mnl W | P18 basic | reuses family | `THUG.exe` marker, do not collapse Python class name with THPS4. |
| `thug2` — Tony Hawk's Underground 2 | — | M:thug2 | Mnl W | P18 basic | reuses family | `THUG2.exe`, own Data role, no inferred THUG Pro compatibility. |
| `tmuf` — Trackmania United Forever | — | M:tmuf | S 7200 | P18 basic | reuses family | `TmForeverLauncher.exe` and actual United `GameData`, not Nations. |
| `xp11` — X-Plane 11 | — | M:xplane11 | Mnl W | P18 basic | reuses family | Install marker, aircraft/scenery file roles; don't infer scenery order editing from root mapping. |

## Variant rows

These rows add witnesses, not keys or packets. `L`, `D`, `M` and `N` have the same meaning as above; abbreviated `M`/`N` inherit the parent's locator. Source-only, externally corroborated and changed-revision variants stay gaps until the exact route is observed. Windows-native and compatibility runs are distinct evidence even when their checked file layout is identical; qualify each on the actual build instead of manufacturing a Cartesian product.

| Canonical key / edition or variant | Legacy | MO2 | Store/runtime | Family → batch | Status | Additional witness |
|---|---|---|---|---|---|---|
| `morrowind` / GOTY | L | N | S 22320/W | P11 → P20 | reuses family | Tribunal/Bloodmoon asset masters; AppID alone doesn't check installed assets. |
| `morrowind` / GOG | L | N | Mnl GOG/W | P11 → P20 | evidence gap | Exact GOTY install, INI and classic runtime from selected root. |
| `Oblivion` / GOTY and Deluxe content | L | N | S 22330/W | P11 → P20 | reuses family | Stock DLC and optional content present; no extra key. |
| `Oblivion` / GOG | L | N | Mnl GOG/W | P11 → P20 | reuses family | Correct GOG Documents/settings and timestamp behavior. |
| `nehrim` / Steam conversion | — | N | S candidate `1014940` | P11 → P20 | evidence gap | Verify [conversion depot](https://store.steampowered.com/app/1014940/) and ownership separately from N's underlying `22330`; manual is the base plan. |
| `enderalse` / GOG | L | N | Mnl GOG/W | P11 → P20 | reuses family | GOG conversion-specific base, prefix, saves and matching extender. |
| `skyrim` / Legendary content | L | N | S 72850/W | P11 → P20 | reuses family | Classic plus owned DLC, not SE. |
| `skyrim_se` / AE and runtime revisions | L | N | S 489830/W | P11 → P20 | reuses family | AE entitlement, exact runtime/SKSE and content; don't identify edition by AppID or broad 1.6 label. |
| `skyrim_se` / GOG | L | N | Mnl GOG/W | P11 → P20 | reuses family | GOG SKSE/version and owned user roots. |
| `skyrim_se` / Epic | — | N | Mnl Epic/W | P11 → P20 | evidence gap | Reconcile native source variant with released target, no Steam/GOG SKSE fallback. |
| `Fallout3` / GOG regular candidate | L | N | Mnl GOG/W | P11 → P20 | evidence gap | Legacy Heroic aliases overlap GOTY; need real edition proof or leave unresolved. |
| `Fallout3GOTY` / GOG GOTY | L | N | Mnl GOG/W | P11 → P20 | reuses family | GOG launcher/root and DLC masters; distinct from Steam `22370`. |
| `Fallout3GOTY` / Epic | L | N | Mnl Epic/W | P11 → P20 | reuses family | Epic launcher and actual GOTY marker; reject regular if mapping ambiguous. |
| `Fallout3` / low violence | — | N | W; exact depot/store unproved | P11 → P20 | evidence gap | Build/launcher distinction, no registry label as marker. |
| `FalloutNV` / Ultimate or low-violence | L | N | S 22380 / regional 22490/W | P11 → P20 | reuses family | DLC markers and regional executable (MO2 tests `enplczru`); no basename-only inference. |
| `FalloutNV` / GOG | L | N | Mnl GOG/W | P11 → P20 | reuses family | Distinguish GOG regional IDs and 4 GB policy; New California separate. |
| `FalloutNV` / Epic | L | N | Mnl Epic/W | P11 → P20 | reuses family | Legacy lists multiple Heroic aliases; exact local edition/path, not region guessed from alias. |
| `ttw` / GOG base | — | N | Mnl GOG/W | P11 → P20 | reuses family | Conversion marker plus matching GOG NV base and user dirs. |
| `ttw` / Epic base | — | N | Mnl Epic/W | P11 → P20 | reuses family | Conversion marker plus actual Epic variant and matching tools. |
| `Fallout4` / GOTY and next-gen | L | N | S 377160/W | P11 → P20 | reuses family | DLC/BA2 variants and build-matched runtime; GOTY is not a separate install key. |
| `Fallout4` / GOG | L | N | Mnl GOG/W | P11 → P20 | reuses family | Separate INI root and edition/runtime inputs. |
| `morrowind_openmw` / distro | L | — | S/Mnl assets; Lnx | P12 → P21 | reuses family | Roles resolve actual XDG config/data and distinct launcher/engine. |
| `morrowind_openmw` / Flatpak | L | — | S/Mnl assets; Lnx | P12 → P21 | reuses family | Scoped sandbox/host access to bound assets, config and saves. |
| `morrowind_openmw` / AppImage launcher and engine | L | — | S/Mnl assets; Lnx | P12 → P21 | reuses family | Explicit matched pair or selected reviewed executable, no classic-launch fallback. |
| `morrowind_openmw` / Windows native | L (engine policy), upstream platform paths | — | S/Mnl assets; W | P12 → P21 | evidence gap | Windows Documents path, engine/config quoting and exact per-user Restore; distinct from source's Linux launcher. |
| `resident_evil_2` / `dx11_non-rt` | L | — | S 883710/W | P13 → P22 | reuses family | Actual branch and legacy hash/map, not a renderer toggle. |
| `resident_evil_3` / `dx11_non-rt` | L | — | S 952060/W | P13 → P22 | reuses family | Own branch and legacy hash/map. |
| `resident_evil_7` / `dx11_non-rt` | L | — | S 418370/W | P13 → P22 | reuses family | Own branch and legacy hash/map. |
| `resident_evil_4` / Separate Ways | L | — | S 2050650/W | P13 → P22 | reuses family | DLC package observable on the supported base build; verify its actual archive routing. |
| `monster_hunter_rise` / Sunbreak | L | M | S 1446780/W | P13 → P22 | needs named strategy | Expansion/build quest and package routing, G02. |
| `elden_ring` / Shadow of the Erdtree | L | — | S 1245620 + DLC 2778580/W | P14 → P23 | reuses family | Scoped entitlement, revision-matched assets and regulation. |
| `nightreign` / The Forsaken Hollows | L | — | S 2622380 + DLC 3531720/W | P14 → P23 | reuses family | Own entitlement and regulation, never ER merge. |
| `daggerfall_unity` / relocated native | L | M (Windows source only for runtime) | Mnl Lnx | P15/P18 → P24 | needs named strategy | Scope executable/data and `Mods` capture after relocation (G04). |
| `Hollow_Knight_Silksong` / native | L | M? | S 1030300/Lnx | P15 → P24 | reuses family | Native executable and exact pack; no imported Windows forced-load option. |
| `Hollow_Knight_Silksong` / Microsoft | L (save lead) | — | Mnl Microsoft/W | P15 → P24 | evidence gap | Confirm actual build/loader and WGS root independently, not from declaration alone. |
| `graveyard_keeper_2` / Steam | L (incorrect 1092790) | — | S 4358690 candidate/W | P15 → P24 | evidence gap | Publisher and save manifest agree; need actual install marker/loader evidence and a refusal for Inscryption, not fallback on wrong ID. |
| `inscryption` / native | L | — | S 1092790/Lnx | P15 → P24 | reuses family | `.x86_64` and checked native loader; competing legacy ID refused. |
| `inscryption` / Microsoft | L (save lead) | — | Mnl Microsoft/W | P15 → P24 | evidence gap | WGS and actual loader admission; Steam file save is not a substitute. |
| `Subnautica` / Epic | L | M | Mnl Epic/W | P15 → P24 | needs named strategy | `Jaguar`, independently observed install, modern/legacy loader and capture (G05). |
| `Subnautica` / historical QMods | — | M | S/Mnl; W | P15 → P24 | needs named strategy | QMods/SMLHelper version and routing vs BepInEx load; G05. |
| `Subnautica_Below_Zero` / Epic | L | M?¹ | Mnl Epic/W | P15 → P24 | needs named strategy | `Foxglove` alias and Below Zero build; G05. |
| `Subnautica_Below_Zero` / historical QMods | — | M | S/Mnl; W | P15 → P24 | needs named strategy | Own branch/wrapper and respective QMods path; G05. |
| `TCG_Card_Shop_Simulator` / Microsoft | L (save lead) | — | Mnl Microsoft/W | P15 → P24 | evidence gap | Verify store layout, actual BepInEx readiness and WGS independently. |
| `Valheim` / native client | L | M | S 892970/Lnx | P15 → P24 | reuses family | Checked wrapper mode and private ownership, no Windows launcher fallback. |
| `Valheim` / dedicated server | — | M (ID/loader routes) | S 896660 candidate; W/Lnx unproved | P15 → P24 | evidence gap | Resolve [server](https://steamdb.info/app/896660/info/) local manifest, executable/pack and start/capture; never infer client eligibility, G06. |
| `Valheim` / additional MO2 AppID | — | M (ID only) | S 1223920 candidate | P15 → P24 | evidence gap | Unresolved in this audit; don't classify it as a client or server without a manifest. |
| `v_rising` / dedicated server | L (client only), upstream workflow lead | — | S/Mnl; server runtime unproved | P15 → P24 | evidence gap | Exact server marker/pack and reviewed local server route; no client reuse without evidence. |
| `marvel_rivals` / Epic | — | — | Mnl Epic/W; external source only | P16 → P25 | evidence gap | Exact store/revision/publisher authorization before runtime, G07. |
| `oblivion_remastered` / Microsoft WinGDK | L (exclusion/save evidence) | M? | Mnl Microsoft/W | P16 + P11 → P25 | evidence gap | Steam handler rejects WinGDK content; no Steam roles, loader or WGS alias. |
| `Final_Fantasy_VII_Remake_Intergrade` / Epic | D (layout/save lead) | — | Mnl Epic/W | P16 + D → P25 | evidence gap | EOS account and actual executable/`End` mapping and FFVIIHook build. |
| `Final_Fantasy_VII_Remake_Intergrade` / Microsoft | D (save lead) | — | Mnl Microsoft/W | P16 + D → P25 | evidence gap | WGS is not a Steam file-based save or proof of modding. |
| `Final_Fantasy_VII_Rebirth` / Epic | D (external lead) | M? | Mnl Epic/W | P16 + D → P25 | evidence gap | Build-specific executable, user path and Reunion readiness; S 2909400 is not proof. |
| `Final_Fantasy_VII_Rebirth` / Microsoft WinGDK | D (external lead) | — | Mnl Microsoft/W | P16 + D → P25 | evidence gap | Observe GDK binary and package consumer; no inherited Steam Reunion. |
| `grandtheftautothetrilogy/gta3` / Steam | — | M (no ID) | S 1546970 candidate/W | P16 → P25 | evidence gap | [AppID](https://store.steampowered.com/app/1546970/) and inspected Liberty City install; release plugin admits installed marker, not this ID. |
| `grandtheftautothetrilogy/sanandreas` / Steam | — | M (no ID) | S 1547000 candidate/W | P16 → P25 | evidence gap | [AppID](https://store.steampowered.com/app/1547000/) and inspected San Andreas install. |
| `grandtheftautothetrilogy/vicecity` / Steam | — | M (no ID) | S 1546990 candidate/W | P16 → P25 | evidence gap | [AppID](https://store.steampowered.com/app/1546990/) and inspected Vice City install. |
| `Hogwarts_Legacy` / Epic | D (external lead) | — | Mnl Epic/W | P16 + D → P25 | evidence gap | Exact Phoenix path/loader and store/user data, not ordinary Steam variant. |
| `Hogwarts_Legacy` / Microsoft | D (save lead) | — | Mnl Microsoft/W | P16 + D → P25 | evidence gap | Reconcile reported WGS/account root and actual available install/build. |
| `Palworld` / PC Game Pass | D (external lead) | — | Mnl Microsoft/W | P16 + D → P25 | evidence gap | WinGDK, WGS and exact loader; no Win64 consumer default. |
| `Palworld` / dedicated server | D (external lead) | — | S/Mnl; runtime unproved | P16 + D → P25 | evidence gap | Separate server package/order, not selected client role (G09). |
| `Stalker_2` / Microsoft WinGDK | D (config rule) | — | Mnl Microsoft/W | P16 + D → P25 | evidence gap | Verify executable/package independently of declared `Saved/Config/WinGDK`. |
| `baldurs_gate_3` / Patch 6 | L | — | S 1086940/W | P17 → P26 | needs named strategy | Parallel `ModOrder`, actual header/campaign; no native Deck. |
| `baldurs_gate_3` / Patch 7 | L | M? | S 1086940/W | P17 → P26 | needs named strategy | Ordered `Mods`, actual header/campaign and curated-vs-local boundaries. |
| `baldurs_gate_3` / Patch 8 native Deck | L | — | S 1086940/Lnx | P17 → P26 | needs named strategy | Hotfix introducing native exe, scoped XDG `Mods`/Public; separately qualify bg3le, no DWrite or prefix reuse. |
| `baldurs_gate_3` / GOG | — | M? | Mnl GOG 1456460669/W | P17 → P26 | evidence gap | Public store/build evidence is not packaged MO2 registration or P29 runtime; selected appdata/prefix only. |
| `divinityoriginalsinenhancededition` / GOG | — | M | Mnl GOG 1445516929 / 1445524575/W | P18 → P26 | needs named strategy | Match actual edition/build and Documents Mods mapping, G11. |
| `divinityoriginalsinenhancededition` / native Linux | Save evidence only | M (Windows layout) | S 373420/Lnx | P18 → P26 | evidence gap | Native user path and package mapping; no Windows Documents emulation. |
| `cyberpunk_2077` / GOG | L | M | Mnl GOG 1423049311/W | P18 → P27 | needs named strategy | Distinct launcher and scoped REDmod cache/runtime. |
| `cyberpunk_2077` / Epic | L | M?¹ | Mnl Epic/W | P18 → P27 | evidence gap | Exact installed revision, launcher and reviewed REDmod DLC/tool. |
| `kingdom_come_deliverance` / GOG | — | M | Mnl GOG 1719198803/W | P18 → P27 | needs named strategy | Edition marker, checked package/version and order ownership. |
| `kingdom_come_deliverance` / Epic | L | M | Mnl Epic/W | P18 → P27 | needs named strategy | Exact Epic binary and its own order/write scope. |
| `dragon_age_origins` / regular | — | M | S 17450/W | P18 → P27 | needs named strategy | Regular installation and distinct DLC/offer registry baseline. |
| `dragon_age_origins` / GOG Ultimate | L (candidate) | M | Mnl GOG 1949616134/W | P18 → P27 | needs named strategy | Verify edition, exact binary and existing Documents XML. |
| `dragon_age_origins` / EA | L (candidate) | M | Mnl EA 70377 / 70843/W | P18 → P27 | evidence gap | Exact edition and ownership; identifiers are not authority to generate vanilla registries. |
| `the_sims_3` / EA 1.69 | L | — | Mnl EA/W | P18 → P27 | needs named strategy | `TS3.exe` vs Steam TS3W, real EA launcher and authored framework. |
| `the_sims_4` / Origin or EA | L | M | Mnl EA/W | P18 → P27 | needs named strategy | Origin manifest/EA marker and actual localized user roots; launcher isn't Play. |
| `witcher_3` / Steam GOTY and classic/next-gen | L | M | S 499450 candidate or 292030/W | P18 → P27 | needs named strategy | 499450 historical declaration; exact local AppID, 4.x revision and DX11/DX12 list effects. |
| `witcher_3` / GOG classic/next-gen | L (build policy) | M | Mnl GOG/W | P18 → P27 | needs named strategy | MO2 lists 1640424747/1495134320/1207664663/1207664643; select actual edition before renderer-specific writes. |
| `No_Man_s_Sky` / GOG and legacy flat Pak | L | M | Mnl GOG 1446213994/W | P18 → P27 | needs named strategy | Use witnessed modern named settings or older flat Pak/sentinel, never both by default. |
| `Project_Zomboid` / native | L | — | S 108600/Lnx | P18 → P27 | needs named strategy | Build 41 vs 42 and explicit `-cachedir`; no sibling Windows prefix. |
| `Stardew_Valley` / GOG | L (loader policy) | M | Mnl GOG 1453375253/W | P18 → P27 | needs named strategy | Independently verify store executable/loader and saves; no Steam client substitution. |
| `Stardew_Valley` / native | L | — | S 413150/Lnx | P18 → P27 | needs named strategy | Exact native Steam/SMAPI choice and scoped config/capture. |
| `Prey_2017` / GOG | L | — | Mnl GOG/W | P18 → P27 | needs named strategy | `x64-GOG/Release`, correct separate user root and Mooncrash identity, G14. |
| `Prey_2017` / Epic | L | — | Mnl Epic/W | P18 → P27 | needs named strategy | `x64-Epic/Release` and exact authored Pak/owned DLC routing, G14. |
| `Prey_2017` / Mooncrash | L | — | S/Mnl; W | P18 → P27 | needs named strategy | `Whiplash` evidence plus separate package witness; same base registration, G14. |
| `Monster_Hunter_World` / Iceborne | D | M | S 582010/W | D → P28 | data-only | Stock expansion plus exact `nativePC` and reviewed Loader package, not Rise. |
| `The_Witcher` / GOG Enhanced | D | M | Mnl GOG 1207658924/W | D → P28 | data-only | Exact install and case mapping; no inference from Steam package. |
| `dungeonsiege1` / GOG | — | M | Mnl GOG 1142020247 candidate/W | P18 → P28 | evidence gap | Release ID reused by both plugin sources; selected I executable/resources mandatory. |
| `dungeonsiegeii` / GOG | — | M | Mnl GOG 1142020247 candidate/W | P18 → P28 | evidence gap | Same ID, different install, own II marker. |
| `kerbalspaceprogram` / Making History | — | M | S 220200 + DLC 283740/W | P18 → P28 | reuses family | DLC isn't a separate install; observe in selected `GameData` layout. |
| `kerbalspaceprogram` / Breaking Ground | — | M | S 220200 + DLC 982970/W | P18 → P28 | reuses family | Distinguish authored DLC tree from a deployable mod. |
| `msfs2020` / Microsoft Store | — | M (Steam config lane only) | Mnl Microsoft/W | P18 → P28 | evidence gap | Separate scoped config path/package layout, no fallback into official content (G18). |
| `starwarsempireatwar/base` / GOG | — | M | Mnl GOG 1421404887/W | P18 → P28 | reuses family | Base exe/data even though product ID is shared with expansion. |
| `starwarsempireatwar/foc` / GOG | — | M | Mnl GOG 1421404887/W | P18 → P28 | reuses family | Expansion exe/data and sibling isolation despite shared ID. |
| `control` / GOG Ultimate | — | M | Mnl GOG 2049187585/W | P18 → P28 | needs named strategy | Actual renderer/loader and assets; G20. |
| `control` / Epic | — | M?¹ | Mnl Epic/W | P18 → P28 | evidence gap | `calluna` in pinned source only; actual edition/allowed loose-loader route required. |
| `dragonage2` / EA or Origin | — | M | Mnl EA/W | P18 → P28 | reuses family | Account and edition-specific user root, not DAO files. |
| `darkestdungeon` / GOG | — | M | Mnl GOG/W | P18 → P28 | evidence gap | Packaged `1719198803` is also KCD's GOG ID in the same package; newer code says `1450711444`. Verify actual product/layout; never infer from old ID. |
| `dragonsdogma` / GOG | — | M | Mnl GOG 1242384383/W | P18 → P28 | reuses family | GOG executable/`nativePC` and saves, no DD2 fallback. |
| `mirrorsedge` / GOG | — | M | Mnl GOG 1893001152/W | P18 → P28 | reuses family | Retail versus GOG settings/data scope. |
| `vampirebloodlines` / GOG | — | M | Mnl GOG 1207659240/W | P18 → P28 | needs named strategy | Own patched/unpatched launch and scoped config initialization, G17. |
| `witcher2` / GOG | — | M | Mnl GOG 1207658930/W | P18 → P28 | reuses family | Exact installed Enhanced build, `CookedPC` and saves. |
| `zeusandposeidon` / GOG | — | M | Mnl GOG 1207659039/W | P18 → P28 | reuses family | Actual base/expansion scenario tree, no shared-ID inference. |

¹ Registration is packaged; only this store declaration is newer in MO2. A legacy declaration can still independently supply a scope lead. Publisher store pages and family research corroborate some additional builds and distributions, not their package effects or availability.

## Unverified registrations and exclusions

Nine source-only MO2 registrations overlap admitted **legacy** rows: `baldursgate3`, `finalfantasy7rebirth`, `kingdomcomedeliverance2`, `oblivion_remaster`, `readyornot`, `schedule1`, `silksong`, `sts2`, `x4`. Their `M:?` references above don't extend admitted behavior. The remaining source-only title rows below have **no admission basis**. Proposed batch only if a matching release/registration trace (and an owner-approved feature split where needed) lands later; none contributes to dispatch sizes. Keep closely related save/tool references outside scope unless they become registrations.

| Canonical key — title/edition | Legacy | MO2 | Store/runtime | Would consume | Status | Missing witness |
|---|---|---|---|---|---|---|
| `Fallout4London` — Fallout: London | Heroic `Fallout_London` alias only | N:fallout4london? | GOG 1897848199 conversion lead; FO4 S 377160 not proof | P11 → P20 | evidence gap | No compiled legacy class, no native DLL in inspected MO2 release; actual conversion marker/store identity, config and runtime. |
| `darksouls2sotfs` — Dark Souls II: Scholar of the First Sin | — | M:darksouls2sotfs? | S 335300/W | P14 → P23 | evidence gap | Find matching MO2 artifact/registration; if admitted prove x64 `Game` and active loose path, not DS2/modern loader. |
| `dispatch` — Dispatch | — | M:dispatch? | S 2592160/W | P16 → P25 | evidence gap | Released plugin/runtime and actual `Dispatch/Content`/Pak/user mapping. |
| `fantasylifei` — Fantasy Life i | — | M:fantasylifei? | S 2993780/W | P16 → P25 | evidence gap | Released plugin/runtime plus `Game/Content`/Pak mapping and profile/account scope. |
| `silenthill2` — Silent Hill 2 remake | — | M:silenthill2remake? | Mnl GOG 1225972913 / 2051029707/W | P16 → P25 | evidence gap | Released plugin/runtime and exact `SHProto` roles, GOG edition and consumer evidence. |
| `batmanarkhamcity` — Batman: Arkham City | — | M:arkhamcity? | S 200260/W | P18 → P28 | evidence gap | Released plugin/runtime, actual GOTY marker, `BmGame`, exact user/renderer. |
| `batmanarkhamcity` / GOG | — | M:arkhamcity? | Mnl GOG 1260066469/W | P18 → P28 | evidence gap | Released plugin/store-specific executable/user roots. |
| `batmanarkhamcity` / Epic | — | M:arkhamcity? | Mnl Epic `Egret`/W | P18 → P28 | evidence gap | Released plugin/store-specific executable/user roots. |
| `Borderlands` — Borderlands GOTY (original) | — | M:borderlands1? | S 8980/W | P18 → P28 | evidence gap | Released plugin/runtime and original root/package rules; Enhanced is not evidenced by this exe. |

- `games/quarantine/game_masseffectlegendary.py` is outside the official loader census. Exclude Mass Effect Legendary Edition; no replacement community plugin. Dark Souls Remastered, Dark Souls II base, Dark Souls III, Armored Core VI, Divinity: Original Sin II (both editions), and other titles referenced only by a save manifest, loader wiki, Nexus/Vortex or a store listing are not registrations at these pins. A registered base product is not evidence for separately installed expansions, ports, remakes or standalone conversions.
- Exclude BG3 `CheckForLsLibUpdates`, `ReparsePakMetadata` and `ConvertJsonsToYaml`, plus non-game native base, installer, LOOT, extractor/archive and preview plugins. This excludes upstream plugins, not independent already-approved Marduk file formats or BG3 behavior. No third-party plugin host, provider synchronization, tool download, copyrighted assets, scripted FOMOD, arbitrary workarounds or byte-identical upstream mechanisms are introduced here. No automatic non-Steam discovery, protected/online bypass, anti-cheat modification, or claims about unrun OS/store/package routes.

## Feature gates before catalogue dispatch

The table distinguishes missing typed behavior from qualification, data and tooling work. Open a bounded feature brief only for a demonstrated missing effect; existing generic journal/launch/config lanes own actual mutations and native qualification. If an effect is required but not safely supportable, hold that row/route for the owner; do not silently narrow parity or implement it during a descriptor packet.

| Gate | Affected title(s)/batch | Smallest addition or ruling |
|---|---|---|
| G01 — same-root ownership | Morrowind classic/OpenMW (P20/P21); conversion or bundled-title variants sharing one physical install (P20/P25/P28) | No new coordination protocol. Keep refusal until owner approves reuse. If retained, allow separately selected registrations with one physical mutation owner and freeze wrong-owner/stale/Restore oracles; all independent roots proceed. |
| G02 — RE structured quests | Monster Hunter Rise and Sunbreak (P22) | Add a checked, title-scoped typed route distinguishing loose quest JSON from a `quests` unit. Reuse P13's plan/Restore; do not introduce a JSON editor or assume all RE titles consume quests. |
| G03 — original Sekiro loader | Sekiro (P23) | First establish if the packaged `mods/` scope needs this original loader on the reviewed build. If required, add one scoped local loader intent with exact version, mod path and reviewed offline execution. No generic ME2 or EML fallback. |
| G04 — DFU scoped order/settings | Daggerfall Unity (P24) | P15 BepInEx cannot satisfy `dfu_mods_json.py` order. Add an opt-in `.dfmod` metadata/identity and dependency check that plans scoped `Mods.json` order from reviewed units, retaining original bytes and separating native relocated user settings/capture. No general Unity bundle editor. |
| G05 — historical QMods | Subnautica / Below Zero (P24) | MO2's packaged checker/mapping distinguishes QMods from BepInEx and their private output. Add an explicitly selected QMods lane using existing checked root/package helpers; exactly one branch for a reviewed build and loader, no file-name fallback across branches. |
| G06 — Unity wrapper, server, source profiles | Valheim; V Rising server lead (P24) | P15 can plan a native wrapper; prove ownership/reversal of Valheim's wrapper mode, including physical placement if retained. Servers stay blocked until exact product manifests, wrappers and output scopes are witnessed; reuse P15 where those match. Hexium is source/community and profile provenance (`src/Thunderstore/{profile_install,r2_profile}.py`), not a new loader; witness existing local source/import lane separately, and leave acquisition to its owner. |
| G07 — allowed runtime | Marvel Rivals, Master Duel (P25/P28); any other protected/online row | No workaround or implementation split that changes protection. Require evidence of permitted route or retain the runtime block; owner rules on dropped scope. Static planning and refusal fixtures are not Play evidence. |
| G08 — witnessed Pak precedence | FFVII Remake Intergrade (P25) | Test whether P16's ranked placement preserves the packaged plugin's effective order; if not, add a build-scoped ordering policy for eligible standalone Paks only, without renaming or splitting IoStore/Blueprint units. |
| G09 — separate UE consumers | FFVII Rebirth, Palworld, Hogwarts Legacy, The First Berserker: Khazan (P25) | Reuse P18 `ue_consumers` for Steam PalSchema/SwapJSON and Rebirth Reunion; missing witness is exact package/build and activation, not a new strategy. Prove Hogwarts `.uplugin` consumer and Khazan Simple Loader independently; add only a checked consumer-specific package identity/path/readiness rule if the existing typed lane cannot express it. Palworld dedicated `ActiveModList` is a separate server route, not client policy; hold absent scope evidence. |
| G10 — inspected packages, journals and scoped tool effects | Baldur's Gate 3 (P26) | P17 plans from validated metadata and LSX state. Retain bounded LSPK/index/meta parsing, exact LSX roundtrip and a reviewed journaled PAK + list apply/Restore through existing lanes. If independently evidenced, add separately reviewed extender/replacer/editor workflows; never admit them as ordinary archive placement or import MO2 helpers. |
| G11 — Original Sin EE dual roots | Divinity: Original Sin EE (P26) | Map explicitly selected `DOCS_MOD` packages to the scoped Documents Mods role and ordinary payload to install `Data`, preserving package units and restoring both; use existing P18 placement if it can express both targets. No BG3 list generator or automatic `.pak` converter. |
| G12 — named supplementary tools | Darktide, Dragon Age: Origins, Hades II, The Sims 3, The Witcher 3, Stardew Valley (P27); Cyberpunk 2077 if optional forced loads cannot use existing intent | Verify the existing typed P18 plan first. Add only missing named intents: reviewed Darktide patcher/update recovery distinct from mod order; DAO exact accepted archive/registry serializer/options and external-baseline checks; Hades II reviewed RoM bootstrap/companion and alternate build; Sims 3 external importer/cache and authored framework; Witcher 3 scoped Script Merger output; Stardew reviewed SMAPI installer/launch and orphan settings capture. Loader selection, import, private output and a physical effect have independent evidence. Never execute a staged package script or use shared overwrite as ownership. |
| G13 — GPAK | Mewgenics (P27) | Bounded `resources.gpak` reader/writer and build-bound repack: verify selected original, reopen output and verify its complete manifest, then publish via retained-original transaction. No broad archive extractor. |
| G14 — CryEngine Pak routing | Prey (2017), including Mooncrash (P27) | P18's layout check alone does not cover legacy `prey.py:124–162`. Add a read-only, build-bound Pak membership classifier over exact base/DLC manifests; ambiguous packages require explicit reviewed route. Reuse the checked game role for `Whiplash/GameSDK/Precache`, not Unreal Pak logic. |
| G15 — local definition tools | Tool-bearing definitions in P25/P28; notable separate tools: Bloons TD 6/Schedule I MelonLoader, both KOTOR patch installers, My Summer Car MSCLoader, Monster Hunter World Stracker's Loader, NieR Special K, PAYDAY 2 SuperBLT, Slime Rancher SRML, Star Wars Outlaws Snowdrop loader, FFXII file/Lua loaders | Data declarations are not checked tool intents. Retain ordinary file placement independently; use one locally versioned, exact build-scoped intent per evidenced tool and journal resulting target writes. Reuse P15/P16 readiness for their actual loaders. If unsupported, recognize and refuse automatic/plain import of the distinct executable installer. No online acquisition here. |
| G16 — MechWarrior native mod units | MechWarrior 5: Mercenaries (P28) | First obtain native marker, exact unit metadata and actual ordering witness. Add only a native unit/order strategy if required; keep declared `MW5Mercs/Mods` simple placement separate. |
| G17 — checked first-use setup | Black & White 2 and Battle of the Gods, Vampire: Bloodlines (P28); GTA Definitive editions (P25) | Preserve useful result without side effects during browsing: typed reviewed launch in place of auto-created batch files; read-only classification in place of renaming saves; create only missing scoped CFGs or reviewed directories and retain originals when applicable. Existing P8/P9 mechanisms first; require explicit owner ruling before dropping perceived workflow. |
| G18 — derived external roles | MSFS 2020 and Master Duel (P28) | Explicit external-root review: bounded `InstalledPackagesPath` parse for `Community`; select the exact LocalData account independently from AssetBundle install mapping. Do not use an arbitrary first sibling, fallback or Official package directory. |
| G19 — physical sentinel | STALKER Anomaly (P28) | Prove runtime requires the separate physical sentinel and exact scope; any absent-file creation must be reviewed and journaled independently of private overlays. Reuse checked argv and `appdata` roles; no install-tree setup on enumeration. |
| G20 — Control loose-loader choice | Control (P28) | Before enabling a special route, prove the launcher vs DX11/DX12 and effective consumer. Reuse an approved local tool/loader intent where expressible; otherwise one per-variant allowed loader role, no unconditional forced library loads. |
| G21 — definition dialect | **All 52 `D` rows** (P25/P28) | Strict `GameDefinitionDocument` v1 is not legacy JSON. Freeze a reviewed per-definition translation and diff of its routes before dispatch, using P16/user-role policy or more constrained existing capabilities first. A bounded addition is needed where a retained route cannot be expressed (not drop fields, normalize away differences, or add raw path settings). For example: KOTOR alone has `flatten_contents`; X4 alone has an executable alternate and install prefix; The Witcher/X4 declare capture whitelist; 25 definitions have `to_prefix` (bind a named platform role, not a literal Wine path), 44 declare `flatten`, 30 `include_siblings`, 24 companion extensions, and 23 `loose_only`. Keep first-match, scoped ownership and each affected row's separate package witness. |
| G22 — existing family effect proof | All applicable P20–P27 rows | The pure P11/P13/P14/P16/P17/P18 planners are not archive codecs, patchers or owned deployment implementations. Before affected special routes dispatch, freeze missing format/tool and byte-level witnesses: exact BSA/BA2/INI/timestamp and extender conversion scopes (P11), RE archive/hash/loose/invalidation and rollback (P13), ER regulation reader/reopen on exact revisions (P14), and Unreal/BG3/other actual consumer effects. Reuse the milestone-specific archive/tool and deployment owners; no common archive format or capability inferred from `.pak`. |

## Batch size and handoff

The title tables above are the exact manifest; each is grouped by its effect where more than one review slice is needed. Counts are **dispatch-candidate base keys**, not store/edition witness counts, release-backed play counts, or a promise that a blocked route is ready. All required gates above apply before dispatch.

| Batch | Base keys | Review slice counts in table order | Additional entry gates |
|---|---:|---|---|
| P20 | 17 | 6 + 11 | P11; G01 and G22 where applicable |
| P21 | 1 | 1 | P12 + P8; G01 |
| P22 | 12 | 12 | P13; G02 and G22 |
| P23 | 4 | 4 | P14; G03 and G22 |
| P24 | 16 | 6 + 10 | P15 + mapped P18; G04–G06 and Steam identity correction |
| P25 | 37 | 12 + 12 + 7 + 6 | P16 + mapped P10/P11/P18; G07–G09, G15, G17, G21/G22 |
| P26 | 3 | 3 | P17 + scoped P3/P8/P18; G10–G11 and G22 |
| P27 | 22 | 12 + 10 | P18 + applicable P7–P9; G12–G14 and G22 |
| P28 | 57 | 11 + 10 + 12 + 12 + 12 | P3/P10/P18; G07, G15–G21 |
| **Total** | **169** | | |

Union arithmetic: 72 release-payload-backed legacy built-in candidates (including the blocked Graveyard Keeper 2 Steam route), plus 52 published definitions, plus 45 MO2-only keys. Of MO2's 76 packaged registrations, 31 overlap legacy code or definitions. One of those, Fallout 3, supplies both legacy regular and GOTY rows; it remains one **source** registration. Source-only MO2 leads and variant rows do not add dispatch keys. Count Black & White 2's two selectable editions, both Empire at War registrations, and the three separate GTA binaries once per edition/registration, not once per shared store or Nexus label.
