# Support diagnostics and log sharing

**Status:** Draft overall. The M3-A03 local slice below is frozen for implementation (2026-11-29); remote sharing stays not dispatchable. M3-A03 owns local diagnostics, log review, copy/export, and retention. M4-A03 owns remote log sharing. Keep human-readable logs separate from authoritative operations and recovery records.

## M3-A03 frozen local slice (2026-11-29)

The local routes below are frozen for implementation. Oracle:
`crates/workspace/tests/support_diagnostics.rs`. Remote share stays Draft.

| Route | Frozen behaviour |
|---|---|
| `support_snapshot` | One new immutable snapshot per call: allowlisted facts, bounded workspace counts and a bounded session-log tail, rendered to UTF-8 text and stored by `snapshotId`. Export and Copy use the stored text; a later append, rotation or view filter never changes it. |
| `support_export_preview` | Binds one stored `snapshotId` and one normalized absolute destination. Records the reviewed byte length and SHA-256, whether a regular file was present to replace, and the reviewed parent directory identity. Writes nothing. Every parent component must be a real directory, never a link. On desktop, the destination must be the exact path the native picker recorded once. |
| `support_export_apply` | Takes only the plan id. Publishes exactly the reviewed bytes to the reviewed destination. A parent chain that gained a link, a parent identity that changed, or a destination whose identity changed, disappeared or appeared after review is refused before any destination-side write (`InvalidPath`/`StalePlan`/`TargetCollision`); neither sentinel is modified. A failed or interrupted publish keeps the prior bytes or a retained pre-image. |
| `support_exports` | No arguments and no filesystem read. Returns the bounded in-memory export history, newest first. Process death loses the list. |
| `support_clear` | Explicit user clear. Removes only inactive manager-owned session logs and returns `removed`/`retained` counts. It never removes the active writer, the recovery journal or a lookalike user file. |

### Export reconciliation

The workspace keeps at most `SUPPORT_EXPORT_HISTORY_KEPT` = 8 export plans,
newest first: plan id, snapshot id, reviewed destination, byte length, SHA-256
and state. A preview records or replaces the plan as `reviewed` and writes
nothing. Apply records `attempted` before the first destination-side write;
success becomes `published`. A known pre-publication refusal (`StalePlan`,
`InvalidPath`, `TargetCollision`, `TargetUnavailable`, `InvalidRequest`,
`UnsupportedTarget`, `MissingPrerequisite`) becomes `refused`. Every other
apply error, including `Io`, stays `attempted` because the destination may have
been reached. Oracle: `crates/workspace/tests/support_export_history.rs`.

Residuals (2026-11-29): `TargetCollision` belongs to the pre-write refusal set
yet can in principle be returned after the publish attempt started, so such an
apply may read `refused` though a write was attempted. A stale apply settles a
matching entry to `refused`, so an earlier `attempted` row can move to `refused`
even though its own outcome stayed unknown, and a `published` row is terminal.
`support_exports` is the only route that reconciles an uncertain apply; the list
is in-memory, lost on restart, and an apply that faults before the attempt is
recorded leaves no entry. The pre-write code list is duplicated in the
workspace, the UI and this section and can drift.

### Frozen snapshot text

```text
marduk support snapshot v1
app: <version>
os: <os>
arch: <arch>
root: app-data
installations: <n>
profiles: <n>
mods: <n>
enabled-mods: <n>
pending: <none|one>
unresolved-launches: <n>
log: <session|none>
log-bytes: <n>
log-omitted: <n>
--- log ---
<tail>
```

An unknown fact omits its line. `root` is the fixed role `app-data`; no resolved
user path is serialized. Counts are bounded integers, never names or paths.

### Frozen limits and redaction

- `SUPPORT_LOG_TAIL_BYTES` = 65 536; `SUPPORT_SNAPSHOT_BYTES` = 131 072; the
  truncation notice is counted inside both budgets. The tail budget is applied
  to the rendered bytes after redaction and lossy decoding, not only to the raw
  bytes read.
