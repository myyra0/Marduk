# Y04 local artifact wizard: packet ledger

Progress and rulings only. Proof lives in the frozen tests and contracts.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| Y04 SKSE64 local artifact wizard | Accepted at `ecd090b` | `ff86cfa`; `m3_local_wizard` sha256 `9e9daf9d…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | wizard 13/13, tools 18/18, overwrite 9/9, multi-root 5/5; full Rust green |
| Y04 durable crash recovery | Accepted at `fbbc037` | `ef5fadf`; `m3_wizard_recovery` `a9c75eb3…`, `m3_wizard_recovery_ext` `4875b878…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | recovery 5/5, ext 5/5, wizard 13/13, file_workspace 22/22; full Rust 989 passed |

## Adapted behaviour

The legacy script-extender route accepts a user-supplied local archive, extracts
to an app-owned temporary area, refuses non-regular entries, binds the
destination, journals per-file backups and rolls back in reverse. Y04 keeps the
supplied-artifact, staging, verified map and reverse-rollback rules, but uses a
declared exact file/digest set and the checked publication path instead of
archive extraction plus direct copy/replace. No installer execution, archive
deletion, Root Folder or managed-mod destination.

## Residuals

- Windows and a real installed game were not exercised; Linux witness only.
- Recovered runs are rolled back, never resumed or verified as a partial
  install. A crash after the record is visible removes only targets that still
  hold the recorded bytes; a renamed root is a conflict until the user resolves
  the record.
- The anonymous publication relies on `O_TMPFILE` support in the destination
  filesystem; an unsupported filesystem refuses instead of using a named
  temporary.
- The directory-sync-failure and pre-stage-creation branches have no runtime
  witness (no proof hook); they are verified by inspection and the adjacent
  cleanup witnesses.
- No upgrade/overwrite path: a different existing destination refuses.
- Extra artifact directories are ignored and their contents are not installed.
- Only the SKSE64 2.2.6 Steam/GOG variants exist; other titles are refused.
- Unprovable-undo `RecoveryConflict` has no direct test seam.
