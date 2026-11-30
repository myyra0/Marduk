# P24 — Unity catalogue oracle

2026-11-30. The draft uses the executable and store identities from [P15](game-family-unity-bepinex.md#pinned-local-references) and the [P24 roster](game-roster.md#p24--unity-and-loaders-p15-p18-for-platform-specific-helpers). For Daggerfall Unity, the pinned `daggerfall_unity.py` standalone detector uses `DaggerfallUnity.x86_64`; Steam 1812390 is the DOS game, not this player. The manual row freezes the native marker only, not the `ARENA2` location or a Windows player. No external code, binary, asset or fixture was reused.

Schema 1 has one installation target and one in-root launch program per row. Steam rows here identify the Windows-format release only; native Inscryption, Silksong and Valheim players are not alternate markers on those rows. Store selection plus the exact install-root regular-file marker checks layout, not executable bytes, build, backend or pack. The Graveyard Keeper 2 manual row is identity-only; Steam 1092790 belongs to Inscryption, and candidate 4358690 is not admitted pending a positive install witness.

Rows with `files` use the install directory as the data root. An already-structured user-supplied package places `BepInEx/core/…` and `BepInEx/plugins/…` unchanged through [generic file Deploy and Restore](../contracts/m2-deployment-and-launch.md). `in_root` routes to the named vanilla executable; the user supplies and configures any matching loader. No automatic pack selection, wrapper stripping, path reshaping, bootstrap ordering, Doorstop or Proton override configuration, or BepInEx readiness checks are added. BepInEx plugins are file paths, not catalogue plugin-list capability. No new settings, saves, archive reads, tools or installers. All 50 wire rows remain `not_evaluated`.

## Blocked or limited

| Title | Declared lane | Remaining evidence or strategy |
|---|---|---|
| Daggerfall Unity | Manual identity; no Deploy or Play | [G04](game-roster.md#feature-gates-before-catalogue-dispatch): relocated data, `.dfmod`, `Mods.json` and private capture; not a BepInEx title. |
| Subnautica, Subnautica: Below Zero | Separate Steam identities and generic Deploy; no Play | [G05](game-roster.md#feature-gates-before-catalogue-dispatch): distinguish each exact build's QMods/SMLHelper and BepInEx routes, with no cross-branch fallback. Epic layouts are separate. |
| Valheim | Steam Windows-format client identity and generic Deploy; no Play | [G06](game-roster.md#feature-gates-before-catalogue-dispatch): native wrapper mode, compatibility load and ownership. Server identities and Hexium source effects are not client admission. |
| Graveyard Keeper 2 | Manual identity; no Deploy or Play | Actual install, Steam manifest, build and pack evidence; no Inscryption AppID or executable alias. |

Microsoft variants, native/dual-depot selection, dedicated servers (including V Rising), title-specific pack and adjunct policy, provider dependencies, private config/capture and save binding remain separate. Neither the draft nor the fixtures qualify any real game, loader, Windows, native Linux or Steam/Proton runtime; installed qualification remains with P29.

## Synthetic witness

`crates/games/tests/unity_catalogue.rs` pins the declared identities and capabilities, and rejects alternate-player, sibling, nested, directory and loader-only markers. `crates/workspace/tests/unity_adapter.rs` uses a synthetic Risk of Rain 2 Steam install and an opaque two-member ZIP. It checks exact install-root destinations, retained original core and active generation across reopen, Restore of displaced bytes and removal of the added plugin. After Restore, Play uses the same profile's staged members in a private view and passes the exact vanilla executable to a synthetic runtime that only records argv. Wrong AppID, sibling executable and a misplaced executable with a loader tree refuse; no game, loader or Proton binary runs.

## Freeze verification

Linux at parent `16f1d59`, after cleaning the games and workspace packages: four games assertions red (schema, registry order and two catalogue witnesses) and four workspace assertions red (two wire goldens and two Risk of Rain 2 witnesses). With `--no-fail-fast`, 318 other games tests and 28 targeted workspace tests passed, including title dispatch and the P22/P23 adapters. TypeScript, all 369 frontend tests and Rust formatting passed.

The schema assertion exposes the bundled loader's use of the lowercase-only local definition key parser. P24 needs exact mixed-case built-in keys without weakening local definition validation or folding lookups. In a disposable source copy, accepting ASCII mixed case in bundled keys and registering the draft made the P24 witnesses pass without workspace effects or title-key dispatch. Neither change is in this freeze.
