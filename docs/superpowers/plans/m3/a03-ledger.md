# A03 local support diagnostics: packet ledger

Progress and rulings only. Proof lives in the frozen tests and contracts.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| A03 support snapshot/export/UI | Accepted at `327c7cc` | `2adc49a`; `support_diagnostics` `9720eff5…`; `SettingsSupport.test` `9e1248c0…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | support 15, file_workspace 22, app 301, Tauri 9; full Rust 107 groups |
| A03 session log producer | Accepted at `327c7cc` | `6d4360b`/`20db814` | `opencode-go/deepseek-v4.1-flash#high` | op/outcome ≤128 bytes, 1MiB rotation, header ownership; `file_index`/`support_clear` omissions pinned |
| A03 installed package smoke | Not run | — | — | required by the plan before a packaged M3 claim |

## Residuals

- No automatic age retention/startup pruning; `support_clear` is the only
  deletion route.
- Remote share/paste is M4-A03; no network route exists.
- Clipboard uses `navigator.clipboard`; unavailable browsers report refusal and
  keep the snapshot.
- Windows support-diagnostics evidence was not run.
- A failed Apply reply with an unknown/transport fault is reported as a possible
  write and requires refresh; no local list route reconciles it.
- The installed package smoke (network unavailable, local archive picker/drop,
  native Play/Deploy/Restore, `smoke:desktop`) is still not run.
