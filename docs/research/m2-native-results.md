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
Steam client. Those rows stay open and require a Windows host or VM with Steam installed. No
Windows result above authorizes a game write; D01/L01 still own that proof.
