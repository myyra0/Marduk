# A03 local support diagnostics: packet ledger

Progress and rulings only. Proof lives in the frozen tests and contracts.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| A03 support snapshot/export/UI | Accepted at `327c7cc` | `2adc49a`; `support_diagnostics` `9720eff5…`; `SettingsSupport.test` `9e1248c0…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | support 15, file_workspace 22, app 301, Tauri 9; full Rust 107 groups |
| A03 session log producer | Accepted at `327c7cc` | `6d4360b`/`20db814` | `opencode-go/deepseek-v4.1-flash#high` | op/outcome ≤128 bytes, 1MiB rotation, header ownership; `file_index`/`support_clear` omissions pinned |
| A03 session log producer | Accepted at `327c7cc` | `6d4360b`/`20db814` | `opencode-go/deepseek-v4.1-flash#high` | op/outcome records, 1 MiB rotation, deliberate omissions |
| A03 export reconciliation | Accepted at `06725fd` | `14404f6`; `support_export_history` `6a245e40…`, `SettingsSupport.history.test` `ddbfd90b…` | `opencode-go/deepseek-v4.1-flash#high` oracle/implementation; DeepSeek phase review | history 4 + 3 ext, support 15, UI 15; status read excluded from the session log |
| A03 bounded log history | Accepted at `33f7164` | `80adb8e`; `support_log_retention` `1af81ad6…`, ext witnesses | `opencode-go/deepseek-v4.1-flash#high` oracle/review; DeepSeek implementation | retention 4, ext 2, support 15, file 22; newest 8 owned rotated logs |
| A03 installed package smoke | Not run | — | — | required by the plan before a packaged M3 claim |

## Residuals

- Retention is count-based (newest 8 manager-owned rotated logs) and best-effort:
  a log whose owner header cannot be read, or whose removal fails, is skipped, so
  the bound is not absolute. There is no age-based expiry.
- A wall clock that steps backwards below the retained stamps can make the fresh
  rotation numerically oldest, so the same call may prune it; the count contract
  still holds.
- Remote share/paste is M4-A03; no network route exists.
- Clipboard uses `navigator.clipboard`; unavailable browsers report refusal and
  keep the snapshot.
- Windows support-diagnostics evidence was not run.
- A failed Apply reply with an unknown/transport fault is reported as a possible
  write and requires `support_exports` to reconcile it. That status read is
  in-memory only: the list is lost on restart, and an apply that faults before
  the workspace records the attempt leaves no history entry at all.
- `TargetCollision` is a known pre-write refusal, but it can in principle be
  returned after the publish attempt has started; such an apply would then read
  `refused` though a destination write may have happened.
- A stale Apply (a plan id the workspace no longer holds) settles a matching
  history entry to `refused`, so an earlier `attempted` row can move to
  `refused` even though its own outcome was unknown.
- The pre-write refusal code list exists in three places — workspace
  `is_pre_write_refusal`, the UI `PRE_WRITE_EXPORT_CODES` set and this
  contract — and can drift if a code is added to only one of them.
- The installed package smoke (network unavailable, local archive picker/drop,
  native Play/Deploy/Restore, `smoke:desktop`) is still not run.
