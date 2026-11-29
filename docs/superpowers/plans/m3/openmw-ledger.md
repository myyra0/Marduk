# Y01 OpenMW config slice: ledger

Progress and rulings only. Proof lives in the contracts and frozen tests.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| OpenMW managed-line writer | Accepted at `e6877bb` (Sol final) | `ce30a2b`; `m3_openmw_config` `c1f7e4da…`; `m3_openmw_config_safety` | `openai/gpt-6.2-sol#high` oracle; `opencode-go.deepseek-v4.1-flash#high` implementation/fixes; Sol final | config 6, safety 7, file 22, recovery 5; `&` escaping, OpenMW name semantics, FIFO/link refusals, original mode/DACL preserved |
| OpenMW profile projection | Accepted at `1a631f1` (Sol final) | `557cd3f`; `m3_openmw_project` `d4bb7a43…`; `m3_openmw_project_safety` | Sol oracle; DeepSeek implementation/fix; Sol final | project 6, safety 2, config 4, config-safety 7 |

## Rulings

- Owner: OpenMW serves one `data=` folder per enabled mod (OpenMW's documented model);
  no merged deploy root.
- `data=` order is vanilla data first, then enabled mods in forward modlist order;
  later lines win.
- Apply re-derives from the live profile and maps any profile/recompute drift to
  `StalePlan`; Preview keeps its diagnostic codes.

## Residuals

- No game registration, discovery, config-path resolution, launch, save roots,
  UI/wire route, variant gate, or journal/Restore integration. Callers supply the
  Morrowind data directory and the `openmw.cfg` path.
- Windows protection/DACL publication and native OpenMW behaviour are unverified;
  only the Linux suite ran.
- RAR support is unrelated to this slice and remains blocked (see D-12).
