# M2 physical wire settings and installation-ID routing

Recorded 2026-11-24 by the third review-remediation writer. Working tree on
`main` at `4424427` plus this pass. Host `cachyos-x8664`, Linux `7.3.6-1-cachyos`,
user `parth` (uid 1000). Default `TMPDIR` is tmpfs. The Windows row is the
disposable `win10-ltsc` VM (`C:\marduk`, native NTFS), not the MSVC CI matrix.

## What changed

- **Settings is a real wire field.** `deploy_preview` requires `settings`:
  `full` or `assets_only`. `assets_only` is recorded on the plan
  (`deployment_plans.settings`, migration `0007_plan_settings.sql`, schema v7)
  and echoed by the preview. `full` is refused with `UnsupportedTarget` and
  reason `Configuration`; the message names the unqualified plugins/INI route.
  It is never converted to `assets_only`. The CLI, Tauri command and TS
  transport send `assets_only`; the TS transport refuses `full` before IPC.
- **Restore/Recover route by requested installation.** `restore
  {installationId}` and `recover {installationId}` look up that installation's
  recorded locator and roots (`OperationJournal::installation`) and reopen them.
  The current selection is not consulted. `Claim` and `verify_pending_pair` no
  longer require the installation row to carry the selection bit, so a recorded
  Restore/Recover stays executable after another installation is selected. An
  unknown ID is `TargetUnavailable` before any effect.
- **CLI managed `launch apply` is a typed refusal.** The CLI exits after the
  request, so it cannot own the child, view, capture or cleanup; it returns
  `UnsupportedTarget`/`Configuration` naming the desktop lifecycle owner before
  a spawn. `launch preview`, `status`, `cleanup` and `discard` remain usable.

## Commands and named results

```
$ cargo test --locked --workspace
62 test binaries `test result: ok`; exit 0.
client_modes: 7 passed (includes full_settings_is_refused_not_downgraded and
restore_and_recover_route_by_requested_installation).
Log: /tmp/opencode/fix4-workspace.log
```

```
$ cargo test --locked -p marduk-cli
unittests:      4 passed; 0 failed
tests/workflow: 11 passed; 0 failed (includes
                cli_managed_launch_apply_is_a_typed_route_refusal)
```

```
$ cd app && npm run test && npm run build
vitest: 90 passed; 0 failed. tsc --noEmit + vite build exit 0.
```

```
$ cargo test --locked --manifest-path app/src-tauri/Cargo.toml
5 passed; 0 failed (lib), 0 tests (bin/doc).
```

Windows VM (`win10-ltsc`, native NTFS `C:\marduk`):

```
C:\marduk> cargo test --workspace --locked
RUN_EXIT_0
client_modes: 4 passed (Linux-only route cases not compiled);
full_settings_is_refused_not_downgraded and
restore_and_recover_route_by_requested_installation pass.
Log read back from the VM: C:\marduk-fix4c.log
```

The Linux `client_modes` journal/launch witnesses reuse the existing
`serial()` guard for the sandbox's spurious `flock` `EWOULDBLOCK`; the durable
gate behavior is unchanged.

## Not run / open rows

| Acceptance | State |
|---|---|
| Full settings transfer (`plugins.txt`/INI roles) | Not implemented; D01/H01 settings rows stay open. `full` is refused, not simulated. |
| CLI managed launch apply | Refused by design; the long-lived desktop shell is the only supported owner. No supervisor was added. |
| Restore/Recover for an installation other than the selected one from the desktop UI | The wire, CLI and Tauri command accept the recorded ID. The current UI has one selected installation and sends that ID; there is no installation switcher. |
| Ignored native-effect, Btrfs/tmpfs cut and private-view rows | Not run in this pass; unchanged by this diff. |
| Real Skyrim SE/Steam install, USVFS package activation, owner visual gate | Still open from A01; not run. |
| MSVC CI matrix | Not run; the row above is a VM run. |
