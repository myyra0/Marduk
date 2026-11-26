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
