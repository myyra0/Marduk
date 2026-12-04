# M2 deployment and managed-launch contract

**Status:** Frozen by B00, 2026-11-24, aligned by P01, 2026-11-25, against [ADR 0010](../adr/0010-deployment-modes.md), [ADR 0008](../adr/0008-direct-mod-linking.md) and [ADR 0011](../adr/0011-m2-file-backed-resolution.md). This is the typed boundary H01, V01, V02 and A01 share. It extends the [M1 recovery contract](m1-recovery.md); it does not restate its guarantees.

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
| `deploy_preview {atRevision, mode, settings}` | `mode` and `settings` are required for a new plan; the preview echoes both. `atRevision` is the scoped profile token. A plan is bound to the selected installation/data identities exactly as in M1, resolves one validated live `mods/<modId>/` inventory, and binds each reviewed winner by mod ID, exact source spelling, identity, length and SHA-256. A preview writes no file and publishes no plan: on Linux it creates any missing **empty** destination parent inside the verified Data root (contained by descriptor walk and link refusal), and the created directory is the reviewed parent identity, so a mod may introduce a new `Data/<dir>/`. An abandoned, refused or failed preview, and Restore, can leave those empty directories unreclaimed ([ADR 0012](../adr/0012-preview-parent-creation.md)). On Windows the inventory walk classifies leaves with `std` metadata; a non-junction reparse leaf is refused at source open (tracked as D-14); Windows physical deployment keeps the refusing resolver until D-13. |
| `deploy_apply {planId}` | Uses the recorded mode/settings. A reopened plan whose recorded installation/data root no longer matches returns `TargetUnavailable`; a changed profile token, inventory seal, source identity/length/digest or destination pre-state returns `StalePlan` (or `RecoveryConflict` for a changed destination). Apply re-observes before effects; it never updates the approved intents, re-resolves a winner or substitutes a mode. |
| `restore {installationId}` | Restores the recorded generation regardless of current selection, as in M1. |
| `recover {installationId}` | Reconciles the one recorded pending operation for that installation, as in M1. |

Hardlink invariants (frozen for H01):

- Each file intent publishes the approved library file directly in the target's proven link domain; the public name links that file, never a vanilla file or a recovery pre-image. No per-generation working copy of mod payload exists ([ADR 0008](../adr/0008-direct-mod-linking.md)).
- Source/public identity checks name the inode, ownership, bytes and link ownership at each phase. A deployed name is the library inode; a second target of the same library file shares that inode, so an extra link is not by itself a conflict. An inode that is not the recorded library file, a foreign filesystem/link domain, `EXDEV`, ENOSPC, access denial or a missing prerequisite fails the operation. There is no Copy publication fallback and no per-generation staging directory.
- Atomic publication and detached bytes use the existing recovery journal, replacement and retain slots. A mod link is detached by identity and never followed into its referent. Vanilla pre-images and displaced originals keep the existing copy/retain behavior; only the mod payload is linked.
- Restore restores the recorded original bytes for a displaced game file and detaches the mod link; bytes written through the link stay in the mod in place. A replaced inode is retained as the existing conflict, never silently deleted.

Managed archive edits share the deployment lifecycle. A Preview records a canonical seal of the admitted bounded byte edits; Apply recomputes that batch from live inputs and returns `StalePlan` before any placement or spawn when the seal is missing or different. An empty batch needs no seal. Apply finalizes only after the edits settle; a failed edit leaves the operation `Applying` for `recover`. Restore and Recover undo the journaled edits before reversing file placement, and an undo that cannot be proven leaves the pending operation and its originals. A title's declared repair capability selects the engine mirror; the mirror is written before the bytes, and the journaled originals remain the rollback source. One installation has at most one outstanding archive-edit scope: a new physical or private edit is `Busy` until the recorded scope is settled.

## Private operations (`linux_private_view`, `windows_usvfs`)

