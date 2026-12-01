# Object-only request args implementation plan

> **For agentic workers:** Use `subagent-driven-development` after approval. Freeze the acceptance tests before product changes; steps use checkboxes.

**Status:** Accepted by owner 2026-12-01; execute with `subagent-driven-development`.

**Goal:** Refuse non-object request args as `InvalidRequest` before any workspace operation runs, and refuse non-object payloads at the desktop's raw-argument decoder.

**Architecture:** Keep the two stages in [ADR 0017](../../adr/0017-keep-the-request-envelope.md): deserialize the envelope, then validate and dispatch its args. Gate args before routing in both workspace entry points; separately gate raw desktop inputs that can be decoded or normalized before the workspace sees them.

**Tech stack:** Rust, locked `serde` 1.0.229 and `serde_json` 1.0.154, Tauri 2, CLI stdio framing. **Spec:** This packet's goal and matrix; ADR 0017 owns the unchanged envelope rules.

## Evidence

Copied the temporary sequence probe into `crates/workspace/tests/sequence_probe.rs`, ran `cargo test --locked -p marduk-workspace --test sequence_probe -- --nocapture`, then removed the copy. Relevant output:

```text
DTO seq -> Ok(Rebind { selection_id: "7" })
DTO reser -> Ok(Object {"kind": String("rebind"), "selectionId": String("7")})
FileIndexRequest seq -> Ok(FileIndexRequest { installation_id: "1", profile_id: "2" })
test result: ok. 1 passed; 0 failed
```

`ReconfigureDestinationDto::Rebind` has only `selection_id`; `installations.rs::ReconfigureDestinationArgs::Rebind` has defaulted `game_dir` first and `selection_id` second. Reinterpreting an unchanged sequence across those DTOs can change a picker handle into a CLI path. The current desktop normalization prevents that reinterpretation. It does not by itself reject sequences: the re-encoded object has already hidden the original shape when it reaches workspace dispatch.

A real `marduk headless` run against an isolated empty catalog returned `Ok` for `status` with `[]`, `TargetUnavailable` for array args to `game_reconfigure_preview` and `launch_preview`, and `MissingInput` for `installer_get` with `["1"]`. `file_index` with `["1","2"]` in that empty catalog returned `InvalidRequest` anyway; after setup with a synthetic Skyrim root, both named and positional `file_index` args using the returned IDs succeeded. `cargo test --locked -p marduk-workspace --test wire_request` passed the existing omission and unknown-key tests.

## Decision and alternatives

- **Workspace entry checks (chosen):** Use `Value::is_object` at the start of normal `Workspace::dispatch` and before any operation-specific arm in `Workspace::dispatch_streaming` (`crates/workspace/src/lib.rs`). Refuse within each existing result-to-envelope/log path, not by returning ahead of it. A check before routing also covers `installers::*`: the seven live callers are arms in `Workspace::handle`, passing raw args to crate-private module functions that decode them themselves. No production caller reaches those raw handlers independently.
- **`crate::decode<T>` only:** Covers the typed parses, including those in installers, but runs too late for `LaunchPreview`, `ToolPreview` and `LocalWizardPreview`, which call `ensure_selected_profile_not_group()` first. Reordering those handlers would also change precedence for object-shaped requests. Don't duplicate the guard in `decode` once both workspace routes gate it.
- **Desktop only:** Cannot protect headless or in-process `Request::new` / public-field construction. The desktop guard still matters as a companion: at `commands.rs::decode_args<T>`, reject non-objects before Serde so a raw desktop destination or scope cannot be normalized into an object first. Keep `ReconfigureDestinationDto` decoding, reserialization and dispatch of that reserialized object: the desktop surface still projects picker handles into a broader workspace type without forwarding raw values. Do not relax the DTO's unknown-field or unknown-kind refusals.
- **`Request` deserialization only:** Misses in-process construction. A map-typed/private field and fallible construction would impose API churn for no gain here; a serde-only gate plus dispatch checks would duplicate validation. Keep `Request`, its default, and `Op` unchanged. A parsed headless frame keeps its correlation ID on `InvalidRequest`; malformed frame handling and the unknown-op/unknown-key envelope refusals stay where they are.

