# M3 start baseline results

Execution checkout: `/home/parth/Projects/Marduk-m3-exec` (isolated worktree). Product tree under test:
`98cc4cf41f2bd2176a9559cef6460374d225d24f`; the required product base
`51be00758e6da7b129cf970bf0b3d278b46f5334` is an ancestor. `git status --porcelain=v1` was empty and
`git diff --check` passed before the runs. Task 0 made no product edits.

Toolchains: Linux `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0 (3acc79c0c 2026-11-05)`,
`node v26.13.1`, `npm 12.2.3`. Windows VM `rustc`/`cargo` 1.100.0, same commits.

## Linux workspace and clients

| Command | Result |
|---|---|
| `cargo test --workspace --locked` | exit 0; 75 test binaries; 519 passed, 0 failed, 87 ignored |
| `cargo fmt --all -- --check` | exit 0, no diff |
| `app/`: `npm ci` | exit 0; 102 packages, 0 vulnerabilities |
| `app/`: `npm test` | exit 0; 12 files, 189 tests passed |
| `app/`: `npm run build` | exit 0 |
| `cargo test --manifest-path app/src-tauri/Cargo.toml --locked` | exit 0 (installed-shell lane) |

## Preflight selectors

| Command | Result |
|---|---|
| `cargo test -p marduk-platform --locked --test proton_discovery` | exit 0; 8 passed, 0 failed |
| `cargo test -p marduk-workspace --locked --test client_modes --test private_linux --test private_windows` | exit 0; `client_modes` 7 passed; `private_linux` 17 passed, 6 ignored; `private_windows` 0 tests on Linux |
| `app/`: `npm test -- src/transport/modes.test.ts` | exit 0; 6 passed |

The Linux `private_windows` result is an empty selector, not route proof; the packaged native route is
covered only by the Windows lane below and remains X05.0 scope.

## Windows native lane

Disposable VM: `win10-ltsc`, Windows 10 IoT Enterprise LTSC 10.0.19044, x64; `x86_64-pc-windows-msvc`,
MSVC 14.44.35207. The checkout `C:\marduk` was replaced from `git archive 98cc4cf` (crates directory
removed first) and run through a scheduled task as `admin`.

| Command | Result |
|---|---|
| `cargo test --workspace --locked` | exit 0; 77 test entries, 410 passed, 0 failed, 47 ignored |
| `cargo test -p marduk-workspace --locked --test client_modes --test private_windows` | exit 0; `client_modes` 3 passed; `private_windows` 14 tests: 3 passed, 11 ignored |
| `cargo test -p marduk-platform --locked windows_usvfs -- --list` | exit 0; lists 4 tests: `canonical_paths_have_no_parent_components`, `environment_block_is_double_terminated`, `live_child_is_listed_as_a_participant`, `relative_join_rejects_escapes` |
| `cargo test --manifest-path app\src-tauri\Cargo.toml --locked` | exit 0; 7 passed, 0 failed |

`private_windows` executed natively: `launch_codes_are_stable_strings`, `capture_keeps_a_rename_over_inode`,
`capture_replaces_atomically_and_refuses_a_reparse_output_parent`. The 11 ignored cases each carry
`ignored, requires the packaged USVFS runtime`; they did not run and are not evidence of the installed
route. The full Windows workspace suite includes the storage, archive, games, platform and workspace
targets; it is recorded as a baseline, not as M3 qualification.

`npm` is not installed on the VM, so `npm test -- src/transport/modes.test.ts` could not run there. The
same file ran green on Linux (6/6); the JavaScript result is not platform-specific, but it is not a
native Windows result.

### Environment failures during the lane (not code)

The first Windows pass filled the VM disk (`LNK1318`, then crates.io download failures) after the
workspace and selector runs had passed. Freeing build cache and stale archives resolved it. Deleting
`C:\Users\admin\AppData\Local\Temp` also made `link.exe` fail with `LNK1104` until the directory was
recreated. The rerun used `CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0` to fit the remaining
space; those settings do not change test semantics.

## M2 limitations check

The accepted M2 limitations were consulted before attributing any refusal to M3. The relevant open rows
are unchanged: Valve Proton aliases are deferred (D-16, the subject of Y02), Windows USVFS installed
game/tool/capture is not run, and the real Windows Steam library/settings rows are not run. No M3 result
in this baseline contradicts them.

## What this baseline does not prove

