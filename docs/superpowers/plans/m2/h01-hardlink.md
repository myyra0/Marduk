# M2-H01 worker brief: Linux physical Hardlink

**Status:** Correction packet inside the accepted H01 run, after [ADR 0008](../../adr/0008-direct-mod-linking.md) (commit `b790def`) superseded the owned-staging rule. Model: `opencode-go/deepseek-v4.1-flash#high`. Reviewer: independent DeepSeek pass from the frozen table.

**Predecessors:** B00 approved and committed. G01 is implemented with Linux evidence; P01/I01 are not accepted in this checkout. The effect, journal composition and recovery are implemented against the existing M1 profile/installation composition. The editable-profile, archive-install, settings-transfer, Steam-handoff and UI rows stay open and are recorded, not claimed.

**Read first:** [plan](2026-11-24-deployment-backends.md#h01--linux-physical-hardlink), [contract](../../contracts/m2-deployment-and-launch.md), [ADR 0008](../../adr/0008-direct-mod-linking.md), [ADR 0010](../../adr/0010-deployment-modes.md), [recovery contract](../../contracts/m1-recovery.md), [source crosswalk](../../research/deployment-backend-reuse.md), [baseline](../../research/2026-11-24-deployment-baseline.md).

## Goal

Publish a deployed name as a hardlink to the **approved library file**, through the existing journal. No per-generation working copy, no copy fallback, no new engine. Vanilla pre-images, the journal, replacement/retain slots and rollback keep their current shapes.

## Correction from the accepted run

The current implementation copies the source into `app_data/effects/...` and links that copy. `b790def` replaces this rule:

- The public name **is** the library inode. A second target of the same mod shares it.
- Editing the library after Deploy changes the deployed name (same inode); editing through the deployed name changes the library. Both are expected, not an error.
- Restore detaches the deployed name (the retain slot may keep a link to the library; no copy) and restores the displaced vanilla original. Edited mod bytes stay in the mod.
- No `stage` directory or per-generation mod copy exists. The only copies are vanilla pre-images and the copy primitive used by archive/settings/recovery.
- Deploy adds no modlist-sized disk delta, only directory entries and vanilla backups.

## Owned seams

- `crates/platform/src/effects.rs`, `crates/platform/src/linux.rs`: keep the link primitive; add a multi-link library-object fingerprint/observation and an identity check against the library inode.
- `crates/storage/src/native_effects.rs`: no source copy in `prepare`; resolve the library path from `StepSpec.output`; link it directly; inspect/edit/restore identity; remove the reclaim of the stage.
- `crates/core/src/recovery.rs`, `crates/core/src/deployment.rs`: accept the linked post-state where the sealed "stage" object is the library file; keep pre/post reasoning exact; do not reclaim a library link.
- `crates/workspace/src/lib.rs`, `crates/storage/src/operation_journal.rs`: mode plumbing unchanged.
- Tests: rewrite `crates/workspace/tests/physical_hardlink.rs`, extend `crates/storage/tests/native_effects.rs` and the composed cut in `recovery_route.rs`.

Do not add Windows hardlink code. Do not touch CLI/Tauri (A01).

## Required design

1. **Library object.** In hardlink mode, `prepare` resolves `StepSpec.output = Source(SourceRef)` to the library payload, verifies the recorded `len`/`sha256` and seals the library file's fingerprint as the expected object. It creates the operation directory only for vanilla pre-image/retain slots. No `stage` copy is written.
2. **Link domain.** The library parent and the target parent must be one proven link domain. Use the actual source path, not just `app_data` vs installation. `EXDEV` or a cross-subvolume/volume pair returns `UnsupportedTarget`/`Unavailable` before any public write. No copy fallback.
3. **Identity.** After publication the target and library share `(st_dev, st_ino)` and bytes. The link count may exceed 2 when another target or a journal retain slot shares the inode; do not demand a fixed count. An inode that is not the recorded library file is the conflict, and no unknown name is unlinked.
4. **Observation.** Keep `observe_target`'s `nlink == 1` guard for unmanaged originals. The hardlink session observes a sealed step's target by identity against the library object; the library object itself is fingerprinted with a multi-link variant that allows any positive link count and still checks ownership, mode, size and digest.
5. **Publish.** `publish_new_absent` = `linkat(library → target)` with no-clobber. `replace_existing_retain_displaced` = rename the vanilla target → displaced retain slot, then link library → target. A cut between those two is the existing interrupted-exchange shape; `resume_interrupted_exchange(Complete)` links. `detach_existing_retain` keeps its current shape (the detached link may be retained; no bytes are copied).
6. **Restore.** Undo preparation still copies the recorded vanilla original into the undo stage (vanilla copies remain allowed). Undo publication moves the library link to the restore retain slot, then publishes the original copy at the target. The library inode and edited bytes are untouched. A foreign replacement (different inode, even with matching bytes) is a `RecoveryConflict` with preserved evidence.
7. **No library cleanup.** Remove/disable `reclaim_working_link` and any code that unlinks the sealed stage in hardlink mode; the sealed object is the library. Journal retain slots may keep links, which cost no data blocks. No purge daemon.
8. **Multi-link source checks.** `source()`/preview and `prepare` must accept a library file that already has links from another target or a prior retained slot. Do not refuse it as multiply linked; still refuse a foreign inode or changed bytes.
9. **Disk delta.** Deploy must not copy the mod payload. Record inode/file-id equality and an allocated-byte comparison for a reference modlist on the named layouts: the delta is the directory entries plus vanilla backups, not the modlist size.

## Frozen acceptance tests

Put the composed cases in `crates/workspace/tests/physical_hardlink.rs` with `#[ignore]` native tests as the existing suites do.

| Test | Exact assertions |
|---|---|
| `hardlink_links_library_file` | The deployed name and the library file share one `(st_dev, st_ino)`; a second target of the same mod shares it too; no mod `stage` copy/directory exists. |
| `hardlink_edit_changes_mod` | Edit the deployed name: the library bytes change. Edit the library: the deployed name changes. `nlink` is not required to be 2. |
| `restore_keeps_edited_mod_bytes` | Edit through the deployed name, Restore: the edited bytes are still in the mod, the displaced vanilla original is back at the target with its exact inode/bytes, and no copy of the mod exists. |
| `foreign_inode_refuses` | Replace the target with a different inode (same or different bytes): Restore returns `RecoveryConflict` and leaves the foreign inode untouched. |
| `different_link_domain_refuses_without_fallback` | Library and game target on different filesystems/subvolumes: preview/apply returns `UnsupportedTarget` (or `Unavailable` at the effect boundary) and no target name is published. No copy bytes appear. |
| `hardlink_io_failure_does_not_commit` | Ordinary access denial (skip as root) or an injected ENOSPC-equivalent failure: the operation blocks, the original remains, no generation is active. |
| `hardlink_publish_and_detach_process_cuts` | Kill after the link/rename and before ACK in separate children. Reopen: unfinished Deploy rolls back or settles; unfinished Restore completes or reports a preserved conflict; repeat recovery changes nothing. |
| `restore_twice_is_noop` | A completed Restore followed by a second Restore reports no active deployment and changes no sentinel. |
| `hardlink_deploy_adds_no_modlist_delta` | For a reference modlist, the allocated-byte delta after Deploy is the vanilla backups plus directory metadata, not the modlist size; library inode/file-id witnesses are recorded. |

Remove `hardlink_shared_mod_edit_does_not_change_deployed` and `unexpected_alias_refuses`; they encode the superseded rule. Keep `pre_existing_two_link_original_refuses` only if it still describes a refused unmanaged vanilla original (not a library link); otherwise replace it with the foreign-inode case.

Extend `crates/storage/tests/native_effects.rs` with: same-inode proof against the library, multi-link library accepted, second target sharing, `EXDEV` refusal, foreign-inode conflict, and the interrupted exchange resuming by link.

## Commands and evidence

```sh
cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage
cargo test --locked -p marduk-workspace --test physical_hardlink --test recovery_route --test native_deployment
TMPDIR=<qualified Btrfs scratch> cargo test --locked -p marduk-workspace --test physical_hardlink -- --ignored --nocapture
```

Update `docs/research/2026-11-24-h01-hardlink.md` with a correction section and new rows: exact commit, host, `findmnt`/`stat -f`, named test lines, inode/file-id and link-count witnesses, allocated-byte delta, each process cut, and anything `not run` (Windows, real Skyrim, settings/Steam). Mark the old working-inode evidence as historical and superseded. Do not claim power-cut durability.
