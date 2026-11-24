# M2-V01 worker brief: Linux private view and managed launch

**Status:** Blocked on H01 acceptance for shared seams. Model: `opencode-go/deepseek-v4.1-flash#high`. Reviewer: independent DeepSeek; Sol only for an unclear ownership/recovery invariant.

**Read first:** [plan](2026-11-24-deployment-backends.md#v01--linux-private-vfs-and-managed-launch-contract), [managed-launch contract](../../contracts/m2-deployment-and-launch.md), [ADR 0008](../../adr/0008-hardlink-and-private-view-deployment.md), [source crosswalk](../../research/deployment-backend-reuse.md), [baseline](../../research/2026-11-24-deployment-baseline.md).

## Goal

One Linux bound-route private view: a materialised shadow of the bound installation/profile, exposed at the canonical game root for a reviewed managed launch, with private writes and captured output. No resident service, no OverlayFS/FUSE fallback, no plain launch.

## Owned seams

- Add `crates/platform/src/linux_view.rs`: view preparation (clone/copy tree, overlay winners, settings mapping), bubblewrap invocation and capability probe, spawn and observation.
- `crates/storage`: a private-view record (launch id, installation, bound profile/profile revision, view root, output root, process evidence, state) and recovery of pending captures/cleanups.
- `crates/workspace/src/lib.rs`: `launch_preview`, `launch_apply`, `launch_status`, `launch_cleanup`, `launch_discard` per the contract.
- Tests: `crates/workspace/tests/private_linux.rs`; reuse the fake-port cases for V02. Extend `recovery_route.rs` only for the composed cut.

Do not touch CLI/Tauri (A01). Do not edit H01's hardlink files except where a shared helper is unavoidable; name it in the report.

## Route

- Prepare under `app_data/views/<launchId>/`:
  - `root/`: a full independent copy of the bound game root. Use `FICLONE`/reflink where the filesystem supports it, otherwise ordinary copy. Never symlink base files into the view; writes must not reach originals.
  - `data/`: the resolved winners copied from the library payloads into `root/Data` (and other registered roots) at their exact relative paths. Writes in the view stay in the view.
  - `settings/`: a profile-owned writable directory for the named settings roles. Bind it over the real settings directory when the route can resolve it; if the route cannot map a required settings role, return `UnsupportedTarget` rather than falling back to assets-only.
  - `output/`: the capture destination for files the managed game/tool creates or edits. It is separate from the view inputs and from the library.
- Launch with the host `bwrap` (>= 0.13). Prefer the pinned form:

```sh
bwrap --die-with-parent --dev-bind / / \
  --bind <view>/root <gameRoot> \
  [--bind <view>/settings <settingsDir>] \
  --chdir <cwd> -- /usr/bin/env <pinned env…> -- <command…>
```

  Probe `bwrap --help` and a real namespace creation (`--dev-bind / / -- /bin/sh -c 'exit 0'`) before preparation; a missing binary, bind support or namespace permission is `UnsupportedTarget`/launch refusal with the reason, never a plain launch. Record an inert native fixture first; then one actual Skyrim SE Proton route can be recorded, but a missing Steam/Proton/game keeps that row `not run`.
- Process ownership: record `prepared` before spawn, `running` only after the spawn succeeds, and `exited` only from the owned child's wait status. Reserve before spawn. An uncertain spawn (spawn call returned but no child handle/exit evidence) is `LaunchFailed` and is never retried. `--die-with-parent` protects against Marduk dying, but cleanup still waits for the recorded child to be gone; no timer deletion.
- Capture: after observed exit, move runtime-created/edited files from `view/data` (and mapped settings) into the launching profile's output role, exactly once. A cut after exit before capture leaves the view and a `pending` record; `launch_cleanup` retries. A live or unobserved participating child keeps cleanup `blocked`.
- `Busy` when the same root has a pending or active physical generation. No auto-Restore.

## Frozen acceptance tests

`crates/workspace/tests/private_linux.rs`, native cases `#[ignore]` where they need bwrap/namespaces:

| Test | Exact assertions |
|---|---|
| `bound_view_sees_winners_outside_stays_vanilla` | Inside a real bwrap namespace on the inert fixture: the duplicate-path winner bytes, a vanilla-only file and the exact `Data`/settings paths are visible as resolved. Outside the namespace, the original game root still has the pre-deploy bytes. |
| `view_writes_and_deletes_do_not_alias_inputs` | A managed process overwrites, renames, deletes and creates files under `Data` and settings. All changes stay in the view/output; the library payload, profile INIs and original game root are byte-identical afterwards. |
| `failed_route_never_starts_plain_game` | Missing `bwrap`, missing bind support, denied namespace creation, missing executable and unverified settings mapping each refuse before spawn. The fixture records no child start and no plain game launch. |
| `view_capture_uses_launching_profile_after_restart` | Launch under profile A, change selection to B, cut after child exit before capture, reopen. Capture is applied once to A's output role (or preserved with `pending`/`blocked` and retryable state), not to B. |
| `live_child_blocks_cleanup_after_wrapper_exits` | Wrapper/parent exits while the participating child is still alive. Cleanup is `blocked`; no view deletion. After the child exits, cleanup completes. Repeat cleanup is a no-op. |
| `uncertain_spawn_is_not_replayed` | Cut after dispatch before receipt. Reopen reports `LaunchFailed` (or preserves the recorded uncertainty) and never spawns a second child. |
| `private_launch_refuses_physical_root` | With a pending or active physical generation on the same root, `launch_preview/apply` returns `Busy` and does not modify the generation or start a child. |

Direct shadow launch, UMU/Proton routing beyond the qualified row, Flatpak and other launchers get independent rows in the report; they are not inferred from the bound route.

## Commands and evidence

```sh
cargo test --locked -p marduk-workspace --test private_linux --test recovery_route
```

Run the ignored cases on the exact host with `bwrap --version`, `findmnt -T` for the scratch root and a recorded namespace probe. Write `docs/research/2026-11-24-v01-linux-view.md` with one row per named check, cold/warm preparation time and allocated bytes for the reference fixture, and every `not run` row (Steam, Proton, real Skyrim, Flatpak). Do not claim a sandbox guarantee for arbitrary software.
