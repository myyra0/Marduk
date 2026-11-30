# P23 — FromSoftware catalogue oracle

2026-11-30. This freezes four descriptor rows and synthetic acceptance tests, not live registration or native qualification. [P14's pinned evidence](game-family-fromsoftware.md#catalogue-inputs-not-admissions) supplies the executable and Steam identities. Its MO2 Basic Games evidence covers PTDE's `DATA/` and Sekiro's `mods/`; the MO2 core checkout does not supply a loader for either. No external code, tools, assets, or game bytes were reused.

| Key | Steam AppID | Install-relative executable marker | Structured input | Managed Play |
|---|---:|---|---|---|
| `darksouls` | 211420 | `DATA/DARKSOULS.exe` | `DATA/…` for a separately prepared loose install | `in_root`, exact vanilla executable |
| `sekiro` | 814380 | `sekiro.exe` | `mods/…` | `in_root`, exact vanilla executable |
| `elden_ring` | 1245620 | `Game/eldenring.exe` | `mod/…` | `none` |
| `nightreign` | 2622380 | `Game/nightreign.exe` | `mod/…` | `none` |

The draft declares Windows binaries and Steam selection. Admission requires a regular file at the install-relative marker, using the platform's case-insensitive lookup. A shared protected stub, sibling executable, or flattened layout is not a substitute. This does not authenticate the executable bytes, build, or DLC. All four declare `files` Deploy with the install directory as the data root. Already-structured archive paths go unchanged through the [generic journal lane](../contracts/m2-deployment-and-launch.md); the catalogue does not unpack or activate them. Settings, plugins, saves, packed reads, tools, and installers stay off. The 34-entry wire golden keeps `not_evaluated` availability.

## Synthetic witnesses

`crates/games/tests/fromsoftware_catalogue.rs` fixes display names, Steam IDs, markers, and capabilities, and checks binding against sibling, stub, misplaced, and directory decoys. The schema oracle requires slash-delimited relative paths for nested markers and the PTDE launch program, while refusing absolute paths, traversal, empty components, and backslash spellings. The binders already walk nested paths; the current bundled JSON loader rejects them before binding.

`crates/workspace/tests/fromsoftware_adapter.rs` fixes the Elden Ring archive paths `mod/regulation.bin` and `mod/parts/…`, checks deployed bytes and the active journal generation across reopen, and checks that Restore recovers the displaced file, removes the added member, and leaves `Game/regulation.bin` and the executable untouched. Separate Steam decoys cover wrong app ID, sibling executable, and missing nested executable. The PTDE fixture refuses a root-level substitute after the nested executable is removed, then records the exact managed argv with the nested executable restored. Elden Ring and Nightreign advertise no managed mode and refuse Play before creating a launch record, even with a synthetic Steam runtime. The runtime records arguments without running an executable, loader, or Proton.

## Deferred

- **Asset and loader routing:** [P14's typed planning](game-family-fromsoftware.md#freeze-boundary) remains separate. Selected package roots, flat-asset routing, DLL/proxy rules, active-loose checks, and loader provisioning have no new workspace effects. Establish PTDE loose readiness independently and confirm Sekiro's actual `mods/` consumer ([G03](game-roster.md#feature-gates-before-catalogue-dispatch)); Sekiro's vanilla Play is not a loader readiness claim.
- **Elden Ring and Nightreign Play:** keep `none` until each title's Mod Engine 3 components, build and runtime binding, and reviewed protection/offline policy are qualified. Do not substitute a protected stub or fall back to vanilla, a sibling loader, or a different launch route.
- **Regulation and capture:** placing a binder is not merging it. Elden Ring still needs exact vanilla/historical basis checks, checked PARAM/CSV conversion and publication; Nightreign has no Elden Ring merge route. FromSoftware-specific capture and cleanup need an owned private run scope with verified retention and Restore. Saves and DLC need title/account/build evidence separately.
- No real install, game-byte, Steam/Proton, loader, or Windows runtime evidence. Linux fixture results do not qualify other paths; native qualification remains with P29.

## Freeze verification

Linux at parent `29587bb`: four games assertions red (schema, two catalogue witnesses, registry order); six workspace assertions red (four adapter witnesses, wire key order and fixture equality). With `--no-fail-fast`, the remaining 315 games checks and 24 targeted workspace checks passed, including P14 policy, P22 adapter and title dispatch. TypeScript, 369 frontend tests and Rust formatting passed.

In a disposable source copy, registering the draft and allowing slash-delimited relative marker and program paths made the catalogue, adapter and wire witnesses pass without a new workspace effect or title dispatch. The scratch changes are not part of this freeze.
