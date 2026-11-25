# M2 real installed Skyrim SE Proton launch: four attempts, no main menu

Four real installed-game attempts were made on 2026-11-26 on host
`cachyos-x8664`, Linux `7.3.6-1-cachyos`, user `parth` (uid 1000, no root).
None reached a visible main menu, and no A01 visual acceptance is claimed.

- **`80516b1`:** `setup --game-dir` registered no Steam library metadata, so the
  settings-role check refused before a launch ID.
- **`af674d2`:** registration succeeded with `--steam-library`; managed `play`
  issued launch `2`, but no `SkyrimSE.exe` window appeared. Reproducing the
  route's spawn with stderr captured showed it passed Steam library roots where
  Proton needs `steamapps` directories, failing with `unable to use parent for
  game drive`. Cleanup was blocked with `exit_unobserved`.
- **`5a6ad96`:** `library_paths` now carry `steamapps`, and `play --wait` holds
  the child, observes exit and completes cleanup. The game still never opened:
  `SkyrimSE.exe` crashed with an access violation during display/D3D
  initialization, with repeated `lock_display_devices Failed to read display
  config` and `Xalia ... No displays available`.
- **`431969b` + headless gamescope:** Xwayland `:2` produced a real 1280×720
  `SkyrimSE.exe` window. It rendered the Skyrim logo with a persistent Steam
  “Thanks for buying” overlay, but no main-menu options appeared. `play --wait`
  observed exit and completed cleanup.

## First attempt at 80516b1: CLI registration blocked

Attempted at `80516b1`. No `SkyrimSE.exe` was started, no window was observed,
no launch ID was issued, and no A01 visual acceptance is claimed.

### Result

`setup --game-dir` registered the real installation with
`installations.steamapps = NULL`. Both `play` and `launch preview` then refused
at the settings-role check with `UnsupportedTarget` / `Configuration` before
preparing a view or spawning:

```
linux_private_view: verified settings roles are unavailable for this
registration; a full private launch is unsupported
```

The real settings directories exist. The operative cause is the CLI
registration path, not a missing game run: the CLI has no way to consume the
Steam library metadata that `scan` mints for the desktop setup route.

### Configuration

| Item | Value |
| --- | --- |
| Commit | `80516b1` |
| Installation | `~/.local/share/Steam/steamapps/common/Skyrim Special Edition` |
| Volume | Btrfs `/dev/nvme0n1p2[/@home]` |
| Steam | App `489830`; client running before and after |
| Proton tool observed in `compatdata/489830/config_info` | `proton-cachyos-slr` (`CachyOS-11.0-100`); the route was not re-resolved because the refusal precedes route discovery |
| Marduk client | CLI `target/debug/marduk` built at `80516b1` |
| Scratch catalog | `XDG_DATA_HOME=/tmp/opencode/marduk-m2-launch` |
| Real Marduk catalog | not used |
| Settings snapshot | `/tmp/opencode/m2-launch-backup-20261126T023358/` |

### Commands and exact results

All commands ran with `XDG_DATA_HOME=/tmp/opencode/marduk-m2-launch`.

```
$ marduk --json setup --game-dir "<Skyrim Special Edition>"
{"ok":true,"result":{...,"installation":{"id":"1",...},
 "profile":{"id":"1","revision":"215026d885e8ae29bfe1b5539fa2cc0843e4caead11a218dd7fc8134f7b25ec3"},...}}
# deployment/restore unavailable: UnsupportedTarget/Configuration (existing
# M1 Btrfs volume constraint, unchanged by this attempt)

$ marduk --json status
# installation id 1, profile id 1, revision
# 215026d885e8ae29bfe1b5539fa2cc0843e4caead11a218dd7fc8134f7b25ec3

$ marduk --json installations
{"ok":true,"result":[{"gameKey":"skyrim_se","id":"1",
 "label":"Skyrim Special Edition","selected":true,
 "settings":{"available":false,"blocker":{"code":"TargetUnavailable",
  "message":"settings paths are unavailable; run Skyrim once from Steam and retry registration"}},
 "target":{"available":true}}]}

$ marduk --json play --installation-id 1 \
    --at-revision 215026d885e8ae29bfe1b5539fa2cc0843e4caead11a218dd7fc8134f7b25ec3
exit 1
{"ok":false,"error":{"code":"UnsupportedTarget",
 "detail":{"reason":"Configuration"},
 "message":"linux_private_view: verified settings roles are unavailable for this registration; a full private launch is unsupported"}}
```

