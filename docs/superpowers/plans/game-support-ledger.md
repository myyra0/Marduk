# Game support refactor: packet ledger

Progress and rulings only. Proof lives in the frozen tests, contracts and
`docs/research/` records.

| Packet | Status | Evidence |
|---|---|---|
| P1 — Stage 2 audit | Complete | Read-only audit at `68094f9`: `title_capabilities` 4/4, `games_catalog` 2/2, `m2_settings` 35/35, `m3_openmw_route` 5/5, `m3_openmw_route_safety` 6/6. Port is faithful for the two built-ins; deltas below. |
| P2 — Independent typed engine routes | Dispatched | Closes: managed mode derived from deploy instead of launch; settings availability keyed on deploy; `plugin_file` empty-string panic path; no injectable matrix oracle. `m3_openmw_route` oracle sha256 `bbd7ca1c…`, strengthened (not weakened) so the OpenMW settings blocker code is pinned to `UnsupportedTarget`; `plugin_file` now keys on the plugin capability alone, the INI prerequisite staying with `selected_settings_paths`, and the generic settings blocker message no longer names Steam or one title. |
| P3 — Checked layout, marker and Steam identity | Accepted (`b197f6c`) | Install/Child/Alternatives layout, scoped marker groups, multi-AppID scan/dedupe, schema v18 AppID persistence with v17 backfill, same-pair conflict refusal; Sol final no blockers. Windows runtime unverified. |
| P4 — Catalogue and generic onboarding surface | Accepted (`05d5b47`) | Stateless `games` command, generated wire enums/fixtures, strict TS parser, pure action state, title-scoped scan/picker/setup with cross-title refusal. |
| P5 — Catalogue onboarding and reviewed Play | Accepted (`7f11e56`) | Catalogue onboarding (Steam/manual, config step only when needed), one setup review, fail-closed Play, one combined external-play apply that validates both reviews before writing, duplicate Steam labels, partial-bind dead end closed. |
| P10 — Selected data-only definitions | Accepted (`fe5ba7f`) | Exact source/key/digest pin, data-only capability mapping, collision/drift refusal, reviewed switching, nested paths, candidate identity binding; 23 witnesses. Descriptor cache never evicts (accepted limitation). |
| P9 — Optional sockets and dispatch guard | Accepted (`fd62632`) | Independent gates for plugins/saves/archives/tools/installers; Skyrim policy behind games adapters; guard scans Rust/TS/Tauri/CLI/archive with exact exemptions and a negative fixture. |
| P8 — Journaled config write and Restore | Accepted (`4367370`) | Durable pre-publication record, schema v20, open reconciliation, atomic Restore exchange, drift/unproven refusal, rebind guard, FIFO nonblock; P8 11, safety 8. Windows runtime unverified. |
| P7 — Generic config and external-launch lanes | Accepted (`1b0af4d`) | `config_deploy`/`external_launch` capability dispatch; OpenMW format/argv in `games/features/openmw`; OpenMW-named workspace modules removed; architectural + behaviour oracles green. |
| P6 — Generic desktop cutover | Accepted (`cd220ef`) | OpenMW Settings tab/commands removed; capability-driven tabs/menu/keyboard, Paths config rebinding, save/restore/content-list edge cases, inert shell and shared modal Escape. Accepted residual: toasts paint under the modal backdrop. |

| P11 — Bethesda/Gamebryo family | Accepted (`c2366c8`) | Research in `docs/research/game-family-bethesda.md`; classic/modern plugin text, timestamp/plain/INI order, TES4 headers, CCC, archive candidates, invalidation plans, edge-case witnesses. Behavioural only; no runtime evidence. |

| P12 — OpenMW family | Accepted (`62ed964`) | Research in `docs/research/game-family-openmw.md`; variant gate, nested data candidates, BAIN boundary, user data roots, reviewed-engine launch; 10 witnesses. Production wiring deferred. |

| P13 — RE Engine family | Accepted (`237b2e2`) | Research in `docs/research/game-family-re-engine.md`; package routing, edition/DLC/build gates, RT/TEX remap, loose/pak order, natives invalidation, loader readiness, user roots; 13 witnesses. No byte-level PAK/TEX wiring. |

| P14 — FromSoftware family | Accepted (`56f78ce`) | Research in `docs/research/game-family-fromsoftware.md`; member/DLL routing, per-title policy, variant gates, installer-scoped loader readiness, regulation merge, account roots, capture; 20 witnesses. Pure policy only. |

| P15 — Unity/BepInEx family | Accepted (`618751e`) | Research in `docs/research/game-family-unity-bepinex.md`; 15 legacy handlers, package/loader/variant gates, install lanes, dependency pins, user roots, config capture; 33 witnesses. Pure policy. |

| P16 — Unreal family | Accepted (`7ef53bd`) | Research in `docs/research/game-family-unreal.md`; pak/IoStore/sig units, UE4SS/Blueprint gates, exact loader paths, destination claims, account validation; 30 witnesses. Oracle correction restored the research project root. |

| P17 — Larian/Pak family | Accepted (`407eb62`) | Research in `docs/research/game-family-larian.md`; variant/root gates, package/install, scoped modsettings, extender; 32 witnesses incl. inactive-adventure and GOG/Proton fixes. |

| P18 — Named local strategies | Accepted (`6e3a019`) | Research in `docs/research/game-family-local-strategies.md`; 17 named strategies, family reuse, scoped placements/intents/reversal, trust-boundary refusals, deterministic order, strict UTF-8; 65 witnesses. |

