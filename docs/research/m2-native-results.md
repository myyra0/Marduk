# M2 native results

Evidence for capabilities that depend on a real host. A row is `available` only where the runtime
result below was recorded for that exact configuration; compile success or a synthetic fixture is
not native evidence.

## G01 — read-only Steam discovery and settings resolution

Recorded 2026-11-24 on the owner-selected Linux host. All reads were against the installed Steam
client; the workspace catalog was opened in a `tempfile` directory, no environment variable was
changed, and no file in a game or settings directory was created, modified or deleted.

### Linux (recorded)

Client roots in the order produced by `marduk_platform::steam::client_roots()`:

```
/home/parth/.local/share/Steam
/home/parth/.steam/steam          (symlink to /home/parth/.local/share/Steam)
/home/parth/.steam/root           (symlink to /home/parth/.local/share/Steam)
/home/parth/.steam/debian-installation   (absent)
```

Flatpak roots were absent. `scan_libraries(&client_roots(), 489830)` returned three `SteamInstall`
observations, one per distinct symlink spelling of the same `steamapps`, and no `SteamIssue`. Path
equality does not collapse those spellings; the brief requires identity-pair deduplication instead:

```
root: /home/parth/.local/share/Steam/steamapps/common/Skyrim Special Edition
root: /home/parth/.steam/steam/steamapps/common/Skyrim Special Edition
root: /home/parth/.steam/root/steamapps/common/Skyrim Special Edition
```

`Workspace::proof_scan_installations(&client_roots())` on those observations produced one candidate:

```
{"candidates":[{"selectionId":"1","gameKey":"skyrim_se","label":"Skyrim Special Edition"}],"issues":[]}
```

That candidate is the canonical spelling. The two roots reached through a symlinked component are
refused by the platform binder's no-links rule (an accepted M1 limitation), so the
`(installation, Data)` dedup branch was **not** exercised on this host; it remains verified by
inspection and needs two bindable aliases (for example a bind mount) for a runtime witness.

`setup {gameDir: "/home/parth/.local/share/Steam/steamapps/common/Skyrim Special Edition"}` returned
`target.available: true`, a single installation `id: 1`, `label: "Skyrim Special Edition"`, and no
game-side deployment marker. `deploy` and `restore` reported `UnsupportedTarget/Configuration`,
which is the pre-existing M1 volume constraint on this Btrfs host and not part of G01.

`list_installations` reported settings unavailable:

```
"settings":{"available":false,"blocker":{"code":"TargetUnavailable",
 "message":"settings paths are unavailable; run Skyrim once from Steam and retry registration"}}
```

This is the expected native state: `steamapps/compatdata/489830/pfx` exists, but
`drive_c/users/steamuser/Documents/My Games/Skyrim Special Edition` and
`drive_c/users/steamuser/AppData/Local/Skyrim Special Edition` do not, because the game has not
been run under Proton on this host. Discovery therefore reports unavailable instead of creating a
directory or guessing a different target. A later D01 run with the game started once is still
required before any settings write.

Evidence harnesses (outside the repository, read-only):

- `/tmp/opencode/g01-native-scan/` — prints client roots and raw `scan_libraries` observations.
- `/tmp/opencode/g01-native-workspace/` — opens a temporary catalog and prints the deduplicated
  scan, `setup` status and `list_installations` for the real installation.

### Windows (partial runtime — 2026-11-24)

Native Windows run on the `win10-ltsc` VM (Windows 10, guest NTFS, SSH as `admin`). Source was the
G01 working tree synced from `main`/`ac2a476` over `tar`, after the review-round fixes and coverage
additions; no game or settings write was made. Command: `cargo test --workspace --locked
--no-fail-fast` through a scheduled task as `admin`. Result: `EXIT=0`, every suite `test result: ok`
(58 result lines), including the named G01 tests:

