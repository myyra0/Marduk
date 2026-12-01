# Game catalogue (Socket schema)

One UTF-8 JSON object per `<id>.json`, up to 64 KiB. Bundled files compile into
Marduk. Put user files in `<app-data>/games/`; restart the client to reload.
Unknown fields, `null` optional fields, and unknown `behaviour` tags are
rejected. IDs preserve their spelling, consist of ASCII letters, digits, `_`
and `-`, and must match the filename.
Duplicate IDs compare without ASCII case. A user file that conflicts with a
bundled ID is refused; among user files the first valid filename in sort order
wins. Refused files do not hide valid files: a workspace reports them as
`catalogueIssues` in status, and the standalone catalogue read also writes them
to stderr.
`skyrim_se` comes first, followed by other built-ins in case-sensitive filename
order, then user files in the same sort order.

```json
{
  "name": "Daffy",
  "id": "daffy",
  "behaviour": "plain_files",
  "folder": "Daffy",
  "exe": "bin/daffy.exe"
}
```

`name`, `id`, `behaviour`, and `folder` are required. `folder` is the expected
install directory's name, not its absolute path or proof of identity.
`behaviour` selects one registered Rust `GameBehaviour` plug that owns deploy,
launch, plugin, settings, archive, and import-layout behaviour.

`exe` can be omitted if `markers` are supplied. Paths are portable, relative,
and slash-delimited; `folder` is one component. `data` is `install` or an
install-relative folder; if omitted, the behaviour plug supplies the default
data root.

## Registered behaviour tags

| `behaviour` | Default data root | Deploy | Plugins | Archives |
| --- | --- | --- | --- | --- |
| `plain_files` | `install` | files | none | none |
| `data_only` | `install` | none | none | none |
| `bethesda_classic` | `Data` | files | `plugins.txt` | BSA / none |
| `bethesda_modern` | `Data` | files | `plugins.txt` | BSA / BA2 |
| `openmw` | `Data Files` | `openmw.cfg` | `openmw.cfg` content/groundcover | BSA |
| `re_engine_invalidation` | `install` | files | none | none |
| `re_engine_loose` | `install` | files | none | none |
| `bepinex` | `install` | files | none | none |
| `ue5` | `install` | files | none | none |
| `fromsoftware_me3` | `install` | files | none | none |
| `fromsoftware_loose` | `install` | files | none | none |
| `larian_bg3` | `install` | files | none | none |

## Optional fields

- `exe`: primary relative executable path. A `.exe` suffix identifies a Windows
  binary; another extension or no extension identifies a native binary.
- `alt_exes`: nonempty list of additional relative executable paths.
- `markers`: `[{ "root":"install", "any_of":["bin/game.exe"] }]`.
  Each group requires one matching file relative to `install` or `data`.
  If omitted, `exe` (and any `alt_exes`) supplies a single install marker.
- `steam`: positive numeric Steam app ID of the game's release.
- `alt_steam_ids`: nonempty list of additional positive Steam app IDs.
- `stores`: nonempty list of explicit store admissions (`steam`, `gog`, `epic`,
  `xbox`, `manual`). When omitted, bundled Bethesda/OpenMW titles admit
  `steam` + `manual`, other bundled Steam titles admit `steam`, and titles
  without `steam` (and user rows) admit `manual`.
- `data`: `install` or an install-relative folder name.
- `saves`: `{"kind":"documents","roots":[{"relative":"My Games/Daffy/Saves","extensions":["sav"]}]}`
  for roots under the user's Documents folder, or `game_relative` with the same
  root shape, where each `relative` is resolved against the game's install
  folder. Omit for no saves. Bundled Documents roots match the reviewed rows, in
  order.

See [wire contract](../../../docs/contracts/game-capabilities-catalog.md)
and [roster evidence](../../../docs/research/game-roster.md).
