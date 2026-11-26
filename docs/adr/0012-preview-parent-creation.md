# ADR 0012: physical preview may create missing destination parents

**Status:** Accepted 2026-11-25 (`e449a7f`).

## Context

A vanilla Skyrim SE `Data` directory contains only the official archives and
plugins; it has no `textures/`, `meshes/` or similar directory. A physical
deployment that refused every missing destination parent therefore refused
ordinary mods. This was deferred as D-15 pending "a creation step with its own
rollback rule".

The first real-game installed run exposed the gap: `textures/winner.dds` was
refused with `InvalidPath` before any plan existed.

## Decision

On Linux, the physical preview resolver creates missing **empty** parent
directories beneath the verified `Data` root with `mkdirat` on an already
verified directory descriptor, then re-lists the component, rejects links and
re-proves device, mount and filesystem-tree containment. The created directory
becomes the reviewed parent identity. The same resolver is used by the internal
copy proof lane; Windows product deployment keeps the refusing physical resolver
under [ADR 0013](0013-windows-deployment-is-usvfs-only.md).

The creation step has no separate rollback. An abandoned, refused or failed
preview, and a successful Restore, may leave empty directories in the game tree.
Restore removes deployed files but does not remove those directories. Exact
vanilla directory topology is not restored. Power-cut durability of the
`mkdirat` entry is not claimed; the deployment barrier fsyncs the published file
and its parent, not a separate directory-entry receipt.

## Consequences

- Ordinary mods can add Data subdirectories, which is required for parity.
- A preview writes empty directories before Apply. This is a visible deviation
  from the earlier "preview writes nothing" rule; the path is contained and no
  file byte is written.
- Empty directories are harmless to Skyrim and cost only namespace entries. If
  exact cleanup becomes a requirement, a later packet must track created
  directories in the plan/journal and remove only those that are still empty.
- If this decision is wrong, the cost is residual empty directories after an
  abandoned preview or Restore, not lost or displaced game data.
