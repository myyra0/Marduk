# Overwrite Implementation Plan

> Execute inline in the current session. Keep changes unstaged.

**Goal:** Make captured Data output visible and usable in the real desktop and give it the same priority on subsequent runs.

**Approved design:** Keep Overwrite per profile. Follow MO2’s pinned, always-on bottom row, highest loose-file priority, named moves into new or existing mods, and confirmed deletion. Retain selected-file operations from the reference. A new mod starts disabled, as in MO2; the review says so before moving files. Keep non-Data capture out of Overwrite. The owning contracts are [deployment and launch](../../contracts/m2-deployment-and-launch.md) and [recovery](../../contracts/m1-recovery.md).

**Architecture:** Project live, owned Data captures from durable receipts into one effective layer. Reuse the layer for file ownership, plugin discovery and reviewed launch/deploy effects. Manage its bytes through the checked file move/removal journal; expose only scoped requests to the desktop.

**Tech stack:** Rust workspace/storage/platform, Tauri 2, React.

**Constraint:** Use the existing receipts and journal. No migration or compatibility path for earlier development builds. Recheck the implementation inline.

**Result:** [Runtime evidence](../../research/overwrite-evidence.md). The inline recheck corrected a second-launch casing mismatch; the native Windows follow-up corrected replay and move failures caused by file permissions. Physical replay uses the existing journal's generated-file representation; its bounds are documented in the owning contract.

## Evidence and reference choices

- `app/src/data/transportApi.ts` projects no pinned Overwrite row and assigns `capturedFiles: []`. Both desktop actions return `UnsupportedTarget`; `transportApi.test.ts` expects the refusal. Nine existing `m3_overwrite` tests passed against the launch-specific copy API. A scratch test reused that fixture to capture `Data/textures/captured.txt`, then prepared a second launch in the same profile: reading that path from the second view returned `NotFound`. The prepared view used a synthetic child; this is not a native Windows runtime result.
- MO2 `src/profile.cpp:514–520` and `src/organizercore.cpp:2091–2142` enable Overwrite at the highest priority and map it after mods. Adapt this order and `src/modlistviewactions.cpp:1395–1493`’s named move and confirmed clear workflow. MO2 uses one instance directory and a new mod defaults to disabled (`src/profile.h:379`); retain the latter, preserve Marduk’s recorded profile ownership.
- The reference `Utils/vfs/overlay.py:1638–1657` also gives Overwrite the final layer. `Games/base_game.py:2103–2116` shares or isolates it according to mod storage; `gui_qt/files/overwrite.py:596–793` acts on selected paths. Adapt path selection and counts. Use journaled, no-clobber publication and checked source removal rather than shell move or recursive clear. No reference implementation code is required.

## Implementation

### 1. Current files and provenance

**Files:** `crates/storage/src/private_views.rs`, `crates/workspace/src/{outputs,overwrite,lib,wire}.rs`, `crates/workspace/tests/m3_overwrite.rs`.

- [x] Add `overwrite_list { installationId, profileId }` for current Data receipts.
- [x] Verify newest receipt selection and leave an unreceipted sentinel untouched. Keep the original capture-owner and settings-role regression tests.

### 2. Effective priority

**Files:** `crates/workspace/src/{launch,deploy,file_index,settings,outputs}.rs`, `crates/platform/src/{linux_view,windows_usvfs}.rs`; add a core source type only where needed to project the same resolution.

- [x] Run `captured_data_is_visible_on_the_next_managed_launch` and verify edits re-capture without a case alias.
- [x] Project Overwrite as the highest-priority loose Data layer in the file index and plugin inventory. Bind launch review to effective bytes; stage overwrite outputs as writable copies.
- [x] Verify `overwrite_priority_matches_file_index_and_physical_deploy` and `captured_plugin_is_available_in_profile_order` on Linux.

### 3. Reviewed moves and deletion

**Files:** `crates/workspace/src/{overwrite,lib,wire}.rs`, reuse `crates/storage/src/operation_journal/save_changes.rs`, tests in `crates/workspace/tests/m3_overwrite.rs`.

- [x] Add scoped `overwrite_change_preview` and `overwrite_change_apply`, including collision refusal, disabled new-mod creation, and journaled per-file cleanup.
- [x] Verify selection, successful deletion, stale review refusal, and a process cut after verified destination publication on Linux.

### 4. Real desktop and package route

**Files:** `app/src-tauri/{build.rs,src/{commands,lib}.rs,capabilities/}`, `app/src/transport/`, `app/src/data/`, `app/src/desktop/{DesktopApp.tsx,screens/OverwriteScreen.tsx}`.

- [x] Register scoped commands and regenerate the schema, parser and types.
- [x] Put the pinned Overwrite row outside persisted mod order and use the native list and reviewed actions. Follow recorded launches through cleanup and refresh the capture list.
- [x] Verify the native command adapter, command allowlist, rendered demo review/cancel/apply flow, and narrow browser layout.

## Verification

The [evidence report](../../research/overwrite-evidence.md) records the Linux, browser, and native Windows checks for the existing routes.
