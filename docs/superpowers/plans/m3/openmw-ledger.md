# Y01 OpenMW config slice: ledger

Progress and rulings only. Proof lives in the contracts and frozen tests.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| OpenMW managed-line writer | Accepted at `e6877bb` (Sol final) | `ce30a2b`; `m3_openmw_config` `c1f7e4da…`; `m3_openmw_config_safety` | `openai/gpt-6.2-sol#high` oracle; `opencode-go.deepseek-v4.1-flash#high` implementation/fixes; Sol final | config 6, safety 7, file 22, recovery 5; `&` escaping, OpenMW name semantics, FIFO/link refusals, original mode/DACL preserved |
| OpenMW profile projection | Accepted at `1a631f1` (Sol final) | `557cd3f`; `m3_openmw_project` `d4bb7a43…`; `m3_openmw_project_safety` | Sol oracle; DeepSeek implementation/fix; Sol final | project 6, safety 2, config 4, config-safety 7 |
| OpenMW installation route and config binding | Oracle frozen; implementation pending | `m3_openmw_route` `417c114e…`, typed API skeleton and unwired v17 DDL in the same commit | Sol oracle | Five assertion reds; projection 6, local reconfigure 13, discovery 9, games 66 passed |
| OpenMW bound-only projection | Correction; unbound path removed | `m3_openmw_project` `9273ca97…`; `m3_openmw_project_safety` `1d2d5cf6…` | DeepSeek implementation; Sol ruling | project 6, safety 2, route 5, route-safety 6, config 4; fixtures registered `morrowind_openmw` and bound `openmw.cfg`; assertions unchanged |

## Registration implementation handoff

- Add the built-in in `crates/games/src/{lib,definitions}.rs`: `executable` and `plugin_file` are optional strings; a deployment capability with `Files` and `OpenMwConfig` variants gates physical planning and admits the OpenMW-specific APIs. Do not extend the user-local definition schema. Thread the manual setup key through `Workspace::setup`, leave discovery unchanged, and reuse the selected layout for reconfiguration. Refuse the absent executable before launch review and gate shared deploy planning (including the proof lane) before native effects. Do not advertise physical deployment or a live settings binding for this route.
- Wire `0016_openmw_config_bindings.sql` into `crates/storage/src/schema.rs` as v17, with no backfill. Use storage's native locator and root identity codecs. Preserve the binding on installation rebind/relocation; it names an independently reviewed directory and is not rewritten. Do not advance existing schema-version assertions until the migration is wired.
- Implement the three new entry points in `crates/workspace/src/openmw_config.rs` against the binding contract. Reuse the checked directory chain and exact content token; observe the config's native regular file identity and link count with existing platform primitives where possible. Obtain the actual data-directory spelling from the live installation binding, not `locator.join(layout.data)`. Compare the installation revision and persisted association again before projection publication.
- The oracle commit keeps the old path-taking projection entry point so existing tests stay green without product code. When implementing the bound entry point, migrate the projection and projection-safety fixtures to register a synthetic OpenMW root and bind their config, retaining their existing assertions; remove the path-taking projection request and entry point. Leave the low-level path-taking writer unchanged. Run the five route witnesses plus projection, projection-safety, local reconfigure, discovery, games, schema migration and formatting checks.

## Rulings

- Owner: OpenMW serves one `data=` folder per enabled mod (OpenMW's documented model);
  no merged deploy root.
- `data=` order is vanilla data first, then enabled mods in forward modlist order;
  later lines win.
- Apply re-derives from the live profile and maps any profile/recompute drift to
  `StalePlan`; Preview keeps its diagnostic codes.
- Config destination selection is explicit; do not infer it from runtime
  packaging or a home-directory convention. No reference code was adapted.

## Residuals

- No OpenMW discovery, automatic config lookup, launcher/runtime selection, save
  roots, UI/wire binding or projection, or journal/Restore integration (D-03).
- Windows protection/DACL publication and native OpenMW behaviour are unverified;
  only the Linux suite ran.
- RAR support is unrelated to this slice and remains blocked (see D-12).
