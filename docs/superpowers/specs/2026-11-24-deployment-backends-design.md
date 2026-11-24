# Deployment backends: hardlinks and private views

**Status:** Proposed replacement for the M2 deployment and launch direction. Review before dispatch. [Orchestrator handoff](../plans/2026-11-24-deployment-backends.md) · [Source and test crosswalk](../../research/deployment-backend-reuse.md).

## Decision

Retire physical Copy as a selectable deployment mode. Deliver Linux Hardlink and Linux private VFS from proven reference workflows, and native Windows private VFS using pinned USVFS. Postpone Windows Hardlink: no suitable reference implementation was found at the pinned revision. Keep symlink deployment, per-mod mode selection and cross-domain physical deployment out of this slice; they are not implicitly removed from parity.

Change direction before M2-D01, not after building temporary Copy. Keep G01/P01/I01, editable profiles and archive install, the resolver, checked roots, durable installation identity, and the publication/recovery journal. Carry over the relevant settings and process witnesses from D01/L01/A01, not their Copy assumptions. The first game witness is Skyrim SE. Synthetic executables qualify mechanisms before real-game testing.

| Mode | User workflow | Launch visibility |
|---|---|---|
| Linux Hardlink | Preview → Deploy → Play → Restore | The game directory is physically deployed. Direct Steam launch with Marduk closed is a retained witness on the qualified Linux route. |
| Linux private VFS | Select profile → managed Play/tool; capture output in that profile | Materialized shadow tree, process-private bind for the canonical path; direct shadow launch is a separate qualification for launchers such as UMU that cannot use the bind route. Outside the managed route, the original game files are visible. |
| Windows private VFS | Select profile → managed Play/tool through USVFS; capture output in that profile | USVFS presents approved mappings to participating processes at canonical paths. Outside the managed route, the original game files are visible. Direct Steam launch from outside Marduk is **not** a supported modded route in this slice. |

No automatic switch between modes, no plain launch when managed launch fails, and no Copy fallback. If the selected mode cannot be proved on the observed configuration, explain why. Copying or cloning bytes internally for private staging, recovery, or settings is not a deployment mode. No broad rewrite, new driver, hand-written hook engine, legacy catalog migration, automatic physical deploy/restore, or arbitrary root routing. Unqualified title, launcher, packaging and hybrid effects stay tracked as gaps.

## Approaches considered

- Finish M2 Copy, then replace it. Retains the existing Windows Steam witness short-term, but builds and qualifies product behavior slated for removal.
- Transplant the reference application or rebuild around its filesystem stack. Maximizes byte-for-byte reuse but duplicates Marduk's resolver, profiles and recovery; the Linux placement and launch code is not a standalone Rust crate.
- **Recommended: reuse at the backend boundary.** Keep reviewed file intents and the storage/ownership model. Translate the reference's substantive Linux behavior into Rust, reuse compatible pure logic and tests where they remove work, and keep USVFS native. Adapt only the MO2 connector behavior needed to call it; do not bring in the Qt shell, its process UI or its catalog.

## Rules the new backends must preserve

The [root](../../contracts/m1-root-verification.md), [resolution](../../contracts/m1-file-resolution.md) and [recovery](../../contracts/m1-recovery.md) contracts remain the authority for checked roots, priority and physical effects. `games` declares game layout, settings and supported executable roles; `platform` owns native linking, private views and process handles; `storage` binds durable artifacts to ownership; `workspace` composes them for CLI and Tauri. No Win32, Linux, Qt or Python API in core. Extend an existing boundary when the frozen tests require it; do not introduce a general launch or filesystem framework.

**Hardlink:** Publish from a checked, independent mutable inode owned by the exact generation and target, never directly from the shared editable mod folder, a vanilla file or a recovery pre-image. The working inode and public target must be in the same proven link domain. First qualify the existing Linux/Btrfs layout; reading library bytes from another filesystem neither proves that layout nor requires linking across filesystems. Atomic publication and detached bytes still go through recovery. Record both names' identities and ownership, not merely a matching digest or link count. If the game edits a deployed inode, retain those bytes and the original; an unknown replacement is a conflict. Reclaim a working source only after no live or recovery reference needs it. Measure private staging space; do not advertise zero-copy behavior from the library.

**Private views:** Prepare from one bound installation/profile snapshot and expose it only for a reviewed managed launch. Do not alias mutable game or tool access to original or library bytes. Separate input from a profile-owned output/work role and prove normal writes, edits, rename/delete and preservation after interruption with fixtures. Bind cleanup and capture to the recorded launch/profile, not current selection. Reserve before spawn, do not replay an uncertain spawn, and do not clean underneath a live or unobserved participating child. No new resident service. Neither a private namespace nor USVFS is a sandbox for arbitrary software; qualify exact expected file and launcher behavior and report limits.

**Skyrim settings:** Retain [D01's plugin and INI behavior](../plans/m2/d01-copy.md#skyrim-settings) for physical deployment, including retained edited plugins and whole-file INI save-back. For private play, route the named settings into the managed view and retain INI changes in the launching profile. The vanilla settings stay unchanged in the qualified private route. Do not quietly omit settings, publish them globally, or offer assets-only as an automatic substitute for an unqualified full route. Original Skyrim and tool visibility checks still apply.

**Reuse and recovery transition:** Use the project's [license and reuse rules](../../../AGENTS.md#license-and-reuse) and gate actual artifacts, not just repositories. Retiring the Copy control does not authorize deleting Restore or stranding a deployed root. For existing M1 or development fixtures, finish recovery and Restore with the matching build before testing the new path; preserve catalogs and original bytes. No migration is assumed. If a supported checkout already has users with pending/active Copy state, qualify its restore path before removing the old effect implementation or obtain a separate transition ruling.

## Approval and handoff

Approval covers the three-mode matrix, replacing M2-D01 before implementation, and the resulting loss of direct modded Steam launch on Windows until another qualified route exists. After approval, record the dated ADR and change the active roadmap/contracts in the owning packet; until then this proposal does not override them.
