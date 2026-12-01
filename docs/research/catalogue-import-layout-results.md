# Catalogue import layout — implementation results

Evidence for the [family import policy program](../superpowers/plans/2026-12-01-family-policy-program.md). The policy
is decided in [ADR 0020](../adr/0020-catalogue-import-layout.md); this file records what was actually run at
`d3520f0`. It supersedes the policy form in
[the RE results](reframework-lua-import-results.md#witness-outcomes-explicit-ignored-run) without invalidating that
run's recorded bytes at its own commit; the RE witnesses now also cover the object-form catalogue and the
expanded twelve-row roster.

## Environment

- Linux `7.3.6-2-cachyos` x86_64; `TMPDIR=/dev/shm` is tmpfs.
- `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0 (3acc79c0c 2026-11-05)`.
- `node v26.13.1`, `npm 12.2.3`.
- Windows VM `win10-ltsc`, Windows 10 10.0.19044; `cargo`/`rustc 1.100.0`; system volume `File System Name :
  NTFS`; checkout `C:\marduk`, temp `C:\marduk-temp` on NTFS.

## Commits

Product and oracle history recorded by this packet:

| Commit | Meaning |
|---|---|
| `1a2e593` | Catalogue selects the import policy; `Title` no longer dispatches on a family. |
| `b1425e0` | Policy values carried in the catalogue: data-rule validation, interned values, named-transform registry. |
| `782cdd3` | Twelve RE rows opt in; the eight additions are JSON only. |
| `90aa01d` | Unity/BepInEx module baseline; the explicit-plugin route and `bepinex_plugins` registration land with the policy values at `b1425e0`. |
| `cfee89a`, `109129a` | Unity oracle frozen, then corrected for fixture order. |
| `a8634dc` | Explicit Unity path witness. |
| `1f0c916` | `riskofrain2` and `Lethal_Company` select `bepinex_plugins`; JSON only, no Rust. |
| `5cd27aa` | Positional policy-bypass witness (test only). |

Four additional commits on this tree are test-only. The defects they fix pre-date the policy work: the restored
Windows build exposed fixtures that assumed Unix absolute paths. No production behaviour changed in any of them:

| Commit | Test-only fix |
|---|---|
| `f3ff9aa` | xEdit plan tests and `title_dispatch` use native absolute paths; `mod tests` only. |
| `0c70b38` | Formatting for the `title_dispatch` witnesses. |
| `cd7ea06` | Larian family anchors use native paths. |
| `d3520f0` | RE/Unreal/Larian family anchors and `app_data` use native paths. |

## Linux matrix

| Command | Observed result |
|---|---|
| `cargo fmt --all -- --check` | clean, exit 0 |
| `cargo build --workspace --locked` | clean, exit 0 |
| `TMPDIR=/dev/shm cargo test --workspace --locked` | exit 0; 164 `test result: ok` lines |
| `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test family_policy_wiring -- --ignored --test-threads=1` | 6 passed, 0 failed |
| `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test unity_family_policy -- --ignored --test-threads=1` | 5 passed, 0 failed |
| `npm test` (in `app/`) | 613 passed, exit 0 |
| `npm run build` (in `app/`) | clean, exit 0 |

The workspace run reports `family_policy_wiring` and `unity_family_policy` as ignored because their cases need
native staging; the two explicit commands above are the runs that executed them. Both explicit runs include the
Linux-only physical fixture.

`family_policy_wiring` (6):

```
test archive_lua_case_aliases_refuse_before_mapping ... ok
test declared_lua_policy_changes_prepared_targets ... ok
test lua_mapping_conflicts_refuse_before_publication ... ok
test lua_routing_does_not_infer_a_package_root ... ok
test mapped_lua_reinstall_binds_exact_source ... ok
test routed_lua_deploys_as_a_profile_winner_and_restores ... ok
```

`unity_family_policy` (5):

```
test declared_plugin_route_changes_targets_and_preserves_bytes ... ok
test mapped_plugin_claims_refuse_before_publication ... ok
test plugin_route_does_not_reinterpret_other_packages ... ok
test routed_plugin_deploys_and_restores ... ok
test routed_plugin_reinstall_keeps_exact_source_binding ... ok
```

The suites cover the twelve-row RE route (`Start.LuA` → `reframework/autorun/Start.lua`, label
`reframework_lua`), the two-row Unity route (`plugins/<tree>` → `BepInEx/plugins/<tree>`, label
`family_layout`), the generic controls, archive-admission and mapped-collision refusals, exact-source Reinstall,
and the Linux physical deploy/Restore of routed bytes. Catalogue tests pin both forms and both pin sets:
`import_layout_resolves_re_from_bundled_json`, `import_layout_refuses_bad_declarations`,
`import_layout_refuses_duplicate_json_keys`, `import_layout_refuses_array_and_mixed_null_raw_forms`,
`named_transform_resolves_from_bundled_json`, `bundled_unity_rows_carry_the_registered_transform`,
`every_bundled_re_engine_row_carries_a_data_rule`,
`bundled_re_engine_definition_pins_stay_stable` and `bundled_unity_definition_pins_stay_stable`. The desktop
decoder accepts `reframework_lua` and `family_layout` and still refuses an unknown token.

## Windows VM matrix

Run as `admin` through a scheduled task at `C:\marduk`; temp variables point at `C:\marduk-temp` on NTFS.

| Command | Observed result |
|---|---|
| `cargo test --locked -p marduk-games` | exit 0; 24 `test result: ok` lines |
| `cargo test --locked -p marduk-workspace --test title_dispatch` | 15 passed, 0 failed |
| `cargo test --locked -p marduk-workspace --test family_policy_wiring -- --ignored` | 5 passed, 0 failed |
| `cargo test --locked -p marduk-workspace --test unity_family_policy -- --ignored` | 4 passed, 0 failed |

The platform split is `cfg(target_os = "linux")`: `routed_lua_deploys_as_a_profile_winner_and_restores` and
`routed_plugin_deploys_and_restores` do not compile on Windows, so 5 of 6 RE and 4 of 5 Unity cases ran there.
The RE case `archive_lua_case_aliases_refuse_before_mapping` is one of the five Windows cases. These runs
exercise the review-time routes, refusals and Reinstall binding against NTFS paths.

## Per-platform limits

- **Windows:** the full workspace suite was not run, only `marduk-games`, `title_dispatch` and the two explicit
  suites. Hosted Windows CI is `not run` because this packet does not push. No Windows physical deployment,
  Restore or launch ran; passing NTFS review cases are not a deployment or support result.
- **Linux:** physical deploy/Restore ran only as the two synthetic tmpfs fixtures, not against a real game
  install.
- **Runtime:** not run on either platform. No game, loader, script interpreter, Proton prefix or native Steam
  client executed.

## What the evidence does not establish

No availability or qualification row changes. The fixtures use synthetic ZIPs, game roots and profile state.
They do not prove loader pickup or readiness, BepInEx/REFramework compatibility, PAK/RT/TEX behaviour, real
game-build behaviour, or Windows deployment. Placements remain review-time choices, and Restore remains
journal-driven. DD2's `%APPDATA%/REFramework/<exe-stem>` fallback and SF6's online Lua disablement remain
behavioural residuals: placement does not prove pickup. See [ADR 0020](../adr/0020-catalogue-import-layout.md).
