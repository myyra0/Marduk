# M2-A01 worker brief: retire Copy, expose modes and managed launch

**Status:** G01/P01/I01 are accepted; H01 is accepted. Blocked on V01 acceptance, the installed real-game rows, and the owner-supplied visual gate. Model: `opencode-go/deepseek-v4.1-flash#high` for transport/workflow; final visual work only after the design gate.

**Read first:** [plan](2026-11-24-deployment-backends.md#a01--retirement-clients-and-installed-acceptance), [managed-launch contract](../../contracts/m2-deployment-and-launch.md), [ADR 0010](../../adr/0010-deployment-modes.md).

## Goal

Expose the approved mode matrix without a Copy choice or fallback, keep Restore/recovery reachable for every supported active state, and route managed Play/tool through the selected profile without a physical generation. Finish the unchanged profile/onboarding parts of M2 A01; record visual and installed evidence separately.

## Owned seams

`crates/workspace/src/lib.rs`, `crates/cli/src/main.rs`, `app/src-tauri/src/commands.rs`, `app/src/transport/*`, `app/src/App.tsx` and its workflow tests. No core engine changes.

## Frozen client cases

| Test | Exact assertions |
|---|---|
| `copy_is_not_selectable_or_a_fallback` | No transport or UI value offers Copy as a mode; a refused mode returns `UnsupportedTarget`; no code path retries with Copy after a refusal. |
| `windows_hardlink_is_not_offered` | Windows mode choices contain only `windows_usvfs`; no disabled hardlink stub or hidden menu entry. |
| `unqualified_route_is_explained_without_spawn` | An unqualified route returns a typed reason and starts no child and no plain launch; the message names the route and the unmet requirement. |
| `managed_launch_uses_selected_profile_without_physical_deploy` | `launch_preview/apply` uses the selected profile revision, creates no physical generation, and `launch_status` reports launch and cleanup separately. |
| `restore_stays_reachable_for_active_state` | Any supported active physical state keeps Restore/recovery reachable, including after a private launch. |

Test dispatcher and client surfaces, not a hidden menu item.

## Behavior

- Replace selection/help/qualification display by the mode matrix. Show Deploy/Restore for physical work and managed Play/tool with output/recovery status for private views. Keep historical evidence; remove dead Copy dispatch only after B00's transition check (already done: no accept-by-default Copy selection).
- Keep Copy as an internal primitive for archive install, staging, settings and retention; remove only the selectable/dispatch surface.
- Do not add a method picker beyond the supported mode per installation in this slice. An unavailable mode is explained, never substituted.
- Finish the unchanged profile/onboarding portions of M2 A01; do not do final visual work without the approved reference.

## Commands

```sh
cargo test --locked --workspace
cd app && npm ci && npm run test && npm run build
cargo test --locked --manifest-path app/src-tauri/Cargo.toml
```

Then installed checks against an approved test installation: Linux Hardlink asset/plugin, Steam with Marduk closed, running/exit and Restore; Linux VFS managed game/tool and capture; Windows USVFS managed game/tool, capture and vanilla outside launch. Real Skyrim SE is required for a support claim. Write one row per test/configuration in `docs/research/2026-11-24-a01-installed.md`, with revision, OS, volume/link domain, package/runtime/architecture, command, observed result and reviewed limits. Missing game/licence/runner leaves a named open row.