- The tail starts at the largest byte offset that is a UTF-8 scalar boundary; a
  split scalar is trimmed, never replaced with U+FFFD. Interior invalid bytes in
  a corrupt log become U+FFFD.
- Credential keys (`token`, `password`, `secret`, `api_key`, bearer values) and
  URL userinfo become `[redacted]`. Absolute POSIX, drive-letter and UNC path
  tokens become `<path>`.
- A refresh always allocates a new `snapshotId`; at most
  `SUPPORT_SNAPSHOTS_KEPT` = 8 reviews stay addressable. An evicted id or a
  different snapshot id is `StalePlan`.

### Frozen log ownership

- The active session log is `<app-data>/logs/session.log`; the recovery journal
  is the catalog at the app root and is never a clear candidate.
- Ownership is proven by the first line `# marduk session log v1`, not by a
  filename or an age. A same-named file without that header is retained. An
  existing empty file is never claimed by writing a header.
- A permission or scan failure is skipped and never blocks startup or reports a
  deletion.
- At most `SUPPORT_LOG_HISTORY_KEPT` = 8 manager-owned inactive rotated logs
  (`session-<unix>.log`) are kept. Retention runs after a successful rotation
  and once from `Workspace::open`, and removes only the oldest owned rotated
  logs by the numeric stamp in the name. It never removes the active
  `session.log`, the recovery journal/catalog, an unowned or headerless
  lookalike, an unparseable name or a non-file entry. A pruning failure is
  skipped and never blocks a request or startup.

### Frozen session-producer rules

- Every dispatched request appends at most one `<op> <outcome>` record: the wire
  operation name and either `ok` or the typed refusal code. Arguments, paths,
  clipboard text and user content never reach the log.
- A successful `file_index` is deliberately omitted. The inventory read is the
  non-writing review a later preview anchors to, so it never changes the
  session-log bytes that a support snapshot would include.
- `support_clear` is not logged, because its postcondition is that the active
  writer stays byte-identical.
- `support_export_preview` is not logged: it writes nothing and must leave the
  active log unchanged for the next snapshot.
- `support_exports` is not logged: the status read is in-memory only, so a
  read-only check neither grows nor rotates the log it would report on.
- A logging, ownership or rotation failure is discarded and never changes the
  request result. A same-named file without the owner header is never appended
  to or rotated.

### Explicit limitations

- Local only. No remote share, paste, update check, embedded support page or
  network read is reachable from these routes (M4-A03).
- Native clipboard Copy uses `SupportSnapshot.text` and applies only the native
  representation (for example CRLF and a terminator); it never produces export
  bytes. Clipboard access stays in the desktop shell; no workspace route takes
  or returns a clipboard.
- Age-based retention is not in this slice. The only automatic deletion is the
  bounded count above; an inactive owned log survives until the limit is
  exceeded or the user clears it.


## Pinned routes

| Route | Evidence and distinction |
|---|---|
| System Information | `gui_qt/settings/view.py:1757–1808` provides selectable local facts and Copy; Copy recollects facts. `Utils/diagnostics/system.py:134–163,265–300` collects runtime/package/renderer facts and displays values for known environment overrides. Retain useful diagnostics, not arbitrary variable values. Copy is local and must match the reviewed facts, not a second collection. |
| Session log | `gui_qt/app.py:24321–24365` clears the dock and full log while keeping the System Information banner, opens the managed folder, or opens a share prompt. The warning/error filter affects reading, not the full persisted log selected by Share. Use an explicit source and scope for preview; a view filter is not consent to send either a filtered or full log. |
| Retention | `Utils/config_paths.py:201–247` excludes active paths from age-based pruning and tolerates unavailable logs. Keep bounded manager-owned logs and protect active writers on both platforms. Do not use a filename or age alone to prove ownership, and never prune a recovery journal or unrelated file. |
| Remote share | `gui_qt/support/log_upload.py:59–80,114–168,171–196` shows size, audience and retention, then reads and scrubs a log tail in the upload worker; there is no byte-level preview. On success it presents and copies a link. `Utils/sharing/paste.py:34–55,72–121` uses a bounded-intent text POST to a third party. A lost reply is not proof that nothing was published. Preserve explicit share and a copyable result, not the live reread or automatic clipboard write. |

