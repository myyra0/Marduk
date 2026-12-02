# BG3 user data and Proton tool execution results

Synthetic results for the UserData deployment role and reviewed managed tools. Runtime qualification is still open.

## Test evidence (Linux host)

- RED: `cargo test -p marduk-workspace --locked --test larian_parity --test proton_tools` failed at the unimplemented role and tool review. Initial failures named the missing `user_data` wire role, the missing `modsettings` preview, and `tool executable roles are not implemented`.
- GREEN: the same two targets report `9 passed` and `5 passed`. Coverage: mixed-root deploy/restore across reopen, generated profile publication and recovery, dependent-before-dependent list order, replaced user-root refusal, preserved/restored original LSX, native XDG user root despite a Proton directory, private-view UserData remap, Proton tool argv and `Z:\` conversion, missing Proton refusal, native tool literals, persisted custom tools, and stale executable/prefix refusal.
- `TMPDIR=/dev/shm cargo test -p marduk-platform -p marduk-storage -p marduk-workspace --locked --no-fail-fast`: all targets passed (125 `test result` lines, none failed).
- `TMPDIR=/dev/shm cargo test -p marduk-core -p marduk-archive -p marduk-games --locked --no-fail-fast`: all targets passed (50 `test result` lines, none failed).
- `cargo fmt --all -- --check`: passed.
- Wire fixture regenerated with `UPDATE_WIRE_SCHEMA=1`; bindings regenerated with `UPDATE_WIRE_BINDINGS=1`. The schema adds `Role::UserData`, `Preview.userData`, `LaunchExecutable.arguments`, `LaunchTool`, `AddLaunchTool`, and the `launch_tools` / `launch_tool_add` operations.

## Not run

- Windows compile and runtime: `cargo check -p marduk-platform --tests --target x86_64-pc-windows-msvc` stopped in `cc-rs` because `lib.exe` is absent on this host. The Windows `%LOCALAPPDATA%` user root, USVFS user-data mapping, private `tool_review` replay, and Windows managed tool execution are compile-unverified and runtime-unverified.
- Real Proton: every Proton result uses the synthetic Steam client, custom compatibility tool, Steam Linux Runtime scripts, and prefix under a temporary directory. No real Steam installation, Proton version, BG3 build, Wine `Z:` mapping, or Windows executable was run.
- Real game data: package inspection uses synthetic v18 LSPK members. No authored BG3 PAK, modsettings file, save, or public profile was read, and no BG3SE/bg3le loader was installed or qualified.
- Private visibility under Steam Runtime pressure-vessel was not observed with real artifacts. The synthetic wrapper records argv/env only.

## Residuals

- `apply` recomputes the generated profile from the observed baseline and compares it with the reviewed bytes; a game rewrite between review and apply is `StalePlan`. A game rewrite after apply is retained by Restore, not interpreted.
- A generated user-data restore publishes the original bytes as a copy even in a hardlink deployment. The displaced live bytes are retained; the original pre-image is restored. No library inode is restored into user data.
- Private-view capture records changed user-data files under the `user_data` role. They are listed but not promotable as Data mods.
- Physical preview and restore may leave empty operation directories beside the user root, as the settings route already does.
- Apply and Restore report a generated user-data retained receipt in their immediate result. A later `operation` read omits it, as it already omits settings receipts, because that read opens no user-data binding.
- User-root refusal names one runtime anchor. A dual-binary BG3 installation stays on the catalogue's Windows route; missing Proton evidence is not native-route evidence.