Read-only catalog check after the refusal:

```
$ sqlite3 /tmp/opencode/marduk-m2-launch/com.marduk.desktop/m2/catalog.sqlite3 \
    'select id, game_key, length(steamapps) from installations;
     select count(*) from private_views;'
1|skyrim_se|
0
```

`steamapps` is the BLOB added by G01 for the verified Steam library; its NULL
length is the missing metadata. `private_views` is empty, so no launch record,
view root or reservation was created.

### Why the CLI cannot supply the missing metadata

- CLI `setup --game-dir` decodes to `Selection::CliPath` and passes
  `steamapps = None` to registration
  (`crates/workspace/src/lib.rs`, `Workspace::setup`).
- `Selection::Desktop` carries the `steamapps` path and is populated by
  `scan_installations`; the handle is process-local and is consumed by the
  desktop `setup` command.
- The CLI has `scan`, `installations`, `select-installation`, `profiles`,
  `select-profile` and `play`, but no `setup --selection-id` (or equivalent) to
  pass a scan candidate to setup.
- `launch_preview` resolves settings only from `selected.steamapps`
  (`crates/workspace/src/launch.rs`, `launch_settings`). With no `steamapps` it
  returns `UnsupportedTarget` / `Configuration`; it does not discover a prefix
  from the game root or fall back to an unverified route.

The existing settings directories were present before the attempt:

```
.../compatdata/489830/pfx/drive_c/users/steamuser/Documents/My Games/Skyrim Special Edition
.../compatdata/489830/pfx/drive_c/users/steamuser/AppData/Local/Skyrim Special Edition
```

There was no `plugins.txt` or `loadorder.txt` anywhere under the prefix before
or after the attempt.

### Settings and install comparison

Snapshot taken before any Marduk command; SHA-256 values matched after the
attempt, so no restore was needed:

| File | SHA-256 (before and after) |
| --- | --- |
| `Documents/My Games/Skyrim Special Edition/Skyrim.ini` | `61c151bc60d5d737dad3d65a99a48d9bb8b50812b6b9f1f993323f0337813fa8` |
| `Documents/My Games/Skyrim Special Edition/SkyrimPrefs.ini` | `29789cbc7a4a2519b081625fbb3a1ad44f9c82465a8f374dcab882d025134465` |
| `Documents/My Games/Skyrim Special Edition/Saves/steam_autocloud.vdf` | `7e9688f1b3c839a3409aa3805820d8b83e78eec96d3abc7a8336c8a77550ac89` |
| `AppData/Local/Skyrim Special Edition` | directory present, empty |

`settings.tar.gz` in the snapshot directory holds those paths. The game root
outside the catalog was unchanged: `Data` still has 34 files, no file under the
game root has an mtime after the attempt began, no Marduk/deploy marker exists
there, and `SkyrimSE.exe` remains
`846efccf0c1374d71f892907f46549560f2fcb0a75cb87a3eed438baa0f1402f`.
Steam was not stopped or signalled.

### Observation, exit and cleanup

| Check | Result |
| --- | --- |
| Launch ID | none issued |
| `SkyrimSE.exe` / launcher process | none |
| Game window / main menu | none |
| `pgrep -af SkyrimSE` | no match |
| View root / reservation | none (`private_views = 0`) |
| `launch status` / `launch cleanup` | not applicable; no launch record |
| Real settings | byte-identical to snapshot; no restore needed |
| Real game install | unchanged |

### Not run

- Managed private-view preparation and the Steam/Proton route spawn.
- `SkyrimSE.exe` process, visible window, main-menu reachability, gameplay.
- Steamworks overlay, save creation, in-game input.
- Launch exit observation, capture and cleanup.
- A01 visual acceptance and any claim that managed Play works on this host.

### Residual

The approved CLI launch row cannot execute at `80516b1` without a supported way
to register the real installation with its verified Steam library metadata.
The smallest product-shaped routes are a CLI `setup --selection-id` (consume a
scan candidate) or attaching verified Steam metadata when `--game-dir` matches a
scanned library. Neither was implemented in this attempt. Until then, only the
desktop scan/setup route can produce a launchable registration, and the real
`SkyrimSE.exe` row remains open.