## Global constraints

No new dependencies, DTO/response changes, frontend or permission changes, or regenerated bindings. The shape check is shallow; object-shaped requests follow the existing typed and domain validation unchanged. Malformed non-objects that formerly reached domain validation now fail as `InvalidRequest` instead. Keep ordinary request-session logging and existing log exclusions; rejected streaming payloads emit no progress. Use Linux and Windows test lanes; the real headless subprocess test follows the current Unix stdio harness. No pushes, branch switches, or oracle edits after freeze.

## Acceptance matrix

| Boundary / input | Expected |
| --- | --- |
| Workspace/headless `status`, args `[]` | `InvalidRequest`, not a status result |
| Workspace `file_index`, args `[installationId, profileId]` with real fixture IDs | `InvalidRequest`; named object with those IDs succeeds |
| Workspace `installer_get`, args `["1"]` | `InvalidRequest`; object `{"sessionId":"1"}` returns `MissingInput` in a fresh workspace |
| Workspace `game_reconfigure_preview`, args `["1","0".repeat(64),{"kind":"rebind","selectionId":"7"}]` | `InvalidRequest`; same fields as an object return `TargetUnavailable` in a fresh workspace |
| Workspace `launch_preview`, args `[]`, `null`, `false`, `1`, or `"text"` | `InvalidRequest`, even with no selection; object `{}` still hits the existing `TargetUnavailable` precondition |
| Workspace streaming `restore`, args `["1"]` | `InvalidRequest`, zero progress events; object `{"installationId":"1"}` returns `TargetUnavailable` in a fresh workspace |
| `{"op":"status"}` and explicit `{"op":"status","args":{}}` | Both dispatch successfully; omission defaults to `{}` |
| `{"op":"status","args":{},"extra":1}` or `{"op":"not_an_operation","args":{}}` | Request decode refuses; headless returns `InvalidRequest` with original ID and serves the next frame |
| Desktop raw reconfigure destination `["rebind","7"]` and existing path-shaped array regression | `InvalidRequest`; handle-shaped array refused before opening workspace; existing object handle still reaches workspace |
| Desktop raw `decode_args::<FileIndexRequest>` with `["1","2"]` | `InvalidRequest`; named object still decodes; wrong-typed object field remains refused |

## Tasks

### 1. Gate workspace dispatch

**Files:** Create `crates/workspace/tests/request_args.rs`; modify `crates/workspace/src/lib.rs`. Keep `crates/workspace/tests/wire_request.rs` unchanged.

- [ ] Freeze workspace cases from the matrix in `request_args.rs`. Use `Request::new` for non-objects so envelope parsing cannot mask missing dispatch checks. Use a fresh workspace for `status`, `installer_get`, reconfigure, launch and streaming restore; capture streaming progress into a `Vec`. For `file_index`, use `tests/support::Fixture`, `Request::setup_from_path`, and the returned installation/profile IDs; assert the equivalent object succeeds. Assert error codes, not error text. Test omitted `status` via `serde_json::from_value::<Request>`.
- [ ] Run `cargo test --locked -p marduk-workspace --test request_args` before implementation. Confirm the no-arg, typed, installer, reconfigure, precondition and streaming regressions fail on their expected baseline behavior, not fixture errors. Freeze the Task 3 headless witness against this same base.
- [ ] Keep the signatures of `Workspace::dispatch` and `Workspace::dispatch_streaming`. In each, make a non-object `request.args` produce `Err(WireError::new(Code::InvalidRequest))` before invoking a handler or constructing its progress feed. Feed the result through the existing completion/log path. Leave operation-specific decoders and object handling alone.
- [ ] Run `cargo test --locked -p marduk-workspace --test request_args --test wire_request` and `cargo test --locked -p marduk-workspace`; require green. Commit the assigned paths after acceptance.