| Request | Exact behavior |
|---|---|
| `launch_preview {installationId, atRevision, executable}` | Binds the selected installation and exact profile revision, resolves winners, reads each winner's live library identity, length and SHA-256, checks that no pending or active physical generation exists on that root, and returns the reviewed launch intent: platform mode, executable role/id, working directory, mapped roots, settings roles and output role. No process is spawned and no view is prepared. |
| `launch_apply {launchId}` | Rechecks the current installation selection and the recorded live library fingerprints, then verifies the recorded archive seal, prepares the view, applies its archive edits, reserves the launch and spawns. A selection change, library change or archive change after Preview is `StalePlan`; nothing is prepared or spawned. Returns a launch record immediately after a successful spawn and does not wait for exit. A confirmed spawn refusal may undo its archive edits; an uncertain spawn returns `LaunchFailed`, retains the archive and both receipts, and is not retried. |
| `launch_status {launchId}` | Returns `launch` and `cleanup` separately. `launch.state` is `prepared`, `running`, `exited`, `capture_failed` or `failed`; `cleanup.state` is `pending`, `complete` or `blocked` with a reason. A live or unobserved participating child blocks cleanup; there is no time-based deletion. |
| `launch_list {installationId}` | Returns that installation's unresolved launches as `{launchId, launch, cleanup}` in id order, independent of the selected installation. It is a read only: no reconciliation, cleanup or process action runs. |
| `launch_cleanup {launchId}` | Retries cleanup and capture for a recorded launch. It never launches, never replays an uncertain spawn, and never treats a missing child as success without recorded exit evidence. |
| `launch_discard {launchId}` | Settles any recorded archive cut first, then removes a prepared-but-never-spawned view. Refuses when a spawn may have occurred; a failed archive undo leaves the view and records for retry. |
| `output_list {launchId}` | Returns `{installationId, launchId, files}` from the recorded capture receipts only. Each file carries its recorded `profileId`, `role`, role-relative `path`, opaque native `identity`, `sha256` and `len`. It never scans a profile output tree or compares files to infer ownership. |
| `output_promote_preview {installationId, launchId, profileId, at, role, path, target, conflict}` | Binds the recorded launch and its owner profile, the exact captured `(role, path, identity, len, sha256)`, the selected installation/profile and scoped revision, the explicit destination (`existing {memberId}` or `new {name}`) and `refuse`/`replace`. Only a recorded `data` capture is promotable; `plugin_settings` and `game_ini` are `UnsupportedTarget`, although `output_list` still reports them. A different owner, receipt or live output, a changed token or a locked profile is refused before a plan exists; under `refuse`, an existing destination file is `TargetCollision`. A preview publishes nothing. |
| `output_promote_apply {installationId, planId}` | Revalidates the selected installation/profile, token, capture receipt, live origin and destination, then copies into the destination mod directory through a temporary, verifies the reviewed length and digest, and publishes. Only a `data` plan is accepted; any settings-role plan is `UnsupportedTarget`. A changed origin, receipt or destination member is `StalePlan`; an existing destination under `refuse` is `TargetCollision`. Returns the published `modId`/`memberId`, the profile revision after publication (for an existing or a new destination), the bound files and `sourceKept: true`. |

Private invariants (frozen for V01/V02):

- For an install-as-data layout, the mapped Data root is the install root and Data captures are relative to the profile output root, without a child directory. A title declaring neither plugins nor settings maps no settings roles.
- Prepare from one bound installation/profile snapshot. Mod files are linked or exposed directly from `mods/<modId>/`, never copied into the view; a write to an existing mod file changes that mod in place, as under the reference ([ADR 0008](../adr/0008-direct-mod-linking.md)). New files are captured to `profiles/<profileId>/output/`. On Linux a shadow keeps its own copy of vanilla files, so a vanilla edit changes only that view and is captured; the clean install is never an effect destination. The logged-in user can still read the view outside the managed process only where the platform route exposes it; the clean install stays the default outside the route.
- A recorded mod link is skipped by its prepared identity, not by name: while the view file still carries the recorded `(dev, ino)` the bytes stay in the mod, and a different inode at that path (a temp file renamed over it, or a delete then create) is captured to the output role. Capture replaces an output file only from a completed temporary file in that output directory; a reparse-point destination or parent is refused, not followed.
- Capture is bound to the recorded launch and launching profile, even if the current selection changes. Capture runs once after observed exit; on a cut it either retains the exact output once or preserves the tree and reports `pending`/`blocked`.
- `Busy` is returned when a physical plan is pending/active on the same root. A private route does not auto-Restore.
- A private launch applies its required archive edits before the spawn reservation. An unconfirmed spawn retains the edited archive and both the journal and engine repair records; reconciliation reports cleanup `blocked` and never undoes those bytes while child activity is unknown. A recorded cut after the edit but before the reservation is undone before any re-Apply or Discard.
- A missing wrapper, prerequisite, binding or executable fails before spawn; the plain game is never launched as a substitute.

Stable error outcomes for private routes: `UnsupportedTarget` (unqualified mode/platform/route), `Busy` (physical work on the root), `StalePlan` (changed scoped profile token, selection or reviewed library fingerprint before prepare), `TargetUnavailable` (missing installation/executable), `InvalidPath`, `RecoveryConflict` (unprovable ownership after a cut), `LaunchFailed` (spawn refused or uncertain) and `Io`. New codes are added only by the owning packet and are listed in its brief.

