# ADR 0017: Keep the request envelope

**Date:** 2026-12-01

**Status:** Accepted.

## Context

Every request is one struct, `Request { op, args }` in `crates/workspace/src/wire.rs`. `Op` has 67
variants, and `Workspace::handle` decodes exactly one argument type per variant — `NoArgs` where the
operation takes nothing. `args` carries a serde default of `{}`, so a request may omit it, and the
seven constructors that send no arguments send `{}`. The struct also declares `deny_unknown_fields`, so
a third top-level key is refused before any handler sees it. `crates/workspace/tests/wire_request.rs`
exercises both declarations: `request_decodes_without_args` and
`request_refuses_an_unknown_top_level_key`.

The desktop surface is not the operation list. `app/src-tauri/build.rs` registers 72 command names;
Tauri derives one `allow-<command>` permission from each, and the handler list in
`app/src-tauri/src/lib.rs` expands from `commands::name` paths. Thirteen command names are not
operation names — the six pickers, `register_game` (which dispatches `Op::Setup`),
`external_launch_preview`, and the config and play commands — and eight operation names have no command
of the same name (`setup`, `output_*`, `tool_*`, `local_wizard_*`). `app/src/security.test.ts` keeps
five lists identical: the TypeScript `COMMANDS`, the build manifest, the `#[tauri::command]` functions,
the handler list and the capability's `allow-*` entries. The TypeScript client calls those named
commands and does not build the envelope; the envelope is the workspace and CLI seam. The client
vocabulary and its generation rule stay with [ADR 0016](0016-generate-the-client-vocabulary.md) and the
[M1 client contract](../contracts/m1-clients.md).

## Decision

Keep `{op, args}` and the per-command desktop surface. No typed request enum, no generated commands.

## Why the alternatives fail

- **A tagged request enum with one variant per operation.** Serde can express the envelope's individual
  rules: adjacent tagging can take `Option<NoArgs>` content for a no-argument operation, and an
  internally tagged enum accepts `deny_unknown_fields` (`ReconfigureDestinationDto` is the existing
  proof; its test refuses an extra field). The cost is what a rewrite must preserve together: omitted
  and empty `args`, the unknown-key refusal, and the separation between envelope parsing and argument
  validation. That last one is not a serde attribute. Today `Request` parses `{op, args}` into a
  `Value`, and the operation's argument rules — the typed decode, IDs, revisions, the path-or-handle
  selection — run afterwards, so a serde failure becomes `InvalidRequest` while an argument rule
  refuses with its own stable code. One variant per operation collapses those two stages into one, and
  the rules that are not serde still need a second stage after the tag is consumed. As a scope estimate,
  312 lines in `crates/*/tests` mention `Request::` or the `"op"` key.
- **Generating commands.** Tauri requires the handler paths in `tauri::generate_handler!` and a
  command-name list in `build.rs`, so a generator would emit Rust source, not only permissions. `Op`
  alone cannot drive it: the command and operation sets differ in both directions, so the desktop
  surface needs a source of truth of its own. A frozen command-set check can still compare generated
  output against that list.

## What changed instead

The duplication the review did find is elsewhere, and each case is a cited helper rather than a
restated rule:

- `crates/workspace/src/selection.rs::from_arguments` holds the path-or-handle selection argument rule
  shared by setup, import, reinstall, reconfigure and installer-open.
- `app/src-tauri/src/commands.rs::decode_args` (with `decode_args!`) is the one desktop-boundary decode;
  a serde failure becomes `InvalidRequest`.

The helpers change no request JSON, operation name, error code or command.

## Cost if wrong

A new desktop command edits five maintained places: build manifest, handler list, capability, client
`COMMANDS`, and the command function. A wire-only operation edits none of them; it still carries a
hand-written argument struct and decode arm. A future client that must build requests rather than call
named commands — a headless protocol — would reopen this decision on its own requirements, not on a
refactor here.