## Second attempt at af674d2: registration fixed, managed launch failed

Attempted at `af674d2` (`cli: accept an explicit Steam library at setup`) on the
same host and install. This attempt reached a spawn and issued launch `2`, but
the game did not open. No playback is claimed.

### Configuration

| Item | Value |
| --- | --- |
| Commit | `af674d2` |
| Installation | `~/.local/share/Steam/steamapps/common/Skyrim Special Edition` |
| Steam library argument | `~/.local/share/Steam/steamapps` |
| Volume | Btrfs `/dev/nvme0n1p2[/@home]` |
| Steam | App `489830`; client running before and after |
| Proton route | `linux_private_view`, `proton-cachyos-slr`, `SteamLinuxRuntime_4` |
| Scratch catalog | `XDG_DATA_HOME=/tmp/opencode/marduk-m2-launch2` |
| Settings snapshot | `/tmp/opencode/m2-launch2-backup-20261126T025337/` |

The scratch path is tmpfs, and the private view is a 15 GB copy of the game
root; `/tmp` had about 11 GB free. For this run the exact `XDG_DATA_HOME` path
was a bind target over a Btrfs-backed scratch store, so the client still saw
`/tmp/opencode/marduk-m2-launch2`. The diagnostic reproduction below ran without
that outer bind. The store and view were removed after the run; no real Marduk
catalog or game file was used as the view.

### Registration and launch commands

```
$ marduk --json setup --game-dir "<Skyrim Special Edition>" \
    --steam-library /home/parth/.local/share/Steam/steamapps
{"ok":true,"result":{...,"installation":{"id":"1",...},
 "profile":{"id":"1","revision":"215026d885e8ae29bfe1b5539fa2cc0843e4caead11a218dd7fc8134f7b25ec3"},...}}

$ marduk --json installations
{"ok":true,"result":[{"gameKey":"skyrim_se","id":"1",
 "label":"Skyrim Special Edition","selected":true,
 "settings":{"available":true},"target":{"available":true}}]}

$ marduk --json launch preview --installation-id 1 --at-revision <rev>
# launchId 1, executable .../SkyrimSE.exe, two settings roles
$ marduk --json launch discard 1
{"ok":true,"result":{"discarded":true,"launchId":"1"}}

$ marduk --json play --installation-id 1 --at-revision <rev>
{"ok":true,"result":{"cleanup":{"state":"pending"},
 "launch":{"pid":353806,"startedAt":"1795642080","state":"running"},
 "launchId":"2","outputDirectory":".../profiles/1/output"}}
```

The recorded route (decoded from `private_views.steam_route`) named app `489830`,
tool `proton-cachyos-slr`, client root `/home/parth/.local/share/Steam`,
`steamapps` `/home/parth/.local/share/Steam/steamapps`, runtime
`.../SteamLinuxRuntime_4`, and **`library_paths =
['/home/parth/.local/share/Steam']`**.

### Process and window observation

At one second after `play`, the recorded process tree was the Proton runtime
(`353806 srt-bwrap`, `353870 pv-adverb`, `353893 srt-bwrap`, `353894 python3
proton`); no `SkyrimSE.exe` was present. A two-second poll from 02:58:28 to
02:59:30 never saw `SkyrimSE.exe`, and `_NET_CLIENT_LIST` stayed at the existing
Spotify window `0x2e00004` throughout. Steam recorded the launch as a process
launched outside Steam (`PID 353919`, container PID `353870`) at 02:58:03, then
removed it at 02:58:05; no game window was created. No game-window screenshot
was taken because there was no game window to target.

The launch record then reported `launch.state = exited` and
`cleanup.state = blocked` with reason `exit_unobserved`.

### Captured Proton failure

The product spawn sends stdout/stderr to null. Reproducing the recorded route
and command with stderr captured (diagnostic only, not a product playback) gave:

```
Proton: Error: unable to use parent for game drive, path /home/parth/.local/share/Steam
```

Proton's `get_validated_steamapps_parent` requires the path's basename to be
`steamapps`; the runtime's `launch-options.py` also searches each entry under
`<path>/common`. The route stores Steam library **roots**, so the product passes
`STEAM_COMPAT_LIBRARY_PATHS=/home/parth/.local/share/Steam` instead of
`/home/parth/.local/share/Steam/steamapps`.

