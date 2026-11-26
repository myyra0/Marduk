# ADR 0010: Selectable deployment is Linux Hardlink, Linux private view and Windows USVFS

**Date:** 2026-11-24

**Status:** Accepted. Supersedes the deployment-mode selection in [ADR 0001](0001-resolve-deployment-before-placement.md). [ADR 0008](0008-direct-mod-linking.md) owns direct mod linking and supersedes the per-generation staging rule this ADR originally carried.

[ADR 0013](0013-windows-deployment-is-usvfs-only.md) supersedes the M2 Windows Hardlink deferral: it is out of scope from M3 onward. The M2 record below remains historical.

Physical Copy is no longer a selectable deployment mode. This slice ships three user-selectable modes:

| Mode | Platform | Publication | Outside-Marduk launch |
|---|---|---|---|
| Linux Hardlink | Linux | Physical: the public name links the approved library file directly, journaled and restorable | Supported on the qualified layout when the game is launched directly |
| Linux private view | Linux | Shadow of the clean install exposed through a bound namespace for a reviewed managed launch; mod winners are linked, not copied | Not modded; the clean install stays visible |
| Windows private view | Windows | Pinned native USVFS mapping for a reviewed managed launch; mod winners are exposed directly | Not modded in this slice |

Windows Hardlink is deferred: no suitable reference implementation was found at the pinned revision, so it is neither implemented nor stubbed. Copy remains an internal primitive for archive install, settings transfer, recovery backups and vanilla copies in a private view; it is never offered as a deployment mode and never becomes an automatic fallback. An automatic switch between modes and a plain launch after a failed managed launch are both forbidden.

Keep the existing profile, resolver, checked-root, durable-identity and journal/recovery authority. Physical modes keep the existing preview/apply/restore/recover operations and stable error envelope; a private view is a managed launch of one bound profile, reports launch and cleanup separately, and creates no physical generation. A private route on a root with pending or active physical effects reports `Busy` and does not auto-Restore.

Mod payload is linked, never copied for publication ([ADR 0008](0008-direct-mod-linking.md)). A write through a deployed name or a private view changes that mod file in place; that is expected, not an error. Vanilla originals are still backed up, journaled and restored; a replaced inode is the existing conflict case. Deploy adds no modlist-sized disk delta, only directory entries and vanilla backups. A cross-volume library/game layout refuses rather than copying. A private view captures new files into the launching profile's output role; existing vanilla copies in a Linux shadow stay private to that view if edited, and the clean install is never an effect destination.

**Cost if wrong:** a game or tool that rewrites a mod file changes the library, and other profiles see that change on their next deploy; there is no per-edit history. Linux Hardlink requires the library and the game target in one proven link domain; a split layout is unsupported instead of silently copied. Windows loses direct modded Steam launch until a qualified route exists (not in this slice). If a later requirement needs per-mod modes, cross-domain physical deployment, Windows Hardlink, symlink deployment or a resident view service, it needs a new dated decision and its own recovery and native evidence.
