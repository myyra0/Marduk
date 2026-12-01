# REFramework Lua import — implementation results

Runtime and fixture evidence for the [family policy plan](../superpowers/plans/2026-12-01-family-policy-wiring.md).
The Linux and desktop runs are at `9384ec5`; the Windows VM run is at `0549a6a` (product base `e3e3a8b`).
The policy and its scope are decided in
[ADR 0019](../adr/0019-reframework-lua-import-policy.md); this file records what was actually run.

## Environment

- Linux 7.3.6-2-cachyos x86_64; `TMPDIR=/dev/shm` is tmpfs.
- `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0 (3acc79c0c 2026-11-05)`.
- `node v26.13.1`, `npm 12.2.3`; Vitest 5.1.1 under `app/`.
- Windows VM `win10-ltsc`, `cargo 1.100.0`, `rustc 1.100.0`, system volume `File System Name : NTFS`.

## Linux matrix

| Command | Observed result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, no output |
| `cargo build --workspace --locked` | `Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 8.76s`; exit 0 |
| `TMPDIR=/dev/shm cargo test --workspace --locked` | exit 0; aggregate of all reported suites: 1484 passed, 0 failed, 96 ignored |
| `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test family_policy_wiring -- --ignored --test-threads=1` | exit 0; `test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.47s` |
| `npm --prefix app test` | `Test Files 28 passed (28)`, `Tests 612 passed (612)`; exit 0 |
| `npm --prefix app run build` | `✓ built in 157ms`; exit 0 |

The workspace run includes every ignored fixture suite: `family_policy_wiring` reported
`0 passed; 0 failed; 5 ignored` there because its cases are opt-in. The explicit ignored command above is the run
that executed them.

## Witness outcomes (explicit ignored run)

```
running 5 tests
test declared_lua_policy_changes_prepared_targets ... ok
test lua_mapping_conflicts_refuse_before_publication ... ok
test lua_routing_does_not_infer_a_package_root ... ok
test mapped_lua_reinstall_binds_exact_source ... ok
test routed_lua_deploys_as_a_profile_winner_and_restores ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.47s
```

- `declared_lua_policy_changes_prepared_targets`: the four opted-in bundled rows map `start.LUA` to
  `reframework/autorun/start.LUA` with label `reframework_lua`; RE4 and the `dungeonsiege1` plain-files control
  keep `start.LUA` with label `none`; Preview writes no game files or profile membership; Apply pairs the exact
  paths and bytes.
- `lua_routing_does_not_infer_a_package_root`: `Download/start.lua` stays under `Download/`; `Data/start.lua`
  keeps the generic `data` mapping; explicit `reframework/autorun/start.lua` stays explicit; `natives/foo.dll`,
  `Root.PAK`, `quest.json` and `dinput8.dll` remain untransformed; Lua plus `fomod/ModuleConfig.xml` returns
  `UnsupportedInstaller`.
- `lua_mapping_conflicts_refuse_before_publication`: each colliding pair returns `InvalidPath`, leaves the
  revision, member and payload unchanged, yields no `Prepared`, and a subsequent valid import succeeds.
- `mapped_lua_reinstall_binds_exact_source`: same bytes reuse the final targets and mapping with a new mod
  revision; changed same-name/same-length bytes return `StageChanged` and leave the prior revision visible; the
  source archive is intact.
- `routed_lua_deploys_as_a_profile_winner_and_restores`: the Linux physical fixture plans one routed `start.LUA`
  destination with the higher-priority member, `needsBackup: true`; the appended `extra.lua` needs no backup;
  Restore recovers `vanilla\n`, removes the appended script, clears marker/generation and leaves the official
  PAK and executable untouched.

## Matrix rows outside the ignored suite

The rest of the matrix covers the two rows outside the ignored suite:

- `crates/games/src/titles/catalogue_tests.rs`: `loose_lua_opt_in_is_bundled_and_install_root_only`,
  `bundled_loose_lua_opt_in_routes_archive_root_scripts`, `lua_routing_refuses_conflicting_claims`,
  `bundled_re_engine_definition_pins_stay_stable`.
