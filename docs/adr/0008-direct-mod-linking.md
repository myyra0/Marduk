# ADR 0008: Link mod payload directly

**Date:** 2026-11-24

**Status:** Accepted. Supersedes the "manager-owned mutable source per generation" rule in the [physical-links draft](../contracts/m2-physical-links.md), and the "library bytes are never mutated" clause of [M2 deployment and launch](../contracts/m2-deployment-and-launch.md).

Hardlink and private-view deployment first copied each winning mod file into a Marduk-owned staging area, then linked or exposed the copy. That protects the mod library from game writes, at the cost of roughly the deployed size in extra storage — about another 100 GB on a 100 GB modlist. Both references link directly from the mod folder instead: legacy hardlinks mod files into the tree, and USVFS redirects reads to the mod file. Neither duplicates payload.

Link mod and vanilla payload directly. Do not create a per-generation mutable copy of it. Two behaviours follow, and both are intentional:

- A new file created by the game or a tool is captured into the launching profile's output role (the Overwrite equivalent), as the references do.
- A write to an existing mod file, through a hardlink or through USVFS, changes that mod file in place. Nothing captures it, and it is not an error. The change is visible to every profile that uses the folder on its next deploy, consistent with [ADR 0007](0007-editable-profiles-and-mod-folders.md).

Recovery still applies to what Marduk displaces: vanilla originals are backed up and restored, a publication is journaled, and an interrupted operation rolls back or completes. A deployed name whose inode still matches the recorded library file is detached by Restore without touching the bytes; bytes changed in place stay in the mod. A replaced inode is the existing conflict case, retained for review rather than deleted.

**Cost if wrong:** a game or tool that rewrites a mod file silently changes the library, and other profiles pick that up on their next deploy. There is no per-edit history. Mitigations available later, none required now: detect and surface mods whose bytes changed since deploy, or opt in to copy-on-write clones for selected file types. Reverting to per-file copies costs the disk this decision removes.