A second diagnostic used the same view and command with
`STEAM_COMPAT_LIBRARY_PATHS=.../steamapps`. The game-drive error disappeared and
`SkyrimSE.exe` appeared briefly (PID `356393`), but still no window was created;
the captured log also contained:

```
Unhandled exception in Xalia:
System.ApplicationException: No displays available
```

That run exited too. So the managed route has at least the library-path defect
and a remaining display/no-window failure; the product attempt stopped at the
first one.

### Cleanup

```
$ marduk --json launch status 2
{"ok":true,"result":{"cleanup":{"reason":"exit_unobserved","state":"blocked"},
 "launch":{"pid":353806,"startedAt":"1795642080","state":"exited"},
 "launchId":"2",...}}

$ marduk --json launch cleanup 2
# same blocked result; the view was not removed
```

No `SkyrimSE.exe`, launcher, Proton or Marduk process remained. The prepared view
was still 15 GB under the scratch store. Because the CLI exits before the child
and later `waitpid` gets `ECHILD`, it cannot record the exit it did not observe;
`launch_cleanup` therefore stays blocked. The disposable scratch store was
removed with `rm -rf` after the catalog and logs were copied to
`/tmp/opencode/m2-launch2-session/`. That is test hygiene, not a successful
product cleanup.

### Settings and install comparison

The fresh settings snapshot matched the first-attempt snapshot:
`Skyrim.ini` `61c151...13fa8`, `SkyrimPrefs.ini` `29789c...4465`,
`steam_autocloud.vdf` `7e9688...ac89`. After the attempt they were byte-identical
again; no `plugins.txt` or `loadorder.txt` existed before or after. The real game
root still had 34 `Data` files, no new file with an mtime after the attempt, and
`SkyrimSE.exe` still hashed
`846efccf0c1374d71f892907f46549560f2fcb0a75cb87a3eed438baa0f1402f`. Proton's
normal prefix initialization did update files under
`compatdata/489830/pfx` (runtime DLLs and registry); no game settings or plugin
file was written.

### Residual

- No process reached a visible window or the main menu; gameplay, Steamworks
  overlay, save creation, capture and A01 visual acceptance remain not run.
- Fix `ProtonRoute.library_paths` / `STEAM_COMPAT_LIBRARY_PATHS` to carry the
  `steamapps` directories, then investigate the remaining no-window/no-display
  failure (possibly the nested `srt-bwrap` or the Steam launch wrapper).
- CLI `play` cleanup needs exit evidence it cannot obtain after the CLI exits;
  the launch record is left `blocked` and the view preserved.
- The real `SkyrimSE.exe` managed-launch row remains open.

## Third attempt at 5a6ad96: route and cleanup fixed, game crashes

Attempted at `5a6ad96` (`cli: add play --wait to observe exit and clean up`,
on top of `363d760` for `steamapps` library paths) on the same host and install.
The managed route reached `SkyrimSE.exe`, but the game crashed before creating a
window. No playback is claimed.

### Configuration

| Item | Value |
| --- | --- |
| Commit | `5a6ad96` |
| Installation | `~/.local/share/Steam/steamapps/common/Skyrim Special Edition` |
| Steam library argument | `~/.local/share/Steam/steamapps` |
| Volume | Btrfs `/dev/nvme0n1p2[/@home]` |
| Steam | App `489830`; client running before and after |
| Proton route | `linux_private_view`, `proton-cachyos-slr`, `SteamLinuxRuntime_4` |
| Scratch catalog | `XDG_DATA_HOME=/tmp/opencode/marduk-m2-launch3` |
| Settings snapshot | `/tmp/opencode/m2-launch3-backup-20261126T031923/` |

As in the second attempt, the exact scratch `XDG_DATA_HOME` path was a bind
target over a Btrfs-backed scratch store because `/tmp` cannot hold the 15 GB
view. The product saw the exact path. The diagnostic reproduction below ran
without that outer bind. The product view was removed by `play --wait` cleanup;
the separate diagnostic copy was removed after recording.

### Registration, route and launch

