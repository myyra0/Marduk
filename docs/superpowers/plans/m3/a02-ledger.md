# A02.2 end-to-end stdio client: packet ledger

Progress, rulings and residuals only. Proof lives in the frozen tests.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| A02.1 framing | Accepted at `17c143e` (`1717773` freeze, `0af2c46` serve, `17c143e` bounds clarification) | — | `crates/cli/tests/headless.rs` sha256 `08539846…` | `opencode-go/deepseek-v4.1-flash#high` | `--test headless` 6 green; `cargo fmt` clean |
| A02.2 end-to-end | Accepted at `5722074` (final Sol review no blockers; DeepSeek phase reviews accepted) | A02.1 accepted | `crates/cli/tests/stdio.rs` sha256 `26c87b78…`; `crates/cli/tests/support/mod.rs` sha256 `e01e0331…` | `opencode-go/deepseek-v4.1-flash#high` | `--test stdio` 7 green + 2 qualified-ignored; `--test headless` 7 green; `--test workflow` 20 green; `--test recovery_route` 8 green / 2 ignored; `--test native_deployment` 11 green with `--ignored` on the `/tmp/opencode` lane; full `cargo test --locked --no-fail-fast` green; `cargo fmt --all -- --check` clean |

The A02.1 serving surface is already committed, so the end-to-end witnesses
mostly confirm it rather than exercising a stub. The one red case is the
durable-receipt gap below, not a harness placeholder.

## Frozen child protocol

Every witness spawns the built CLI with `std::process::Command` through
`CARGO_BIN_EXE_marduk` and drives real pipes.

`crates/cli/tests/support/mod.rs` owns:

- `Fixture` — isolated `XDG_DATA_HOME`/`XDG_RUNTIME_DIR`/`HOME`, a synthetic
  `Skyrim Special Edition` game root, `run`/`run_at`/`command`, `app_root`,
  `game_dir`, and `stdio()`.
- `Headless` — one `marduk headless` child with piped stdin/stdout/stderr:
  `send(&[u8])`, `send_frame(&Value)`, `send_line(&[u8])` (adds the newline),
  `frame() -> Value` (exactly one response line), `close_stdin`,
  `drop_stdout` (client stops reading), `finish() -> Finished`.
- `Finished` — `status`, `trailing_stdout`, `stderr`, `assert_clean()`;
  `Headless::drop` kills the child so a failed assertion cannot leave a writer
  holding the instance gate.
- `envelope(&Output)` and `tree(&Path)` for the direct-CLI witnesses.

`crates/cli/tests/stdio.rs` owns: `frame`, `status_frame`,
`depth_frame(levels, id)`, `capped_status_line(id, total)`,
`assert_invalid_frame`, `contents` (relative path + bytes), `fingerprint`
(relative path + inode + mtime + directory flag + bytes, same fixture only) and
`directory_entries`.

Limits are pinned as literals in the oracle — 8 MiB per frame including the
newline, JSON depth 64, id 128 UTF-8 bytes — so moving `headless::MAX_*` cannot
move the oracle.

## Frozen cases

| Case | State |
|---|---|
| `stdio_never_dispatches_invalid_frames` | green — 15 invalid variants (blank, whitespace, malformed, version, missing key, numeric id, over-long id, trailing tokens, duplicate `v`/`id`/`request`, non-object request, extra key, depth 65, invalid UTF-8) each get one framed `InvalidRequest`; a following valid frame dispatches and observes the unchanged profile; the terminal over-cap line is answered once; 16 stderr diagnostics, stdout JSON only; profile files and game fingerprint unchanged |
| `stdio_reconnect_observes_without_reapplying_claimed_plan` | green — new session `status` agrees on installation, profile id, revision and `activeGenerationId`, and does not resend `deploy_apply`; the reconnected `operation` result is byte-identical to the claiming apply result (including `retainedFiles`), and so is the direct CLI's |
| `stdio_and_cli_return_same_profile_effect` | green — identical fixtures; `import_preview` and `import_apply` through stdio return byte-identical responses to the direct CLI, the same 64-hex revision, and identical `profiles/1` and `mods/1` bytes; the game tree is unchanged |
| `stdio_invalid_frame_leaves_the_stream_aligned` | green — malformed frame then depth-64 frame (framing accepts it: id preserved; workspace refuses its placeholder args) and a 128-byte id frame that dispatches |
| `stdio_rejects_invalid_utf8_then_serves_the_next_frame` | green — invalid UTF-8 line rejected, next valid frame dispatches, one stderr diagnostic |
| `stdio_accepts_a_frame_exactly_at_the_byte_cap` | green — 8 MiB line including newline accepted and dispatched; an 8 MiB + 1 line is terminal and answered once |
| `stdio_rejects_an_unterminated_final_line` | green — parked `create_profile` without its newline is answered `InvalidRequest`, exits 0, and creates no profile |
| `stdio_writer_failure_does_not_retry_the_frame` | green — closed stdout ends the session nonzero; the accepted `create_profile` ran exactly once |