```
steam_discovery: 5 passed  (discovers_second_library_from_manifest,
                            invalid_manifest_does_not_hide_other_library,
                            reads_legacy_library_entries_and_comments,
                            refuses_metadata_outside_the_documented_limits,
                            identical_client_roots_are_visited_once)
m2_discovery:    7 passed  (the Linux-only settings test does not build here;
                            includes scan_mints_at_most_32_candidates,
                            selection_change_keeps_archive_tokens,
                            unknown_installation_selection_is_invalid_request)
cli bin:         tests::cli_resolves_the_shared_app_data_root ... ok
```

Logs: `/tmp/opencode/g01b-windows.log` (copy of `C:\marduk\g01b-win.log`), plus focused
`m2_discovery` reruns after the final review edits: `/tmp/opencode/g01b2-windows.log` (test rename)
and `/tmp/opencode/g01b3-windows.log` (selection assertion replaced a weaker one and a comment
changed; 7 passed, `EXIT=0`). This replaces the earlier compile-only rows for parser, identity,
registration and the CLI data root.

Still `not run` on Windows: the registry `SteamPath` value and `FOLDERID_LocalAppData` /
`FOLDERID_Documents` resolution. Steam is not installed in the VM (`HKCU\Software\Valve\Steam` has no
`SteamPath`), so `client_roots()` and `settings_paths()` were not exercised against a real Windows
Steam client. Those rows stayed open until the lane below and required a Windows host or VM with
Steam installed. No Windows result above authorizes a game write; D01/L01 still own that proof.

