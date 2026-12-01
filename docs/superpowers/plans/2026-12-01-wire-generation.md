# Wire bindings generation

**Status:** approved in conversation on 2026-12-01. Execute with `subagent-driven-development`.

## Goal

Derive the TypeScript client contract (types, enum arrays, parsers) from the Rust wire vocabulary, so
one source owns shape and validation. Delete the hand-maintained mirrors but keep every current refusal
behaviour.

## Current evidence

- `crates/workspace/src/wire.rs`: 158 pub types, 110 operations, 163 serde attributes.
- `app/src/transport/wire.ts`: 183 type aliases, 91 hand-written parsers, 36 enum arrays.
- Drift already shipped: `Operation.retainedFiles`/`captures`, `Progress.completed`/`total`,
  `Target.role` narrowed to `data`.
- Eight DTOs live in `app/src-tauri/src/commands.rs` and are mirrored in `wire.ts`.
- The client contract (`docs/contracts/m1-clients.md:42`) says hand-written mirrors are the starting
  point and generation should be revisited when mirror upkeep costs more than tooling.

## Approach

Rust types are the only source. `schemars` emits a JSON Schema; a generator in the workspace crate
walks it and writes checked-in TypeScript:

1. `app/src/transport/wire.types.ts` — type aliases.
2. `app/src/transport/wire.enums.ts` — the `as const` value arrays.
3. `app/src/transport/wire.parsers.ts` — structural parse functions in today's error format.

Hand-written remain: `parseId`, `parseRevision`, `parseDecimal`, `parseEnvelope`, and the inline
`Detail` exactly-one-shape check. Semantic fields carry `#[schemars(extend("x-marduk-parser" = "…"))]`
so the override lives beside the Rust field, not in a separate table.

`wire.ts` becomes a thin re-export shim, so all 44 importers and every parser name stay stable.

## Global constraints

- No behaviour change except the three known drifts now reaching the UI. Every current refusal must
  still refuse; every accepted fixture must still parse.
- Generated files are checked in. Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.
  The same test fails when a generated file is stale.
- No new runtime dependency in `app/`. `schemars` is a build-side Rust dependency only.
- Keep the public exports of `app/src/transport/wire.ts` unchanged (types, arrays, parse functions).
- `cargo fmt --all`, `cargo test -p marduk-workspace`, `npm run build`, `npm test` must pass.
- Do not edit the Rust serialization of any DTO to make generation easier. Adapt the generator instead.
- One task, one local commit. No push, no branch switch, no amend.
- Model assignment: worker-standard = `opencode-go/deepseek-v4.1-flash#high`; worker-simple =
  `opencode-go/beam-free#high`; task review = DeepSeek; final whole-branch review = `openai/gpt-6.2-sol#high`.

## Tasks

### Task 1: derive the schema and export it

Files: `crates/workspace/Cargo.toml`, `crates/workspace/src/wire.rs`,
`crates/workspace/tests/wire_schema.rs` (new), `app/src/transport/fixtures/wire.schema.json` (generated).

- Add `schemars` at the version already resolvable in this workspace; derive `JsonSchema` on every wire type.
- Types with hand-written `Serialize` (`Code`, `Envelope`, `Request`) get explicit `schema_with` functions
  or are excluded; `Detail` uses the untagged schema.
- One test assembles a root schema whose `$defs` holds every generated type, writes
  `app/src/transport/fixtures/wire.schema.json` under `UPDATE_WIRE_SCHEMA=1`, and otherwise compares.
- Assert: `Code` schema strings equal `Code::as_str` for all 40 variants; an `Option` field with
  `skip_serializing_if` is absent from `required`; `Detail` is an `anyOf`; no `$defs` name collides.
- Acceptance: `cargo test -p marduk-workspace --test wire_schema` and `cargo fmt --all -- --check`.

### Task 2: generate types and fix the drift

Files: `crates/workspace/tests/wire_bindings.rs` (new generator), `app/src/transport/wire.types.ts`
(generated), `app/src/transport/wire.ts`, `app/src/transport/wire.test.ts` if a fixture needs it.

- Walk the Task 1 schema and emit one TS type alias per `$defs` entry, with the existing TS names
  (a small rename map for `LimitKindDto`→`LimitKind` and the other nine observed name drifts).
- `wire.ts` re-exports the generated types and keeps its parsers, now annotated by those types.
- Fix the three drifts: parse `retainedFiles`, `captures`, progress `completed`/`total`, and accept
  the `game_root` role.
- Acceptance: `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`,
  `npm run build`, `npm test`.

### Task 3: move the stray desktop DTOs into the vocabulary

Files: `app/src-tauri/src/commands.rs`, `crates/workspace/src/wire.rs`, regenerated bindings.

