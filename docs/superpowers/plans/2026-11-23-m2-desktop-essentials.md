# M2 desktop essentials implementation plan

> **For agentic workers:** Use `subagent-driven-development`. One approved top-level packet per orchestrator session. Follow `AGENTS.md` for model bindings, frozen tests, independent review, and escalation. G01 test preparation is approved; hold implementation for the tests-first checkpoint. This index is not a worker brief.

**Goal:** Deliver Skyrim SE onboarding, editable profiles and mods, local install, safe copy deployment and direct Steam play on Linux and Windows.

**Architecture:** Extend the M1 workspace and journal. `games` supplies one built-in game definition; native paths and processes stay in `platform`. Editable documents and payload folders are current state; SQLite records IDs, bindings and recovery, not a mirror of the documents.

**Tech stack:** Existing Rust workspace, SQLite, Tauri 2 and React. Keep the locked ZIP reader. Reader pins for 7z/TAR require the I01 gate.

**Spec:** [M2 design](../specs/2026-11-23-m2-desktop-essentials-design.md), [file authority ADR](../../adr/0007-editable-profiles-and-mod-folders.md).

## Dispatch and constraints

- Sequence: **G01 → P01 → I01 → D01 → L01 → A01**. Keep one writer on shared files. Read the spec's upstream references before writing complex logic; a local checkout is fine. Verify a license before copying or bundling code. Record exact source and adaptation in the owning report.
- Start with G01 after plan approval and a clean baseline check. Before each worker dispatch, the planner freezes the exact fixture into the named suite, records its expected failing result against the predecessor, and marks that packet `ready`. Sol owns high-risk native/recovery oracles. Other packet gates below are dependencies, not items to skip. Do not mark an entire milestone ready at once.
- **Do not send this index alone to a worker.** Send the owning brief and frozen test paths. [G01 has its detailed brief](m2/g01-discovery.md). The remaining sections are planner checklists until their briefs pin exact signatures/wire fields, named fixtures and red/green commands. The worker does not choose a reader, journal transition, native path, product behavior or fallback. If one is not specified, stop and return it to the planner.
- In G01, make the shared workspace `app_data_root_in(base)` return `base.join(APP_IDENTIFIER).join("m2")`; both clients already call it. Leave the old catalog and installation markers alone. Never adopt deployed M1 fixtures; use M1 to recover/Restore those first. No migration flags.
- Btrfs on Linux and native NTFS on Windows; verify the exact layouts used. No delta, link modes, VFS, automated Deploy/Restore, or power-cut claim. No arbitrary Skyrim settings path. Do not add new frontend dependencies or do final visual work without the approved Figma design.
- Reuse the existing `Request`/`Envelope` transport and stable `Code`s. Request IDs are decimal strings at the wire; native paths enter through checked picker tokens or CLI paths. Keep profile, installation and plan identity explicit in effect requests. Tests and library APIs do not rely on frontend state.
- No real game writes or launch during planning. Run the real-game smoke last, in an approved test installation, after synthetic/native scratch tests. A missing environment blocks its acceptance row; it does not authorize a workaround.

## Review focus

- Different installation selected after the picker or preview: never acts on that installation (G01, D01).
- Removed/malformed editable file or a changed mod payload: do not regenerate user state or apply the old preview (P01, D01).
- Failed archive replacement after some entries stage: prior member and bytes still work (I01).
- A crash after files on one destination volume changed: restore from recorded evidence, not the current profile (D01).
- Steam handoff not observed or Steam-launched Skyrim still running: report the difference and recheck before writing (L01).

## G01 — Discovery, registration and settings paths

- [ ] Freeze the [G01 worker brief](m2/g01-discovery.md) fixtures and record the baseline results. Then dispatch against that brief only.

## P01 — Editable profiles and mod list

**Depends on:** G01. **Files:** `crates/storage/src/{lib.rs,library.rs,profile_files.rs,schema.rs}`, the fresh migrations, `crates/core/src/{profiles.rs,ids.rs,resolve.rs}`, `crates/workspace/src/lib.rs`. Test: `crates/workspace/tests/m2_profiles.rs`.

**Interfaces:** In `profile_files.rs` parse and publish the profile documents named in the spec: `profile.toml` for name/options, `modlist.toml` for an ordered row list, `loadorder.txt` for optional explicit plugin state/order. Rows are `mod` (`member_id`, `mod_id`, name, enabled, optional notes/URL/properties) or `separator` (`member_id`, name, locked); order is low to high. Groups are sections bounded by separators; collapse, filter and saved view state never write the order. Use stable opaque IDs with registered directory locations, not file paths in editable references. Return a content token for the document being edited and require it in update calls. No generation of a new mod ID for hand edits.

