# Desktop archive workflows

**Workflow design approved 2026-12-10.** The revised plan adds archive code cleanup for review.

Two workflows share the word “archive”: installing a mod from a local container, and inspecting packages loaded by a game. Keep them separate. Plugin edits belong under Plugins.

- **Install:** Use MO2’s format-aware picker and mod-list drop placement. Keep multi-file drops from the parity baseline: review each file independently and in order. Picker and drop enter the same review. The desktop offers the already qualified ZIP, 7z and plain/gzip/bzip2/xz TAR formats; the backend identifies them by content. An explicit Apply installs at the reviewed priority. Cancelling, refusing, or replacing an import follows the existing staging and publication contract.
- **Archives:** Follow MO2’s read-only list: one row for each winning package in the selected profile’s Data view, with name, owner, and state that the game rules can establish. Include base-game packages. For OpenMW use the projected `fallback-archive` list. Distinguish an empty profile from an unavailable scan or unknown activation state. No generic archive toggle. A row does not require indexing any packed member.
- **Plugins:** Keep the parity baseline’s single/batch ESL flag and OpenMW groundcover actions. ESL edits use the existing checked preview and application; show skipped reasons and require Apply. Groundcover uses the existing token-checked profile classification and its existing config projection.
- **Archive code:** Stop making a second copy of the ZIP file list and use one admission path for plain and compressed TAR after format detection. Keep existing format checks, file preview and install behavior. Adapt MO2’s workflow and title rules where applicable; keep Marduk’s existing cross-platform readers and checked publication.

The simpler options were to remove the empty tab or reuse it as an editable archive registry. Removing it would lose useful MO2 behavior. A registry would invent a second source of activation state. Package inventory and activation can instead use sources the game and app already own.

No new installer wizard, packed-conflict index, pack/unpack workflow or format expansion. RAR stays in D-12. The [reader audit](../../research/2026-12-10-desktop-archive-audit.md#what-to-simplify) rules out a direct `ba2` swap; this packet does not add a second parser to compensate.
