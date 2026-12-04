# Shared archive recovery: Task 3 evidence

Date: 2026-12-04. Branch `fix/shared-archive-recovery`, base
`3bf5d6d4d1e07224a0dded6530b3a7423d767970`.

This records the runtime evidence for the deployment/launch archive lifecycle.
All test commands used `--locked`, `CARGO_PROFILE_TEST_DEBUG=0`,
`CARGO_INCREMENTAL=0` and the focused target
`/tmp/opencode/marduk-review.DjIxrG/execution-target`.

## Smaller recovery implementation

On an unprivileged Linux checkout of `a8c4d34`, the two unchanged
`read_only_archive_*` tests failed: both Restore and Cleanup reported
completion despite denying write access to the real PAK. Both pass with the
shared undo routine. The focused tests also cover persisted state after the
first archive write, a private launch with its own copy, cross-scope cleanup, and
truncation followed by Recover. The plain `archive.dat` test checks journal
retention and exact byte restoration without a PAK header or repair file.

`cargo test --locked --offline --workspace --no-fail-fast`: 1,640 passed,
102 ignored. `re_engine_parity` passed all 17 cases and
`archive_recovery_lifecycle` passed all 13. The only failure was
`marduk-cli::tests::managed_launch_ops_are_exposed`, reproduced on `a8c4d34`.

The implementation follows the bounded PAK writes and installation repair
record in `src/Utils/re_engine/pak.py`; it saves the journal before writing.
MO2's `src/usvfsconnector.cpp` informs the private-view behavior. Clearing
virtual mappings does not undo a physical archive edit. The current behavior
is specified in [deployment and launch](../contracts/m2-deployment-and-launch.md).

The Windows GNU compile check stopped in `lz4-sys`: the host lacks
`x86_64-w64-mingw32-gcc`. Native Windows runtime was not run.

## Earlier implementation: frozen lifecycle oracle

```sh
cargo test -p marduk-workspace --test re_engine_parity
# 17 passed; 0 failed; 0 ignored.
```

The six formerly red cases now pass:

- `archive_review_refuses_changed_patch_set`
- `archive_review_refuses_changed_patch_set_on_private_launch`
- `archive_permission_failure_after_loose_placement_leaves_deployment_recoverable`
- `recover_deploy_after_first_archive_write_before_acknowledgement`
- `read_only_archive_restore_retains_recovery_and_retries`
- `spawn_refusal_and_spawning_reconcile_restore_pak_patches`

The last case now asserts the corrected uncertain-spawn behavior: an
unconfirmed spawn keeps the patched PAK and both records, reports cleanup
`blocked`, and a replay returns `LaunchFailed` without a child.

Two cut cases print their intentional `catch_unwind` panic text
(`cut before archive writes after the last loose placement`, `cut before
detaching the first loose file`) and still report the test as passed.

## Required suites

```sh
cargo test -p marduk-core -p marduk-platform -p marduk-storage
# Every test binary green; no failures.

cargo test -p marduk-workspace --test re_engine_parity --test physical_hardlink \
  --test native_deployment --test proton_tools --test larian_parity
# re_engine_parity 17 passed; proton_tools 5 passed; larian_parity green.
# physical_hardlink and native_deployment have no non-ignored Linux cases in
# this environment (15 and 11 ignored).

cargo test -p marduk-workspace --lib
# 42 passed.

cargo test -p marduk-workspace --test private_linux
# 19 passed; 0 failed; 6 ignored (native wrapper cases).

cargo test --workspace --no-fail-fast \
  --target-dir /home/parth/.cache/marduk-task3-target
# One target failed: the known baseline `marduk-cli`
# `tests::managed_launch_ops_are_exposed`. Every other target passed,
# including the 17-case `re_engine_parity` oracle and `private_linux`.
```

## Focused new cases

- `marduk_core::binary_patch::tests::seal_is_canonical_over_range_and_file_order`
  proves the review seal ignores range/file discovery order and changes when
  the batch changes.
- `re_engine::tests::mirror_precedes_bytes_and_an_empty_scope_settles_the_mirror`
  proves a read-only archive keeps its bytes while the repair mirror already
  exists, and the manifest-only route removes an already-original entry when no
  scope rows remain.
- `journal_fixes::outstanding_archive_scope_tracks_a_pending_deploy_and_settles_with_it`
  proves an outstanding deploy scope is reported and disappears when the
  operation settles.
- `journal_fixes::archive_review_seal_round_trips_and_is_replaced_for_the_same_plan`
  proves the physical plan seal is durable and idempotently replaced.
- `private_linux::launch_discard_settles_an_archive_cut_before_the_reservation`
  seeds a launch-scope row for a previewed record, discards it, and proves the
  archive pre-image and row are settled before the view is removed.
- `private_linux::launch_apply_refuses_a_second_archive_scope` seeds an
  outstanding launch scope and proves a second launch Apply returns `Busy`
  before preparing a view or changing the archive.

All target cases passed.

## Fix round 1

Base `5b13925d4f9104bac57290c1a7602d64326b337e`.

```sh
cargo test -p marduk-workspace --test archive_recovery_lifecycle
# 6 passed; 0 failed.

cargo test -p marduk-core --lib binary_patch
# 4 passed, including duplicate-path batch refusal.

cargo test -p marduk-workspace --test re_engine_parity
# 17 passed.

cargo test -p marduk-workspace --test private_linux --test launch_gameroot_overlay \
  --test recovery_route --test m3_openmw_launch --test m3_openmw_launch_safety
# private_linux 19 passed, 6 ignored; launch/recovery targets green.

cargo test -p marduk-core -p marduk-platform -p marduk-storage
# Every binary green; journal_fixes 13 passed including the cross-scope
# presence query case.

cargo test --workspace --no-fail-fast
# One target failed: the known baseline marduk-cli
# tests::managed_launch_ops_are_exposed. Every other target passed.
```

