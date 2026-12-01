# ADR 0018: Object-only request args

**Date:** 2026-12-01

**Status:** Accepted. The envelope itself is unchanged; [ADR 0017](0017-keep-the-request-envelope.md) owns its rules.

## Context

A request's `args` is a `serde_json::Value`; [ADR 0017](0017-keep-the-request-envelope.md) owns the
envelope and its stages. Serde accepts a JSON sequence for a struct-shaped type: the sequence elements fill
the fields positionally. An array `args` could therefore reach a handler written for a named object, and
for the reconfigure destination the sequence order and the DTO order differ, so a picker handle could be
read as a path.

A check inside the envelope's deserialization would not cover in-process callers, who build `Request` with
`Request::new` or its public fields. The gate has to sit where dispatch reads the arguments.

## Decision

From 2026-12-01, every ingress that dispatches a request requires `args` to be a JSON object and refuses any
other JSON shape as `InvalidRequest` before a handler runs.

The gates are:

- `crates/workspace/src/lib.rs::Workspace::dispatch`, before `handle` is called.
- `crates/workspace/src/lib.rs::Workspace::dispatch_streaming`, before routing to a streaming operation and
  before its progress feed is built.
- `app/src-tauri/src/commands.rs::decode_args<T>`, before `serde_json::from_value`, so a raw desktop
  payload cannot be normalized into an object on the way in.

Workspace refusals go through the existing result and logging path, so the headless session keeps the
correlation id it already parsed. The desktop decoder returns the existing error envelope directly, before
the workspace opens. Nothing else changes: no DTO, response, wire version, generated vocabulary or command
surface.

## Acceptance

- `crates/cli/tests/stdio_request_args.rs::stdio_request_shape_preserves_correlation_and_stream_alignment`
  sends one array `status`, one unknown request key, one unknown operation, one omitted `args` and one `{}` in
  a single child process. The first three answer `InvalidRequest` under their own non-null ids, the last two
  succeed, and the session exits cleanly with no unread reply.
- `crates/workspace/tests/request_args.rs` covers both workspace entry points directly, including that a
  refused streaming request emits no progress.
- `decode_args_tests::a_sequence_payload_is_refused` and
  `reconfigure_destination_tests::a_handle_sequence_is_refused_before_workspace_opens` in
  `app/src-tauri/src/commands.rs` cover the desktop boundary.

The headless witness is Unix-only (`#![cfg(unix)]`) because it follows the existing subprocess stdio harness;
the workspace and desktop tests are not platform-gated.

## Residual

- The check is shallow. It looks only at the top-level `args` value; nested values still follow their
  operation's decoders. Concretely, a nested `destination` sequence still maps its second element to
  `game_dir` in `ReconfigureDestinationArgs` (that field is declared first), so a handle can still become a
  path on headless or in-process routes that carry that sequence inside an object-shaped request.
- Bare DTO deserialization still accepts sequences:
  `serde_json::from_value::<ReconfigureDestinationDto>(json!(["rebind", "7"]))` succeeds, and the same
  declaration-order reading reaches the nested `ReconfigureDestinationArgs` decode. No test pins either bare
  decode: the plan's sequence probe recorded the DTO result, while
  `a_sequence_destination_cannot_become_a_path` pins only the desktop gate and its comment records the DTO's
  single-field sequence reading. Only the ingress helpers above refuse these forms. A future endpoint that
  calls a raw workspace handler directly must validate at its own ingress or route through
  `Workspace::dispatch`.
- Clients that relied on accidental positional decoding must send named objects. Object-shaped requests take
  their existing typed and domain validation unchanged.

## Rollback cost

Reverting the two workspace conditions and the desktop guard restores positional acceptance at those ingresses.
There is no data migration, wire version bump or generated-file update. Reverting only the desktop guard
re-opens normalization of raw sequences before the workspace sees them; keep the desktop guard if the
workspace gate is retained. The reconfigure DTO-to-object projection is independent of this gate and stays
either way.
