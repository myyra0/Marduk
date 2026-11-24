# M2-V02 worker brief: Windows native USVFS connector

**Status:** Upstream build/test gate passed and the pinned runtime is bundled (`306c8bb`). This packet is the connector and native proof. Model: `opencode-go/deepseek-v4.1-flash#high`.

**Read first:** [plan](2026-11-24-deployment-backends.md#v02--windows-native-usvfs), [V02 results](../../research/2026-11-24-v02-usvfs.md), [managed-launch contract](../../contracts/m2-deployment-and-launch.md), [ADR 0010](../../adr/0010-deployment-modes.md), [ADR 0008](../../adr/0008-direct-mod-linking.md), [ADR 0009](../../adr/0009-bundle-pinned-usvfs.md).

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

1. Re-run the experiment under the direct-link policy: map the **library winner file** directly to its game target and map an empty **output role** directory over `Data` with `LINKFLAG_CREATETARGET` (and settings copies separately). Do not create a per-mod view copy.
2. Spawn the child through `usvfsCreateProcessHooked`; it reads the winner, edits the winner, edits a vanilla-only file, creates a new file, renames and deletes.
3. Expected by [ADR 0008](../../adr/0008-direct-mod-linking.md): the winner edit lands in the **library file**, the new file lands in the output role, and the clean install stays unchanged. A vanilla-only write must go to the output role or be left unsupported; it must not modify the clean install. Record the exact flags and byte locations.
4. If a direct library edit lands in the install instead of the library, the direct mapping is not qualified for that path; fix the mapping or leave it unsupported. Do not fall back to a full view copy or Copy.

Record the exact mapping/flag combination and the observed byte locations in `docs/research/2026-11-24-v02-usvfs.md`. Only then integrate.

## Connector

Add `crates/platform/src/windows_usvfs.rs` (Windows only). No Qt, Win32 types or USVFS types in core.

- Load the matching DLL from the bundled directory with `LoadLibraryExW(LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)` and resolve exports with `GetProcAddress` (add the `Win32_System_LibraryLoader` feature to `windows-sys` if needed). Verify all four shipped files against the ADR 0009 digests embedded in the code, not the adjacent `SHA256SUMS`; refuse a mismatch/missing proxy. The four-file pin and restricted load path are the shipped behavior.
- C ABI: `usvfsCreateParameters`, `usvfsSetInstanceName`, `usvfsCreateVFS`, `usvfsVirtualLinkFile`, `usvfsVirtualLinkDirectoryStatic`, `usvfsCreateProcessHooked`, `usvfsGetVFSProcessList2`, `usvfsDisconnectVFS`, `usvfsFreeParameters`. Every mapping BOOL is checked; a prepare failure clears mappings/disconnects and never spawns.
- Check every mapping result. A missing/mismatched runtime, a refused mapping or an unsupported child is a typed refusal; never a plain launch.
- Spawn with `usvfsCreateProcessHooked`; keep the process handle, wait for it, read the exit code, then block cleanup while `usvfsGetVFSProcessList2` still names a connected process. Do not use the process-list entry alone as activation proof.
- Capture from the recorded writable view/output roles once after exit; preserve the view if capture/cleanup is incomplete. No timer deletion.
- Mod winners are mapped from the library directly; no per-mod view copy exists. The output role is independent of the library and the clean install. A mod edit changes the library (expected); a vanilla/new write must land in the output role or be unsupported.

## Workspace/storage

- Reuse `private_views` and the five launch ops. Add `windows_usvfs` as an allowed `private_views.mode` (migration `0005_usvfs_mode.sql`) and a per-record mode. The Linux path keeps `linux_private_view`.
- On Windows, `launch_preview/apply/status/cleanup/discard` select the Windows connector; on Linux they keep the current implementation. On a platform without the connector, `UnsupportedTarget`.
- Bind the bundled artifact directory at composition: Tauri passes `resource_dir()/resources/usvfs`; tests use a proof setter (do not add a wire field). Record the artifact path/hash in the launch record.
- `Busy` for pending/active physical work on the same root; refuse a foreign deployment marker as V01 does.

## Frozen tests

`crates/workspace/tests/private_windows.rs`, `#![cfg(windows)]`, `#[ignore]` where native:

| Test | Exact assertions |
|---|---|
| `checked_mapping_failure_prevents_spawn` | Break one library-file and one output mapping independently; no process starts, partial mappings cleared. |
| `failed_hook_or_unsupported_child_does_not_succeed` | Missing/mismatched runtime and an unbound route report failure; no plain launch. |
| `view_edit_changes_mod_and_captures_new_files` | Winner/vanilla/settings reads resolve. An edit to a mapped winner changes the **mod file**, not a copy; a new file lands in the approved profile output; a vanilla-only write stays out of the clean install; an outside process sees the untouched vanilla install. Include a child with its own reads. Record x64/x86/mixed rows separately. |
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