**Superseded 2026-11-26:** the [Unblocked Windows non-launch lane](#unblocked-windows-non-launch-lane-2026-11-26)
installed the Steam client and moved the registry `SteamPath` and both known-folder rows to passed at
`de6b43c`. Still open: a real Skyrim library and a live settings directory.

## P01 — file-backed profiles and mod folders

Recorded 2026-11-25 at commit `806b22f` (P01 implementation + fix rounds). Acceptance is
`ce37672`; later commits are test/doc-only and do not change the exercised product. Every run used
`tempfile` scratch trees; no real game or live settings directory was written. The exact command,
suite and named case are recorded below; availability rows do not move from these synthetic runs.

### Linux (recorded)

Host checkout on Btrfs; qualified scratch `TMPDIR=/home/parth/.cache/marduk-p01-btrfs`.

| Command | Result |
| --- | --- |
| `cargo test --locked --workspace` | all suites `test result: ok`, 0 failed |
| `cargo test --locked -p marduk-storage --test native_effects -- --ignored --test-threads=1` | 25 passed, 0 failed |
| `cargo test --locked -p marduk-workspace --test physical_hardlink -- --ignored --test-threads=1` | 13 passed, 0 failed |
| `cargo test --locked -p marduk-workspace --test private_linux -- --ignored --test-threads=1` | 5 passed, 0 failed, real `bwrap`/user-namespace route |
| `cargo test --locked -p marduk-workspace --test native_deployment -- --ignored --test-threads=1` | 11 passed, 0 failed |
| `cargo test --locked -p marduk-workspace --test recovery_route -- --ignored --test-threads=1` | 2 passed, 0 failed |
| `cargo test --locked -p marduk-workspace --test deployment_marker -- --ignored --test-threads=1` | 9 passed, 0 failed |

Named P01 witnesses in the non-ignored suites: `profile_edits_persist_without_sql_mirroring`,
`copies_keep_shared_mods_but_independent_rows`, `profile_lifecycle_is_local_to_installation`,
`ordered_rows_respect_locked_separators`, `copies_inis_as_opaque_files`,
`zip_append_publication_is_file_visible_and_not_replayed`,
`post_intent_failure_is_not_replayed_or_reclaimed`, `previous_catalog_is_refused_without_modification`,
`launch_refuses_a_profile_selection_change_after_preview`,
`editable_membership_and_live_folder_define_hardlink_preview`,
`edited_inputs_refuse_reviewed_hardlink_plan`, `two_rows_keep_distinct_inline_properties`.

### Windows (recorded)

`win10-ltsc` VM, Windows 10, native NTFS, SSH as `admin`; source synced with `git archive HEAD`
at `806b22f` after removing `C:\marduk\crates` and the resource tree.

| Command | Result |
| --- | --- |
| `cargo test --workspace --locked --no-fail-fast` | `EXIT=0`, 64 suites, 0 failed |
| `cargo test -p marduk-workspace --test private_windows -- --ignored --test-threads=1` | 11 passed, 0 failed (USVFS runtime; x64 managed, x86 child) |
| `cargo test -p marduk-workspace --test native_deployment -- --ignored --test-threads=1` | 5 passed, 0 failed (Copy proof lane) |

The full Windows workspace ran `m2_profiles` 5/5 (the Linux-only settings, permission-cut and
active-physical cases do not build there) and `windows_catalog_staging` 1/1. Final acceptance full-workspace rerun at `ce37672`: `EXIT=0`, 64 suites, 0 failed
(`/tmp/opencode/p01-win-accept2.log`). Native logs: `/tmp/opencode/p01-win-polish.log`,
`/tmp/opencode/p01n-win.log`, `/tmp/opencode/p01n-dep.log`.

### Not run

Real Skyrim SE, Steam/Proton/UMU/Flatpak launch, installed package acceptance, and the full settings
transfer remain `not run`. No support row or availability claim moves from P01. Same-privilege
races, power-cut behaviour and pid-reuse states remain outside the guarantee as recorded in ADR 0011.

## I01 reader gate

Recorded 2026-11-25 before dispatching the local-install packet.

| Crate | Pin | Features | License | `rust-version` |
| --- | --- | --- | --- | --- |
| `sevenz-rust2` | `=0.25.0` | `default-features = false` (LZMA/LZMA2, BCJ; no AES/PPMd/BZip2/Deflate/compress) | Apache-2.0 | 1.93 |
| `tar` | `=0.4.46` | `default-features = false` | MIT OR Apache-2.0 | 1.63 |
| `bzip2` | `=0.6.1` | default (`libbz2-rs-sys` 0.2.7) | MIT OR Apache-2.0; `libbz2-rs-sys` is bzip2-1.0.6 | 1.82 |
| `lzma-rust2` | `=0.25.0` | `std`, `xz` | Apache-2.0 | 1.85 |
| `flate2` | `=1.1.11` | `rust_backend` (existing crate version in the lock) | MIT OR Apache-2.0 | 1.67 |

All are compatible with GPL-3.0-only. `bzip2`'s default backend is the Rust `libbz2-rs-sys`, so no
C toolchain is needed on either platform. `sevenz-rust2`'s `lzma-rust2` dependency unifies with the
direct pin; `lzma-rust2` also exposes `lzma2_get_memory_usage` and
`lzma_get_memory_usage_by_props`, so the preflight ceiling uses the pinned decoder's own numbers.

Build evidence:

| Platform | Command | Result |
| --- | --- | --- |
| Linux, rustc 1.100.0 | throwaway `reader-gate` crate with the exact pins, `cargo build` | `BUILD_EXIT=0` |
| Windows 10 NTFS VM, rustc toolchain, native MSVC | same crate, `cargo build --locked` | `BUILD_EXIT=0` |

Memory witness (`payload-bigmem.7z`, a 600 MiB zero file compressed with `-m0=lzma2:d=512m`;
independent 7-Zip 26.06 fixture, 91,965 bytes):

| Platform | Limit | Result |
| --- | --- | --- |
| Linux | 262,144 KiB | `MaxMemLimited { max_kb: 262144, actaul_kb: 524392 }` before the first payload byte |
| Windows | 262,144 KiB | same refusal |

`ArchiveReader::new_with_memory_limit` reads only headers, so the ceiling is checked again by this
packet's admission preflight against the pinned coders and dictionaries before any staged payload
file can be created. The witness above is why the frozen suite requires an admission-time
`LimitExceeded { kind: DecoderMemory }`, not a mid-stream decoder error.

Fixtures under `crates/archive/tests/fixtures/m2/` were produced by 7-Zip 26.06, GNU tar, gzip,
bzip2, xz 5.8.4 and Python 3.14's `zipfile`/`tarfile`; no fixture was written by the reader under
test. Tool output and platform rows are records, not availability claims: within this
archive/reader packet the real Skyrim/Steam/Proton rows remain `not run`. The later installed
Proton launch (window rendered, main menu not reached) is recorded in
[`2026-11-26-real-launch.md`](2026-11-26-real-launch.md).

## I01 — local archives and installation

Recorded 2026-11-25 at `9489a6f` for the Rust crates (earlier `805b060`, `f329045` and `dc6c8a2` runs
were superseded by the review fixes; `1943a9c` changes only the desktop transport/Tauri arguments). Every
run used `tempfile` scratch trees; no real game or live settings directory was written.

### Linux (recorded)

Qualified Btrfs scratch `TMPDIR=/home/parth/.cache/marduk-p01-btrfs`.

| Command | Result |
| --- | --- |
| `cargo test --locked --workspace` | 66 suites `test result: ok`, 0 failed |
| `cargo test --locked -p marduk-archive --test m2_archive` | 6 passed (`each_supported_container_streams_same_payload`, `sevenz_empty_file_is_admitted_and_streamed`, `deep_dot_rooted_path_is_linear_and_admitted`, `sevenz_decoder_memory_ceiling_refuses_before_payload`, `failed_entry_cannot_publish_replacement`, `admission_is_not_driven_by_the_file_suffix`) |
| `cargo test --locked -p marduk-workspace --test m2_install` | 8 passed (`mapping_preserves_internal_layout`, `wire_mapping_reports_the_reviewed_layout_and_refusals`, `each_supported_container_imports_the_same_payload`, `sevenz_empty_member_is_published`, `failed_entry_cannot_publish_replacement`, `replace_and_reinstall_are_bound_to_exact_member`, `reinstall_uses_the_import_that_wrote_the_mod`, `cut_after_document_publication_is_not_replayed`) |
| `cargo test --locked -p marduk-platform --test library_staging_witnesses` | 8 passed |
| `cargo test --locked -p marduk-cli --test workflow` | 11 passed |
| `cargo test --locked -p marduk-workspace --test physical_hardlink -- --ignored --test-threads=1` | 13 passed |
| `cargo test --locked -p marduk-workspace --test private_linux -- --ignored --test-threads=1` | 5 passed (real `bwrap`) |
| `cargo test --locked -p marduk-workspace --test native_deployment -- --ignored --test-threads=1` | 11 passed |
| `cargo test --locked -p marduk-workspace --test deployment_marker -- --ignored --test-threads=1` | 9 passed |
| `cargo test --locked -p marduk-workspace --test recovery_route -- --ignored --test-threads=1` | 2 passed |

### Windows (recorded)

`win10-ltsc` VM, native NTFS, SSH as `admin`; source synced with `git archive HEAD` after removing
`C:\marduk\crates` and the resource tree. The VM's 54 GiB system disk had no room for a fresh
debug+incremental workspace target, so the lane used `CARGO_INCREMENTAL=0` and
`CARGO_PROFILE_DEV_DEBUG=0`; neither changes test behavior or native APIs.

| Command | Result |
| --- | --- |
| `cargo test --workspace --locked --no-fail-fast` | `EXIT=0`, 66 suites, 0 failed |
| `cargo test -p marduk-archive --test m2_archive` (inside the workspace run) | 6 passed |
| `cargo test -p marduk-workspace --test m2_install` (inside the workspace run) | 8 passed |
| `cargo test -p marduk-workspace --test private_windows -- --ignored --test-threads=1` | 11 passed (USVFS runtime) |
| `cargo test -p marduk-workspace --test native_deployment -- --ignored --test-threads=1` | 5 passed (Copy proof lane) |

Logs: `/tmp/opencode/accept-i01-win.log`, `/tmp/opencode/accept-i01-pw.log`,
`/tmp/opencode/accept-i01-nd.log`; Linux: `/tmp/opencode/i01-final3-workspace.log`.

### Not run

Real Skyrim SE, Steam/Proton/UMU/Flatpak launch, a real installed mod import into a game tree, and
installed package acceptance remain `not run` in this I01 lane. The later installed Proton launch
(window rendered, main menu not reached) is recorded in
[`2026-11-26-real-launch.md`](2026-11-26-real-launch.md). No availability row moves from these
synthetic runs. Same-privilege races, power-cut behaviour and pid-reuse states remain outside the
guarantee.

Recorded residual: `tar` 0.4.46 decodes PAX/GNU long-name extension bodies before the admitted-entry
metadata cap. Those bytes are not bounded by `max_total_bytes`, `max_archive_bytes` or the XZ
dictionary ceiling; only process memory and the decompressor's own output bound a crafted body.
Replacing that decode needs a parser/design ruling.

## M2-H01 settings/plugin transfer

Run on Linux Btrfs under the named scratch `/home/parth/.cache/marduk-h01-settings` (`TMPDIR`) at
`5961b28`; the CLI, `m2_settings`, workspace and crate rows were re-recorded at `c079445`, and the
remaining rows below are the `5961b28` record. The Windows two-volume row below was re-executed at `bf0fa8a` and `3f0a00f` for the
Windows INI read and checked profile-write primitives, at `3732c07` for the game INI publication
stage assertions, and most recently at `431969b` with the distinct seeded-profile case from
`1af60b8` (that run is the row below). Those are primitives, not the composed capture/restore
route: the core preview/commit/restore + journal capture path passed at `de6b43c`/`061faaf`; the
Workspace/client route remains `not run` on Windows. The oracle is
`docs/superpowers/plans/m2/h01-settings.md`; this section records only executed rows.

| Command | Result |
| --- | --- |
| `TMPDIR=/home/parth/.cache/marduk-h01-settings cargo test --locked -p marduk-storage --test native_effects settings_same_volume_btrfs_roundtrip -- --ignored --test-threads=1` | `test result: ok. 1 passed; 0 failed` (25 filtered out). Real Btrfs copy-only settings deploy, save-back into the profile, restore of the original bytes, and retention of the exact edited plugin file. |
| Same command with `TMPDIR=/tmp` (tmpfs) | `1 passed; 0 failed`. Non-Btrfs Linux settings copy/restore on tmpfs; same bytes and retention assertions. |
| `TMPDIR=/home/parth/.cache/marduk-h01-settings cargo test --locked -p marduk-workspace --test m2_settings -- --test-threads=16` | `test result: ok. 35 passed; 0 failed` at `c079445`, five consecutive runs |
| `cargo test --locked -p marduk-cli --test workflow` | `test result: ok. 18 passed; 0 failed` at `c079445` |
| `TMPDIR=/home/parth/.cache/marduk-h01-settings cargo test --locked --workspace` | all suites `test result: ok`, exit 0 at `c079445` |
| `cargo test --locked -p marduk-core -p marduk-platform -p marduk-storage` | all suites `test result: ok` at `c079445` |
| `cargo fmt --all --check` | exit 0 at `c079445` |
| `git diff --check` | exit 0 at `c079445` |

### Windows two-volume settings (recorded)

Recorded 2026-11-26 on `win10-ltsc` (native NTFS); first at `4b5ba33`, then re-executed at
`0a5c88f` with the stronger stage-identity assertions, at `bf0fa8a` and `3f0a00f` with the
Windows INI read and checked profile-write primitives, at `3732c07` with the game INI
publication stage assertions, and at `431969b` with the distinct seeded-profile case (the row
below records that latest run). Settings and app data were
disposable `tempfile` trees in the user's temp area on `C:`; the game fixture was a disposable temp
tree on `D:`, a 2 GiB NTFS VHD labelled `MardukD`. No real Skyrim install, `plugins.txt` or settings
directory was read or written. Source synced with `git archive` of the tested tree. Settings deploy
and restore, the native INI read, and the checked profile-write primitives (replace-and-retain,
absence, and a refused write) were executed. Both settings publications are checked by identity and
stage location, not bytes alone: each publishes the prepared stage object itself, differs from the
object it replaced, and vacates its stage file; no `.marduk-settings-` slot is created under the
`D:` game temp root, game directory or `game/Data` (the slot directory may remain by design). The refused-capture case uses the
existing proof seam that refuses **before** any profile write; it does not demonstrate mid-write
atomicity, journal `failed` handling or a blocked-Restore path on Windows. The composed core
capture/restore engine and journal save-back (`capture_settings`, journal) were executed at
`de6b43c` on 2026-11-26 (see the [Unblocked Windows non-launch lane](#unblocked-windows-non-launch-lane-2026-11-26));
the Workspace/client composed route remains **not run** on Windows.

| Command | Result |
| --- | --- |
| `cargo test -p marduk-storage --test settings_windows -- --ignored --test-threads=1` | At `431969b`: `1 passed; 0 failed`; `EXIT=0` (`finished in 0.24s`). Log: `/tmp/opencode/m2-h01-settings-win-431969b.log` (local copy of `C:\marduk\settings-current.log`). Distinct `seeded-profile\n`: a seeded existing profile INI is unchanged by live INI publication; deploy/restore of `plugins.txt` plus the INI read and checked profile-write primitives (replace-and-retain, absence, refused write). Stage identity for both publications: each publishes the prepared stage object itself, differs from the replaced object, and vacates its stage. Proof seam caveat: the refused-capture case uses the proof seam that refuses before any profile write; it does not demonstrate mid-write atomicity, journal `failed` handling or a blocked-Restore path on Windows. The composed core capture/restore engine and journal save-back were executed at `de6b43c` on 2026-11-26 (see the Unblocked Windows non-launch lane); the Workspace/client composed route remains not run on Windows. Settings and app data on `C:`; game fixture on `D:`; stage and retain beside the settings root on `C:`. |

The run also corrected the witness fixture and exposed one native defect. `write_settings_stage`
fingerprinted the stage while its writer was still open; Win32 refuses that second open as a sharing
violation because the fingerprint opens with `FILE_SHARE_READ`. The writer is now dropped before the
artifact check. The fixture had used the `C:\` drive root, whose inherited `Authenticated Users`
modify ACE the copy source-DACL guard correctly refuses to launder into the private effect area;
settings now live in the user's private temp tree, as real profile settings do. Logs:
`/tmp/opencode/m2-h01-settings-win-bf0fa8a.log`, `/tmp/opencode/m2-h01-settings-win-3f0a00f.log`,
`/tmp/opencode/m2-h01-settings-win-3732c07.log` and `/tmp/opencode/m2-h01-settings-win-431969b.log`
(`1 passed`, `EXIT=0`).

### Corrections recorded 2026-11-26

These are oracle corrections and their ordinary-use reason; they are not runtime evidence rows.

- **Generation step 5:** a load-order-known plugin whose mod is disabled or removed must not survive
  from a live `plugins.txt` line. The profile is the authority, so a live line whose name is in
  `loadorder.txt` is dropped; otherwise disabling or removing a mod would silently leave the plugin
  enabled. Truly unrelated live entries are still preserved with their order, spelling and bit.
- **View leniency:** `plugin_view`/`plugin_edit` use a lenient effective order. Missing-master,
  late-master and cycle enforcement stays in generation (Preview/Deploy); otherwise a broken
  profile could not be viewed or repaired.
- **Settings parent binding:** a settings `BoundTarget` is compared by role, relative path and leaf;
  its recorded parent is not the leaf binding because `verify_settings` proves the directory identity
  separately. This keeps a v10 catalog written before the binding correction restorable. Data still
  requires exact parent equality.
- **Recorded settings roots:** Preview reports a missing settings route as `UnsupportedTarget`;
  Apply, Restore and Recover report `TargetUnavailable` for an already-recorded full plan.
- **Seal bytes:** the settings seal is computed once from the exact bytes that build the payload,
  so Apply cannot accept a seal for different bytes. The case-variant settings leaf refusal also
  counts an exact entry plus a variant as ambiguous (`InvalidPath`).

### Windows compile and runtime at `5961b28`

Recorded 2026-11-26 on `win10-ltsc` (native NTFS, no Skyrim install and no `D:` volume). Source
synced with `git archive HEAD`; `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0` as before.
This is Windows compile/runtime evidence for the shared code and tests; it is not settings
two-volume evidence.

| Command | Result |
| --- | --- |
| `cargo check --workspace --all-targets --locked` | `EXIT=0`; the Windows-only `native_deployment` and `settings_windows` targets compile. |
| `cargo test --workspace --locked --no-fail-fast` | `EXIT=0`; no suite failed. `client_modes` 3 passed; `settings_windows_two_volumes` ignored (no `D:`); `m2_settings` reports 0 tests because that workspace suite is Linux-only. |

Windows settings deploy/restore and the Windows INI read plus checked profile-write primitives were
executed later at `bf0fa8a`, with the profile replace-and-retain assertions strengthened at
`3f0a00f` and both settings publications' stage assertions at `3732c07`, re-run with the distinct
seeded-profile case at `431969b` (see the H01 row above). The composed core capture/restore engine and
journal were executed at `de6b43c` on 2026-11-26 (see the Unblocked Windows non-launch lane); the
Workspace/client composed route remains `not run` on Windows.
This compile/runtime lane is not evidence for that row.

### Windows compile and runtime at `af8e7e4`

Recorded 2026-11-26 on `win10-ltsc` (native NTFS, no Skyrim install and no `D:` volume). Source
synced with `git archive HEAD`; `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0` as before.
Log: `C:\marduk\final-suite.log` (local copy `/tmp/opencode/final-suite.log`).

| Command | Result |
| --- | --- |
| `cargo check --workspace --all-targets --locked` | `EXIT=0`; Windows-only `native_deployment` and `settings_windows` targets compile. |
| `cargo test --workspace --locked --no-fail-fast` | `EXIT=0`; no suite failed. `settings_windows_two_volumes` ignored (no `D:`); `m2_settings` reports 0 tests (Linux-only suite). |

## Unblocked Windows non-launch lane (2026-11-26)

Recorded at `de6b43c` on `win10-ltsc` (Windows 10 19045, native NTFS). The commit adds two ignored
Windows tests and changes no product code. Source was synced with `git archive HEAD` after removing
`C:\marduk\crates`; `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0` were set for space, as in
the earlier Windows lanes. No game was installed or launched, and no Steam account was used. The
settings fixture was a disposable `tempfile` tree on `C:` and the game fixture a disposable
`tempfile` tree on the reattached 2 GiB `D:` VHD (`MardukD`).

### G01 Windows Steam and settings resolution

The official client installer was downloaded from
`https://cdn.akamai.steamstatic.com/client/installer/SteamSetup.exe` (2,380,800 bytes) and run
silently:

```
SteamSetup.exe /S
INSTALL_EXIT=0
```

The first client launch completed its self-update (`Steam.exe` `FileVersion 10.41.26.25`,
`ProductVersion 01.00.00.02`) and wrote the registry value:

```
HKCU\Software\Valve\Steam\SteamPath    REG_SZ    c:/program files (x86)/steam
```

No login occurred, so the client created no `steamapps` library and no game is present. The new test
uses a synthetic `steamapps` tree for manifest discovery and creates two uniquely named disposable
leaf directories under the real known folders for the settings check:

```
cargo test -p marduk-platform --test steam_windows --locked -- --ignored --test-threads=1
test registry_client_root_and_known_folder_settings_resolve ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 filtered out; finished in 0.01s
```

Observed results:

- `client_roots()` returned `c:/program files (x86)/steam` and the root contains `steam.exe`.
- `scan_libraries` over the synthetic client root read `appmanifest_489830.acf`, reported one
  `SteamInstall` at `steamapps\common\Skyrim Special Edition`, and reported no issue. The synthetic
  `compatdata/489830/pfx` tree was present but never executed.
- `settings_paths` resolved the created `%LOCALAPPDATA%\Marduk G01 Synthetic Settings` and
  `<Documents>\My Games\Marduk G01 Synthetic Settings` leaves through `FOLDERID_LocalAppData` and
  `FOLDERID_Documents`; removing the plugin leaf made it return `None` instead of substituting.
  On Windows the settings roles come from the known folders, not from the Proton prefix.

Rows moved from `not run` to passed: the registry `SteamPath` read, `client_roots()` against an
installed Windows client, both `FOLDERID_LocalAppData` and `FOLDERID_Documents` resolution, and
`settings_paths()` against a verified synthetic tree. The test is `#[ignore]`d because it needs the
installed client; the full workspace run below therefore reports it ignored. Still `not run`: a real
Skyrim install in a Windows Steam library, a live Skyrim settings directory, and any Windows game or
settings write. Logs: `/tmp/opencode/g01-steam-win.log` (copy of `C:\marduk\g01-steam-win.log`).
Re-run at `061faaf` with the missing-INI case and guarded leaf cleanup: `1 passed; 0 failed`; log
`/tmp/opencode/steam-final-061faaf.log`.

### Windows composed settings capture/restore

A second new ignored test drives a full settings plan and generation through the existing core
preview/journal seam, then Restore through the same journal. It uses `NativeEffects` in the internal
`Copy` proof mode; settings and app data are on `C:`, the game fixture on `D:`.

```
cargo test -p marduk-storage --test settings_windows settings_windows_composed_capture_restore --locked -- --ignored --test-threads=1
test settings_windows_composed_capture_restore ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 filtered out; finished in 0.28s
```

The test builds a profile through `Catalog`, supplies the reviewed settings inputs (`PluginSettings`
+ two `GameIni`) directly to `preview_deployment_with_settings`, and commits the plan with
`commit_deployment`. It then edits one live INI, deletes the other, and cuts Restore before the third
public effect. Observed:

- Restore captured the edited live INI into the deployed profile and recorded the deleted INI as
  absence before the first live restore write; the first-effect case below witnesses that ordering
  directly.
- The cut left the plugin restore and one INI restore effect done; the profile already held the
  edited bytes and absence.
- A fresh journal and port completed `recover_pending` without recapturing the restored live INI:
  the profile still held the game-edited bytes, the deleted INI stayed absent in the profile, and
  both live originals were restored.

At `061faaf` a second case, `settings_windows_composed_captures_before_first_effect`, cuts Restore
before its first public effect on a fresh fixture. Both touched live INIs were already in the
deployed profile (the game-edited bytes and absence) while no live file had been rewritten;
`recover_pending` then completed and restored both live originals. The full settings target ran
`3 passed; 0 failed` (`0.61s`); log `/tmp/opencode/settings-final-061faaf.log`.

This is the composed engine and journal route, not the Workspace/client route: `ModeMatrix` gives
Windows no physical deploy mode, so `deploy_preview` cannot construct this generation there. The
Workspace/client composed route therefore remains `not run` on Windows, as do a real game tree and
real settings. The row moved for the composed core preview/commit/restore and capture ordering only;
this is not an M2 acceptance claim and authorises no client availability or game write. Logs:
`/tmp/opencode/settings-composed-win.log` (copy of `C:\marduk\settings-composed-win.log`) and
`/tmp/opencode/settings-final-061faaf.log`.

### Full Windows workspace

```
cargo test --workspace --locked
EXIT=0
```

All 73 suite result lines reported `test result: ok`; no suite failed. The two new tests appear as
ignored in this run (they were run explicitly above), as do the existing `D:`-dependent
`settings_windows_two_volumes` and Windows deployment witnesses. Log:
`/tmp/opencode/m2-unblocked-windows.log` (copy of `C:\marduk\m2-unblocked-windows.log`).

### Local verification

Run on the Linux host at the same commit:

| Command | Result |
| --- | --- |
| `cargo test --locked --workspace` | `EXIT=0`; every suite `test result: ok`, 0 failed. The Windows-only tests are not compiled here. Log: `/tmp/opencode/m2-unblocked-local.log`. |
| `cargo fmt --all --check` | exit 0 |
| `git diff --check` | exit 0 |

No availability row moves from the local Linux run, and no M2 acceptance follows from this lane.
