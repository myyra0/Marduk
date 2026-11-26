# M2 desktop essentials implementation plan

> **For the M2 controller:** Start at the [orchestrator handoff](m2/orchestrator.md) when the owner starts the run. Use `subagent-driven-development` in each approved top-level packet session. Do not send this index alone to a worker.

**Goal:** Deliver Skyrim SE onboarding, editable profiles and mods, local install, then Linux Hardlink, Linux and Windows private-view deployment with a managed launch, replacing selectable Copy. **The owner accepted M2 with limitations on 2026-11-26 at `210df24`; see [status](../../m2/status.md) and [limitations](../../m2/limitations.md).**

**Architecture:** Extend the M1 workspace and journal. `games` supplies one built-in game definition; native paths, links, views and processes stay in `platform`. Editable documents and payload folders are current state; SQLite records IDs, bindings, recovery and private-view references, not a mirror of the documents.

**Tech stack:** Existing Rust workspace, SQLite, Tauri 2 and React. Keep the locked ZIP reader. Reader pins for 7z/TAR require the I01 gate. Linux private views use the pinned shadow-tree and bound-namespace route; Windows uses the pinned native USVFS runtime.

**Spec:** [M2 design](../specs/2026-11-23-m2-desktop-essentials-design.md), [deployment backend design](../specs/2026-11-24-deployment-backends-design.md), [ADR 0010](../../adr/0010-deployment-modes.md), [file authority ADR](../../adr/0007-editable-profiles-and-mod-folders.md).

## Dispatch and constraints

- Sequence: **G01 → P01 → I01 → B00 → H01/V01/V02 → A01**. B00 is the owner-approval routing gate in the [deployment backend plan](2026-11-24-deployment-backends.md) and updates this index before packet work. D01 is superseded as written; H01 owns physical deployment, V01/V02 own private views, A01 retires Copy and finishes clients. Keep one writer on shared files.
- Before each dispatch, freeze the owning brief's tests, record their expected failures, and mark only that packet `ready`. Implementers do not pick readers, journal transitions, supported native layouts, product behavior or fallbacks. Return a discrepancy to the controller.
- Use a fresh catalog per G01 and the ADR. Recover and Restore deployed M1 test fixtures in M1 before reusing the installation.
- Btrfs on Linux and native NTFS on Windows; verify the exact layouts used. No delta, per-mod modes, cross-domain physical deployment, Windows Hardlink, symlink deployment or power-cut claim. Copy is not selectable and is never a fallback. No arbitrary Skyrim settings path. Do not add new frontend dependencies or do final visual work without the approved Figma design.
- Reuse the existing `Request`/`Envelope` transport and stable `Code`s. Request IDs are decimal strings at the wire; native paths enter through checked picker tokens or CLI paths. Keep profile, installation and plan identity explicit in effect requests. Tests and library APIs do not rely on frontend state.
- No real game writes or launch during planning. Run the real-game smoke last, in an approved test installation, after synthetic/native scratch tests. A missing environment blocks its acceptance row; it does not authorize a workaround.

## Review focus

- Different installation selected after the picker or preview: never acts on that installation (G01, H01, V01, V02).
- Removed/malformed editable file or a changed mod payload: do not regenerate user state or apply the old preview (P01, H01).
- Failed archive replacement after some entries stage: prior member and bytes still work (I01).
- A crash after files on one destination volume changed: restore from recorded evidence, not the current profile (H01).
- An edited or foreign hardlink target is not silently replaced; original bytes stay recoverable (H01).
- A private launch never falls back to a plain launch, and capture/cleanup bind to the launching profile (V01, V02).
- Steam handoff not observed or Steam-launched Skyrim still running: report the difference and recheck before writing (V01, A01).

## Worker briefs

- [x] [G01 — discovery and registration](m2/g01-discovery.md). Accepted; Linux and Windows registry/known-folder rows passed. The real Windows Skyrim library/settings row is A01 installed evidence.
- [x] [P01 — editable profiles and folders](m2/p01-profiles.md). Accepted 2026-11-25 (`ce37672`); file-backed profiles and mod folders.
- [x] [I01 — local archives and installation](m2/i01-local-install.md). Accepted 2026-11-25 (`9489a6f`); ZIP, 7z and plain/gzip/bzip2/xz TAR with Append/Replace/Reinstall/Discard.
- [ ] [B00 — approval, baseline and routing](2026-11-24-deployment-backends.md#b00--baseline-and-routing). Not a worker packet; the controller runs it.
- [x] [H01 — Linux physical Hardlink](m2/h01-hardlink.md). Accepted 2026-11-24; supersedes D01's copy effects and carries its settings behavior. Settings/Steam/P01 rows remain open.
- [x] [H01 settings/plugin transfer](m2/h01-settings.md). Accepted `5961b28`; Linux/Btrfs and tmpfs transfer/save-back tested; Windows deploy/restore and native INI read/profile-write recorded `431969b`; composed core engine/journal `de6b43c`; Workspace/client route not run.
- [ ] [V01 — Linux private view](m2/v01-linux-view.md). Implemented `6573c60`; Steam/Proton route `93a8392` with frozen synthetic tests and Sol PASS. Real installed launch, tool registry and Flatpak rows remain open.
- [ ] [V02 — Windows USVFS](m2/v02-windows-usvfs.md).
- [ ] [D01 — copy and Skyrim settings](m2/d01-copy.md). **Superseded as written**; its [settings section](m2/d01-copy.md#skyrim-settings) is carried by H01. Do not dispatch its copy effects.
- [ ] [L01 — Steam Play and running guard](m2/l01-steam.md). Its observation guard is carried into H01/A01; no direct modded Steam route on Windows in this slice.
- [ ] [A01 — desktop and installed acceptance](m2/a01-desktop-acceptance.md). Functional harness/CLI/import controls, real desktop transport, plugin view/edit and full-settings wiring implemented (`69631fe`); installed shell/plugin panel smoke recorded (`6256986`); real hardlink row recorded; actual game main menu, VFS game/tool, Windows USVFS installed and visual rows open.