## Proposed review and effect boundaries

- Produce one bounded, redacted UTF-8 snapshot with scope and omitted-byte information. Preview shows its text; local export and remote share use its exact bytes. Copy uses the same text with only the native clipboard representation applied (e.g. [Windows `CF_UNICODETEXT`](https://learn.microsoft.com/en-us/windows/win32/dataxchg/standard-clipboard-formats) uses CRLF and a terminator). Clipboard formatting never changes the exported or uploaded bytes. A refresh creates a new snapshot; later appends, rotation and filters never change an existing one. Count the truncation notice in the final cap and test multibyte boundaries. Local export binds a checked destination and preserves any prior bytes on failure or leaves a recoverable operation.
- Minimize fields before recording them. Follow [OWASP's logging guidance](https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html#data-to-exclude): exclude credentials and session grants at the producer, then redact untrusted tool output and errors before preview/export. Allowlist useful diagnostic facts and safe environment values; unknown values are omitted, not copied raw. Keep useful categories, error codes, ordering and path roles without disclosing user paths or private URLs. Use synthetic markers in checks.
- Remote share requires separate approval of the exact bytes and recipient service, with audience and retention disclosed. Before dispatch, cancel causes no request; after dispatch, dismissal isn't withdrawal. Return verified link, known refusal or unknown outcome. Keep local export available on refusal and uncertainty. No automatic replay of uncertain POST without proven idempotency or evidence it was never applied ([RFC 9110 §9.2.2](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.2.2)). Do not echo returned share links into later default diagnostic exports.
- **G-EXT remains open.** The [reference host's public documentation](https://paste.c-net.org/) was read on 2026-11-20; it says the ordinary 180-day expiry refreshes on access, and describes exceptions for hosting networks. It documents deletion credentials separately; the pinned client does not acquire them. That is not service approval, verified deletion, a guaranteed maximum lifetime or a reason to choose the same host. Qualify service terms, response identity, retention, and any offered deletion semantics before enabling real sharing. No paste was created, read back or deleted. If the remote route cannot be qualified, local export is still useful but does not close remote-share parity.

## Proposed planner witnesses

| Witness | Fixture and distinguishing result |
|---|---|
| `support_snapshot_does_not_reread_live_log` | Preview a bounded session tail with system facts, a filtered-out info line inside the tail and synthetic credential/path markers. Append and rotate while review is open. Export and fake remote body equal the reviewed bytes; clipboard readback equals the reviewed text after decoding and normalizing only native representation. None includes a later log record, split character or secret marker. |
| `diagnostic_export_refuses_replaced_destination` | Pick an existing file, then replace its identity before the reviewed write. Refuse without modifying either sentinel. Interrupt an approved replacement before publication and verify original bytes or an actionable recovery result. |
| `support_share_cannot_retry_an_unconfirmed_publication` | Cancel before send: zero transfers. Fake host receives the body and loses the reply: one send and unknown outcome, even after reopening; local export still works. Separately confirm a valid result is copyable; reject a result outside the approved service policy. |
| `log_clear_and_prune_keep_recovery_and_active_writers` | Clear the current session with both log views open; preserve system context and show subsequent records consistently. Prune one expired manager-owned inactive log, not an old open stream, lookalike user file, or recovery journal; simulated permission failure does not block startup or report deletion. |

Freeze schema, limits, owned storage policy and fake transports before review. No live transfer or filesystem mutation is authorized by this plan.
