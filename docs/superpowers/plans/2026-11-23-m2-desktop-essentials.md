# M2 desktop essentials implementation plan

> **For the M2 controller:** Start at the [orchestrator handoff](m2/orchestrator.md) when the owner starts the run. Use `subagent-driven-development` in each approved top-level packet session. Do not send this index alone to a worker.

**Goal:** Deliver Skyrim SE onboarding, editable profiles and mods, local install, safe copy deployment and direct Steam play on Linux and Windows.

**Architecture:** Extend the M1 workspace and journal. `games` supplies one built-in game definition; native paths and processes stay in `platform`. Editable documents and payload folders are current state; SQLite records IDs, bindings and recovery, not a mirror of the documents.

**Tech stack:** Existing Rust workspace, SQLite, Tauri 2 and React. Keep the locked ZIP reader. Reader pins for 7z/TAR require the I01 gate.

**Spec:** [M2 design](../specs/2026-11-23-m2-desktop-essentials-design.md), [file authority ADR](../../adr/0007-editable-profiles-and-mod-folders.md).

## Dispatch and constraints

- Sequence: **G01 → P01 → I01 → D01 → L01 → A01**. Keep one writer on shared files. Read the spec's upstream references before writing complex logic; a local checkout is fine. Verify a license before copying or bundling code. Record exact source and adaptation in the owning report.
- Before each dispatch, freeze the owning brief's tests, record their expected failures, and mark only that packet `ready`. Sol owns high-risk native/recovery oracles. Implementers do not pick readers, journal transitions, supported native layouts, product behavior or fallbacks. Return a discrepancy to the controller.
- Use a fresh catalog per G01 and the ADR. Recover and Restore deployed M1 test fixtures in M1 before reusing the installation.
- Btrfs on Linux and native NTFS on Windows; verify the exact layouts used. No delta, link modes, VFS, automated Deploy/Restore, or power-cut claim. No arbitrary Skyrim settings path. Do not add new frontend dependencies or do final visual work without the approved Figma design.
- Reuse the existing `Request`/`Envelope` transport and stable `Code`s. Request IDs are decimal strings at the wire; native paths enter through checked picker tokens or CLI paths. Keep profile, installation and plan identity explicit in effect requests. Tests and library APIs do not rely on frontend state.
- No real game writes or launch during planning. Run the real-game smoke last, in an approved test installation, after synthetic/native scratch tests. A missing environment blocks its acceptance row; it does not authorize a workaround.

## Review focus

- Different installation selected after the picker or preview: never acts on that installation (G01, D01).
- Removed/malformed editable file or a changed mod payload: do not regenerate user state or apply the old preview (P01, D01).
- Failed archive replacement after some entries stage: prior member and bytes still work (I01).
- A crash after files on one destination volume changed: restore from recorded evidence, not the current profile (D01).
- Steam handoff not observed or Steam-launched Skyrim still running: report the difference and recheck before writing (L01).

## Worker briefs

- [ ] [G01 — discovery and registration](m2/g01-discovery.md). [Linux predecessor results](../../research/m2-g01-test-first.md) are recorded; verify the frozen test diff matches them before dispatch.
- [ ] [P01 — editable profiles and folders](m2/p01-profiles.md).
- [ ] [I01 — local archives and installation](m2/i01-local-install.md).
- [ ] [D01 — copy and Skyrim settings](m2/d01-copy.md).
- [ ] [L01 — Steam Play and running guard](m2/l01-steam.md).
- [ ] [A01 — desktop and installed acceptance](m2/a01-desktop-acceptance.md).