`archive_recovery_lifecycle` proves: a legacy preview with archive effects but
no seal is `StalePlan`; a second physical scope is `Busy`; manual repair
refuses spawning, live-spawned, blocked and failed launches without touching
the PAK, mirror or rows; a launch re-Apply settles a cut first; and launch
cleanup and spawned/exit reconcile with no rows leave an active deployment's
PAK, mirror and journal rows untouched.

The deploy, restore and cleanup call sites now propagate the RE wrapper result,
so a malformed or unreadable repair document blocks those recovery paths while
per-entry restore errors remain intentionally retained. Launch cleanup/status
sites deliberately keep `let _`: they are best-effort post-terminal or
uncertain-spawn passes that must not turn a cleanup observation into a write
failure. A cleanup-blocked or unconfirmed launch refuses archive repair with
`Busy` on purpose; its records stay with the launch lifecycle and are handled
once the launch settles or through manual repair. Two deliberate residuals
follow: a launch's own mirror-only cut (or a mirror-removal failure after the
journal rows cleared) waits for manual repair with bytes untouched; a Deploy
empty-scope recovery blocks on a malformed or unwritable mirror document
instead of ignoring it.

Native Windows execution remains unverified; the VM is shut off and the cross
linker is absent.

## Fix round 2

Base `275028d78515caffd82ee1faf49d14b1d0b151a6`; fix commit
`387191df8d9ee32c842055de27140f2bee975d13`.

```sh
cargo test -p marduk-workspace --test archive_recovery_lifecycle --test re_engine_parity
# archive_recovery_lifecycle 6 passed; re_engine_parity 17 passed.

cargo test -p marduk-workspace --test private_linux
# 19 passed; 6 ignored.

cargo test -p marduk-storage --test journal_fixes
# 13 passed.

cargo test --workspace --no-fail-fast
# Only the known marduk-cli baseline failure.
```

The manual-repair case now covers `spawned/running/pending` and asserts the
PAK, mirror and journal rows are untouched for every refusal. The cross-scope
case has both previewed cleanup and spawned/exit reconcile arms. The
claimed-replay test was removed because claimed plans are replayed before the
one-scope refusal and the test passed at base.

## Final wave

Base `5dfa4cce12df359f0d70a4871c73a6d0fea96b29`; short-build fix
`92f33166976e0a4e896d027cbd1e3f354186cb79`, parent
`0cc7d2b05b6f9785eeef598bccba872ed682289e`.

```sh
cargo test -p marduk-workspace --test archive_recovery_lifecycle
# 13 passed after the short-build correction; includes legitimate shorter-build
# skip, truncated patched-slot skip plus manual-repair heal, full-length Steam
# update skip, read-only journaled retry, manifest-only blocked repair and
# retry, workspace-reopen seals for physical and private Apply, and exact
# no-second-write replay.

cargo test -p marduk-workspace --lib re_engine::tests
# 12 passed; includes generic and RE short retention, legacy missing-mirror
# reconstruction, and oversized-table skip cases.

cargo test -p marduk-workspace --test re_engine_parity
# 17 passed.

cargo test -p marduk-core --lib binary_patch
# 3 passed after deleting the unused normalize_prefix helper and its test.

cargo test -p marduk-storage --test p3_migration_witnesses --test journal_fixes
# p3 3 passed (schema-22 gains archive_reviews and private_views.archive_seal,
# legacy row reads with no seal); journal_fixes 13 passed.

cargo test -p marduk-workspace --test private_linux --test re_engine_adapter \
  --test recovery_route
# private_linux 19 passed, 6 ignored; re_engine_adapter 7 passed; recovery_route
# 8 passed, 2 ignored.

cargo test -p marduk-core -p marduk-platform -p marduk-storage
# Every binary green.

cargo test --workspace --no-fail-fast
# Only the known marduk-cli baseline failure.
```

A live file shorter than the recorded reviewed prefix returns `Retain` from the
shared restore outcome on both the reviewed-length and legacy header/table
paths; `Unproven` remains absent or a proven full-length different build. A
`Retain` pak is skipped, never written with old bytes, and its journal records
stay in the returned retained set. The generic, no-mirror route therefore
returns `RecoveryConflict` and keeps every row, so the pending operation stays
retryable. The RE wrapper first ensures a durable mirror entry exists for every
retained record, writing it from the journal row through the atomic mirror
writer when absent, then clears the scope and removes entries only for
`Settled` or `Unproven` records. Manifest-only repair treats `Retain` the same
way: skip and keep the entry until a valid build allows healing. Residual: a
stale repair entry can remain for a shorter build until manual repair runs after
settlement. A pre-existing legacy mirror without build evidence still relies on
the zeroed-slot shape; that slot alone cannot prove the expected build, so the
old skip behavior is unchanged in this packet. The manifest-only route removes
resolved entries but returns the first per-entry error, so a read-only patched
archive blocks manual repair and succeeds after permissions are restored.
`outstanding_archive_scope` returns `bool`; its test-only scope struct is gone.
The two apply loops remain separate on purpose: one writes the physical
archive, the other patches the private view copy.

## Configuration and gaps

- Linux, unprivileged user. Root skips the mode-bit refusals by design; the
  frozen `unprivileged` guard is retained.
- Windows was not executed. The VM is shut off and the cross linker is absent,
  so this record makes no Windows availability claim.
- `physical_hardlink` and `native_deployment` non-ignored Linux cases are
  covered by the workspace run above; their ignored cases need the native
  environment named in the contract.
- The known baseline failure `marduk-cli tests::managed_launch_ops_are_exposed`
  is outside this packet and was not used as evidence.
