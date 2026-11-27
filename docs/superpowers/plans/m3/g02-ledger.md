# G02 data-only definitions: packet ledger

Progress and rulings only. Proof lives in the frozen tests and the linked
`docs/research/` rows, never in this ledger.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| G02.1 | Oracle frozen, implementation pending | `0dbd9f4` | `test: freeze local game definitions` (parent `0dbd9f4`) | not dispatched | `crates/games/tests/local_definitions.rs`; expected assertion-red |

## G02.1 dependency decision

`marduk-games` uses the versions already locked by `marduk-workspace`:
`serde = 1.0.229` with `derive` and `serde_json = 1.0.154`. The lock file gains
only `marduk-games` dependency edges; no package or version is added. A strict
schema is not trustworthy when written as ad hoc string parsing, and the
workspace already ships this stack for typed wire data.

## Legacy behaviour adapted

- The legacy custom-game JSON loader declares a display name, stable game ID,
  relative executable/data paths, a deployment-layout kind, store identifiers
  and optional routing rules from one local document. G02.1 keeps that as
  data-only typed input, but adds a mandatory schema revision, refuses unknown
  fields and never loads a class, dialog or module from the document.
- Legacy identity separates a stable handler/definition ID from the concrete
  installation path and from optional store IDs. G02.1 keeps a stable game key
  and a per-store installation identity, and keeps the definition revision out
  of that identity, so two store variants of one title cannot collapse and a
  document revision cannot rename an installation.
- Legacy discovery loads built-in handlers first and only fills gaps from user
  definitions. G02.1 freezes the same precedence as a static table whose first
  entry is the existing Skyrim SE definition; an unknown key is never
  substituted and a refused local revision leaves the built-in callable and
  unchanged.
- Legacy validation was permissive: an unrecognised deploy type defaulted to
  standard, unknown rule fields were ignored and a malformed handler was
  silently skipped. G02.1 deliberately refuses instead: unknown schema, unknown
  fields, duplicate keys, absolute or `..` paths, embedded commands/scripts or
  dynamic libraries, remote transports and inherited definitions. Refusal keeps
  the previous active definition; it is not a fallback or a partial load.
- The legacy share-code encoder and repository loader are not part of G02.1;
  G02.1 accepts only a typed local document. Remote catalogs remain M4-G01 and
  share codes are not carried into the new format.
