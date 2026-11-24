# M2 deployment and managed-launch contract

**Status:** Frozen by B00, 2026-11-24, against [ADR 0010](../adr/0010-deployment-modes.md) and [ADR 0008](../adr/0008-direct-mod-linking.md). This is the typed boundary H01, V01, V02 and A01 share. It extends the [M1 recovery contract](m1-recovery.md); it does not restate its guarantees.

## Modes

| Wire `mode` | Platform | Creates a physical generation | Managed launch owns cleanup |
|---|---|---|---|
| `linux_hardlink` | Linux under `marduk-platform` | Yes | No |
| `linux_private_view` | Linux under `marduk-platform` | No | Yes |
| `windows_usvfs` | Windows under `marduk-platform` | No | Yes |

Copy is not a mode. An unsupported or wrong-platform mode returns `UnsupportedTarget` before any public or private write, with no fallback. `settings` is orthogonal to `mode`: `full` writes the verified `plugins.txt`/INI roles, `assets_only` does not. A physical plan records both; apply and restore use the recorded values, never the current request or selection. A client without a qualified settings route refuses `full` with `UnsupportedTarget`; it never substitutes `assets_only`.

## Physical operations (`linux_hardlink`)

Existing `deploy_preview`, `deploy_apply`, `restore`, `recover` and `operation` keep their M1 shapes and the stable `Code` envelope, with these additions:

| Request | Addition |
|---|---|
| `deploy_preview {atRevision, mode, settings}` | `mode` and `settings` are required for a new plan; the preview echoes both. A plan is bound to the selected installation/data identities exactly as in M1. |
| `deploy_apply {planId}` | Uses the recorded mode/settings. A reopened plan whose recorded installation/data root no longer matches returns `TargetUnavailable`; a changed profile revision or source fingerprint returns `StalePlan`. No re-resolution and no mode substitution. |
| `restore {installationId}` | Restores the recorded generation regardless of current selection, as in M1. |
| `recover {installationId}` | Reconciles the one recorded pending operation for that installation, as in M1. |

Hardlink invariants (frozen for H01):

- Each file intent publishes the approved library file directly in the target's proven link domain; the public name links that file, never a vanilla file or a recovery pre-image. No per-generation working copy of mod payload exists ([ADR 0008](../adr/0008-direct-mod-linking.md)).
- Source/public identity checks name the inode, ownership, bytes and link ownership at each phase. A deployed name is the library inode; a second target of the same library file shares that inode, so an extra link is not by itself a conflict. An inode that is not the recorded library file, a foreign filesystem/link domain, `EXDEV`, ENOSPC, access denial or a missing prerequisite fails the operation. There is no Copy publication fallback and no per-generation staging directory.
- Atomic publication and detached bytes use the existing recovery journal, replacement and retain slots. A mod link is detached by identity and never followed into its referent. Vanilla pre-images and displaced originals keep the existing copy/retain behavior; only the mod payload is linked.
- Restore restores the recorded original bytes for a displaced game file and detaches the mod link; bytes written through the link stay in the mod in place. A replaced inode is retained as the existing conflict, never silently deleted.

## Private operations (`linux_private_view`, `windows_usvfs`)

| Request | Exact behavior |
|---|---|
| `launch_preview {installationId, atRevision, executable}` | Binds the selected installation and exact profile revision, resolves winners, reads each winner's live library identity, length and SHA-256, checks that no pending or active physical generation exists on that root, and returns the reviewed launch intent: platform mode, executable role/id, working directory, mapped roots, settings roles and output role. No process is spawned and no view is prepared. |
| `launch_apply {launchId}` | Rechecks the current installation selection and the recorded live library fingerprints, then prepares the view, reserves the launch and spawns. A selection change or a library change after Preview is `StalePlan`; nothing is prepared or spawned. Returns a launch record immediately after a successful spawn and does not wait for exit. An uncertain spawn returns `LaunchFailed` and is not retried. |
| `launch_status {launchId}` | Returns `launch` and `cleanup` separately. `launch.state` is `prepared`, `running`, `exited`, `capture_failed` or `failed`; `cleanup.state` is `pending`, `complete` or `blocked` with a reason. A live or unobserved participating child blocks cleanup; there is no time-based deletion. |
| `launch_cleanup {launchId}` | Retries cleanup and capture for a recorded launch. It never launches, never replays an uncertain spawn, and never treats a missing child as success without recorded exit evidence. |
| `launch_discard {launchId}` | Removes a prepared-but-never-spawned view. Refuses when a spawn may have occurred. |

Private invariants (frozen for V01/V02):

- Prepare from one bound installation/profile snapshot. Mod files are linked or exposed directly, never copied into the view; a write to an existing mod file changes that mod in place, as under the reference ([ADR 0008](../adr/0008-direct-mod-linking.md)). New files are captured to the profile-owned output role. On Linux a shadow keeps its own copy of vanilla files, so a vanilla edit changes only that view and is captured; the clean install is never an effect destination. The logged-in user can still read the view outside the managed process only where the platform route exposes it; the clean install stays the default outside the route.
- A recorded mod link is skipped by its prepared identity, not by name: while the view file still carries the recorded `(dev, ino)` the bytes stay in the mod, and a different inode at that path (a temp file renamed over it, or a delete then create) is captured to the output role. Capture replaces an output file only from a completed temporary file in that output directory; a reparse-point destination or parent is refused, not followed.
- Capture is bound to the recorded launch and launching profile, even if the current selection changes. Capture runs once after observed exit; on a cut it either retains the exact output once or preserves the tree and reports `pending`/`blocked`.
- `Busy` is returned when a physical plan is pending/active on the same root. A private route does not auto-Restore.
- A missing wrapper, prerequisite, binding or executable fails before spawn; the plain game is never launched as a substitute.

Stable error outcomes for private routes: `UnsupportedTarget` (unqualified mode/platform/route), `Busy` (physical work on the root), `StalePlan` (changed profile revision, selection or reviewed library fingerprint before prepare), `TargetUnavailable` (missing installation/executable), `InvalidPath`, `RecoveryConflict` (unprovable ownership after a cut), `LaunchFailed` (spawn refused or uncertain) and `Io`. New codes are added only by the owning packet and are listed in its brief.

## Owned paths and isolation

- Physical vanilla pre-images, backups and retained artifacts stay under the operation directory beneath the app-owned `effects/` root, or a checked slot in the target's link domain as the packet proves. A mod publication has no working source copy.
- Private views live under `app_data/views/<launchId>/` and are recorded in the catalog with their installation/profile/launch identity. Captured new files land in the launching profile's output role; a game or tool that edits an existing mod file changes that mod in place, as under the reference ([ADR 0008](../adr/0008-direct-mod-linking.md)).
- `core` sees only typed intents, identities and outcomes. `platform` owns link/link-domain and view primitives; `storage` owns journal/view records and recovery references; `workspace` composes them for CLI and Tauri.

## Test commands (frozen)

- `cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage`
- `cargo test --locked -p marduk-workspace --test physical_hardlink --test recovery_route --test native_deployment`
- `cargo test --locked -p marduk-workspace --test private_linux --test recovery_route`
- Windows: `cargo test --locked -p marduk-platform -p marduk-workspace`, then the named `private_windows` native cases per the V02 brief.
- Native cases run with the documented proof runner on the named scratch roots; a unit-only pass is not native evidence.
