# M2-V01 worker brief: Linux private view and managed launch

**Status:** Dispatch after H01 is accepted. Model: `opencode-go/deepseek-v4.1-flash#high`. Reviewer: independent DeepSeek; Sol only for an unclear ownership/recovery invariant.

**Read first:** [plan](2026-11-24-deployment-backends.md#v01--linux-private-vfs-and-managed-launch-contract), [managed-launch contract](../../contracts/m2-deployment-and-launch.md), [ADR 0010](../../adr/0010-deployment-modes.md) and [ADR 0008](../../adr/0008-direct-mod-linking.md), [source crosswalk](../../research/deployment-backend-reuse.md), [baseline](../../research/2026-11-24-deployment-baseline.md).

**Predecessors:** H01 accepted. G01 has Linux evidence. P01 is **not** implemented, so there is no profile folder yet: use a recorded `app_data/runtime/<profileId>/` output role, keyed by the launching profile id, with a comment that P01/A01 adopts the real profile folder. Do not invent the P01 editable-modlist format. Settings are resolved from the existing `marduk_platform::steam::settings_paths` where the registration supplies them; an unresolved required settings role keeps the full route `UnsupportedTarget`.

## Goal

One Linux bound-route private view: a shadow of the bound installation/profile, exposed at the canonical game root for a reviewed managed launch. Vanilla files are private copies; mod winners are hardlinked from the library, so a write to a mod file changes that mod in place. New files are captured to the output role. No per-mod copy, no resident service, no OverlayFS/FUSE fallback, no plain launch.

## Files and modules

- Add `crates/platform/src/linux_view.rs` and register it in `crates/platform/src/lib.rs` for Linux only.
- Add `crates/storage/src/private_views.rs` and a migration `0004_private_views.sql` for the launch/view record.
- Extend `crates/workspace/src/lib.rs` with the ops below.
- Add `crates/workspace/tests/private_linux.rs`; extend `recovery_route.rs` only for the composed cut.

No CLI/Tauri work (A01). Do not change H01's link publication except a shared helper you name in the report.

## Wire shape (extends the frozen contract)

Add `Op` variants and serde DTOs:

| Request | Args | Result |
|---|---|---|
| `launch_preview` | `{installationId, atRevision, executable: {kind: "game"\|"tool", id?}}` | `{launchId, mode, executable, workingDirectory, gameRoot, dataRoot, settings: [{role, source, view}], outputDirectory, profileId, revision}`. Binds the selected installation and exact revision; `Busy` if a physical plan is pending/active on the same root; no spawn, no view. |
| `launch_apply` | `{launchId}` | `{launchId, launch: {state, pid?, startedAt?}, cleanup: {state, reason?}, outputDirectory}`. Prepares the view, reserves the launch, spawns, returns immediately after a successful spawn. |
| `launch_status` | `{launchId}` | Same record after reconciliation: `launch.state` in `prepared/running/exited/capture_failed/failed`; `cleanup.state` in `pending/complete/blocked`. |
| `launch_cleanup` | `{launchId}` | Idempotent reconciliation/capture/cleanup. Never spawns. |
| `launch_discard` | `{launchId}` | Removes a `prepared`-and-never-spawned view; refuses after a possible spawn. |

Stable codes: `UnsupportedTarget`, `Busy`, `StalePlan`, `TargetUnavailable`, `InvalidPath`, `RecoveryConflict`, `LaunchFailed`, `Io`. Add `LaunchFailed` to `Code` only if no existing code names a refused/uncertain spawn; the client test expects a typed refusal, not a plain launch.

## View preparation

Under `app_data/views/<launchId>/`:

- `root/`: an independent copy of the bound game root. Use `FICLONE`/reflink per file where the filesystem supports it (verified on Btrfs), otherwise ordinary copy. Preserve directories, regular files, modes and mtimes; recreate symlinks only if they stay inside the copied tree, otherwise refuse the route (`UnsupportedTarget`) rather than alias the original.
- Overlay winners at their exact relative paths under `root/<data>` by **hardlinking the library payload**, after removing the vanilla copy at that path. A write to that view file changes the mod file in place, as [ADR 0008](../../adr/0008-direct-mod-linking.md) requires. Verify the resulting inode and bytes against the resolved fingerprint before launch. If the link fails (different domain), refuse the route; do not copy the mod payload.
- `settings/<role>/`: profile-owned writable copies for `PluginSettings` and `GameIni` when the registration supplies those paths; bind each over the real directory. Missing required role for `full` → `UnsupportedTarget` before spawn.
- `output/`: the captured output role; the launch record names the launching profile id. Mod-link paths are recorded so capture never duplicates them; a mod edit is already in the library.
- Record the view root, settings mappings, output dir, launch id, installation, profile/revision and prepared file manifest (path, len, mtime) in the catalog. The manifest is how capture distinguishes new/changed files from the prepared view without hashing the whole game root.

## Launch and ownership

Probe before preparation: `bwrap --help` contains `--bind`/`--dev-bind`, and a real `bwrap --die-with-parent --dev-bind / / -- /bin/sh -c 'exit 0'` succeeds. A missing binary, bind support or namespace permission is a typed refusal with the reason.

Use:

```sh
bwrap --die-with-parent --dev-bind / / \
  --bind <view>/root <gameRoot> \
  [--bind <view>/settings/<role> <realSettingsDir>] \
  --chdir <cwd> -- /usr/bin/env <pinned env…> -- <command…>
```

- `Command::process_group(0)` so the managed launch has its own process group. Record `pid` and `pgid` in the same durable reservation that precedes the spawn.
- `launch_apply` returns immediately after a successful spawn. `launch_status`/`launch_cleanup` reconcile: `waitpid(pid, WNOHANG)` for exit, then `kill(-pgid, 0)` to detect a live participating child. Capture/cleanup only when the group is empty (or the child is provably gone). A wrapper exit with a live child leaves `cleanup.state = blocked`; no timer deletion.
- An uncertain spawn records `failed`, clears the reservation as not-replayable, and never spawns again.
- Capture once after observed exit: walk `view/settings/*` and `view/root/<data>` and copy files that are new or differ from the prepared manifest into `output/`, preserving relative paths, **excluding recorded mod-link paths**. New files go to the output role; a write to a vanilla copy is captured for that profile; a mod edit stays in the mod. Keep the view if capture is incomplete and report `pending`/`blocked`; repeat capture is idempotent (same bytes, no duplicates).
- `Busy` when a physical plan is pending/active on the root. No auto-Restore.

## Frozen acceptance tests

`crates/workspace/tests/private_linux.rs`, native cases `#[ignore]` where they need bwrap/namespaces:

| Test | Exact assertions |
|---|---|
| `bound_view_sees_winners_outside_stays_vanilla` | Inside a real bwrap namespace on the inert fixture: duplicate-path winner bytes, a vanilla-only file and exact `Data`/settings paths are visible as resolved. Outside the namespace the original root still has pre-deploy bytes. |
| `view_writes_follow_reference_policy` | A managed process overwrites, renames, deletes and creates under `Data` and settings. A new file is captured to the output role; an edit to an existing mod file lands in that mod file; a vanilla-only edit stays out of the clean install (view/output only); profile INI save-back still applies. No mod payload is copied into the view. |
| `failed_route_never_starts_plain_game` | Missing `bwrap`, missing bind support, denied namespace creation, missing executable and unresolved settings each refuse before spawn; no child start and no plain launch. |
| `view_capture_uses_launching_profile_after_restart` | Launch under profile A, change selection to B, cut after child exit before capture, reopen. Capture is applied once to A's output role (or preserved with `pending`/`blocked` and retryable state), not B. |
| `live_child_blocks_cleanup_after_wrapper_exits` | Wrapper exits while a participating child stays alive in the group: cleanup is `blocked`, no view deletion. After the child exits, cleanup completes. Repeat cleanup is a no-op. |
| `uncertain_spawn_is_not_replayed` | Cut after dispatch before receipt: reopen reports `LaunchFailed` or preserved uncertainty and never spawns a second child. |
| `private_launch_refuses_physical_root` | Pending/active physical generation on the same root: preview/apply returns `Busy`, no child, no generation change. |
| `launch_never_falls_back_to_unvirtualized` | If preparation or the bind fails after the command is built, the process is not started. |

Direct shadow launch, UMU/Proton routing beyond one qualified row, Flatpak and other launchers get independent report rows; do not infer them from the bound route.

## Commands and evidence

```sh
cargo test --locked -p marduk-platform -p marduk-storage
cargo test --locked -p marduk-workspace --test private_linux --test recovery_route
```

Run ignored cases with `bwrap --version`, `findmnt -T` on the scratch, and a recorded namespace probe. Write `docs/research/2026-11-24-v01-linux-view.md`: one row per named check, cold/warm preparation time and allocated bytes for the reference fixture (prove the view adds no modlist-sized copy; the vanilla copy and settings remain), and every `not run` row (real Skyrim, Steam/Proton, Flatpak). A passing synthetic launch is not a real-game or sandbox guarantee.
