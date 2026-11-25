# M2-V01 correction: Steam/Proton managed game route

**Status:** ready for implementation. Source-checked design (legacy `08fe1a481`, current
Proton/SLR docs, real installed CachyOS row).

**Route:** bind the private view inside the Steam Linux Runtime container, not outside it.
Spawn argv: `<runtime>/_v2-entry-point --verb=waitforexitandrun -- <runtime>/pressure-vessel/libexec/steam-runtime-tools-0/srt-bwrap --die-with-parent --dev-bind / / --bind <view>/root <gameRoot> [--bind <view>/settings/<role> <real dir>] --chdir <gameRoot> -- <tool>/proton waitforexitandrun <gameRoot>/SkyrimSE.exe`.
Set `STEAM_COMPAT_CLIENT_INSTALL_PATH`, `STEAM_COMPAT_DATA_PATH=<steamapps>/compatdata/<appid>`,
`STEAM_COMPAT_INSTALL_PATH`, `STEAM_COMPAT_LIBRARY_PATHS`, `STEAM_COMPAT_TOOL_PATHS`,
`STEAM_COMPAT_MOUNTS=<gameRoot>:<viewRoot>`, `STEAM_COMPAT_APP_ID`, `SteamAppId`, `SteamGameId`,
`SteamOverlayGameId`, fixed `PATH`, existing `HOME`; no shell; no prefix bind; no plain fallback.

**Discovery:** prefix exists; owning Steam client root; `config.vdf` per-app mapping then `0`;
tool dir from `compatdata/<appid>/config_info` as written and with `/run/host` stripped, walking
ancestors for executable `proton` + `toolmanifest.vdf`, declared name checked; fallback only when
`config_info` is absent: mapped name under client/library `compatibilitytools.d` and
`STEAM_EXTRA_COMPAT_TOOLS_PATHS`; runtime from `require_tool_appid` manifest, require
`_v2-entry-point` + `srt-bwrap`; Steam client running by live pid/comm + pipe. Any missing check is
`UnsupportedTarget`, no alternate tool.

**Scope ruling:** custom `compatibilitytools.d` tools (the verified row) are supported. Valve-shipped
aliases without a resolvable declaration are refused; alias resolution is deferred to D-16.

**Seams:** `games::GameTarget` on the definition; extend the existing VDF reader in
`platform::steam`; `ProtonRoute` encode/decode; `linux_view::proton_command`; launch
`LaunchRoute::{Native,Proton}` with preview resolve/apply re-verify; storage nullable
`steam_route` column migration; no core change; no tool registry.

**Frozen tests:** container-path tool discovery; no arbitrary fallback; per-app over global mapping;
evidence-based client presence; exact argv/env and bind pairs; no plain spawn at every refusal;
apply rechecks recorded route; restart round-trip; recorded route wins over changed mapping; existing
group/no-replay tests on the Proton fake entry; ignored real-route visibility evidence.
Real Skyrim launch remains `not run` until an approved installed run.