- `app/src/transport/wire.test.ts` decodes `reframework_lua` and still refuses an unknown mapping token.

`cargo test --locked -p marduk-games --lib bundled_re_engine_definition_pins_stay_stable` reports
`running 1 test`, `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 28 filtered out`. The pins remain
Rise `c18d9f9638141bdf52b150596c81b9cbd2c3973bf3c1f80b7d8845264a9f335b`, Wilds
`fc15b25e6731ce798f6cb0fdb9e97064a6d5f86249d5a4e8aafb4e3b2c7f5171`, Pragmata
`086eb87a0792e925ee831b855946b61be0db7580ddef70705ebfea89760cd140` and Requiem
`7436227345df74b6ffbac22109b8d01089929349121325f8d67481b47a6da13e`.

## Caller and surface checks

- `grep -rnE 'unity_bepinex::|unreal::|fromsoftware::|larian::|re_engine::|features::local' crates --include='*.rs'`
  finds the five other family imports and `features::local` only in `crates/games/tests/*_family.rs` /
  `local_strategies.rs`, and **one** production `re_engine::` call:
  `crates/games/src/title.rs:269` (`FamilyPolicy::ReEngineLooseLua => re_engine::route_loose_lua(...)`).
  `crates/games/tests/re_engine_family.rs:4` is the test import.
- `git diff --name-only e3e3a8b..HEAD` contains no schema, golden, fixture or generated parser path; filtering the
  list for `fixture|golden|schema|wire\.parsers|generated` prints nothing. `app/src/transport/fixtures/prepared.json`
  and `app/src/transport/wire.parsers.ts` are unchanged. The four changed catalogue JSON documents are the
  declared opt-in, not schema or goldens.

## Platform gaps

- **Windows/NTFS: 4 of 5 witnesses passed.** The compile failure was a missing re-export of
  `probe_installation_move` at `crates/platform/src/windows.rs:3311`, introduced by `3c3e439` and fixed at
  `0549a6a`. `HEAD` was synced to the `win10-ltsc` VM (Windows 10 10.0.19044, checkout `C:\marduk`, temp
  `C:\marduk-temp` on NTFS) and the suite ran through a scheduled task as `admin`:

  ```
  cargo test --locked -p marduk-workspace --test family_policy_wiring -- --ignored --test-threads=1
  ```

  ```
  Finished `test` profile [unoptimized + debuginfo] target(s) in 30.26s
  Running tests\family_policy_wiring.rs (...)
  running 4 tests
  test declared_lua_policy_changes_prepared_targets ... ok
  test lua_mapping_conflicts_refuse_before_publication ... ok
  test lua_routing_does_not_infer_a_package_root ... ok
  test mapped_lua_reinstall_binds_exact_source ... ok
  test result: ok. 4 passed; 0 failed; 0 ignored; ... finished in 1.84s
  ```

  The fifth case, `routed_lua_deploys_as_a_profile_winner_and_restores`, is `cfg(target_os = "linux")` and does
  not compile on Windows, so 4 of the 5 ran there. Still `not run`: the GitHub Actions Windows CI matrix (it
  needs a push, which this packet does not do), the Linux-only physical fixture, and any game, loader or script
  execution. No Windows physical-deployment or support result is claimed; the four passing cases exercise the
  review-time transform, conflict refusal and reinstall binding against NTFS paths, not a physical deployment into
  a game install, a restore or a loader launch.
- **Runtime: not run.** No game, REFramework loader, Proton prefix or script interpreter executed. Placement does
  not prove that a user's loader picks the script up; restore was exercised as file bytes only.

## What the evidence does not establish

No availability or qualification row changes. The fixtures are synthetic ZIPs, game roots and profile state; they
prove the review-time transform, the typed refusals, the publish handoff and the existing physical journal's
restore of the routed bytes. They do not prove loader readiness, PAK/RT/TEX behaviour, boss or quest routing,
Windows filesystem semantics, or compatibility with a real game build.
