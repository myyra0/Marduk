# M2-G01 tests-first results

Linux predecessor `c9ff19c`: `cargo test --workspace --locked --no-fail-fast` ran 371 passing tests, 0 failing, 60 ignored. `ac2a476` changed only docs. No production changes were made for the red run.

| Command | Observed result against M1 with G01 tests |
| --- | --- |
| `cargo test --locked -p marduk-workspace --no-fail-fast --lib --test app_data` | 16 passed, 4 failed. The existing resolver omits `m2`; opening the old-root sentinel as a catalog fails with `Storage`. |
| `cargo test --locked -p marduk-storage --test journal_boundaries` | 20 passed, 2 failed. `switching_registration_keeps_prior_recovery` returned `Busy`; `restore_seal_requires_the_committed_managed_identity` returned `ActiveDeployment` at the new switch assertion. |
| `cargo test --locked -p marduk-platform --test steam_discovery` | Compile-time red: `E0432`, no `marduk_platform::steam`. Neither test body ran. |
| `cargo test --locked -p marduk-workspace --test m2_discovery` | Compile-time red: `E0599`, no `Workspace::proof_scan_installations`. No test body ran. |
| `cargo test --locked -p marduk-cli --test workflow` | 10 passed. |
| `cargo test --locked -p marduk-workspace --test workflow` | 17 passed. |

Windows and real Steam discovery/settings checks: not run. These results do not qualify any native write or launch route.

## Post-review coverage additions (2026-11-24)

The first review found contract branches with no witness. These tests were added after the
implementation, so they are coverage extensions, not pre-implementation red oracles: each passes on
the implementation and would fail if its branch regressed. The original fixtures and assertions above
are unchanged; the frozen-suite hashes in the packet ledger were updated for the additions.

| Test | Contract branch |
| --- | --- |
| `reads_legacy_library_entries_and_comments` | legacy `libraryfolders → numeric key → value` form and `//` comments |
| `refuses_metadata_outside_the_documented_limits` | 1 MiB input cap, eight-level nesting cap, exact `AppState.appid` binding |
| `identical_client_roots_are_visited_once` | one visit per identical `steamapps` path, in first-seen order |
| `unknown_installation_selection_is_invalid_request` | unknown and malformed installation IDs |
| `selection_change_keeps_archive_tokens` | archive handles survive a selection change; installation handles do not |
| `scan_mints_at_most_32_candidates` | at most 32 usable scan handles, each distinct |

The Windows rerun below is recorded in [M2 native results](m2-native-results.md).
