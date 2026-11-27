# G02 data-only definitions: packet ledger

Progress and rulings only. Proof lives in the frozen tests and the linked
`docs/research/` rows, never in this ledger.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| G02.1 | Implemented; accepted pending final review (`2883e0a`, empty-executable fix in `fix: refuse empty definition executables`) | `0dbd9f4` | `579a979` `test: freeze local game definitions` sha256 `28d5c274…f280fcff`; `576f05c` `test: pin strict definition refusals`; `a5e91f3` `test: cover definition route and token edges` sha256 `5dca38f7…2fbce91` | `opencode-go/deepseek-v4.1-flash#high` (`a43fa8a` implementation, `2883e0a` review fixes, follow-up fix) | `crates/games/tests/local_definitions.rs`; `crates/games/tests/local_definitions_strict.rs` |

## G02.1 review outcome and residuals

- Review fixes in `2883e0a`: executable name policy runs before absolute-path
  refusal, so an absolute interpreter reports `EmbeddedCommand`; declared paths
  delegate to `RelativePath::parse`; store IDs are identity tokens; a local key
  may not shadow a built-in; a refused document leaves the registry unchanged.
- Follow-up fix: an empty final executable component (`""`, `" "`, `"bin/"`,
  `"."`) is `InvalidPath` before the Windows `.exe` rule, so a malformed path is
  not mislabelled as an embedded command.
- Oracle hash: see the table above. This ledger stays progress and rulings only;
  the frozen tests are the proof.
- Store-id residual: `...` and leading/trailing dots are accepted as identity
  tokens. They only become a filesystem concern if a consumer uses an ID as a
  filename; no G02.1 consumer does.
- Native limitation: a bare interpreter name such as `bash` is allowed because a
  definition carries no argv channel to pass it a payload. The native route
  refuses known interpreter names and script/library extensions, not the
  absence of arguments.
- Native limitation: only the executable's final component is normalized and
  checked. Non-final components are not `RelativePath`-validated, but the
  executable resolves only beneath the installation root.
- Final independent review is pending; no reviewer verdict is recorded here.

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
