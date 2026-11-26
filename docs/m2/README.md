# M2 documents

The M2 slice is the Skyrim SE desktop essentials workflow. It was **accepted by the owner with
limitations on 2026-11-26**. Start with the [status](status.md), then the
[accepted limitations](limitations.md). Packet order and dispatch rules
live in the [M2 index](../superpowers/plans/2026-11-23-m2-desktop-essentials.md); packet status,
models and evidence links live in the
[deployment ledger](../superpowers/plans/2026-11-24-deployment-backends-ledger.md).

## Packet briefs

| Packet | Brief |
|---|---|
| B00 | [deployment backends plan](../superpowers/plans/2026-11-24-deployment-backends.md#b00--baseline-and-routing) |
| G01 | [discovery and registration](../superpowers/plans/m2/g01-discovery.md) |
| P01 | [editable profiles](../superpowers/plans/m2/p01-profiles.md) |
| I01 | [local archives and installation](../superpowers/plans/m2/i01-local-install.md) |
| H01 | [Linux physical Hardlink](../superpowers/plans/m2/h01-hardlink.md) |
| H01 settings | [settings/plugin oracle](../superpowers/plans/m2/h01-settings.md) |
| V01 | [Linux private view](../superpowers/plans/m2/v01-linux-view.md), [Steam/Proton route](../superpowers/plans/m2/v01-proton-route.md) |
| V02 | [Windows USVFS](../superpowers/plans/m2/v02-windows-usvfs.md), [connector](../superpowers/plans/m2/v02-connector.md) |
| A01 | [desktop acceptance](../superpowers/plans/m2/a01-desktop-acceptance.md) |
| D01 | [historical copy/settings reference](../superpowers/plans/m2/d01-copy.md) |

## Evidence

| Run | Record |
|---|---|
| Deployment baseline and mode routing | [2026-11-24](../research/2026-11-24-deployment-baseline.md) |
| Hardlink native results | [2026-11-24](../research/2026-11-24-h01-hardlink.md) |
| M2 native results | [m2-native-results](../research/m2-native-results.md) |
| Linux private view | [2026-11-24](../research/2026-11-24-v01-linux-view.md) |
| Windows USVFS | [2026-11-24](../research/2026-11-24-v02-usvfs.md) |
| Desktop clients and installed rows | [2026-11-24](../research/2026-11-24-a01-clients.md) |
| Real installed Skyrim hardlink/restore | [2026-11-25](../research/2026-11-25-a01-installed.md) |
| Settings/plugin transfer | [M2-H01 settings/plugin transfer](../research/m2-native-results.md#m2-h01-settingsplugin-transfer) |

## Review record

| Review | Result |
|---|---|
| I01 archive/install lanes | DeepSeek PASS, Sol PASS |
| H01 missing-parent correction | Sol PASS; ADR 0012 |
| A01 transport wiring | independent review of eight findings: all resolved |
| A01 plugin/full-settings and folder actions | functional PASS; security PASS; installed shell/plugin panel smoke `6256986`; plugin panel capture `0152da0`; visual reference open |
| V01 Steam/Proton risk review | Sol blocked on the cleared session environment; fixed `93a8392`; focused confirmation resolved |
| V02 connector | native x64/x86 rows accepted; installed rows open |
| H01 settings | DeepSeek PASS; Sol risk PASS at `1254631`; Windows deploy/restore + native primitives `431969b`; composed core engine `de6b43c`; Workspace/client route not run |

Reviewers receive the frozen brief, the exact diff and command outcomes. A writer never approves its
own change. Supporting transcripts stay out of the reviewer brief.