Promotion is data-only, enforced by the routes: `output_promote_preview` and `output_promote_apply` refuse a `plugin_settings` or `game_ini` capture with `UnsupportedTarget`, while `output_list` still lists it. It copies a complete temporary into the destination directory and refuses before any name change when the reviewed digest does not match, so a failed publication leaves the captured source and the destination's original bytes intact. A `new` destination is one fresh empty mod created through the profile document; a failed publication never removes a completed payload. When the final name change reports a failure, it is classified by rereading the destination: the reviewed bytes are success, a different existing file is `TargetCollision`, and an absent or unreadable destination is `Io`. An uncertain document exchange retains its pre-image and reports `Io`. An Apply consumes its plan even when it refuses, so a retry needs a fresh Preview. Promotion never runs capture or view teardown and never removes the captured output. Residual: any publication error on a `new` destination keeps its member row, because the destination may already hold the reviewed bytes; the client reviews the reported failure rather than accepting an unproven rollback.

## Editable profiles and route projections (P01)

| Request | Result / exact mutation |
|---|---|
| `list_profiles {installationId}` | `ProfileHeader[]` in ascending ID, including hidden registrations. |
| `profile_view {profileId}` | `ProfileView {profile, modlistAt, rows}` reread from the documents. Refresh calls it again. |
| `select_profile {installationId, profileId}` | `ProfileView`; changes that installation's selection only. A profile of another installation is `InvalidRequest`. |
| `create_profile {installationId, name}` | New empty `ProfileView`; the installation's first profile is its Default. |
| `copy_profile {profileId, name}` | New `ProfileView`: fresh member IDs, same mod IDs, order and metadata, source INIs and `loadorder.txt`. |
| `edit_profile {profileId, at, patch}` | `ProfileHeader`; `at` is the `profile.toml` hash. Unlocking is its own request. |
| `remove_profile {profileId, at}` | `{removedProfileId, selectedProfileId}`; `at` is the `profile.toml` hash. Default, locked and in-use profiles are refused; removing the selected profile selects its installation's Default. |
| `edit_modlist {profileId, at, edit}` | `ProfileView`; `at` is the `modlist.toml` hash. A locked profile returns `ProfileLocked`; a bad reorder returns `InvalidOrder`. |
| `order {atRevision, memberIds}` | Retains the mod-only projection. `memberIds` is a complete permutation of the current mod rows by member ID; separators keep their slots and every locked separator's prefix set is unchanged. |

`ProfileHeader.at` and `ProfileView.modlistAt` are the raw 64-character lowercase SHA-256 of the exact document bytes. `status.profile` is the selected profile projection or `null` when unconfigured or unreadable; `profileError` carries the typed reason and display path for the latter, and never blocks Restore, Recover, `operation` or launch cleanup. The client keeps those controls enabled and disables only profile-dependent edit, import, deploy and launch review when `status.profile` is `null`. `activeProfileId` is the profile recorded by the active generation, independent of the current selection; a client labels a profile deployed only when it is both selected and `activeProfileId`. `status.profile.revision` is the scoped token defined by [ADR 0011](../adr/0011-m2-file-backed-resolution.md); it is opaque and never a decimal counter.

Documents are UTF-8 TOML with unknown app fields and malformed or missing registered documents returning `InvalidProfileFile` with the display path. No read rewrites or reseeds a document. `ImportPreview` binds the selected profile, its scoped token and the picker handle; `ImportApply` re-observes the stage, checks that selection and token, and publishes only `modlist.toml` after moving the staged payload to `mods/<modId>`. A cut after the recorded intent is `ImportNotPrepared` on retry. With no selected installation, both import routes return `TargetUnavailable`; with no qualified stage, `StageUnavailable`. Replace, Reinstall, Discard and additional archive decoders belong to the reader packet.

## Settings and plugin projection (H01)