### 2. Gate raw desktop args; retain reconfigure projection

**File:** `app/src-tauri/src/commands.rs` (`decode_args`, `reconfigure_preview`, `decode_args_tests`, `reconfigure_destination_tests`).

- [ ] Freeze `decode_args_tests::a_sequence_payload_is_refused` and `reconfigure_destination_tests::a_handle_sequence_is_refused_before_workspace_opens`. Exercise `["1","2"]` via `decode_file_index`; for reconfigure call `reconfigure_preview` with installation `"1"`, `"0".repeat(64)`, and `["rebind","7"]`, assert `InvalidRequest` and an empty app-data directory. A nonnumeric path string or a bare `InvalidRequest` assertion alone can pass via downstream ID parsing; keep the existing raw-path rejection and object-handle tests.
- [ ] Run `cargo test --locked --manifest-path app/src-tauri/Cargo.toml a_sequence_payload_is_refused` and the same command with `a_handle_sequence_is_refused_before_workspace_opens`. Expect the former to decode successfully on baseline and the latter to reach `TargetUnavailable`.
- [ ] In `decode_args<T: DeserializeOwned>(value: Value) -> Result<T, WireError>` reject `!value.is_object()` as `InvalidRequest` before `serde_json::from_value`; leave its serde-error mapping and macro untouched. Keep the DTO-to-object reserialization in `reconfigure_preview`; update its comment to explain the narrower desktop projection.
- [ ] Run `cargo test --locked --manifest-path app/src-tauri/Cargo.toml` and `cd app && npm run build && npm test`; require green, including command-security checks. Commit the assigned paths after acceptance.

### 3. Prove headless behavior and record the decision

**Files:** Create `crates/cli/tests/stdio_request_args.rs` and `docs/adr/0018-object-only-request-args.md`. Read but do not edit `crates/cli/tests/headless.rs`, `crates/cli/tests/stdio.rs`, or ADR 0017.

- [ ] Use the frozen `stdio_request_shape_preserves_correlation_and_stream_alignment` test: `#![cfg(unix)]`, `mod support`, `Fixture::stdio()`, and a single process. Send `status` with `[]` (`array`), with an unknown request key (`extra`), an unknown op (`unknown`), omitted args (`omitted`), and `{}` (`empty`), each in a valid v1 frame. Assert exactly one response per input, matching non-null ID, `InvalidRequest` on the first three, success on the last two, and `finish().assert_clean()`. Before Task 1, run `cargo test --locked -p marduk-cli --test stdio_request_args` and confirm the first response is successful; rerun after Task 1. Keep existing frame oracles intact.
- [ ] Record the dated guarantee and rollback cost in the ADR, referencing the acceptance tests and ADR 0017 rather than copying the envelope rules. Record the actual check outcomes in the execution handoff; don't mark an unavailable platform as passed.
- [ ] Run `cargo test --locked -p marduk-cli --test stdio_request_args --test headless --test stdio`, `cargo test --locked -p marduk-workspace --test wire_schema --test wire_bindings`, and `cargo fmt --all -- --check`; require green without updating generated files. Commit both assigned paths after acceptance. Final review checks the exact gate placement, desktop projection, unchanged oracles, and recorded results.

## Residual and rollback cost

This is not recursive schema validation. Nested values still follow their operation's existing decoders (including legitimate lists); in particular, the workspace's nested reconfigure destination is not newly shape-checked by the outer `args` gate. Desktop reconfigure's direct destination input gets its own check. Bare DTO deserialization still accepts the sequence forms observed above. Any future endpoint calling a raw handler directly must validate at its own ingress or use workspace dispatch.

No data migration or wire version bump. Clients relying on accidental positional decoding must send named JSON objects. Rolling back the two guards restores positional acceptance at those ingresses; retain the pre-existing desktop normalization even if the guards are reverted.
