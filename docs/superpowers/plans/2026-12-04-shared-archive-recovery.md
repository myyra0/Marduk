# Shared Archive Recovery Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `subagent-driven-development` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax. **Packet: ready.** Scope, worktree and the unconfirmed-spawn test correction were approved on 2026-12-04.

**Goal:** An engine can request a bounded edit to an installed file and rely on shared recovery for completion, rollback and retry.

**Architecture:** Keep the existing SQLite operation journal, physical deployment lifecycle and private launch records. Game adapters emit reviewed byte ranges and file-version evidence. Share format-independent byte recovery across both placement routes; keep the older PAK proof decoder in the RE Engine adapter.

**Tech stack:** Existing Rust 2024 workspace and SQLite. No dependencies added.

**Spec:** [Shared archive recovery](../specs/2026-12-04-shared-archive-recovery-design.md).

## Global Constraints

- Implement the approved spec on top of the existing [recovery protocol](../../architecture.md#persistence-and-recovery). No new operation framework or changes to the supported deployment modes.
- The installed archive is a verified GameRoot target. Platform code owns checked native opens and durable writes; game format code only decides the intended bytes and what identifies the expected file.
- No whole-archive staging. Check the bounded reviewed prefix and read or write only reviewed byte ranges. No arbitrary paths or writes through an unverified replacement.
- Do not discard unresolved operation records. Read existing SQLite PAK rows and the existing manual repair manifest format.
- Freeze the acceptance tests before product implementation. Use Sol for the recovery oracle and risk-intensive reviews. Commit only task-owned paths in the execution checkout.

## Review Focus

- An unreadable archive, a missing archive and a proven different build are distinct outcomes. Permission and I/O failures keep originals; absence or replacement writes nothing.
- One failed archive after another has changed, an interrupted write, and a restart after restoring only part of the batch must all leave a retryable recovery path.
- A private launch can be interrupted after patching the live archive and before reserving a child. Apply, Discard and Cleanup must not strand those bytes. Preserve the existing safe process-observation rules.
- A stale preview and existing journals live across restart. A PAK update before Apply is stale, and old recovery records remain usable.
- An ordinary synthetic file with nonzero replacement bytes must use the same shared effect and recovery path, with no RE Engine format check.

## Task 1: Freeze the acceptance oracle

**Files:** `crates/workspace/tests/re_engine_parity.rs`, `crates/core/tests/binary_patch_recovery.rs`; use the checked fixture utilities in `crates/workspace/tests/support/`. Only the explicitly approved unconfirmed-spawn correction may change existing assertions. The recovery agent reviews any fault-injection use against the existing proof seams.

**Test interface:** `marduk_core::binary_patch::restore_bytes(current: &[u8], original: &[u8], replacement: &[u8]) -> Result<bool, DeployError>` is the pure range check used by the common recovery module. `Ok(false)` means already original; `Ok(true)` permits original bytes to be written after verifying the file's build proof. `RecoveryConflict` means malformed or unrecognized bytes. Actual I/O retention and retries are observable in the workspace route tests.

- [ ] Add `read_only_archive_restore_retains_recovery_and_retries`. Under an unprivileged user, deploy the fixture's texture, chmod the patched PAK to `0444`, call Restore, assert a retryable error and exact patched bytes, present SQLite originals and repair record. Reopen, chmod `0644`, call Recover for the pending Restore; assert exact vanilla bytes, deployed mod removed, records gone, next Restore a no-op.
- [ ] Add `read_only_archive_cleanup_retains_recovery_and_retries`. Launch via the controlled Linux private view; assert the view PAK and installed PAK are distinct files. With the child exited and live PAK `0444`, assert no `cleanup.complete`, both records retained, original patched bytes unchanged. After reopen and `0644`, assert successful Cleanup and exact vanilla bytes. Reuse the existing process proof; assert no actual game is launched.
- [ ] Add `archive_review_refuses_changed_patch_set` for both physical Apply and private launch. Replace the previewed PAK with a generated valid PAK with a changed entry table at the same path. Assert `StalePlan`, no modified installed archive, and no new placement or child.
- [ ] Add core range-check cases for `1234` → `WXYZ`: `1234` is settled; `WXYZ` and a partial attempted write `WX34` require undo after build verification; `WQ34` is a conflict. For workspace, add a second-archive failure and a restart cut after the first archive write before acknowledgement; recover archive bytes and already placed loose files. Add a restart with restored bytes and the mirror entry removed but SQLite still present; Recover settles without rewriting. Use the current operation/fault-injection seam or persisted cut states rather than new production-only test switches.
- [ ] With explicit approval, correct the unconfirmed-spawn half of `spawn_refusal_and_spawning_reconcile_restore_pak_patches`: status reports a failed launch and blocked cleanup, exact patched bytes and both records retained, no replayed child. The confirmed refusal half still asserts immediate successful undo.
- [ ] Run the two permission regressions against the original behavior and record failure at the expected assertions. Compile and freeze the shared oracle as its fixture interface becomes available; record separately any initial missing interface. Commit the frozen tests and report baseline failures versus task-related failures.

## Task 2: Deepen byte edits behind the existing recovery seam

**Files:** `crates/games/src/behaviour.rs`, `crates/games/src/features/re_engine/mod.rs`, shared recovery code in `crates/core/src/`, checked file effects in `crates/platform/src/`, `crates/storage/src/operation_journal.rs`, the storage migration and migration tests. Move only the binary edit implementation out of `crates/workspace/src/re_engine.rs`; keep the PAK parser and compatibility decoding with that adapter.

**Handoff:** The existing `BehaviourDeployPlan::binary_patches` remains the game adapter's output. `BinaryPatch` carries the reviewed prefix length alongside path, expected SHA-256, offset, original and replacement, so common code can validate the same input without parsing a PAK. Retain the existing `BinaryPatchScope::{Deploy, Launch}` and persisted originals. Version the added evidence; older rows decode via the existing PAK parser, not a zero-only automatic check.

- [ ] Validate the patch batch before mutation: use the existing checked GameRoot path and target identity, checked offset arithmetic, equal nonzero pre/post lengths, disjoint ranges, and consistent proof per file. Use prefix verification and bounded reads. Reuse the same checked open handle for verification and mutation.
- [ ] Record immutable intent and originals in `OperationJournal::record_binary_patches` before writing. Store review length and native file identity with new records. Keep parse/encode of the installation repair record at the engine-specific seam; new repair records carry build evidence. Check backwards reading of the existing repair format and prove old automatic journal rows preserve their archive-build check.
- [ ] Recover against observed bytes. Read first, distinguish no file from read failure, and normalize only recorded old/new ranges before checking the expected digest. Use the core `restore_bytes` test interface above for classification after an interrupted write. A recoverable partial write must consist of recorded old/new bytes and reconstruct the reviewed prefix. Preserve a changed or unverified file untouched. Retire records only after all edits in the scope have settled; if retirement fails, the next pass can recognize already-restored bytes. Make duplicate recording with a different intent a refusal instead of replacing the known originals.
- [ ] Run the shared oracle, the migration witness and non-archive core/storage suites. Preserve the old Steam updated/deleted PAK cases. Commit this task and hand over the validated effect contract, migration result and any platform gaps.

## Task 3: Bind archive effects to Deploy, Launch and Restore

**Files:** `crates/core/src/{deployment,recovery}.rs`, `crates/workspace/src/{deploy,launch,re_engine,tools}.rs`, `crates/storage/src/{operation_journal,private_views}.rs`, the storage migration if required by the review seal, [deployment and launch contract](../../contracts/m2-deployment-and-launch.md), evidence in `docs/research/`. Reuse the existing dispatch and status interfaces.

**Handoff:** Persist an archive review seal alongside the existing physical plan and private launch record; compute it from the admitted patch batch and checked native target identities. Compare at Apply before any effects. Only new work can re-plan; Restore and Recover use journaled originals. Current previews lacking a seal may proceed when the approved route has no archive effects; otherwise require a fresh review.

- [ ] Use a narrow callback inside the existing root gate in `commit_deployment_with_progress`, after ordinary placement and before `Finalize::DeployCommitted`. Preserve the existing public interface for callers without archive edits. An error or cut leaves `Applying` recoverable, and an already-claimed Apply replays its status without writing. Apply uses the originating Deploy operation ID.
- [ ] Use one undo callback in `restore_with_progress` and `recover_pending`: after entering `Restoring` or `RollingBack`, after existing verification/capture, and before reversing file placement. A failed undo leaves the pending operation and originals. Recovering Deploy uses its own operation ID; normal or resumed Restore uses its originating Deploy ID. Remove the workspace's obsolete post-terminal rollback call.
- [ ] Apply archive edits before private view spawn. If a process cut leaves a recorded archive attempt before spawn, recover it before any new Apply or Discard can reuse that launch. Use the same recovery module after confirmed refusal or qualified cleanup; unknown or live process state blocks undo and retains both records. An unwritable archive leaves pending cleanup and originals available for retry. Refuse a second physical archive-edit scope on the same installation while the first is outstanding. Keep today's separate edited copies for the Linux view and Windows USVFS mapping behavior.
- [ ] Route manual repair through the same journaled entry point when a journal exists; respect the same live/uncertain launch gate. Use the existing manifest-only recovery route when no active journal owns the edit. Never treat a partially repaired batch as done. Reuse the reference behavior identified in the spec and name any adaptation in the evidence report.
- [ ] Run `cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage` and `cargo test --locked -p marduk-workspace --test re_engine_parity --test physical_hardlink --test native_deployment --test proton_tools --test larian_parity`. Run the new cut cases explicitly on their supported layout. Run the applicable native Windows checks on the disposable VM where available; record test names, result lines, configurations and gaps. Do not infer Windows availability from compile success.
- [ ] Update the owning contract with the observed guarantee and put evidence in `docs/research/`. Commit the task. Request a Sol review of the entire branch against the frozen oracle and packet.