- Move `SelectionDto`, `ReconfigureDestinationDto`, `GameConfigStatusDto`, `ConfigBindReviewDto`,
  `ConfigProjectCountsDto`, `ConfigProjectReviewDto`, `ExternalLaunchReviewDto`, `GameStartedDto`
  into the workspace wire module; keep `WorkspaceStatusDto` as the existing alias.
- Desktop commands import them; no field or rename changes.
- Acceptance: `cargo test -p marduk-workspace`, `cargo build --workspace`, `npm run build`, `npm test`.

### Task 4: generate the enum arrays

Files: `crates/workspace/tests/wire_bindings.rs`, `app/src/transport/wire.enums.ts` (generated),
`app/src/transport/wire.ts`, `crates/workspace/tests/wire_enums.rs`.

- Emit the 11 `as const` arrays from the Rust enums; `wire.ts` re-exports them; delete the hand-written
  arrays. Keep `wire-enums.json` as the existing witness or retire it only if the new test covers the
  same values in order.
- Acceptance: `npm test` (enum mirror test), regeneration is a no-op on a clean tree.

### Task 5: generate the structural parsers beside the hand ones

Files: `crates/workspace/tests/wire_bindings.rs`, `app/src/transport/wire.parsers.ts` (generated),
`app/src/transport/wire.special.ts` (new), `app/src/transport/wire.parity.test.ts` (new).

- Emit one parse function per object/enum type using the existing helpers (`record`, `text`, `list`,
  `oneOf`, `bool`, `integer`, exact-key checks) and the existing message format.
- Preserve every refusal the hand parsers perform. Where the schema cannot express it (a plain `String`
  validated against a client array, a range, a bespoke rule) add an `x-marduk-parser` annotation on the
  Rust field or a named special parser in `wire.special.ts`. Never drop a check to make generation pass.
- `wire.special.ts` owns `WireFormatError`, `record`/`text`/`list`/`bool`/`integer`/`oneOf`,
  `parseId`, `parseRevision`, `parseDecimal`, `parseEnvelope`, `parseDetail`.
- A parity test runs the generated and hand parsers over every fixture and a mutation corpus and
  asserts identical accept/reject outcomes and identical field paths in errors.
- Nothing is wired into `wire.ts` yet; the hand parsers stay authoritative until parity is green.
- Acceptance: parity test green, `npm run build`, `npm test`, regeneration no-op.

### Task 6: switch to the generated parsers and delete the mirror

Files: `app/src/transport/wire.ts` (shim only), `app/src/transport/wire.test.ts`,
`app/src/transport/fixtures/*` where a fixture was TS-only.

- Re-export the generated parsers under today's names, delete the hand-written bodies, and remove the
  remaining hand type declarations; `wire.ts` keeps re-exports and the public helper names.
- Keep the parity test until the hand parsers are gone, then delete it.
- Add fixtures for the five TS-only JSON files or delete them if nothing reads them; the schema test
  is the new witness for shape.
- Acceptance: `wc -l app/src/transport/wire.ts` shows only the shim (target ≤ 200 lines),
  `npm test`, `npm run build`, `cargo test -p marduk-workspace`.

### Task 7: record the decision

Files: `docs/contracts/m1-clients.md`, `docs/adr/0016-generate-the-client-vocabulary.md` (new),
`docs/architecture.md` if a pointer is needed.

- Replace the "write TS mirrors by hand" sentence with the generation rule, the regen command and the
  freshness test.
- ADR: one source, escape hatches, cost if wrong (regeneration friction, generator bug), what stays
  hand-written and why.
- Acceptance: docs describe only what the tests enforce.

### Task 8: whole-branch review

- Sol reviews the full diff, the acceptance evidence and the drift fix; findings feed one fix wave.

## Acceptance summary

- `cargo fmt --all -- --check`, `cargo build --workspace --locked`, `cargo test --workspace --locked`.
- `cd app && npm run build && npm test`.
- Generated files reproduce byte-for-byte.
- `wire.ts` under 200 lines; no hand-written type alias or enum array remains.
- The three drifts are gone and the fixtures that carry them prove it.

## Residuals

- `ExternalLaunchReview.encoding` generates as `string`, not the three-token union
  `'utf8' | 'unixHex' | 'windowsUtf16Hex'`. The source field is
  `ExternalLaunchReviewDto.encoding: &'static str`, which the schema can only describe as a string.
  A Rust enum with the same serde spellings would keep the wire vocabulary identical and is the clean
  follow-up; it was left out here because the value is chosen inline by platform code at each call site.
  The renderer still validates the tokens at runtime in `parseExternalLaunchReview`.