- The packaged USVFS runtime route (11 ignored cases) and any real game/tool launch.
- A real Steam cache or real Proton alias; Y02 freezes synthetic appinfo fixtures.
- Any M3 product capability; no packet beyond the starting checkout and oracle planning has run.

## Y02: Steam-supplied Valve Proton resolution (synthetic evidence)

Product commits: appinfo reader `6875d03` (packet Y02.1), launch binding `c3106b3` (packet Y02.2).
These runs qualify the Linux Steam adapter in synthetic fixtures only. No real Steam cache, Steam client,
Proton runtime or Skyrim launch was used, so D-16 remains open and nothing is marked available.

### Reader contract and limits (Y02.1)

- Format source: [SteamDatabase/SteamAppInfo appinfo.vdf notes](https://github.com/SteamDatabase/SteamAppInfo#appinfovdf)
  (recorded format versions 41 and 42), with SteamKit's binary KeyValue reader as the structural
  comparator. The planning read-only inspection of a v41 cache is recorded in
  [m3-planning-inputs](m3-planning-inputs.md#steam-supplied-proton-lookup-d-16); no cache bytes are a
  fixture.
- v41: magic `0x07564429`, 16-byte header, `(appid, size)` entries terminated by appid 0, 60-byte entry
  prefix, string-table offset; entry scan bounded before the table.
- v42: magic `0x0756442A`, 44-byte shard header (shard index/count, app count, index/string/data sizes),
  index entries scanned by checked summary size, all data ranges checked, shard 161 for registry record
  `891390` only.
- Limits: cache file 128 MiB, selected record 8 MiB, each string 1 MiB, 1,048,576 strings, depth 32;
  all lengths are validated before allocation or advancing.
- Selection: `appcache/appinfo/` is authoritative when present (missing target shard is `Ok(None)`);
  `appcache/appinfo.vdf` is read only when that path is absent; a non-directory layout path is `Invalid`.
- Only `appinfo/extended/compat_tools/<alias>/{appid,from_oslist,to_oslist}` is inspected; only
  Windows→Linux declarations resolve; only registry record `891390` supplies alias authority.
- CRC/SHA-1/PICS token and summary semantics are not validated (bounded only) by contract decision.
- Tests at `c3106b3`: `cargo test -p marduk-platform --locked --lib steam::appinfo::tests` — 21 passed,
  0 failed. Fixtures are synthetic v41/v42 builders; no real cache contents.

### Launch binding (Y02.2)

- `ProtonToolSource::{Custom, Valve { app_id }}` is recorded on `ProtonRoute`; custom routes keep the
  `MRPR1` bytes unchanged, Valve routes use `MRPR2` with a trailing positive tool app id and strict decode.
- Valve discovery: registry alias → tool app id → `appmanifest_<id>.acf` in the client or a listed
  library → `steamapps/common/<installdir>` with executable `proton` and `toolmanifest.vdf` (no
  `compatibilitytool.vdf` required); canonical containment and canonical dedupe; `toolmanifest.vdf`
  still governs the runtime.
- Precedence: both candidates valid → `ToolAmbiguous`; Valve only → Valve route; custom only → custom
  route; neither → existing refusal, with `ToolCatalogUnusable` ahead of `ConfigInfoUnusable` when the
  catalog is malformed and no custom candidate validates.
- Verification re-resolves the alias, installed directory and manifest-selected runtime; a changed alias,
  moved directory or changed runtime refuses and never adopts the replacement. Equivalent canonical
  runtime spellings are accepted while the recorded route is kept.
- Tests at `c3106b3`: `cargo test -p marduk-platform --locked --test proton_discovery` 25 passed, 0 failed;
  `cargo test -p marduk-platform --locked` 120 passed, 0 failed, 14 ignored;
  `cargo test -p marduk-workspace --locked --test private_linux --test client_modes` 24 passed, 6 ignored;
  `cargo test -p marduk-storage --locked --test private_route` 1 passed; `cargo fmt --all -- --check`
  clean. Controller re-ran the 25-case discovery suite and the 21-case appinfo suite at this commit.

Not run: a packaged Skyrim SE Steam launch under a Valve-supplied Proton runtime, the real live Steam
client handoff, and any native installed-game row. The synthetic suite does not close D-16 native
availability.

## X05.0: Windows packaged private-view baseline

Executed on the disposable `win10-ltsc` VM at product HEAD
`c3106b3fdec6e4026a66f731408417c00cf25a0f`, synced from `git archive` after removing `crates`.
Host `x86_64-pc-windows-msvc`, MSVC 14.44.35207. The runtime came from the packaged Tauri resource
directory `app/src-tauri/resources/usvfs` (the default proof path, not a source-tree copy).

Artifacts and SHA-256 (read from the package `SHA256SUMS`, confirmed with `certutil`):

| File | SHA-256 |
|---|---|
| `usvfs_x64.dll` | `1736d7ff7ff902fdf5b679094747f44a3dbc9084465281e66e52a16809fe9d21` |
| `usvfs_proxy_x64.exe` | `5fa405548933c3f63f741278c07ff6d81f5a81b23bf332502415a8feea34fab9` |
| `usvfs_x86.dll` | `47105d7bbe9e718ccdddd0d24e55016f275ac86b340226291e04e2478182aa5e` |
| `usvfs_proxy_x86.exe` | `739360b0d8cfd3c91f6619c772d4a5f366bf74abf8c44fb60549d0423175dc69` |

These match the connector's pinned digests. Caller/child coverage that actually executed: the managed
proof child is built with `rustc` from `tests/fixtures/usvfs_child.rs` (x64) and installed as
`SkyrimSE.exe`; `view_edit_changes_mod_and_captures_new_files` additionally starts a 32-bit
`C:\Windows\SysWOW64\cmd.exe` child through the x86 proxy.

### Results

| Command | Result |
|---|---|
| `cargo test -p marduk-workspace --locked --test client_modes --test private_windows -- --ignored` | exit 0; `private_windows` 11 passed, 0 failed, 0 ignored in 22.38 s |
| `cargo test -p marduk-workspace --locked --test client_modes --test private_windows` | exit 0; `client_modes` 3 passed; `private_windows` 3 passed, 11 ignored |
| `cargo test -p marduk-platform --locked windows_usvfs` | exit 0; 3 passed, 1 ignored (`live_child_is_listed_as_a_participant`, needs the artifact path) |

The 11 packaged cases that ran and passed:
`attach_gate_refuses_a_child_the_runtime_never_registers`,
`checked_mapping_failure_prevents_spawn`,
`cut_before_exit_observation_blocks_cleanup`,
`failed_hook_or_unsupported_child_does_not_succeed`,
`launch_never_falls_back_to_unvirtualized`,
`launch_refuses_a_profile_selection_change_after_preview`,
`private_launch_refuses_foreign_marker`,
`private_launch_refuses_physical_root`,
`uncertain_spawn_is_not_replayed`,
`view_capture_uses_launching_profile_after_restart`,
`view_edit_changes_mod_and_captures_new_files`.

Together these exercise expected view visibility for the modded winner, an in-place mod-file edit, an
outside reader seeing clean bytes, profile-specific capture after restart, a refused unregistered child,
a refused hook/missing runtime, no plain-launch fallback, and no spawn replay. No hardlink or Copy
fallback was offered or used.

### Diagnostic failure (not a frozen route case)

`cargo test -p marduk-platform --locked windows_usvfs -- --include-ignored` with
`MARDUK_USVFS_ARTIFACTS` set runs the x86 diagnostic `live_child_is_listed_as_a_participant`, which
crashed the test process with `STATUS_ACCESS_VIOLATION` (`0xc0000005`) after printing:

```
ERROR: invalid argument {/d}
#> process 6764 started with commandline: test_file_operations_x86.exe /d /s /c ping -n 6 127.0.0.1 > nul
```

The diagnostic passes shell arguments to `test_file_operations_x86.exe` as if it were `cmd.exe`. This
is a defect in the diagnostic harness, not one of the eleven packaged route cases above, and it is
recorded for X05 rather than worked around with a different backend.

### Not run

- `npm test -- src/transport/modes.test.ts` on the VM: Node/npm is not installed there. The same file
  ran green on Linux (6/6); it is not a native Windows result.
- A real installed game, real Steam library or installed tool through the packaged route. The M2
  limitation row stays open; no route was inferred from these synthetic cases.

## Native Windows lane for the M3 local-library paths

Executed on the disposable `win10-ltsc` VM at product HEAD
`5c70b371b71edf9cc9eff970fa412c458b3cb9f4`, synced from `git archive` after removing `crates`.
`x86_64-pc-windows-msvc`, packaged `resources/usvfs` artifacts as above, `CARGO_PROFILE_TEST_DEBUG=0`
and `CARGO_INCREMENTAL=0` to fit the VM disk.

| Command | Result |
|---|---|
| `cargo test -p marduk-workspace --locked --test file_workspace --test file_edit_recovery` | exit 0; `file_workspace` 15 passed, `file_edit_recovery` 5 passed (Linux-only rows gated out) |
| `cargo test --manifest-path app\src-tauri\Cargo.toml --locked` | exit 0; 8 passed |
| `cargo test -p marduk-workspace --locked --test client_modes --test private_windows -- --ignored` | exit 0; `private_windows` 11 passed, 0 failed in 22.61 s |
| `cargo test --workspace --locked --no-fail-fast` | exit 0; 93 suites, 560 passed, 0 failed, 36 ignored |

This is native NTFS evidence for the file-edit journal and its crash cuts, the conflict/file workspace,
the profile-group client path and the packaged private-view route. It does not qualify a real game,
real Steam library or installed tool; those rows stay open.

### USVFS diagnostic crash

`cargo test -p marduk-platform --locked windows_usvfs -- --include-ignored` runs
`live_child_is_listed_as_a_participant`, which crashes the test process with
`STATUS_ACCESS_VIOLATION` (`0xc0000005`) while listing the x64/x86 `cmd`/`ping` children. Removing the
previously mis-argued `test_file_operations_x86.exe` probe did not stop the crash. The packaged route
cases above are unaffected and stay green. This is recorded as a candidate USVFS/runtime issue for X05;
it is not a passing route, a backend change or a reason to add a fallback.

## X03 named deployment-root effects

Tested at code HEAD `d7df66fc14b3159df76a0dd269ae0436fa8205fd` (a following commit changes only a
test comment). Schema v12 adds `game_root` to the operation journal; a populated v11 fixture upgrades
transactionally and keeps its rows and encodings.

Linux Btrfs (`TMPDIR` on the repository volume):

| Command | Result |
|---|---|
| `cargo test -p marduk-workspace --locked --test m3_multi_root` | 4 passed; sole-marker retain cut rolls back, restores original bytes/inode, no pending/active state |
| `cargo test -p marduk-workspace --locked --test physical_hardlink -- --ignored` | 15 passed, including `missing_layout_marker_refuses_new_preview_and_unclaimed_apply` |
| `cargo test -p marduk-workspace --locked --test recovery_route -- --ignored` | 2 passed |
| `cargo test --workspace --locked --no-fail-fast` | exit 0, no failures |

Windows VM (`win10-ltsc`, packaged USVFS artifacts, root disk free at the end):

| Command | Result |
|---|---|
| `cargo test -p marduk-workspace --locked --test m3_multi_root -- --include-ignored` | exit 0; 3 passed, including `windows_native_resolve_target_refuses_game_root`; Linux rows gated out |
| `cargo test --workspace --locked --no-fail-fast` | exit 0; 94 suites, 550 passed, 0 failed, 37 ignored; v11→v12 migration row passed |
| `cargo test --manifest-path app\src-tauri\Cargo.toml --locked` | exit 0; 8 passed |
| `cargo test -p marduk-workspace --locked --test client_modes --test private_windows -- --ignored` | exit 0; `private_windows` 11 passed in 22.61 s |

Not run: a real installed game, Steam library or tool; the D-15 empty-directory cleanup (still the
accepted directory-only residual); Windows runtime beyond the checks above.

## Windows evidence — later packets (2026-11-28)

Commit `ecd090b` (Y04), synced with `git archive` to `C:\marduk`, `cargo clean`
first (the VM disk had filled with a previous full target; the full workspace
build does not fit after that). Native Windows results:

| Command | Result |
|---|---|
| `cargo test -p marduk-games --locked --test bethesda_content --test local_definitions --test local_definitions_strict --test skyrim_se --no-fail-fast` | bethesda_content 19 passed; local_definitions 11 passed; local_definitions_strict 16 passed; skyrim_se 2 passed; 0 failed |
| `cargo test -p marduk-workspace --locked --test isolated_saves --test m3_content_edits --test local_reconfigure --test local_reconfigure_safety --test m3_local_wizard --test m3_tools --no-fail-fast` | isolated_saves 14 passed; m3_content_edits 9 passed; reconfigure/wizard/tool targets are Linux-gated (0 tests on Windows); 0 failed |

Not run on Windows: the Linux-gated reconfigure relocation, local tool and
wizard execution suites; a real installed game; packaged desktop smoke. The VM
free space was 13.1 GB after the targeted builds and is not sufficient for a
full-workspace debug target.
