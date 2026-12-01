# Request seam cleanup

**Status:** approved in conversation on 2026-12-01. Execute with `subagent-driven-development`.

## Goal

Remove the duplication the second architecture finding pointed at, without changing the request
envelope or the Tauri command surface.

## Evidence that narrowed the scope

- There are 67 operations, not 110. Each has one args struct and one decode site in `Workspace::handle`.
- The TypeScript client invokes 72 named Tauri commands; it never builds `{op, args}`.
- Tauri requires literal handler paths and one permission per command generated from `build.rs`; a macro
  cannot generate the command set. Five lists are kept identical by `app/src/security.test.ts`.
- A tagged typed-request enum cannot express the current contract: `args` may be omitted, `{}` is used for
  no-arg ops, and the outer struct refuses unknown keys. Changing it would churn ~300 test sites.

## Scope

1. One selection-argument helper used by the five duplicated `{gameDir | selectionId}` validations.
2. One decode helper and `Envelope<T>: From<WireError>` so the 14 Tauri commands stop repeating a
   four-line decode/error block; `game_reconfigure_preview` uses it instead of `Value → DTO → Value`.
3. An ADR recording why the full typed-request rewrite is rejected, with the numbers above.

## Non-goals

- No change to `{op, args}`, `Op`, the request constructors, the 72 command names, capabilities, or the
  TypeScript client.
- No typed dispatch enum; no generated Tauri commands.

## Global constraints

- Behaviour-preserving. Every request that parses today must parse; every refusal keeps its code.
- No new dependency. No wire-shape change; generated bindings must not change.
- `cargo fmt --all -- --check`, `cargo test -p marduk-workspace`, `cargo test --manifest-path
  app/src-tauri/Cargo.toml`, `cd app && npm run build && npm test` must pass.
- One task, one local commit. No push, amend or branch switch.

## Tasks

### Task 1: one selection-argument helper

Files: `crates/workspace/src/selection.rs`, `crates/workspace/src/lib.rs`,
`crates/workspace/src/installations.rs`, `crates/workspace/src/installers.rs`.

- Add `pub(crate) fn from_arguments(game_dir: Option<&str>, selection_id: Option<&str>) ->
  Result<Selection, WireError>` in `selection.rs`: non-empty path and no handle → `CliPath`; no path and a
  handle → `Desktop`; anything else → `InvalidRequest`.
- Use it in `SetupArgs` (keep its extra rules: a non-empty `steamLibrary` only with a path, the desktop
  route refuses a library, and `gameKey` is passed through), `ImportPreviewArgs`, `ReinstallPreviewArgs`,
  `installers::OpenArgs`, and both non-`Replace` arms of `ReconfigureDestinationArgs`.
- Add unit tests for: path only, handle only, both, neither, empty path, empty handle.
- Acceptance: the workspace suite and `cargo fmt`.

### Task 2: one decode helper at the desktop boundary

Files: `crates/workspace/src/wire.rs`, `app/src-tauri/src/commands.rs`.

- Add one `fn decode_args<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, WireError>` in
  `commands.rs` mapping any serde failure to `InvalidRequest`, plus a local `decode_args!` macro that
  returns the error envelope. `?` cannot be used: `Envelope<T>` is not a `Try` type.
- Replace the 14 repeated decode/error blocks with `let args = decode_args!(X, json!({ … }));`
  (`group_preview`, `group_apply`, `profile_transfer_preview`, `profile_transfer_apply`, `file_index`,
  `file_map_export`, `file_preview`, `file_mutation_preview`, `file_mutation_apply`, `save_locations`,
  `save_entries`, `save_change_preview`, `save_change_apply`, `game_reconfigure_preview`).
- `game_reconfigure_preview`: decode the destination once through the helper (no `Value → DTO → Value`).
- Keep every refusal as `InvalidRequest` with the same observable result. Do not change command
  signatures, names or the JSON the client sends.
- Acceptance: desktop-crate tests, workspace tests, `npm run build`, `npm test`.

### Task 3: record the decision

Files: `docs/adr/0017-keep-the-request-envelope.md` (new), `docs/backlog-improvements.md` if a pointer
belongs there.

- Context: the 67-operation request envelope, the three hand-written forms and the double decode.
- Decision: keep `{op, args}` and the per-command Tauri surface; the five reasons from the evidence.
- What was simplified instead (the two helpers).
- Cost if wrong: the request shape stays hand-written per operation; a new op still touches the command
  lists.

### Task 4: whole-branch review

- Reviewer checks the diff, the behaviour claims and the ADR numbers.

## Acceptance summary

- No wire or generated-file change.
- Selection and decode duplication gone; commands shorter by roughly the repeated blocks.
- All four suites pass; ADR records the rejected alternative with evidence.
