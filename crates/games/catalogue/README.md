# Game catalogue v2

One UTF-8 object per `<id>.json`, up to 64 KiB. Bundled files compile into
Marduk. Put user files in `<app-data>/games/`; restart the client to reload.
Unknown fields and preset versions are rejected. IDs preserve their spelling,
consist of ASCII letters, digits, `_` and `-`, and must match the filename.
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
  "preset": "plain-files@1",
  "folder": "Daffy",
  "exe": "bin/daffy.exe"
}
```

`name`, `id`, `preset`, and `folder` are required. `folder` is the expected
install directory's name, not its absolute path or proof of identity.
`steam`, when present, is the positive numeric Steam app ID of the game's
release. It is not a mod provider and does not itself grant Steam admission.
Leave it out for games without a Steam release.

`exe` can be omitted if `markers` are supplied. Paths are portable, relative,
and slash-delimited; `folder` is one component. `data` is `install` or an
install-relative folder; if omitted, the preset supplies the root.

## Presets

| Preset | Data root | Deploy | Launch | Plugins | Archives |
| --- | --- | --- | --- | --- | --- |
| `bethesda-classic@1` | `Data` | files | `exe` | active-only, timestamps | BSA |
| `bethesda-modern@1` | `Data` | files | `exe` | starred, text order | BSA |
| `openmw@1` | `Data Files` | `openmw.cfg` | external OpenMW | content and groundcover | BSA |
| `re-engine@1`, `fromsoftware@1`, `unity-bepinex@1`, `unreal@1`, `larian@1`, `plain-files@1` | install | files | `exe` | none | none |
| `data-only@1` | install | none | none | none | none |

`exe` supplies an in-root launch program only for file presets, and only if
set. A `.exe` program identifies a Windows binary; another extension or no
extension identifies a native binary. With no program or `exe` the target
defaults to Windows. OpenMW inspects the asset installation's `exe`, not the
external engine, and uses `openmw.cfg` for settings. Other
presets default to no settings. Preset defaults do not add loader or engine
support and there is no `deploy` override.

## Optional fields

- `saves`: `{"kind":"documents","roots":[{"relative":"My Games/Daffy/Saves","extensions":["sav"]}]}`
  for roots under the user's Documents folder, or `game_relative` with the same
  root shape, where each `relative` is resolved against the game's install
  folder, for example `{"kind":"game_relative","roots":[{"relative":"Saves","extensions":["sav"]}]}`.
  Omit for no saves. Bundled Documents roots match the reviewed rows, in order.
  User declarations are metadata, not reviewed locations or save-write authority.
- `launch`: `{"kind":"none"}`, `{"kind":"in_root","program":"bin/game.exe"}`
  for a file preset, or `{"kind":"external_program"}` for OpenMW. Program
  arguments are not user fields.
- `plugins`: `{"kind":"none"}`, `{"kind":"plugins_txt","text":"starred","order":"text"}`,
  or `{"kind":"content_list"}` for OpenMW, whose preset supplies the `content`
  and `groundcover` keys. Text modes are `active_only`, `starred`; order modes
  are `text`, `timestamps`, `text_unless_test_files`.
- `settings`: `{"kind":"none"}`, `{"kind":"ini","directory":"Daffy","names":["Daffy.ini"]}`
  under Documents/My Games, `{"kind":"in_root","names":["Daffy.ini"]}`, or
  `{"kind":"config_file"}` for OpenMW, whose preset supplies `openmw.cfg`.
- `import_layout`: a rule object, only in a bundled document. The data rule is
  `{"rule":"root_suffix","suffix":".lua","directory":"reframework/autorun","lowercase":true,"label":"reframework_lua"}`:
  an archive-root `.lua` script is routed to `reframework/autorun/<stem>.lua`,
  the stem keeps its spelling, and `lowercase` rewrites the suffix. The suffix
  must be one dot-prefixed portable component; the directory must be relative
  and portable. `reframework_lua` is admitted only for the reviewed RE shape
  under an `install` data root; every other data rule uses `family_layout`.
  `{"transform":"bepinex_plugins"}` selects a registered code-backed transform.
  Unknown rules, transforms, fields and mixed forms are refused; user documents
  may not declare it. Omission keeps the generic layout.
- `archives`: `none`, `bsa`, `ba2_only`, or `bsa_ba2`.
- `markers`: `[{ "root":"install", "any_of":["bin/game.exe"] }]`.
  Each group requires one matching file relative to `install` or `data`.
  If omitted, `exe` supplies a single install marker.

User rows are discoverable through the catalogue only. They do not replace
the separate reviewed definition workflow or enter installation dispatch.
See [wire contract](../../../docs/contracts/game-capabilities-catalog.md)
and [roster evidence](../../../docs/research/game-roster.md).