A registration has a settings route only when it carries a Steam `steamapps` library from a scan candidate or `--steam-library`, verified against the bound game root ([M1 rule](m1-clients.md#shared-operations-not-separate-engines)); no route is inferred from the working directory or a neighbouring library. A registration without that verified library has no `full` route.

| Request | Shape / exact behavior |
|---|---|
| `plugin_view {installationId, profileId}` | `{at, profile: [{name, enabled, implicit}], live: {absent, entries: [...]}}`. `at` is the lowercase SHA-256 of the exact `profiles/<profileId>/loadorder.txt`; `profile` lists implicit rows first, then the managed effective order, then loadorder-only names. Reads only; a missing live `plugins.txt` is `absent: true`. |
| `plugin_edit {installationId, profileId, at, entries}` | Rewrites only `loadorder.txt` through the checked sibling replacement and returns the new `plugin_view`. `entries` must be a complete order-preserving permutation of every non-implicit name; implicit, duplicate, missing or extra names are `InvalidOrder`, a stale `at` is `StalePlan`, and a locked profile is `ProfileLocked`. The live file is untouched. |

Settings refusals: `UnsupportedTarget` at Preview for a missing, moved, linked or multi-spelling settings root, invalid ccc, an unreadable managed-plugin TES4 header, a declared TES4 record body above 16 MiB, or non-CP1252 name; `TargetUnavailable` at Apply/Restore/Recover when a recorded settings root no longer resolves; `InvalidOrder` and `MissingPrerequisite` from plugin generation; `StalePlan` for a changed profile token, selection, inventory seal or reviewed settings input; and `Busy` when another registration resolves to either the same plugin directory identity or the same INI directory identity. `Busy` is checked at Preview and again at Apply before any write. Assets-only is an explicit alternative, never a substitution.

`full` deploy writes Data, then `plugins.txt`, then the reviewed INIs. Apply uses the recorded roots, reviewed bytes and seal. Restore saves every touched live INI (bytes or absence) into the deployed profile before the first live restore write, then restores `plugins.txt`, the INIs and Data. A recorded `done`/`absent` capture is never repeated from restored originals: recovery after a cut reuses it, so the profile keeps the pre-restore live state. The frozen oracle for these cases is [h01-settings](../superpowers/plans/m2/h01-settings.md).

### BG3 user data and managed tools

- `user_data` is an independent root role. The first successful review binds the installation and selected runtime to the existing directory identity: verified Steam Proton prefix on Linux, host XDG data for a native Linux build, or `%LOCALAPPDATA%` on Windows. Apply, Restore and Recover reopen the recorded identity; moving or substituting the directory causes refusal. A build with both Windows and native executables keeps the catalogue's Windows route; failure to qualify Proton is not native-route evidence.
- BG3 package winners go to `UserData/Mods`; declared loose assets and `bin` files go to the installation. Read the Public LSX campaign and version before generating a list for active modules; refuse if the baseline or required module evidence is missing. Override-only packages do not trigger a profile rewrite. An ordinary import still does not authorize installing the extender bootstrap.
- Physical Preview reports generated `userData` bytes separately from mod winners. User PAK links and generated LSX publication share the existing deployment steps and their pre-images. On Restore or rollback the journal removes names that were absent and restores displaced files; a substituted inode is refused, not overwritten. A refused or restored preview can leave empty parents. Private launch remaps UserData inside the existing view and records changed files under its own capture role; those captures are not promotable as Data mods.
- `launch_tools {installationId}` returns the installation's discovered bundled and registered custom tools. `launch_tool_add {installationId, name, executable}` registers an absolute local file; registration is not execution. `launch_preview {…, executable:{kind:"tool", id, arguments?}}` reviews the selected executable's identity and bytes, working directory and argument vector. A Linux Windows tool requires the selected game's verified Proton route and prefix identity; standalone absolute Linux path arguments become `Z:\…` only with the game's root drive mapping verified. Apply rechecks the executable and prefix, runs through the private view, and does not fall back to direct execution. A native tool runs directly through that view without a title launch wrapper or shell command string. Tools are trusted local executables, not sandboxed programs.

## Owned paths and isolation

- Physical vanilla pre-images, backups and retained artifacts stay under the operation directory beneath the app-owned `effects/` root, or a checked slot in the target's link domain as the packet proves. A mod publication has no working source copy.
- Private views live under `app_data/views/<launchId>/` and are recorded in the catalog with their installation/profile/launch identity. Captured new files land in `profiles/<profileId>/output/`; a game or tool that edits an existing mod file changes that mod in place, as under the reference ([ADR 0008](../adr/0008-direct-mod-linking.md)).
- `core` sees only typed intents, identities and outcomes. `platform` owns link/link-domain and view primitives; `storage` owns journal/view records and recovery references; `workspace` composes them for CLI and Tauri.

## Test commands (frozen)

- `cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage`
- `cargo test --locked -p marduk-workspace --test physical_hardlink --test recovery_route --test native_deployment`
- `cargo test --locked -p marduk-workspace --test private_linux --test recovery_route`
- Windows: `cargo test --locked -p marduk-platform -p marduk-workspace`, then the named `private_windows` native cases per the V02 brief.
- Native cases run with the documented proof runner on the named scratch roots; a unit-only pass is not native evidence.
