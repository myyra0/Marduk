# Game catalogue v2 freeze

2026-11-30, Linux, parent `2420b60`. No external implementation was reused.
The bundled descriptors came from the six previous catalogue files. New
install-folder metadata and held Steam identities are sourced in the
[roster](game-roster.md#reading-the-manifest).

Before implementation, `bundled_catalogue_has_exactly_one_document_per_registered_id`
and `steam_identity_is_retained_without_admitting_held_steam_releases` failed
on the old bundle layout. `games_returns_the_builtin_capability_catalog_without_an_installation`
failed on missing provenance, `games_lists_user_metadata_without_shadowing_or_installation_authority`
found only 50 rows instead of 51, and the client parser rejected `source`.
Migration checks also exposed a dropped New Vegas regional AppID, onboarding
fixtures which assumed OpenMW was second, and acceptance of `steam: null`.

After cleaning `marduk-games` and `marduk-workspace`, the final Linux runs:

- `cargo test -p marduk-games --locked`: 320 passed.
- `cargo test -p marduk-workspace --locked --test games_catalog --test title_dispatch`:
  21 passed.
- Workspace `fromsoftware_adapter`, `re_engine_adapter`, `unity_adapter`,
  `game_scoping`, and `wire_fixtures`: 20 passed.
- `cd app && npx tsc --noEmit && npm test -- --run`: 371 passed.
- `cargo fmt --all -- --check` and Linux desktop `cargo check --locked` passed.

All 50 wire capability rows equal the parent fixture by key after excluding
the new `source` field. The family oracles compare expanded stores, layouts
and capability values; the user-file oracle checks parse refusals, no shadow,
descriptor reuse and no installation admission. No native game, Steam,
Windows or Proton route was run or newly qualified.
