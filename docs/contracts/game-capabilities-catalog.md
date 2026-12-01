# Games catalog

Send `{"op":"games","args":{}}` (or omit `args`). Additional arguments are
`InvalidRequest`. The success envelope's `result` is an array of
`GameCapabilities` records. See the [game catalogue schema](../../crates/games/catalogue/README.md)
for source files, order, and diagnostics. No installation selection is required.
The operation does not discover installations or add reviewed definitions.

Each record has these fields:

| Field | Value |
| --- | --- |
| `key` | Stable title key |
| `displayName` | Title display name |
| `source` | `builtin`, `user` |
| `deploy` | `files`, `config`, `none` |
| `launch` | `in_root`, `external_program`, `none` |
| `plugin` | `plugins_txt`, `content_list`, `none` |
| `settings` | `ini`, `config_file`, `none` |
| `save` | `documents`, `game_relative`, `none` |
| `archive` | `bsa`, `bsa_ba2`, `ba2`, `none` |
| `availability` | `not_evaluated` |

The kinds describe declared capabilities, not current prerequisites or write
authority. Use installation and route responses for runtime availability;
archive kind alone does not qualify inventory or extraction.

A workspace status carries `catalogueIssues`, an array of `{file, reason}`
records for user catalogue files refused at open. Only the file name is
present. Valid user rows in `<app-data>/games/*.json` appear in `games` with
`source: user`, bind any built-in `behaviour` plug, and may be selected to run
installations without shadowing `builtin` IDs.
