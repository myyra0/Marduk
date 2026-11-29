# OpenMW managed config (Y01 support)

This slice rewrites one existing `openmw.cfg` from caller-supplied inputs. It does not discover or register OpenMW, derive paths or plugin order from an installation, add a wire/UI route, or integrate with deployment, journal generations, or Restore. The retained pre-image is the only recovery artifact; recovery is manual.

## Render

`marduk_games::openmw::render_config(existing, &plan)` is pure. It refuses non-UTF-8 input with `InvalidDocument`. Recognize assignments by the first `=` and match the trimmed key case-insensitively against `data`, `content`, `groundcover`, and `fallback-archive`. Blank lines, `#` comments and all other lines keep their bytes and relative order apart from line endings. Strip whitespace-only lines at the end of the unmanaged part and append one empty separator line, even if that part is empty. Emit the managed block in the order below, with LF endings and a final LF (normalize CRLF and lone CR).

- `data`: write the plan's ordered native absolute paths as `data="<path>"`, without normalizing or resolving them. Refuse a relative or non-UTF-8 path or one containing `"`, CR, LF or NUL with `InvalidRequest`; directory existence is not checked.
- `content`: write `Morrowind.esm`, `Tribunal.esm`, `Bloodmoon.esm` first, then the supplied enabled names in order, excluding `builtin.omwscripts` and emitted groundcover names. Deduplicate case-insensitively, keeping the first spelling.
- `groundcover`: for `Explicit`, keep the first spelling of each enabled, eligible, non-vanilla selection in selection order, using the existing groundcover eligibility predicate and case-insensitive matching/deduplication. An explicit empty list removes all groundcover entries. For `Inherited`, take values from the existing document, not the enum's carried list; keep their spelling, order and multiplicity under the `groundcover=` key. For filtering ordinary content against inherited values, trim surrounding whitespace and strip a surrounding pair of quotes before comparing.
- `fallback-archive`: `None` moves the existing lines into this part of the block without changing their spelling, whitespace or order. `Some` replaces them with `Morrowind.bsa`, `Tribunal.bsa`, `Bloodmoon.bsa` followed by supplied names, deduplicated case-insensitively in first-occurrence order. An empty `Some` writes only the three vanilla archives.

Refuse CR, LF or NUL in caller-supplied content and fallback names with `InvalidRequest`; one value must not introduce another line. Use the existing `generate_config` groundcover rules where applicable without changing that API's behavior.

## Review and apply

`Workspace::openmw_config_preview` accepts an absolute native path whose final name is `openmw.cfg`. The document must already be a regular file reached through existing directories without links or junctions. A missing parent or file is `TargetUnavailable`; an invalid path, link or wrong object kind is `InvalidPath`. Invalid UTF-8 or an invalid render plan is `InvalidRequest`. Preview writes nothing. Its opaque result binds the destination, parent directory identity, and exact current byte length and SHA-256. The report exposes the current and rendered tokens and counts of emitted lines for each managed key.

`Workspace::openmw_config_apply` consumes the opaque preview. Revalidate the parent chain and directory identity and recheck the existing regular document's byte length and SHA-256 before publication. A changed binding, vanished document or token mismatch is `StalePlan`, without writing to the destination or retaining a sibling. Do not create a directory or replacement for a missing document.

Stage the reviewed bytes in the verified parent using exclusive sibling creation and a flushed write, then use `marduk_platform::effects::publish_document` to replace the document. Unlike profile document writes, this path does not call `discard_document_retain`: return the actual retained sibling path on success, and leave earlier backups alone. Report success with the rendered token only after a checked reread matches the reviewed bytes and the publication helper confirms publication. If publication or reread is uncertain after the pre-image has been retained, return `OpenMwConfigError::Uncertain` with the actual retained path, not success or an automatic rollback. Do not use the profile writer's create-if-missing path or its private directory opener, which can create missing directories.

The token and parent checks detect changes between review and apply; they do not provide an atomic compare-and-swap against a same-privilege process racing the publication. The slice claims no power-loss guarantee beyond the native publication primitive.
