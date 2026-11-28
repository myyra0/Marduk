# Y04 exact named local wizard: packet ledger

Progress and rulings only. Proof lives in the frozen tests and contract, never
in this ledger.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| Y04 SKSE64 supplied-artifact wizard | Accepted pre-Sol at `53ca6ac` (tests `b3d0fb1`, base `2ac2dbb`; Sol final review pending) | `crates/workspace/tests/m3_local_wizard.rs` sha256 `b3a51d2f…`; `docs/contracts/m3-local-wizards.md` sha256 `51d1a980…` | `opencode-go/deepseek-v4.1-flash#high` | `m3_local_wizard` 8/8, `m3_tools` 18/18, `m3_overwrite` 9/9, `m3_multi_root` 5/5; full Rust 959 passed, 91 ignored, 0 failed; `cargo fmt --all -- --check` clean |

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
- Extra artifact subdirectories are ignored and their contents are never
  installed. Extra regular files and symbolic links are refused, and a detected
  title other than the reviewed title is `InvalidRequest`.
- The verified stage copy and stage removal are shared with the local tool route;
  each caller keeps its own error mapping, and the in-process rollback and the
  no-fetch/no-shell route are unchanged.

## Residuals

- Windows and installed-game evidence are not run.
- No crash-recovery record for a process that dies between two publications.
- No upgrade path: a different existing destination refuses; replacing an older
  extender is a separate review.
- Extra artifact subdirectories are ignored rather than reviewed: their contents
  are neither installed nor reported as supplied entries.
- A detected title other than Skyrim Special Edition is refused with
  `InvalidRequest`; no other game's wizard is registered in this slice.
