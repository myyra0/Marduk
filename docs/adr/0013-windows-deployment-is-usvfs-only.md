# ADR 0013: Windows mod deployment is USVFS only

**Date:** 2026-11-26  
**Status:** Accepted by owner. Updates [ADR 0010](0010-deployment-modes.md) from M3 onward.

Windows Hardlink is out of scope, not deferred parity work. Windows has one mod deployment route: managed game/tool launch through the pinned USVFS connector. No physical staging into the public game tree, relocated-game substitute, physical fallback, or direct modded launch outside the manager. If an applicable process or installation cannot use USVFS, refuse the route and give the reason. Linux keeps exactly the existing Hardlink and private-view modes; bound and direct-shadow execution are routes of the latter, not additional modes.

This restricts **mod deployment**, not checked local storage, save edits, or the ability to read and finish recovery records that already exist. An explicit game/tool operation may have an independently reviewed effect outside mod deployment, such as publishing tool output to a profile. It must not stand in for a rejected USVFS mapping. A title that can only achieve modded play through persistent writes to the public game tree on Windows needs an owner ruling, not a workaround. Retain Copy internally per ADR 0010; no new selectable physical method.

**Enforcement:** `ModeMatrix::for_platform`, `physical_mode`, and the Linux-only guard in `crates/workspace/src/deploy.rs`; `crates/workspace/tests/client_modes.rs` and `app/src/transport/modes.test.ts`. Qualification of new USVFS routes still requires native evidence per [G-PRIVATE-WIN](../architecture.md#decision-and-proof-register).

**Cost if wrong:** Tools or launchers that cannot participate in USVFS, or games that require physical mod placement on Windows, will have an explicit unsupported route. Supporting one later needs a new decision and native recovery proof, not a fallback.
