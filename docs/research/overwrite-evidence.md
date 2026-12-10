# Overwrite evidence — 2026-12-09

MO2 maps the instance Overwrite after ordinary mods (`src/organizercore.cpp:2091–2142`) and pins it enabled at highest priority (`src/profile.cpp:514–520`). Its context actions move into a named new or existing mod and confirm clearing (`src/modlistviewactions.cpp:1395–1493`). The other reference also applies Overwrite last (`Utils/vfs/overlay.py:1638–1657`), with selected-file moves/deletion and ownership tied to the mod storage scope (`gui_qt/files/overwrite.py:596–793`, `Games/base_game.py:2103–2116`).

Marduk adapts these behaviors through the [launch and deployment contract](../contracts/m2-deployment-and-launch.md). The profile stays the owner. No implementation was copied; current receipt inventory, writable shadow copies and journaled file moves provide the corresponding effects.

## Runtime witnesses

The initial replay probe captured a generated file, then prepared a second managed view in the same profile. The generated path returned `NotFound`. The same route now runs in `crates/workspace/tests/m3_overwrite.rs`.

| Configuration | Witness | Outcome |
|---|---|---|
| Linux, Btrfs and tmpfs, synthetic managed child with the production bound view and capture | `captured_data_is_visible_on_the_next_managed_launch`, `switch_profile_before_exit_does_not_rehome_output` | Capture is visible at the next launch, and an edit is captured back to the same owned path even when the view uses different directory casing. Selecting another profile does not re-home output. |
| Linux, Btrfs and tmpfs, physical `linux_hardlink` route | `overwrite_priority_matches_file_index_and_physical_deploy` | Overwrite won a case-insensitive mod path conflict in the file index and in published game bytes. Restore removed the published path and kept captured bytes. |
| Linux, Btrfs and tmpfs, checked file journal | `overwrite_lists_one_current_receipt_and_moves_only_reviewed_data`, `overwrite_refuses_case_collision_and_stale_delete`, `overwrite_recovers_interrupted_move_after_verified_publication` | Selection moved without the unrelated sentinel; the colliding mod and stale capture retained their bytes. A child cut after target confirmation retained the source until verified cleanup on reopen. |
| Linux, Btrfs and tmpfs, Skyrim settings route | `captured_plugin_is_available_in_profile_order` | The generated plugin appeared in managed rows and in the sort proposal. |
| Desktop adapter unit/integration tests and Chromium demo | `npm test`, `npm run build`, `cargo test --locked --manifest-path app/src-tauri/Cargo.toml`; Chromium review then move from a four-file list | Desktop wire and command allowlist checks passed. Browser move left three files and controls remained visible at narrow width. The Chromium run did not exercise Tauri launch or native capture. |
| Windows 10 LTSC x64, NTFS, bundled USVFS | `overwrite_replays_into_hooked_child_and_moves_to_disabled_mod` in `crates/workspace/tests/private_windows.rs` | A second hooked process read the capture ahead of an enabled lower-priority mod. A reviewed move created a disabled mod with the selected bytes, and a subsequent reviewed deletion removed a different capture while retaining the replayed file. The clean installation and lower-priority mod retained their original bytes. |

## Windows follow-up — 2026-12-10

`win10-ltsc` guest, Windows 10 build `19044.7846`, NTFS C: scratch, MSVC Build Tools 17.14 and Rust `1.100.1` x64. Tested `150047e` plus the Overwrite working-tree changes, with the repository's bundled x64/x86 USVFS runtime in its resource directory. The Windows GUI was not exercised in this run.

The new witness reproduced two permission failures. Preparing the second view used a native backup copy that tried to reproduce file security metadata. The checked move then refused a captured file that had inherited broader write grants from its parent. The private view now uses the adapter's existing verified byte copy, and Windows creates new capture files with the existing owner-only document primitive. The move journal retains its original metadata checks.

- `cargo test --locked --offline -p marduk-workspace --test private_windows -- --include-ignored --test-threads=1 --nocapture`: `overwrite_replays_into_hooked_child_and_moves_to_disabled_mod ... ok`; `test result: ok. 15 passed; 0 failed; 0 ignored`.
- The broader Windows platform/workspace run failed 12 tests across `effects_primitives`, `isolated_saves`, `support_diagnostics`, `support_export_history`, and `support_export_history_ext`. The same 12 named tests failed on clean `150047e` in the same VM and scratch configuration.
- Linux `cargo test --workspace --locked` after the Windows fixes: 1,652 passed, 102 ignored.
