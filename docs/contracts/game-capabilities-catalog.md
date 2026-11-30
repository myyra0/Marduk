# Games catalog

Send `{"op":"games","args":{}}` (or omit `args`). Additional arguments are
`InvalidRequest`. The success envelope's `result` is an array of
`GameCapabilities` records in built-in registration order. No installation
selection is required. The operation does not discover installations or add
local JSON definitions to the catalog.

Each record has these fields:

| Field | Value |
| --- | --- |
| `key` | Stable title key |
| `displayName` | Title display name |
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
