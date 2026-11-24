# ADR 0008: Selectable deployment is Linux Hardlink, Linux private view and Windows USVFS

**Date:** 2026-11-24

**Status:** Accepted. Supersedes the deployment-mode selection in [ADR 0001](0001-resolve-deployment-before-placement.md); the resolution-before-placement rule still stands.

Physical Copy is no longer a selectable deployment mode. This slice ships three user-selectable modes:

| Mode | Platform | Publication | Outside-Marduk launch |
|---|---|---|---|
| Linux Hardlink | Linux | Physical: publish a link from an operation-owned working inode in the target's link domain, journaled and restorable | Supported on the qualified layout when the game is launched directly |
| Linux private view | Linux | Materialised shadow tree exposed through a bound namespace for a reviewed managed launch | Not modded; the clean install stays visible |
| Windows private view | Windows | Pinned native USVFS mapping for a reviewed managed launch | Not modded in this slice |

Windows Hardlink is deferred: no suitable reference implementation was found at the pinned revision, so it is neither implemented nor stubbed. Copy remains an internal primitive for staging, archive install, settings transfer and retention; it is never offered as a deployment mode and never becomes an automatic fallback. An automatic switch between modes and a plain launch after a failed managed launch are both forbidden.

Keep the existing profile, resolver, checked-root, durable-identity and journal/recovery authority. Physical modes keep the existing preview/apply/restore/recover operations and stable error envelope; a private view is a managed launch of one bound profile, reports launch and cleanup separately, and creates no physical generation. A private route on a root with pending or active physical effects reports `Busy` and does not auto-Restore.

Hardlink never publishes from the shared editable mod folder, a vanilla file or a recovery pre-image. Each file intent stages one independent working inode inside the target's proven link domain and publishes a link to that inode. A game edit to the deployed inode is retained on Restore; an unknown replacement inode is a conflict, not silently reclaimed. Recorded working sources stay until no live or recovery reference needs them, and staging space is measured rather than advertised as zero-copy.

Private views prepare from one bound installation/profile snapshot, separate writable input from a profile-owned output role, bind cleanup and capture to the recorded launch/profile, reserve before spawn, never replay an uncertain spawn, and never clean underneath a live or unobserved child. No resident service, helper install, broader sandbox access or OverlayFS/FUSE fallback is added to reach that result.

**Cost if wrong:** Linux Hardlink adds a per-file working inode and therefore real staging space; the library is not the published inode. Windows loses direct modded Steam launch until a qualified route exists. A private view that cannot use the bound route on an observed launcher is reported unsupported instead of falling back, which narrows the workflow for that launcher. If a later requirement needs per-mod modes, cross-domain physical deployment, Windows Hardlink, symlink deployment or a resident view service, it needs a new dated decision and its own recovery and native evidence.
