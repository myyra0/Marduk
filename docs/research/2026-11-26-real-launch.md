# M2 real installed Skyrim SE Proton launch: blocked at CLI registration

Attempted 2026-11-26 at `80516b1` on host `cachyos-x8664`, Linux `7.3.6-1-cachyos`,
user `parth` (uid 1000, no root). This is a real installed-game attempt, not a
playback row. No `SkyrimSE.exe` was started, no window was observed, no launch
ID was issued, and no A01 visual acceptance is claimed.

## Result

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

## Configuration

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

## Commands and exact results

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

## Why the CLI cannot supply the missing metadata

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

## Settings and install comparison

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

## Observation, exit and cleanup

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

## Not run

- Managed private-view preparation and the Steam/Proton route spawn.
- `SkyrimSE.exe` process, visible window, main-menu reachability, gameplay.
- Steamworks overlay, save creation, in-game input.
- Launch exit observation, capture and cleanup.
- A01 visual acceptance and any claim that managed Play works on this host.

## Residual

The approved CLI launch row cannot execute at `80516b1` without a supported way
to register the real installation with its verified Steam library metadata.
The smallest product-shaped routes are a CLI `setup --selection-id` (consume a
scan candidate) or attaching verified Steam metadata when `--game-dir` matches a
scanned library. Neither was implemented in this attempt. Until then, only the
desktop scan/setup route can produce a launchable registration, and the real
`SkyrimSE.exe` row remains open.
