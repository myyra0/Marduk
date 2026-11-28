# Y04 exact named local wizard: packet ledger

Progress and rulings only. Proof lives in the frozen tests and contract, never
in this ledger.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| Y04 SKSE64 supplied-artifact wizard | Oracle and skeleton frozen | `crates/workspace/tests/m3_local_wizard.rs`; `docs/contracts/m3-local-wizards.md` | pending | 4 cases frozen red |

## Scope

One wizard only: `skse64`, one declared release (`2.2.6`) per store, installed
from a previously supplied local artifact directory into game-root role targets.
No download, shell, process, Root Folder or managed-mod destination.

## Rulings

- The exact release table and file names live in
  `crates/games/src/tools/skse64.rs`; the contract states rules only.
- Rerun of an exactly installed release is a no-op, not a typed refusal; a
  destination holding different bytes refuses.
- A forced mid-apply failure rolls back published effects in-process. A crash
  between effects retains the verified stage but is not claimed as a recovery
  record in this slice.
- Store/edition detection is not proven; the bound installation identity and
  the declared distribution select the set, and the exact set gates the write.

## Residuals

- Windows and installed-game evidence are not run.
- No crash-recovery record for a process that dies between two publications.
- No upgrade path: a different existing destination refuses; replacing an older
  extender is a separate review.
