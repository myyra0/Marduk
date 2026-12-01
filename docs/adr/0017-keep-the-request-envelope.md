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
`app/src-tauri/src/lib.rs` expands from literal `commands::name` paths. Thirteen command names are not
operation names — the pickers, `register_game` (which dispatches `Op::Setup`), `games`, and the config
and play commands — and eight operation names have no command of the same name (`setup`, `output_*`,
`tool_*`, `local_wizard_*`). `app/src/security.test.ts` keeps five lists identical: the TypeScript
`COMMANDS`, the build manifest, the `#[tauri::command]` functions, the handler list and the
capability's `allow-*` entries. The TypeScript client calls those named commands and does not build the
envelope; the envelope is the workspace and CLI seam. The client vocabulary and its generation rule stay
with [ADR 0016](0016-generate-the-client-vocabulary.md) and the
[M1 client contract](../contracts/m1-clients.md).

## Decision

Keep `{op, args}` and the per-command desktop surface. No typed request enum, no generated commands.

## Why the alternatives fail

- **A tagged request enum with one variant per operation.** It has to reproduce two properties of one
  struct. Adjacent tagging (`tag = "op"`, `content = "args"`) makes `args` per-variant content, so both
  the omitted form and `{}` are accepted only through a per-variant wrapper (`Option<NoArgs>` or a
  defaulted field). Internal tagging reads the variant from the same map and strips the tag key before
  the payload decodes, so the args structs' own `deny_unknown_fields` still refuses unknown argument
  keys — but the check cannot live on the enum itself, and `{op, args}` with its required/omitted-`args`
  split can no longer be one struct. Either form rewrites how every client builds a request: 312 lines
  in `crates/*/tests` name `Request::` or the `"op"` key.
- **Generating commands.** The handler list is literal paths expanded by `tauri::generate_handler!`, and
  the permission names come from the literal list in `build.rs`. Filling either from the operation enum
  means generating Rust source, and it would leave the five-list equality test with nothing to compare.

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
