# M2-V02 worker brief: Windows native USVFS private view

**Status:** B00 approval done. **The upstream build/test gate is complete** on the native Windows VM: pinned USVFS x64 and x86 build, and 12/12 ctest pass on both ([evidence](../../research/2026-11-24-v02-usvfs.md)). Connector and storage work waits on V01's shared contract. Model: `opencode-go/deepseek-v4.1-flash#high` for integration; the installed/real-game proof is recorded as evidence, not inferred.

**Implementation brief:** [V02 connector](v02-connector.md) (use this next).

**Read first:** [plan](2026-11-24-deployment-backends.md#v02--windows-native-usvfs), [managed-launch contract](../../contracts/m2-deployment-and-launch.md), [ADR 0010](../../adr/0010-deployment-modes.md), [source crosswalk](../../research/deployment-backend-reuse.md), [upstream results](../../research/2026-11-24-v02-usvfs.md), [Windows VM rules](../../../AGENTS.md#windows-test-vm).

## Goal

Use the pinned native USVFS runtime to present approved mappings to a reviewed Windows game/tool launch, capture writable output, and never launch unvirtualized as a fallback.

## Pinned inputs

- USVFS `57f1ea5e6ad13f7435a7af184748e6c1312c5637` (local clone `/tmp/opencode/marduk-mo2.ERIo7Y/usvfs`; refetch by pin if absent).
- Public ABI `include/usvfs/usvfs.h`; launch behavior `src/usvfs_dll/usvfs.cpp`; presets `CMakePresets.json`; third-party terms in `licenses/` and `vcpkg*.json`.
- Reference connector behavior only: MO2 `src/{organizercore,usvfsconnector,spawn,processrunner}.cpp` at `4ba22f0d8b6f9e08e44008b8395cd774551b4ebe`. Do not port Qt, the process UI or the catalog.

## Gates before product integration

1. **License/notices.** Record the exact runtime files, linked dependencies, build inputs and notices in `docs/research/`. GPLv3-compatible alone is not clearance; if notices conflict with branding, stop and escalate.
2. **Upstream build/test on native Windows** in the documented VM. The toolchain and both configuration results are recorded in [the upstream results](../../research/2026-11-24-v02-usvfs.md). Reproduce from the pinned checkout with:
   ```bat
   cmake --preset vs2022-windows-x64
   cmake --build --preset vs2022-windows-x64 --config Release
   cmake --preset vs2022-windows-x86
   cmake --build --preset vs2022-windows-x86 --config Release
   ctest --test-dir vsbuild64 -C Release --output-on-failure
   ctest --test-dir vsbuild32 -C Release --output-on-failure
   ```
   Expected: 12/12 on each, including the cross-architecture runners once both binaries exist. A VM without the native toolchain is `not run`, not a pass.
3. **Artifact package.** Bind exact package-local DLLs/proxies; record architecture, hashes, matching filenames and notice files. A DLL load or a `TRUE` return is not activation evidence.

## Integration

- Add `crates/platform/src/windows_usvfs.rs` and Windows-only build/package inputs. No Qt or Win32 types in core.
- Reuse the V01 contract and tests: `launch_preview/apply/status/cleanup/discard`, the same `Busy` rule for a physical generation on the root, the same launch/cleanup separation and no-replay rule.
- Build the mapping list from the resolved winners: map the **library payload directly** at each target (no per-mod view copy, per ADR 0008), plus a writable profile-owned output mapping with create-target for new files and a writable settings mapping. Check every mapping result; clear partial mappings when preparation fails; do not start the process.
- Activation must be proven by expected file visibility for the supported launch paths, not by spawn return, an executable blacklist or a shared process-list entry. If a path can execute unvirtualized or write outside its approved role under ordinary use, leave it unsupported pending an independently reviewed fix.
- Do not use an alternate hook, a plain launch fallback, or a broad exception list.

## Frozen acceptance tests

`crates/workspace/tests/private_windows.rs`; reuse V01 fake-port cases where the native route can reach them.

| Test | Exact assertions |
|---|---|
| `checked_mapping_failure_prevents_spawn` | Break one file mapping and one output mapping independently; preparation fails, no process starts, and partial mappings are cleared. |
| `failed_hook_or_unsupported_child_does_not_succeed` | Missing/mismatched runtime and a deliberately unbound route report failure without a plain launch. |
| `view_edit_changes_mod_and_captures_new_files` | Winner, vanilla-only and settings reads resolve. An edit to a mapped winner changes the **mod file** in place; a new file lands in the approved profile output; a vanilla-only write stays out of the clean install; an ordinary outside process sees the vanilla install. Include an approved child with its own reads. x86, x64 and mixed children are separate rows. |
| `view_capture_uses_launching_profile_after_restart` | Same cut semantics as V01, on the native route. |
| `uncertain_spawn_is_not_replayed` | Same no-replay rule. |
| `private_launch_refuses_physical_root` | `Busy` with a pending/active physical generation; no child starts. |

## Evidence

Run `cargo test --locked -p marduk-platform -p marduk-workspace` on native Windows, then the named `private_windows` native cases per the frozen brief, then the installed artifact against an approved test installation. Write `docs/research/2026-11-24-v02-usvfs.md`: upstream build/test lines, process/child architecture, build hashes, exact launcher/working directory, expected output, cleanup, and every `not run` row (real Skyrim, Steam handoff, protected processes, early loads). Removed or unqualified routes are not a passing launch check.
