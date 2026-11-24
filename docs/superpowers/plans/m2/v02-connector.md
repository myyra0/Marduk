# M2-V02 worker brief: Windows native USVFS connector

**Status:** Upstream build/test gate passed and the pinned runtime is bundled (`306c8bb`). This packet is the connector and native proof. Model: `opencode-go/deepseek-v4.1-flash#high`.

**Read first:** [plan](2026-11-24-deployment-backends.md#v02--windows-native-usvfs), [V02 results](../../research/2026-11-24-v02-usvfs.md), [managed-launch contract](../../contracts/m2-deployment-and-launch.md), [ADR 0008](../../adr/0008-hardlink-and-private-view-deployment.md), [ADR 0009](../../adr/0009-bundle-pinned-usvfs.md).

**Bundled runtime:** `app/src-tauri/resources/usvfs/` (flat): `usvfs_x64.dll`, `usvfs_proxy_x64.exe`, `usvfs_x86.dll`, `usvfs_proxy_x86.exe`, notices, `SHA256SUMS`. Load through the reviewed connector only.

## VM lane

The disposable VM is running with VS 2022 Build Tools, Rust 1.100 msvc, CMake and
vcpkg. Two helper scripts exist on this host:

- `/tmp/opencode/sync_vm.sh` copies the working tree to `C:\marduk` (warm Cargo target, uncommitted changes included).
- `/tmp/opencode/run_vm.sh <tag> '<command>'` runs one command as admin under `vcvars64` and prints its log. Example:

```sh
/tmp/opencode/sync_vm.sh
/tmp/opencode/run_vm.sh v02 'cargo test -p marduk-platform --locked'
```

Use a distinct `<tag>` per run. A `cargo clean` in `C:\marduk` is allowed once if
metadata is corrupted; do not delete `C:\usvfs-src` (upstream checkout).

## First experiment (do this before the integration)

Determine what this pinned runtime actually does to a **writable mapped source**
and to an **existing destination file**:

1. Create `view/data` and `view/settings` as ordinary independent copies of a fixture `Data`/settings tree.
2. `usvfsCreateParameters` → `usvfsSetInstanceName` → `usvfsCreateVFS`; link `view/data` to the fixture `Data`, and `view/settings` to the settings path, with the flags you intend to ship (start without `FAILIFEXISTS`; test `RECURSIVE` and `CREATETARGET` deliberately).
3. Spawn the test child through `usvfsCreateProcessHooked` (the child can be the test binary re-invoked with a mode argument). The child reads a mapped winner, writes/renames/deletes a mapped file and creates a new file.
4. Assert where the bytes landed: `view/data`, the original `Data`, the library fixture, and the output role. If a write reaches the original install or the library, that path is unsupported pending a reviewed fix — do not claim isolation and do not fall back.

Record the exact mapping/flag combination and the observed byte locations in `docs/research/2026-11-24-v02-usvfs.md`. Only then integrate.

## Connector

Add `crates/platform/src/windows_usvfs.rs` (Windows only). No Qt, Win32 types or USVFS types in core.

- Load the matching DLL from the bundled directory with `LoadLibraryW`/`GetProcAddress` (add the `Win32_System_LibraryLoader` feature to `windows-sys` if needed). Verify the file hash against `SHA256SUMS` before loading; refuse a mismatch/missing proxy.
- C ABI: `usvfsCreateParameters`, `usvfsSetInstanceName`, `usvfsCreateVFS`, `usvfsVirtualLinkFile`, `usvfsVirtualLinkDirectoryStatic`, `usvfsCreateProcessHooked`, `usvfsGetVFSProcessList2`, `usvfsDisconnectVFS`, `usvfsFreeParameters`. Every mapping BOOL is checked; a prepare failure clears mappings/disconnects and never spawns.
- Check every mapping result. A missing/mismatched runtime, a refused mapping or an unsupported child is a typed refusal; never a plain launch.
- Spawn with `usvfsCreateProcessHooked`; keep the process handle, wait for it, read the exit code, then block cleanup while `usvfsGetVFSProcessList2` still names a connected process. Do not use the process-list entry alone as activation proof.
- Capture from the recorded writable view/output roles once after exit; preserve the view if capture/cleanup is incomplete. No timer deletion.
- The view/output roles are independent of the library and the clean install. If a qualified path cannot keep an edit private, leave it unsupported.

## Workspace/storage

- Reuse `private_views` and the five launch ops. Add `windows_usvfs` as an allowed `private_views.mode` (migration `0005_usvfs_mode.sql`) and a per-record mode. The Linux path keeps `linux_private_view`.
- On Windows, `launch_preview/apply/status/cleanup/discard` select the Windows connector; on Linux they keep the current implementation. On a platform without the connector, `UnsupportedTarget`.
- Bind the bundled artifact directory at composition: Tauri passes `resource_dir()/resources/usvfs`; tests use a proof setter (do not add a wire field). Record the artifact path/hash in the launch record.
- `Busy` for pending/active physical work on the same root; refuse a foreign deployment marker as V01 does.

## Frozen tests

`crates/workspace/tests/private_windows.rs`, `#![cfg(windows)]`, `#[ignore]` where native:

| Test | Exact assertions |
|---|---|
| `checked_mapping_failure_prevents_spawn` | Break one file and one output mapping independently; no process starts, partial mappings cleared. |
| `failed_hook_or_unsupported_child_does_not_succeed` | Missing/mismatched runtime and an unbound route report failure; no plain launch. |
| `canonical_view_is_private_and_captures_output` | Winner/vanilla/settings reads resolve; writes/edits/rename/delete stay private; an outside process sees vanilla; edited/generated bytes land in the approved profile output. Include a child with its own reads. Record x64/x86/mixed rows separately. |
| `view_capture_uses_launching_profile_after_restart` | Same cut semantics as V01. |
| `uncertain_spawn_is_not_replayed` | Same no-replay rule. |
| `private_launch_refuses_physical_root` | `Busy` with pending/active physical work; no child. |
| `launch_never_falls_back_to_unvirtualized` | A prepare/bind failure after command construction starts nothing. |

Run on the VM:

```sh
/tmp/opencode/sync_vm.sh
/tmp/opencode/run_vm.sh v02-ws 'cargo test --workspace --locked'
/tmp/opencode/run_vm.sh v02-native 'cargo test -p marduk-workspace --test private_windows -- --ignored --test-threads=1 --nocapture'
```

The artifact is loaded from `C:\marduk\app\src-tauri\resources\usvfs` in the proof lane. A package check must run from the Tauri resource path, not the source tree.

## Evidence

Write `docs/research/2026-11-24-v02-usvfs.md` (replace the current upstream-only doc): upstream build/tests, the first experiment, mapping/flag table, artifact hashes, process/child architecture, exact launcher/working directory, expected output, cleanup, and every `not run` row (real Skyrim, Steam handoff, protected processes, early loads). A removed/unqualified route is not a passing launch check. Do not commit or push.
