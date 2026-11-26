# M2 status

M2 is the Skyrim SE desktop essentials slice: onboarding, editable profiles and mods, local
install, physical and private-view deployment, and a managed launch. **The owner accepted M2 with
limitations on 2026-11-26** at code commit `ca54df9`; this page records what is delivered, what is
limited, and where the evidence lives. Acceptance does not convert any `not run` row into a pass.

## Task list

| Packet | Deliverable | State |
|---|---|---|
| B00 | Approval, routing and shared M2 contract | accepted |
| G01 | Steam discovery and installation registration | accepted; Windows registry/known-folder rows passed `de6b43c`; real Windows Skyrim library deferred to A01 |
| P01 | Editable profiles, mod folders and document authority | accepted `ce37672` |
| I01 | Local archives and installation (ZIP, 7z, TAR) | accepted `9489a6f` |
| H01 | Linux Hardlink assets, missing-parent correction | accepted `958dd59`; settings/plugins row open |
| V01 | Linux private view and Steam/Proton managed route | route implemented `93a8392`, synthetic tests and Sol PASS; real installed launch open |
| V02 | Windows USVFS connector | connector accepted `e318d5b`; installed game/tool/capture rows open |
| A01 | Desktop transport, CLI and installed acceptance | functional clients wired `77288f1`; plugin/full-settings `69631fe`; registered-ID folder actions `4dc3544`; installed shell/plugin panel smoke `6256986`, plugin panel capture `0152da0`; visual reference open |
| H01-settings | Full `plugins.txt`/INI transfer, save-back and recovery | accepted `5961b28`; Linux/Btrfs/tmpfs executed; Windows deploy/restore + native primitives at `431969b`; composed core capture/restore engine `de6b43c`; Workspace/client route not run |
| D01 | Historical copy/settings reference | superseded as written; settings section carried by H01 |
| L01 | Running-game guard | observation guard carried by H01/A01 |

## Acceptance

The owner accepted M2 on 2026-11-26 with the limitations below. The accepted code is `ca54df9`;
the record was committed afterward. Tests at acceptance: workspace all green, app `188` tests, app
build, Tauri `7` tests; Windows native settings and G01 rows are recorded separately. Final Sol whole-branch review PASS at `ca54df9`. The limitations are explicit owner-accepted scope, not evidence that the rows passed.

## Accepted limitations

| Item | Kind | Accepted limitation |
|---|---|---|
| Linux settings on ext4 | not run | no; tmpfs and Btrfs are executed, ext4 is not a qualified layout |
| A01 plugin view/edit and folder actions | wired `69631fe`/`4dc3544`; installed shell/plugin panel smoke `6256986`, plugin panel capture `0152da0`; visual row open | no for the functional route; yes for release acceptance |
| Real installed Skyrim SE launch through the Proton route | window rendered and the Steam overlay observed under headless gamescope (installed run at `431969b`, recorded at `44bceb6`); main menu, Steamworks acceptance and no-relaunch remain open | yes |
| Actual `SkyrimSE.exe` playback/open | game process and 1280x720 window rendered (installed run at `431969b`, recorded at `44bceb6`); Steam overlay observed, main menu not reached | yes for acceptance |
| Windows USVFS installed game/tool/capture rows | not run | yes |
| G01 real Windows Steam library and live Skyrim settings | not run | yes; registry `SteamPath` and synthetic `steamapps`/known-folder discovery rows passed, but no run against a real Windows Steam library or live Skyrim settings; distinct from the Windows USVFS launch row |
| Windows composed settings capture/restore | core engine passed `de6b43c`; Workspace/client route not run | no for the engine; yes for the client route |
| Windows packaged settings routes | not run | yes; unpackaged native NTFS deploy/restore is recorded |
| A01 visual reference and full installed workflow | open | yes; installed shell/plugin panel smoke `6256986` and plugin panel capture `0152da0` are recorded |
| Steam/Proton display and overlay | observed (installed run at `431969b`, recorded at `44bceb6`); window and persistent Steam overlay rendered, main menu not reached | yes |
| Steamworks acceptance and no-relaunch evidence | not run | yes |
| Valve Proton alias resolution | deferred, [D-16](../backlog-deferred.md) | no; declared limitation |
| Empty `Data` parent directories left after preview/Restore | accepted residual, [ADR 0012](../adr/0012-preview-parent-creation.md) | no; declared residual |

No launch is claimed from synthetic argv tests. A green workspace or a static filesystem check is
not installed evidence.

## Next actions

1. Run the remaining V02 installed rows and finish the real Proton/Skyrim main-menu, Steamworks and no-relaunch evidence.
2. Finish A01 installed acceptance and the owner visual gate; the plugin/full-settings route is wired.
3. Update qualification and inventory only from executed evidence, then run the whole-branch review.

## The documents

| File | What it is for |
|---|---|
| [README](README.md) | Index of M2 plans, evidence and review records |
| [limitations](limitations.md) | Accepted limitations and unproven claims, with closure |
| [deployment ledger](../superpowers/plans/2026-11-24-deployment-backends-ledger.md) | Packet status, models, evidence links and rulings |
| [M2 index](../superpowers/plans/2026-11-23-m2-desktop-essentials.md) | Packet order and dispatch constraints |
| [contracts](../contracts/) | Normative behaviour for deployment, views and recovery |
| [research](../research/) | Run records and source crosswalks |
