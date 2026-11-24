# Deployment backend baseline, 2026-11-24

B00 baseline for the [deployment backend plan](../superpowers/plans/2026-11-24-deployment-backends.md). This records what the checkout actually proves; it is not native deployment evidence for the new modes.

## Checkout and workspace

- Base commit `6b1658c3300cf6cf83f295c4b8c629ac9968fa24` (plan, design and reuse crosswalk).
- The tree also contained the B00 documentation changes listed in the packet ledger; no product code had changed.
- `480bac3` contains G01 code. No ledger row found in this checkout proves G01 passed, and P01/I01 are not complete here. H01 therefore treats the M2 physical route as implemented against the existing M1 composition, not as an already-accepted D01 route.
- No D01 copy implementation had begun outside `480bac3`; the M1 copy engine remains the current physical implementation and is the safety baseline.

## Host configuration

| Item | Observed value |
|---|---|
| OS | CachyOS, kernel `7.3.6-1-cachyos` (Linux) |
| CPU | AMD Ryzen 5 7600X |
| Workspace filesystem | `/home` on Btrfs `subvol=/@home`, `compress=zstd:1`, `ssd`, `space_cache=v2` |
| `bwrap` | bubblewrap 0.13.1 at `/usr/bin/bwrap` |
| Rust | cargo 1.100.0, toolchain `stable` |
| Windows VM | libvirt domain `win10-ltsc`, present and `shut off`; no USVFS toolchain run in this baseline |

The Linux hardlink and private-view native tests must use a scratch root on the Btrfs `/@home` subvolume or a tmpfs. A cross-subvolume negative needs a second Btrfs subvolume, not a different filesystem-name check.

## Command run

```sh
cargo test --locked --workspace
```

Result: **passed, 0 failed, 0 measured failures**. Every non-ignored test target reported `test result: ok`; ignored native cases remain ignored (10, 11, 20, 9, 4 and 1 per target) as before this change. Exact per-target counts are reproducible with the command above on the recorded commit. This is a compile and logic baseline only, not a claim that any new native route is qualified.

## Existing safety baseline

- `crates/core/src/{deployment,recovery}.rs` implements the preview/apply/restore/recover state machine and the checked replacement rules in [M1 recovery](../contracts/m1-recovery.md).
- `crates/storage/src/native_effects.rs` implements the current copy effects; `crates/platform/src/effects.rs` owns the copy/publish/replace/detach primitives.
- `crates/platform/src/linux.rs` refuses multiply-linked regular files on the generic checked route. H01 must keep that guard for unknown/pre-existing aliases and add an explicit owned-link route rather than weakening it.
- No selectable deployment mode exists yet in the workspace wire; M1 uses Copy internally and M2-D01 was never implemented. A01 owns the visible mode selection.

## Open inputs at baseline

- G01/P01/I01 acceptance remains unproven in this checkout; A01's installed acceptance cannot close without it.
- Windows USVFS build prerequisites and native artifact proof are `not run`; the VM is available but shut off.
- No real Skyrim SE installation, Steam library or Proton prefix was used in this baseline.
