# M2 limitations and unproven claims

**M2 was accepted by the owner on 2026-11-26 with these limitations.** A row here is an accepted
limitation, not a claim of support. Close a row only with the named run recorded in
`docs/research/`.

| Item | Kind | Impact | Closure |
|---|---|---|---|
| Windows composed settings client route | not run | the core preview/commit/restore + journal capture engine passed on Windows; the Workspace/client route cannot build a physical generation there | client-route evidence |
| Real Skyrim SE main menu | partial | the game process and a 1280x720 window rendered under headless gamescope with the Steam “Thanks for buying” overlay; the main menu was not reached | dismiss/disable overlay and reach the menu |
| Actual `SkyrimSE.exe` playback | window rendered; main menu not reached | process/window and overlay evidence exists from the installed run at `431969b`, recorded at `44bceb6`; playback acceptance needs the menu | same installed run |
| Steam client presence/ownership during launch | partial | a live client and its overlay were observed during the installed launch; Steamworks acceptance and no-relaunch remain unproven | installed row |
| Windows USVFS installed game/tool/capture | not run | connector is native-tested, the product route against an installed game is not | Windows VM with a real install |
| Real Windows Steam library and live Skyrim settings (G01) | not run | registry `SteamPath` and synthetic `steamapps`/known-folder discovery rows passed; no run against a real Windows Steam library or live Skyrim settings, distinct from the passed discovery rows and from the Windows USVFS launch row ([status G01](status.md)) | real Windows library/settings run |
| Windows packaged settings rows | not run | unpackaged Windows deploy/restore is recorded; installed-package settings remain unproven | packaged Windows run |
| Linux settings on ext4 | not run | tmpfs and Btrfs copy/restore are executed; ext4 is not a qualified layout | out of scope unless ext4 becomes supported |
| A01 real file-manager launch | not run | Linux opener is code-tested only; Windows/macOS branches and Windows junction refusal are not runtime-proven; a foreground-blocking handler would stall commands while the workspace lock is held | installed file-manager run |
| Final Sol whole-branch review | not run | the provider usage limit cut the last attempt; DeepSeek whole-branch review passed after the recorded fixes | rerun Sol review |
| A01 visual reference and full installed workflow | open | the installed shell renders the real workspace and plugin panel (`6256986`), but no reference comparison or full workflow is accepted | owner reference and a full installed run |
| Valve Proton aliases | deferred [D-16](../backlog-deferred.md) | custom `compatibilitytools.d` tools only; aliases refuse | later appinfo resolution |
| Empty created `Data` parents after preview/Restore | accepted residual, [ADR 0012](../adr/0012-preview-parent-creation.md) | empty directories are not reclaimed | declared out of scope for now |
| Exact directory topology on Restore | accepted residual | files return; empty directories may remain | not planned |
| Prefix writes and files outside `Data`/settings | residual | capture never reads the prefix; those writes stay | declared capture boundary |
| Concurrent Steam launch of the same game | residual | no cross-process lock | limitation; single client owns the catalog |
| Real power-cut recovery | not run | process cuts are tested; power loss is not | deferred evidence |
| ext4 and Btrfs cross-subvolume | not run | declared out of the qualified layouts | out of scope |
| Copy as a deployment mode | retired by ADR 0010 | Copy is never selectable or a fallback | keep retired; internal copy primitives remain |
| Flatpak and UMU routes | unqualified | refuse rather than fall back | later route qualification |
| Native game/tool route after the Proton change | not run | the Proton route supersedes the old bare routes for Skyrim | installed row |
