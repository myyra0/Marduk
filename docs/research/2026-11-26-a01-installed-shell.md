# Installed desktop shell under headless gamescope

On 2026-11-26 the desktop shell at `ba0c31e` rendered the registered real
Skyrim Special Edition installation in a headless gamescope session. This is
shell-rendering evidence only: no A01 visual acceptance, interaction acceptance
or M2 acceptance is claimed.

## Build

```
npm --prefix app run build
cargo build --locked --manifest-path app/src-tauri/Cargo.toml --features tauri/custom-protocol
```

Both commands completed; the rebuilt `app/src-tauri/target/debug/marduk-desktop`
(03:57) embeds the frontend built at 03:57. The binary was not reused from an
older frontend.

## Registration and session

- Scratch catalog: `XDG_DATA_HOME=/tmp/opencode/marduk-a01-shell`; the real
  catalog was not used.
- Registration: `marduk setup --game-dir "/home/parth/.local/share/Steam/steamapps/common/Skyrim Special Edition" --steam-library /home/parth/.local/share/Steam/steamapps`
  returned `installation.label = "Skyrim Special Edition"`, profile `1`,
  revision `215026d8…`, and reported `linux_private_view` / `linux_hardlink`
  modes.
- Shell command:
  `gamescope --backend headless -W 1280 -H 800 -w 1280 -h 800 -r 60 -- env XDG_DATA_HOME=/tmp/opencode/marduk-a01-shell ./app/src-tauri/target/debug/marduk-desktop`
- Xwayland display `:2`; window `0x400003`
  (`WM_CLASS = "marduk-desktop", "Marduk-desktop"`, `_NET_WM_NAME = "Marduk"`,
  `_NET_WM_PID = 396449`). Capture used
  `DISPLAY=:2 import -window 0x400003`, never the host display.

## Screenshots

- `/tmp/opencode/marduk-a01-shell/shots/shell.png` — initial shell, 1280×800.
- [`2026-11-26-a01-plugins.png`](2026-11-26-a01-plugins.png) — after clicking the
  Plugins tab, 1280×800 (raw capture `/tmp/opencode/marduk-a01-shell/shots/plugins.png`).

![Plugins panel showing 80 plugins from the real installation](2026-11-26-a01-plugins.png)

The initial capture shows the `Skyrim Special Edition` installation label, the
`Default` profile with `Not deployed`, the Mods/main pane with its empty-state
copy, and the right detail pane with Plugins, Conflicts, Data, Archives, Saves
and Tools tabs. No error screen appeared.

The Plugins capture shows the `Plugins` panel with `80 shown` and the enabled
`Skyrim.esm`, `Update.esm`, `Dawnguard.esm`, `HearthFires.esm`,
`Dragonborn.esm` and creation-club plugin rows from the real installation.

The right edge of both captures clips the trailing part of the toolbar and tab
row (`Downlo…`); the window was 1280 px wide inside the 1280×800 gamescope
output. This was not investigated further.

## Cleanup

`SIGTERM` to the Tauri process (`396449`) exited it and gamescope
(`396421`) shut down its primary child; no `marduk-desktop` or `gamescope`
process remained. The game was never launched. Catalog writes stayed under
`/tmp/opencode/marduk-a01-shell` (`com.marduk.desktop/m2/…`). The real settings
files remained `Skyrim.ini 61c151bc…` and `SkyrimPrefs.ini 29789cbc…`, matching
the earlier snapshot, and `git status` was clean.

## Remaining

- No visual-reference comparison, interaction acceptance beyond the Plugins tab,
  or A01/M2 acceptance was attempted.
- Windows native rendering of this shell is unverified by this run.
- The clipped right edge at 1280×800 needs a separate check.
