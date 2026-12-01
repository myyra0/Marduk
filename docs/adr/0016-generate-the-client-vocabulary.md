# ADR 0016: Generate the client vocabulary

**Date:** 2026-12-01

**Status:** Accepted. Replaces the hand-written mirror rule in the [M1 client contract](../contracts/m1-clients.md), which now holds the generation rule itself.

## Context

The Rust wire types are canonical, but the desktop client mirrored them by hand: 158 public types in `crates/workspace/src/wire.rs` produced 183 TypeScript aliases, 91 structural parsers and 36 enum arrays in `app/src/transport`. The mirrors were checked against Rust-serialized fixtures, and the contract deferred generation until mirror upkeep cost more than tooling.

That point was reached. Drift had already shipped: `Operation.retainedFiles` and `captures` were missing, `Progress.completed`/`total` were missing, and `Target.role` was narrowed to `data` while the backend accepted `game_root`. Each was a field or token the client could not see or would refuse.

## Decision

One source owns shape and validation:

1. `crates/workspace/tests/wire_schema.rs` walks `schemars` output into `app/src/transport/fixtures/wire.schema.json`.
2. `crates/workspace/tests/wire_bindings.rs` walks that schema into `wire.types.ts` (172 type aliases), `wire.enums.ts` (35 `as const` arrays) and `wire.parsers.ts` (171 structural parsers in the existing error format).
3. `wire.ts` is a re-export shim. Every generated file is checked in and compared byte-for-byte by its test, so the tree is reproducible from the Rust types; the regeneration command lives in the contract.

The schema step is separate because `schemars` is a build-side Rust dependency; `app/` gains no generator dependency.

TypeScript names stay stable: a rename map covers the definitions whose Rust and client names differ, so no importer module and no exported parser name changes. `wire.ts` re-exports the generated vocabulary under those names.

## What stays hand-written, and why

`app/src/transport/wire.special.ts` holds `WireFormatError`, the shared primitives (`record`, `text`, `list`, `bool`, `integer`, `oneOf`), the special parsers (`Selection`, `WireError`, `Availability`, `Reconciliation`, folder choices, support destinations), `parseId`, `parseRevision`, `parseDecimal`, `parseEnvelope`, `parseDetail`, `Envelope`, `Id`, `Revision`, and thirteen client-only arrays (`PHASES`, `LAUNCH_STATES`, `PHYSICAL_MODES`, …, `QUARANTINE_REASONS`). IDs stay decimal strings, range-checked with `BigInt` and returned as the original text; revisions are 64-character lowercase hex tokens; the schema can only describe both as strings.

`app/src/transport/wire.ts` declares the command arguments that sit outside the generated wire schema, because their Rust counterparts are command-argument types (`EditArgs`, `OpenFolderArgs`, `HeaderPatchArgs`, `RowPatchArgs`, `SeparatorPatchArgs`, `PluginEntryArgs`) rather than wire DTOs: `ModlistEdit`, `OpenFolderTarget`, `PluginEditEntry`, `HeaderPatch`, `RowPatch`, `SeparatorPatch`. It also keeps the presentation-only shapes (`ImagePreview`, its reason and content unions, the file-origin variants), `Recover`, `FolderChoice`, and five exported aliases with no importer: `Blocker`, `GameCatalogSource`, `Mapping`, `ArchiveFileOrigin`, `CapturedFileOrigin`.

`QUARANTINE_REASONS` is the one hand array the schema cannot reach (its Rust enum lives in the storage crate and travels as a plain string), so it keeps its own witness: `wire-enums.json` and `UPDATE_WIRE_ENUMS=1 cargo test -p marduk-workspace --test wire_enums`.

The generator ignores `additionalProperties: false`; only an explicit `x-marduk-closed` definition adds the unexpected-key check, and `GameCapabilities` is currently the only one.

## Adding a field or operation

Change the Rust wire type, then regenerate. A new parser rule the schema cannot express goes on the Rust field as `#[schemars(extend("x-marduk-parser" = "…"))]`, so the override sits beside the field it constrains instead of in a generator table. A new closed token set is a Rust enum, which yields the array and the union together.

## Consequences

Editor and compiler feedback now comes from the generated files: a field the schema does not describe has no name in the generated types, and a rename becomes a client-wide diff.

**Residual.** `ExternalLaunchReview.encoding` is generated as `string`, not `'utf8' | 'unixHex' | 'windowsUtf16Hex'`, because the Rust field is `&'static str`. The parser still applies the closed token list through `x-marduk-parser = "oneOf:NATIVE_ENCODINGS"`. Replacing the field with a Rust enum keeps the wire vocabulary identical and is the clean follow-up; the value is currently chosen inline by platform code at each call site.

**Ruling.** An explicit `null` for `WireError.message` or `.detail` is accepted as absent rather than refused. The schema permits `null` for both, and Rust omits absent fields, so the case is unreachable on the wire. The fixture test "treats null error detail and message as absent" pins the behaviour.

Generated arrays carry the Rust enum's declaration order, and `SAVE_STORES` has an order-sensitive UI consumer (the saves-screen option list), so reordering that Rust enum is a visible client change. Several of the client-only arrays have no alias at all.

**Cost if wrong:** a generator bug is a client-wide outage — one bad emitter rule reaches every parser and every screen at once, and the checked-in files reproduce the bug faithfully until it is fixed. Regeneration also adds a step to every wire change: editing `wire.types.ts` by hand is now a test failure, and a forgotten regeneration blocks the suite rather than shipping drift it cannot see.
