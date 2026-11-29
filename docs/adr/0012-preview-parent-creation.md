# ADR 0012: physical preview may create missing destination parents

**Status:** Accepted 2026-11-25 (`e449a7f`). Revised 2026-11-29 (`abdeef0`) for
recorded parent cleanup.

## Context

A vanilla Skyrim SE `Data` directory contains only the official archives and
plugins; it has no `textures/`, `meshes/` or similar directory. A physical
deployment that refused every missing destination parent therefore refused
ordinary mods. This was deferred as D-15 pending "a creation step with its own
rollback rule".

The first real-game installed run exposed the gap: `textures/winner.dds` was
refused with `InvalidPath` before any plan existed.

Without a record, an abandoned preview or a Restore leaves empty directories in
the game tree, and a later Apply cannot tell a directory the preview created
from one the user already had. The preview therefore records each directory it
creates, and Apply/Restore remove only those directories under a narrow rule.

## Decision

On Linux, the physical preview resolver creates missing **empty** parent
directories beneath the verified `Data` root with `mkdirat` on an already
verified directory descriptor, then re-lists the component, rejects links and
re-proves device, mount and filesystem-tree containment. The created directory
becomes the reviewed parent identity. The same resolver is used by the internal
copy proof lane; Windows product deployment keeps the refusing physical resolver
under [ADR 0013](0013-windows-deployment-is-usvfs-only.md).

The preview records every directory it created in `plan_preview_parents`, in
the plan's own transaction: role `data`, relative path and native identity. The
set is all-or-nothing under a frozen budget (4096 entries, 1 MiB of path bytes).
A preview that exceeds the budget stores no records rather than a partial claim.

A refused stale Apply marks the plan in `plan_preview_discards` and deletes its
creation records, then removes the recorded directories deepest-first, skipping
any directory referenced by another unclaimed, non-discarded plan on the same
`Data` root. The comparison is case-folded and component-wise: a plan intent at
`Textures/Shared/leaf.dds` keeps the recorded directory `textures` and
`textures/shared`. A discarded plan can no longer Apply; its next attempt is
`StalePlan`, because it would write files whose parents can no longer be
reclaimed.

A successful Restore removes the deploying plan's recorded directories
deepest-first under the same veto and only when the live directory is still the
recorded identity and is empty (the kernel checks emptiness in `unlinkat`). The
veto applies to parents bound by another unclaimed, non-discarded plan; a
vetoed directory is left in place and its receipt is retained so that plan's own
Restore can reclaim it later. A missing, changed or non-empty directory is left
in place and never fails Restore.

Schema version 16 adds `plan_preview_discards`; a version 15 catalog, which
already has `plan_preview_parents`, gains it on open. Windows keeps neither the
creation step nor the cleanup.

## Consequences

- Ordinary mods can add Data subdirectories, which is required for parity.
- A preview writes empty directories before Apply. This is a visible deviation
  from the earlier "preview writes nothing" rule; the path is contained and no
  file byte is written.
- Empty directories are harmless to Skyrim and cost only namespace entries.
- The cleanup is best-effort, not a second transaction. A failed removal leaves
  the directory and its receipt; it never removes a directory by name alone
  without re-proving identity and containment.

Residuals:

- A Restore completed through `Recover` settles the pending operation on the
  recovery route and does not run the directory cleanup, so it can leave the
  recorded empty parents behind (`crates/workspace/src/deploy.rs`,
  `recover_pending`).
- A crash or power loss after `mkdirat` but before the plan transaction commits,
  and any preview whose parent set exceeds the record budget, leave directories
  with no receipt. A later Apply or Restore cannot reclaim them.
- A preview that is never applied, refused or restored (the client abandons it)
  leaves its empty directories and an unclaimed plan; they remain until a later
  Restore of that plan.
- Plans created by a catalog before this record existed have no parent rows, so
  their Restore leaves those directories.
- Power-cut durability of the `mkdirat` entry is not claimed; the deployment
  barrier fsyncs the published file and its parent, not a separate
  directory-entry receipt.
- The removal re-checks the recorded identity immediately before `unlinkat`,
  but a same-privilege process that swaps the directory between the check and
  the unlink is outside the threat model.
- If this decision is wrong, the cost is residual empty directories after an
  abandoned preview, a refused Apply or a Restore, not lost or displaced game
  data.
