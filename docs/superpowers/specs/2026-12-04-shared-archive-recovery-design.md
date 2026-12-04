# Shared archive recovery

**Goal:** A managed edit inside a game archive participates in deployment and launch recovery. An engine supplies the edit; it does not implement its own rollback.

## Evidence

On `a8c4d34`, two Linux fixtures made the real game archive read-only after patching. Both physical Restore and private Launch Cleanup reported completion, left the archive patched and deleted its original bytes from SQLite and the installation repair record. The private view used a separate archive file; the loss concerned the explicit edit to the installed archive. Plain-file Restore with a read-only deployed mod file restored the original.

## Approaches

- **Repair RE Engine cleanup only.** Smallest immediate patch. It leaves the archive edit outside the normal completion lifecycle, so a future game adapter can repeat the mistake.
- **Replace entire archives as ordinary files.** Reuses whole-file recovery, but can require copying large game archives and changes the space and filesystem requirements of existing routes.
- **Selected: manage byte edits in the existing recovery lifecycle.** Keep the existing deployment and launch routes. Use one format-independent recovery module for an admitted edit to a bounded range, with game-specific planning and verification of the expected archive. Reuse the existing journal instead of introducing an operation framework.

## Expected behavior

- An approved edit records its target, expected archive, original bytes and replacement before mutation. Apply refuses a changed input rather than computing a different edit after Preview.
- Physical Apply completes after both file placement and archive edits settle. A private launch reserves and spawns after its required archive edits settle. Failed or interrupted work leaves enough durable evidence to recover and is not replayed as a fresh operation. Preserve the launch contract's distinction between a definite spawn refusal and an unconfirmed spawn: the latter does not authorize undo while child activity is unknown.
- Restore, Recover, Launch Cleanup and manual repair retain the originals if a matching archive cannot be opened, read or restored. Restored permissions allow a retry. A proven game update or missing archive keeps the existing skip behavior without writing old bytes into a new build. Unknown state retains the recovery record.
- Use a separate file for the Linux shadow archive as today. Keep the current required real-archive edits and the Windows USVFS route. Existing repair records remain readable. The custom Game definition locator problem is a separate recovery change.

This applies the [existing recovery protocol](../../architecture.md#persistence-and-recovery) and preserves the [deployment modes](../../adr/0010-deployment-modes.md) and [Windows route](../../adr/0013-windows-deployment-is-usvfs-only.md).

**Acceptance correction requiring approval:** The second scenario of `spawn_refusal_and_spawning_reconcile_restore_pak_patches` currently demands immediate archive undo after an unconfirmed spawn. Align only that scenario with the [existing launch contract](../../contracts/m2-deployment-and-launch.md#private-operations-linux_private_view-windows_usvfs): it must retain the archive and both recovery records and report blocked cleanup. Keep the definite-spawn-refusal assertions.

## Reference behavior

Reuse legacy's retryable repair and second-archive rollback behavior: `src/Utils/re_engine/pak.py:389–427` and `src/Utils/vfs/_builtin_phase1_selftest.py:414–456`. A zeroed slot alone cannot prove the archive is the expected build. MO2's `src/usvfsconnector.cpp:196–232` clears and rebuilds virtual mappings; this informs private-view cleanup, but dropping a mapping cannot undo an in-place edit. These are source references, not runtime evidence.
