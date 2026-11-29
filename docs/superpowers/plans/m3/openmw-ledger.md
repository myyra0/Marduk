# Y01 OpenMW config slice: ledger

Progress and rulings only. Proof lives in the contracts and frozen tests.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| OpenMW managed-line writer | Accepted at `e6877bb` (Sol final) | `ce30a2b`; `m3_openmw_config` `c1f7e4da…`; `m3_openmw_config_safety` | `openai/gpt-6.2-sol#high` oracle; `opencode-go.deepseek-v4.1-flash#high` implementation/fixes; Sol final | config 6, safety 7, file 22, recovery 5; `&` escaping, OpenMW name semantics, FIFO/link refusals, original mode/DACL preserved |
| OpenMW profile projection | Accepted at `1a631f1` (Sol final) | `557cd3f`; `m3_openmw_project` `d4bb7a43…`; `m3_openmw_project_safety` | Sol oracle; DeepSeek implementation/fix; Sol final | project 6, safety 2, config 4, config-safety 7 |
| OpenMW installation route and config binding | Accepted at `b72c49e` (Sol final) | `def611e`; `m3_openmw_route` `deaa1e2c…`; `m3_openmw_route_safety` `0b41fe00…` | Sol oracle; DeepSeek implementation/fixes; orchestrator Windows re-export; Sol final | route 5, route-safety 6, config-only deploy/launch/plugin gates, schema v17 binding, Windows external-file observer |
| OpenMW reviewed launch | Accepted at `eda7130` (Sol final) | `299809d`; `m3_openmw_launch` `138e33b4…`; `m3_openmw_launch_safety` | Sol oracle; DeepSeek implementation/fixes; Sol final | launch 5, safety 3, route 5; exact documented argv, effective-user execute check, direct execve/CreateProcessW, no shell, no zombies |
| OpenMW bound-only projection | Accepted at `b72c49e` (Sol final) | `m3_openmw_project` `9273ca97…`; `m3_openmw_project_safety` `1d2d5cf6…` | DeepSeek implementation; Sol ruling | project 4, safety 6, route 5, route-safety 6, config 6; unbound path removed; fixtures migrated with assertions unchanged |
| OpenMW native engine launch | Oracle frozen; implementation pending | `m3_openmw_launch` `138e33b4…` and API skeleton | `openai/gpt-6.2-sol#high` oracle | Launch 5 assertion-red; route 5 and project 6 green; Linux fake only |
| OpenMW desktop exposure | Implemented; simplified to add-and-play with the reviewed program remembered (`refactor: reduce OpenMW settings to add-and-play`) | `openmw_commands_tests.rs` (A→B→A generation plus remembered-program and bind-failure witnesses); `SettingsOpenMw.test.tsx` `cd596add…`; `SettingsSupport.test.tsx`; `security.test.ts` | DeepSeek V4.1 Flash 1017 (`opencode-go/deepseek-v4.1-flash#high`) | typed Rust suite 19, launch 5, route 5, `tsc`, focused Vitest 34, full Vitest 322 |

## Rulings

- Owner: OpenMW serves one `data=` folder per enabled mod (OpenMW's documented model);
  no merged deploy root.
- `data=` order is vanilla data first, then enabled mods in forward modlist order;
  later lines win.
- Apply re-derives from the live profile and maps any profile/recompute drift to
  `StalePlan`; Preview keeps its diagnostic codes.
- Config destination selection is explicit; do not infer it from runtime
  packaging or a home-directory convention. No reference code was adapted.
- Owner approved (2026-11-29) collapsing the five-button desktop section to
  `Add Morrowind (OpenMW)` (folder + config picks, one setup review) and
  `Change openmw.cfg` / `Play`. `Play` reviews the profile write and the launch
  together, and there is no standalone projection review, so a projection
  cannot be applied while a launch review is pending. The reviewed engine is
  remembered in process state and exposed as `programLabel`; launch preview
  accepts an optional selection and reuses the remembered engine otherwise.
  This ruling rewrites the frozen `SettingsOpenMw.test.tsx` oracle to
  `cd596add…`; the `openmw_commands_tests.rs` assertions are kept and extended.
- Owner approved (2026-11-29) one UI oracle correction: the Settings host holds
  the OpenMW in-flight flag, so tab changes and every close path (Close button,
  Escape, backdrop) are refused while a request is pending and the panel stays
  mounted until it settles; the settled notice, including the retained-backup
  warning, is therefore never discarded. New oracle
  `SettingsOpenMw.test.tsx` `248d3240…` supersedes `cd596add…` and adds
  `blocks_tab_changes_and_close_until_the_openmw_apply_settles`.

## Residuals

- No OpenMW discovery, automatic config lookup, launcher/runtime selection, save
  roots, first-run onboarding, CLI operation, or journal/Restore integration
  (D-03). Registration and engine selection are explicit; the reviewed engine
  is remembered only for the process lifetime, so a restart asks for it again.
  Native engine launch does not track exit status or provide timeout/Stop.
- The desktop pickers use the locked dialog plugin, which reports Cancel when
  its Linux or Windows backend cannot represent a selected non-UTF-8 name; such
  a name can appear cancelled before Marduk receives a path. A path that does
  arrive is kept losslessly, and a failed conversion is a typed `InvalidPath`.
- Windows protection/DACL publication and native OpenMW behaviour are unverified;
  only the Linux suite ran, and launch evidence is an inert Linux fake rather
  than the real engine.
- RAR support is unrelated to this slice and remains blocked (see D-12).