| P19 — Roster pin and batch map | Complete (docs `fd41a8e`) | `docs/research/game-roster.md`: 72 legacy candidates + 52 definitions + 92 MO2 registrations -> 169 catalogue candidates + 103 variant rows; 16 source-only unverified; nine batch sizes 17/1/12/4/16/37/3/22/57 and missing-feature map. Scope ruling recorded. |

| P20 — Bethesda catalogue batch | Accepted (`172f6b8`) | 17 descriptors + Skyrim SE/OpenMW registered (18 live keys); capability matrix aligned to implemented readers/launchers; 24 save rows; blocked routes typed (Enderal settings, Starfield Play, F76, v103/TES3/v2-v3 BA2). Evidence `not_evaluated`; no native run. |

| P20-data — Data-driven catalogue | Accepted (`ea14bec`) | 18 titles in three schema-1 JSON files, one-time interning, strict validation, hand-written tables deleted; goldens unchanged. |
| P21 — OpenMW catalogue batch | Blocked | One key is live, but classic Morrowind and OpenMW share one `Data Files` pair; P3 refuses two titles on the same pair and the same-root variant ruling (P23) is still open. Needs owner decision: one variant per registration, or two registrations with one physical mutation owner. |

| P22 — RE Engine catalogue batch | Accepted (`b2f47da`) | 12 RE titles live with `files` deploy + `in_root` Play (install-as-data), RE4 synthetic import/deploy/restore/launch proof, one shared case-resolution rule for deploy/overlay/executable. Monsters/root-PAK/invalidation/loaders deferred. |

| P23 — FromSoftware catalogue batch | Accepted (`21bddb0`) | 4 titles live; nested marker/exe validation; structured file deploy + journal/Restore; Play DS/PTDE and Sekiro only; ER/Nightreign Play blocked pending Mod Engine 3. 34 keys. |

| P20-JSON v2 — Per-game catalogue | Accepted (`4e5a5c3`) | 50 `<id>.json` files, 10 versioned presets, no `deploy` field, Steam IDs retained, bundled + user loader with `source`, no-shadow, invalid-file warnings; user rows metadata-only. |
| P24 — Unity catalogue batch | Accepted via v2 (`4e5a5c3`) | 16 Unity titles in per-game files; structured pack deploy + Risk of Rain 2 adapter; Daggerfall/Subnautica/Valheim/ GK2 blocked metadata. |

| P25 — Unreal catalogue batch | Accepted (`c7de300`) | 37 titles moved to per-game files (87 keys); blocked rows metadata-only; Crash Bandicoot 4 deploy/Restore/exact-Play fixture; display-name colon corrected. |

| P28 — Standard/root batch | Accepted (`6716c2c`; digests `9b9c723`) | 57 titles, 144 keys; 21 metadata-only, 36 plain-files (15 Play); Planet Zoo deploy/Restore/Play fixture; Steam/MO2 values checked; frozen per-file SHA-256 pins replace self-comparisons. |

| P26 — Larian catalogue batch | Blocked | 3 keys (`baldurs_gate_3`, `divinityoriginalsin`, `divinityoriginalsinenhancededition`). Needs `.pak` metadata plus `modsettings.lsx` generation/merge before deploy/Play is real. Not registered. |
| P27 — Named-strategy catalogue batch | Blocked | 22 keys (Cyberpunk/REDmod, KCD 1/2, Darktide, DAO, Hades 1/2, Sims 3/4, Witcher 3, No Man's Sky, RimWorld, 7 Days to Die, Jagged Alliance 3, Project Zomboid, Stardew Valley, RDR2, Balatro, Bannerlord, Slay the Spire 2, Mewgenics, Prey 2017). Each needs its strategy's effect lane wired; not registered as inert rows. |
| P29 — Installed/native qualification | Not run | No real game, Steam/Proton, Windows/NTFS or package evidence in this session. Every live row remains `not_evaluated`. |
| P30 — M3 game-support acceptance | Not run | Depends on P29 and the blocked catalogue rows; M3 is not claimable. |

Generic layer complete. Next, research and implement family feature modules in
order, each with a `docs/research/` record from legacy + web and an
implementation witness, before any catalogue batch.

Review hardening (2026-11-30) is recorded in the research doc: root-marker
units, strict UTF-8 baselines, per-destination Hades effects, baseline-row
refusals, lane allowlists, deterministic multi-unit order and idempotent
registry/manifest merging. `crates/games/tests/local_strategies.rs` carries the
witnesses; the 46 earlier witnesses are unchanged.

## P1 findings carried forward

- `deploy.rs` derives `physical`/`managed` from the deploy capability, not each
  capability independently; `config_only_game` conflates `Config` with `None`.
- `installations.rs` gates settings availability on deploy kind and embeds an
  OpenMW-specific blocker in generic code.
- `settings.rs` treats an empty `plugin_file` as a path and can panic for a
  title pairing INI settings with a content list.
- The low-level config writer still validates against a title-named constant
  rather than the descriptor filename.
- The dispatch guard omits `app/src-tauri`, matches quoted literals only and
  hardcodes keys; it does not yet enforce the claim it documents.
- `MORROWIND_OPENMW_KEY` is public only to serve one workspace module.
- No injectable title means the capability matrix is tested only through the
  two real titles.
- First-Steam-ID-only narrows `stores()` without a two-ID witness.
- The INI-less profile baseline change has no test pinning either outcome.