```
$ marduk --json setup --game-dir "<Skyrim Special Edition>" \
    --steam-library /home/parth/.local/share/Steam/steamapps
# installation 1, profile 1,
# revision 215026d885e8ae29bfe1b5539fa2cc0843e4caead11a218dd7fc8134f7b25ec3

$ marduk --json installations
{"ok":true,"result":[{"gameKey":"skyrim_se","id":"1",
 "label":"Skyrim Special Edition","selected":true,
 "settings":{"available":true},"target":{"available":true}}]}

$ marduk --json launch preview --installation-id 1 --at-revision <rev>
# launchId 1; discarded
$ marduk --json launch discard 1
{"ok":true,"result":{"discarded":true,"launchId":"1"}}

$ marduk --json play --installation-id 1 --at-revision <rev> --wait
{"ok":true,"result":{"cleanup":{"state":"complete"},
 "launch":{"pid":385197,"startedAt":"1795643591","state":"exited"},
 "launchId":"2","outputDirectory":".../profiles/1/output"}}
```

The decoded route now records
`library_paths ['/home/parth/.local/share/Steam/steamapps']`, and the product
passed the corresponding `steamapps` directory to Proton. The diagnostic
reproduction using this recorded route did not show the previous
`unable to use parent for game drive` error.

### Process and window observation

At 5-second intervals during and after preparation, no `SkyrimSE.exe` was
observed by `pgrep -x SkyrimSE.exe`, and `_NET_CLIENT_LIST` stayed at the
existing Spotify window `0x2e00004`. Steam recorded the launch as launched
outside Steam (`PID 385302`, container PID `385268`) at 03:23:15, added PID
`385445`, then removed both at 03:23:16. No game window existed, so no
game-window screenshot was taken; the main menu was never reached.

`play --wait` reported `launch.state = exited` and `cleanup.state = complete`;
the view was removed and no process remained.

### Captured crash

Because the product nulls the child's stdout/stderr, the current route was
reproduced against a disposable reflink view with the same Proton environment
and command, with `PROTON_LOG=1`. `SkyrimSE.exe` appeared and then crashed. The
captured Wine log contains:

```
EXCEPTION_ACCESS_VIOLATION addr=00000001410120F3
virtual_unwind backtrace: 00000001410120F3: L"SkyrimSE.exe" + 00000000010120F3
err:system:lock_display_devices Failed to read display config.
EXCEPTION handling: System.ApplicationException: No displays available
SteamAPI_Init(): Loaded 'C:\Program Files (x86)\Steam\steamclient64.dll' OK.
```

The inner container does see `DISPLAY=:0`, `WAYLAND_DISPLAY=wayland-1`,
`XDG_RUNTIME_DIR=/run/user/1000`, `XAUTHORITY`, and `/tmp/.X11-unix/X0`; the
remaining failure is after Wine display/D3D initialization, not the removed
Steam-drive error. The diagnostic log is
`/tmp/opencode/m2-launch3-session/steam-489830-cachyos-11.0-20261015-slr.log`;
the condensed lines are in
`/tmp/opencode/m2-launch3-session/crash-evidence.txt`.

### Cleanup and settings

`play --wait` completed cleanup and removed the product view; the catalog copy
shows `cleanup_state = complete`. The diagnostic view and scratch store were
removed after recording. No `SkyrimSE.exe`, launcher, Proton or Marduk process
remained. The real settings matched the snapshot exactly
(`Skyrim.ini 61c151…`, `SkyrimPrefs.ini 29789c…`,
`steam_autocloud.vdf 7e9688…`); no `plugins.txt`/`loadorder.txt` existed. The
real game root still has 34 `Data` files, no new files, and
`SkyrimSE.exe` still hashes
`846efccf0c1374d71f892907f46549560f2fcb0a75cb87a3eed438baa0f1402f`.

### Residual

- No visible window or main menu; gameplay, Steamworks overlay, save creation,
  capture and A01 visual acceptance remain not run.
- The next blocker is the `SkyrimSE.exe` access violation during display/D3D
  initialization under the nested Proton route, with `lock_display_devices`
  and Xalia display errors. The Steam launch wrapper or nested `srt-bwrap`
  display integration is the remaining route question.
- `play --wait` cleanup works for this route and observed exit; the earlier
  `exit_unobserved` cleanup defect is fixed for this client path.
- The real `SkyrimSE.exe` managed-launch row remains open; no playback claim.

## Fourth attempt at 431969b: headless gamescope renders a window, no menu