Workspace ops: `list_profiles {installation_id}`, `select_profile {installation_id, profile_id}`, `create_profile {installation_id, name}`, `copy_profile {profile_id, name}`, `edit_profile {profile_id, at, patch}`, `remove_profile {profile_id, at}`, and `edit_modlist {profile_id, at, edit}`. `at` identifies contents of the document being changed. Profile patches set only name/hidden/locked; modlist edits are explicit tagged operations for member changes, empty mod, separator, reorder and batch enable/remove. Return the new snapshot, not a frontend patch. On-disk edits remain readable even when the profile is locked in the app.

- [ ] Freeze Default/Create/Copy/Rename/Hide/Lock/Remove cases. Copy gets distinct profile/member IDs but same mod folder IDs. Removing a deployed or pending profile fails without invoking Restore. Keep Default visible and protected from removal. New uses the captured baseline; Copy uses source profile files. Empty mods make an empty registered directory. Remove detaches membership, not payloads.
- [ ] Freeze `A`, disabled `B`, locked separator, `C`: a filtered/sorted/saved view leaves bytes and order alone; crossing the separator fails; a move inside a section updates only the intended row IDs. Batch enable/remove touches only submitted IDs. External valid edits appear on Refresh; malformed file reports its path and remains byte-for-byte unchanged; a stale edit fails without overwriting.
- [ ] Run `cargo test -p marduk-workspace --test m2_profiles` and `cargo test -p marduk-core --test priority`.

## I01 — Local archive install

**Depends on:** P01 for publication. **Files:** `crates/archive/src/{lib.rs,sevenz.rs,tar.rs}`, `crates/archive/Cargo.toml`, `crates/platform/src/library_stage.rs`, `crates/storage/src/library.rs`, `crates/workspace/src/lib.rs`. Tests: `crates/archive/tests/m2_archive.rs`, `crates/workspace/tests/m2_install.rs`.

**Interface:** Add `admit_archive<R: Read + Seek>(reader: R, limits: ZipLimits) -> Result<AdmittedArchive<R>, ArchiveError>` in `crates/archive/src/lib.rs`, with `Zip`, `SevenZ`, `Tar` cases. Keep `admit_zip` and its regression tests. Expose ordered logical entries and sequential streaming into checked staging; do not require random access or use a filesystem extractor. Treat source snapshots and their digest as format independent.

- [ ] Pin `sevenz-rust2` and `tar` plus the required gzip/bzip2/xz decoders after verifying locked APIs, licenses, 7z decoder-memory bounds, and buildability here and on Windows. No RAR, decoder fallback, universal helper, or format rewrite. If the candidate fails those checks, bring back the specific blocker; no worker chooses a new reader unreviewed.
- [ ] Freeze ordinary format fixtures with `Data/textures/winner.dds` containing `mod\n`; verify the payload under `textures/winner.dds`, including supported 7z under the wrong suffix. Preserve meaningful nested directories. A later unsafe path or truncated entry after a valid one leaves the old mod (`old\n`) and modlist unchanged. Reinstall with identical filename and size but a different digest is refused.
- [ ] Keep existing Import Preview/Apply. Picker and drop share that path; review each selected archive independently. Publish the new validated folder before the one `modlist.toml` update. Replace preserves member ID, order and enabled state. Do not use current files as evidence that an old interrupted import should be replayed.
- [ ] Run `cargo test -p marduk-archive` and `cargo test -p marduk-workspace --test m2_install` on Linux and Windows. Record list, stream, and install outcome for each format shipped.

## D01 — Copy and Skyrim settings

**Depends on:** G01/P01/I01. **Files:** `crates/core/src/{deployment.rs,recovery.rs,targets.rs}`, `crates/games/src/skyrim_se.rs`, `crates/platform/src/effects.rs`, `crates/storage/src/{native_effects.rs,operation_journal.rs}`, fresh migrations, `crates/workspace/src/lib.rs`. Test: `crates/workspace/tests/m2_copy.rs`; extend `crates/storage/tests/native_effects.rs` for native cut witnesses.

**Interfaces:** Reuse `DeployPreview`/`DeployApply`/`Restore`/`Recover` and the recorded plan/operation IDs. Preview binds installation ID, profile ID, profile inputs, and reviewed source bytes. Existing archive paths remain `Data` targets; internally admit the exact handler-selected `plugins.txt` and three named INIs as checked file intents rather than caller-supplied paths. Stage on the destination volume and reuse the existing checked publish/replace/detach protocol. Do not introduce dynamic destination roles or a settings engine.