## Red at freeze (resolved)

`crates/cli/tests/stdio.rs:342` in
`stdio_reconnect_observes_without_reapplying_claimed_plan`:

- The claiming `deploy_apply` result carries `retainedFiles` naming the three
  operation-owned retained slots (`original`, `step`, `displaced`); the test
  reads the `original` slot and verifies it still holds the displaced `base\n`
  bytes.
- The reconnected `operation` result is the same record without
  `retainedFiles` (empty vector, omitted by `skip_serializing_if`).
- Impact: A02 line 40 says a claimed-but-unacknowledged plan is reconciled
  using recorded receipts and clients poll `operation`; a client that lost the
  apply reply can recover the revision and generation but not the retained-byte
  receipt.
- Fix direction: the `operation` read path must reconstruct the same
  `retainedFiles` (and `captures`) report from the durable step records and the
  recorded operation-owned locations. Removing the report from apply is not a
  fix: the retained original must stay visible. This is a workspace change
  owned by the implementer, not a CLI framing change.

Resolved: `Workspace::recorded_operation` rebuilds the report from the journal
steps and the operation-owned slot layout (`effects/ops/<operation>/<ordinal>/
<forward|undo>/<slot>`), and both `operation` and a replayed `deploy_apply`
claim return it. Apply keeps its live port for the location, so its bytes are
unchanged.

## Pre-session limitation

Gate busy, app-data resolution failure and `Workspace::open` failure happen
before `headless::serve` runs. None of them writes a v1 frame: human mode writes
a diagnostic to stderr, and `--json` writes one unframed workspace envelope.
The frozen stdio cases assume the workspace opened successfully. If A02 later
requires framed pre-session errors, that is a separate, explicit contract change
with its own oracle.

## Residuals

- An over-cap line is terminal by the A02.1 ruling: the valid frame must precede
  it, and a valid frame after it is not served. The reference crosswalk's
  "over-budget frame followed by a valid ping" is therefore not part of this
  freeze; changing the ruling changes both A02.1 and A02.2 oracles.
- `stdio_invalid_frame_leaves_the_stream_aligned` proves depth-64 framing
  acceptance by preserving the id and letting the workspace refuse placeholder
  args, because no current request decoder accepts arbitrary nested containers.
  Dispatching at depth 64 is covered by the A02.1 in-process witness with a fake
  dispatcher.
- The effect cases require a qualified import stage (`stdio_and_cli…`) and
  import + deploy stages (`stdio_reconnect…`); on an unqualified volume they
  fail explicitly instead of skipping. This checkout's `/tmp/opencode` lane is
  qualified.
- `stdio.rs` is `#![cfg(unix)]`; a Windows lane needs a different catalog
  isolation route, and native evidence belongs to the Windows VM lane.
- No launch/poll/cancel, batch, event stream or daemon case. Writer-failure
  dispatch count is asserted here through the created profile; the exact
  in-process dispatch count remains the A02.1 witness.
- The reconnected `operation` receipt now reports the journaled save-back
  `captures`; private-view launch captures are read through the outputs route
  and are not part of the operation receipt.
- The reconnect receipt omits retained entries whose step root is
  `PluginSettings` or `GameIni`. This is a scope choice, not a proof limit: the
  read path does not open a settings binding, so it does not derive those
  slots. Apply still reports them.
- On Windows the apply receipt names slots under the private root spelling
  (`\\?\Volume{GUID}\...`) while the reconnect read path builds the path from
  the app-data spelling. Both name the same object. This is unconditional on
  Windows, not a symlink-only case.
- Retained paths are derived from the app data root. If that root is reached
  through a symlink, the read path can spell a slot differently from the live
  port's resolved spelling while naming the same object.
- The frozen `stdio_reconnect…` case re-reads the claim through `operation` by
  id, not through a replayed `deploy_apply`. That the replay also reports the
  receipt is covered transitively by the workflow cases and the shared
  `recorded_operation` path, not by this oracle.
- The same case's "no second generation" check counts entries under
  `revisions/` (import revisions), not deploy generations. The case proves no
  re-apply through the unchanged game fingerprint and `profiles/1` bytes
  instead; a deploy generation count is not asserted there.