Attempted at `431969b` (then HEAD; it contains the `5a6ad96` `--wait` route
and later documentation/steam changes) on the same host and install. A real
1280×720 `SkyrimSE.exe` window was created and rendered, but the visible frame
never advanced past the Skyrim logo and a persistent Steam “Thanks for buying”
overlay. The main menu was not visibly reached. No M2 acceptance is claimed.

### Configuration

| Item | Value |
| --- | --- |
| Commit | `431969b` |
| Display | `gamescope --backend headless`, Xwayland `:2`, 1280×720 at 60 Hz |
| Installation | `~/.local/share/Steam/steamapps/common/Skyrim Special Edition` |
| Steam library argument | `~/.local/share/Steam/steamapps` |
| Proton route | `linux_private_view`, `proton-cachyos-slr`, `SteamLinuxRuntime_4` |
| Scratch catalog | `XDG_DATA_HOME=/tmp/opencode/marduk-m2-launch4` |
| Settings snapshot | `/tmp/opencode/m2-launch4-backup-20261126T032929/` |

The exact scratch `XDG_DATA_HOME` path was a bind target over a Btrfs-backed
scratch store because `/tmp` cannot hold the 15 GB view. Gamescope ran
**outside** that bind; the bind and Marduk ran inside its Xwayland child. An
initial attempt with gamescope itself inside the bind failed before Marduk with
`/tmp/.X11-unix not owned by root or us`; inverting the nesting fixed it.

### Command

```
$ gamescope --backend headless -W 1280 -H 720 -w 1280 -h 720 -r 60 -- \
    bwrap --dev-bind / / --bind <btrfs-store> /tmp/opencode/marduk-m2-launch4 -- \
    env XDG_DATA_HOME=/tmp/opencode/marduk-m2-launch4 \
    ./target/debug/marduk --json play --installation-id 1 \
    --at-revision 215026d885e8ae29bfe1b5539fa2cc0843e4caead11a218dd7fc8134f7b25ec3 --wait
```

Setup reported installation `1`, profile `1`, `settings.available: true`; the
recorded route again had
`library_paths ['/home/parth/.local/share/Steam/steamapps']`.

### Process, window and frame evidence

Gamescope created Xwayland `:2`. The game window was `0x1e00003`:

```
WM_NAME = "Skyrim Special Edition"
WM_CLASS = "steam_app_489830", "steam_app_489830"
_NET_WM_PID = 390184
```

The screenshot of that window is 1280×720 ([`2026-11-26-skyrim-window.png`](2026-11-26-skyrim-window.png);
raw capture `/tmp/opencode/m2-launch4-session/menu-win-033823.png`):

![Skyrim window with the persistent Steam overlay at 1280×720](2026-11-26-skyrim-window.png)

It shows the Skyrim logo on the right and a persistent Steam “Thanks for
buying Skyr…” panel at the bottom right. The left side, where the main-menu
options normally render, is black; later captures and a contrast-boosted crop
were unchanged. The game process stayed alive for about 7:47 with the main
thread busy (about 125% CPU); Escape, Shift+Tab and a click on the panel did not
clear the overlay. Process-only was not treated as playback: the main menu was
not visibly rendered.

### Cleanup and settings

`SIGTERM` was sent only to `SkyrimSE.exe` (PID `390184`). `play --wait` printed:

```
{"ok":true,"result":{"cleanup":{"state":"complete"},
 "launch":{"pid":389987,"startedAt":"1795644214","state":"exited"},
 "launchId":"2","outputDirectory":".../profiles/1/output"}}
```

Gamescope exited after its child; no game, Proton, Marduk or gamescope process
remained and the product view was removed. The real settings remained identical
to the snapshot (`Skyrim.ini 61c151…`, `SkyrimPrefs.ini 29789c…`,
`steam_autocloud.vdf 7e9688…`); no `plugins.txt`/`loadorder.txt` existed. The
real game root still has 34 `Data` files and `SkyrimSE.exe` still hashes
`846efccf0c1374d71f892907f46549560f2fcb0a75cb87a3eed438baa0f1402f`.

### Residual

- The game window rendered under headless gamescope, but the main menu did not.
  The persistent Steam “Thanks for buying” overlay, or a game/overlay wait
  before the menu, is the remaining blocker.
- No gameplay, Steamworks overlay acceptance, save creation, capture or A01
  visual acceptance was attempted.
- The real `SkyrimSE.exe` managed-launch row remains open.