- [ ] **Gate:** Sol freezes destination-local staging, original retention and the process-cut oracle against the existing journal before effect work. Prove Btrfs and native NTFS layouts in scratch, including ordinary Windows settings on `C:` and game on a separate NTFS volume. If the existing protocol cannot extend safely, stop that packet and bring back the narrow native blocker. No unqualified route gets a green availability row.
- [ ] Freeze two installations with same-named profiles. A deployed does not prevent B with distinct settings; shared settings refuse a second full deployment before effects. A missing drive leaves the affected deployment recoverable. A stale plan or edited payload makes no public writes. Unrelated paths survive, and a parent created during Deploy may remain empty after Restore.
- [ ] Freeze plugin case: a base list with unrelated `Other.esp`, official masters, and two app-managed plugins. Keep unrelated order, enable only eligible resolved entries, honor explicit disable/order, and report missing masters. Refresh shows manual live edits; Restore puts back the original and reports the retained whole edited file if displaced. Do not add reconciliation UI.
- [ ] Freeze INI case: Deploy `SkyrimPrefs.ini = profile\n` over `original\n`, let Skyrim write `game\n`, then Restore: profile becomes `game\n`, live becomes `original\n`. No transfer for an INI not copied by Deploy. If profile write fails, preserve the live file so Retry remains possible.
- [ ] Freeze a process cut after the first destination write but before the settings write, and one during Restore. Reopen against recorded IDs with a different profile selected. Recover yields original files/absence and preserves all required originals. Repeat is a no-op. Do not infer power-cut support.
- [ ] Run `cargo test -p marduk-workspace --test m2_copy`, `cargo test -p marduk-storage --test native_effects`, and the frozen native child-process commands from the Sol gate.

## L01 — Steam Play and running detection

**Depends on:** G01, D01. **Files:** `crates/platform/src/{steam.rs,linux.rs,windows.rs}`, `crates/workspace/src/lib.rs`. Test: `crates/workspace/tests/m2_steam.rs`.

**Interfaces:** Workspace `play {installation_id}` consumes verified Steam registration and deployment status and returns a handoff result, not a running claim. Report `Starting`, `Running`, `NotRunning`, or `Unknown` in status for this installation. Check native process identity and the actual game/prefix route before Deploy/Restore. Where a running game uses shared settings, refuse settings writes regardless of which registration launched it. Do not store a dispatch row or signal a name/prefix.

- [ ] Fake Steam fixture: profile B selected while profile A is deployed on the same installation shows A before handoff; Play does not mutate anything. Steam pointing to a different installation refuses launch. Starting blocks writes; an observed game keeps blocking after wrapper exit; waking after timeout without detection reports unobserved. Closing the app does not Restore. Status `Unknown` does not authorize a settings write.
- [ ] Validate native observation for the supported Steam route on both OSes. Timebox the optional Stop probe to the current adapter/known handle path. If no reliable owned game handle is returned, omit Stop; do not expand process matching or hold up Play. Actual game Play/exit is recorded at A01.
- [ ] Run `cargo test -p marduk-workspace --test m2_steam`.

## A01 — Desktop and native acceptance

**Depends on:** G01–L01; approved Figma only for the visual task. **Files:** `app/src/{App.tsx,App.test.tsx}`, `app/src/components/ModList.tsx`, `app/src/transport/wire.ts`, `app/src-tauri/src/commands.rs`, `app/smoke/desktop.ts`, `crates/cli/tests/workflow.rs`; results in `docs/research/m2-native-results.md`.

- [ ] Extend the existing shell and fixture transport with Scan/Browse, profiles/list, local install reviews, selected/deployed status, Deploy, Restore, and Play. Use the same command outcomes in CLI fixtures. Show disabled reasons and preserve keyboard access. No desktop-only game filesystem logic.
- [ ] Run `cargo test --workspace --locked`, `cargo fmt --all --check`, `npm --prefix app test`, and `npm --prefix app run build`; use the existing Windows/Linux desktop build and smoke jobs and record installed artifact names. If Windows automated driving is unavailable, perform and record a native manual run instead of calling the advisory job a pass.
- [ ] **Visual gate:** After the owner supplies the approved Figma design, implement it using Figma as the source. Test the visual changes in a browser and installed shell. Until then functional tests can run on the existing shell; no final design claims.
- [ ] **Last:** Run the spec's real-Skyrim workflow on each OS from the installed artifact. Record separate rows for Play from Marduk and direct Steam launch with Marduk closed. Verify active plugin and INI behavior, Restore bytes, and the actual game/process observation. Record what was not run. Submit the exact combined diff and recorded outcomes for the final independent Sol review. No publish action is implied.
