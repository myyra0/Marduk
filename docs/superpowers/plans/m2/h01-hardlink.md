# M2-H01 worker brief: Linux physical Hardlink

**Status:** Ready for dispatch after B00. Model: `opencode-go/deepseek-v4.1-flash#high` (worker-standard). Reviewer: independent DeepSeek pass from the frozen table; escalate to Sol only if a recovery invariant is unclear.

**Predecessors:** B00 approved and committed. G01 is implemented with Linux evidence; P01/I01 are not accepted in this checkout. Therefore this packet implements the **effect, journal composition and recovery** against the existing M1 profile/installation composition. The editable-profile, archive-install, settings-transfer, Steam-handoff and UI rows stay open and are recorded as unmet predecessors, not silently claimed. Do not add P01/I01 work here.

**Read first:** [plan](2026-11-24-deployment-backends.md#h01--linux-physical-hardlink), [contract](../../contracts/m2-deployment-and-launch.md), [ADR 0008](../../adr/0008-hardlink-and-private-view-deployment.md), [recovery contract](../../contracts/m1-recovery.md), [source crosswalk](../../research/deployment-backend-reuse.md), [baseline](../../research/2026-11-24-deployment-baseline.md).

## Goal

Publish a deployed file as a hardlink to an **operation-owned working inode**, through the existing journal, with Restore retaining edits and refusing foreign replacements. No copy fallback, no direct link to the library payload, no new engine.

## Owned seams

- `crates/platform/src/effects.rs`, `crates/platform/src/linux.rs`: add the owned-link primitive and a link-aware target observation. Linux only; do **not** add a Windows hardlink stub (deferred).
- `crates/storage/src/native_effects.rs`: open a hardlink session, link publication, interrupted-exchange resume, linked observation.
- `crates/core/src/recovery.rs`, `crates/core/src/deployment.rs`: accept the linked post-state (stage remains as the second link), and keep pre/post reasoning exact.
- `crates/workspace/src/lib.rs`: mode plumbing for preview/apply and adapter selection.
- Tests: add `crates/workspace/tests/physical_hardlink.rs`; extend `crates/storage/tests/native_effects.rs` and `crates/workspace/tests/recovery_route.rs` where the composed cut belongs. Do not fork the existing fixture helpers.

Do not modify `crates/platform/src/windows.rs` or add Windows hardlink code. Do not touch CLI/Tauri (A01).

## Required design

1. **Working inode.** `prepare` still copies the reviewed source into the operation stage under `app_data/effects/...` (an independent inode, not the library). Publication creates the target name with `linkat` from that stage inode. Keep the stage name after publication: it is the second link to the same inode and is the recorded working source. One inode per file intent.
2. **Link domain.** Use the existing `same_rename_domain` check before publication, and let `linkat` report `EXDEV`. A cross-domain or unqualified layout returns `UnsupportedTarget`/`Unavailable` before any public write. Never fall back to copy.
3. **Identity.** After publication the target and stage are the same `(st_dev, st_ino)` with `st_nlink == 2`; the library payload is a different inode. Reject a target whose link count or alias set does not match the recorded stage (an unexpected third alias or a foreign inode), and never unlink an unknown alias.
4. **Observation.** Keep `observe_target`'s `nlink == 1` guard for the generic route. Add a link-aware observation used only by the hardlink session that allows `nlink == 2` when the stage path names the same inode and the ownership/mode/size/hash checks pass. The journal's post-state accepts either `stage == Absent` (copy publication) or `stage == Regular(staged)` with `target == Regular(staged)` (link publication).
5. **Publish.** `publish_new_absent` = `linkat(stage → target)` with no-clobber. `replace_existing_retain_displaced` = rename target → displaced retain slot (existing checked exchange), then link stage → target. A cut between those two is the existing interrupted-exchange shape; `resume_interrupted_exchange(Complete)` must **link**, not rename, when the session is hardlink. `detach_existing_retain` is unchanged.
6. **Restore.** Undo preparation still copies the recorded original into the undo stage. Undo publication is a link when the forward generation was hardlink, so the restored target is a link to the undo working inode. The edited deployed inode is retained in the displaced slot; the original bytes are restored. A foreign replacement (different inode, even with matching bytes) is a `RecoveryConflict` with preserved evidence.
7. **No direct library link.** The library payload must never be the published inode. Editing the library after deploy must not change the deployed target.
8. **Reclaim.** Do not delete a recorded working source while a live or recovery reference exists. Leaving the second link in place is acceptable (same inode, no extra data blocks); record it in the report. Do not add a cleanup daemon or purge routine.

## Mode plumbing

Add a deployment mode to the plan/preview boundary so the recorded mode survives restart:

- `DeploymentMode { Copy, LinuxHardlink }` in core; `Copy` remains the default for existing M1 callers until A01 removes it.
- Persist it with the plan (schema column with a safe default). `commit`/`restore` reopen the recorded mode; a mismatched live request is `StalePlan`/`InvalidRequest`, never a substitution.
- Workspace `deploy_preview` accepts `mode` (contract names: `linux_hardlink`); the existing no-mode call keeps `Copy` for M1 compatibility in this packet. A01 makes the mode explicit and removes Copy selection.
- The adapter is chosen from the recorded mode; there is no fallback when the hardlink adapter refuses.

Keep the change as small as those requirements allow. If a schema column or trait signature change would touch more fakes than necessary, prefer the smallest change that still survives a process restart and does not infer the mode from live files.

## Frozen acceptance tests (do not weaken; names are the oracle)

Put the composed cases in `crates/workspace/tests/physical_hardlink.rs` with `#[ignore]` native tests as the existing suites do.

| Test | Exact assertions |
|---|---|
| `hardlink_uses_owned_source` | After Deploy: deployed target and the recorded stage share `(st_dev, st_ino)` with `nlink == 2`; the library payload has a different inode; editing the deployed target changes neither the library bytes nor a second target nor the retained original. |
| `hardlink_shared_mod_edit_does_not_change_deployed` | Edit the library payload after Deploy: the deployed target's bytes and inode are unchanged. |
| `different_link_domain_refuses_without_fallback` | With app data and game root on different filesystems/subvolumes, preview/apply returns `UnsupportedTarget` (or `Unavailable` at the effect boundary) and no target name is published. No copy bytes appear at the target. |
| `hardlink_io_failure_does_not_commit` | Make the target parent non-writable (ordinary access denial; skip as root) or inject ENOSPC-equivalent failure. The operation blocks, the original bytes remain at the target, and no generation is active. |
| `unexpected_alias_refuses` | Add a third hardlink name to the deployed inode. Observation is not a success; the operation/recovery reports a conflict or unsupported metadata and removes no unknown alias. |
| `hardlink_publish_and_detach_process_cuts` | Kill after the link/rename and before ACK in separate child processes. Reopen: unfinished Deploy rolls back or settles to the exact reviewed state; unfinished Restore completes or reports a preserved conflict; a second recovery changes nothing. |
| `restore_retains_edit_and_refuses_foreign_replacement` | Edit the deployed target, Restore: original bytes are at the target, edited bytes are retained at the recorded displaced location, and the operation reports success. Separately replace the target with a new inode (same or different bytes): Restore returns `RecoveryConflict` and leaves the foreign inode untouched. |
| `restore_twice_is_noop` | A completed Restore followed by a second Restore reports no active deployment (or the recorded no-op) and changes no sentinel. |

Extend `crates/storage/tests/native_effects.rs` with the primitive-level cases: same-inode proof, `EXDEV` refusal, link-count/alias refusal, and the interrupted exchange resuming by link. Port the relevant negative fixtures named in the crosswalk (`test_standard_transfer_errors_fail_without_success_commit`, `test_enospc_remains_fatal`) and invert the fallback fixture: unsupported domain refuses before public writes.

## Commands and evidence

```sh
cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage
cargo test --locked -p marduk-workspace --test physical_hardlink --test recovery_route --test native_deployment
TMPDIR=<qualified Btrfs scratch> cargo test --locked -p marduk-workspace --test physical_hardlink -- --ignored --nocapture
```

Record in the packet report: exact commit, host, `findmnt`/`stat -f` for the scratch and cross-domain roots, the named test lines, inode/link-count witnesses, each process-cut result, and anything `not run` (Windows, real Skyrim, settings/Steam predecessors). Do not claim power-cut durability or zero-copy behaviour. `docs/research/2026-11-24-h01-hardlink.md` holds the evidence rows.
