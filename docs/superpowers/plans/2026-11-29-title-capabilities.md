# Title capabilities: Stage 1 handoff

Stage 1 owns built-in registration, typed declarations and the
[games catalog wire contract](../../contracts/game-capabilities-catalog.md).
It does not change existing workspace routing, picker purposes, storage or UI.

The interface is `marduk_games::titles::{registered_titles, title}`:
`registered_titles() -> &'static [Title]`,
`title(&str) -> Result<&'static Title, UnknownTitle>`. Add declarations under
`crates/games/src/titles/`, not in engine switches. Unknown keys do not fall
back to the manual setup default. `Title` and capability types are in
`marduk_games::title`; getters return values, except `layout()` returns
`&GameLayout`. `StoreSpec::Steam(u32)` describes the scan identity;
`StoreSpec::Manual` describes path admission. GOG save-path data is not a
GOG discovery implementation.

## Workspace migration

| Current caller | Capability seam for the worker |
| --- | --- |
| `lib.rs::game`, `installations.rs` and platform-facing callers | Resolve via `titles::title`, preserve `TargetUnavailable` for unknown keys, use `key()`, `display_name()`, `layout()`, `stores()` and `steam_app_id()`. Store choice is not launch choice. Preserve current scan scope, deduplication, picker consumption and identity checks unless separately approved. |
| `deploy.rs` (`require_deployable_game`, status/modes, restore entry) | File mode requires `DeployCapability::Files`; config projection uses `Config(_)`. Decide physical and managed modes independently from deploy and launch kinds, then intersect with host modes. Preserve error order and recorded recovery paths. |
| `launch.rs` (`launch_preview`, `preview_route`, `apply_route`, executable resolution) | Require `LaunchCapability::InRoot(path)` for the existing managed route. `installation_target()` supplies the existing Native/Windows selector for Proton and store-root rules, not the external engine target. Preserve OpenMW's `MissingPrerequisite` on managed preview. |
| `openmw_launch.rs` | Match `LaunchCapability::ExternalProgram(spec)` at preview and apply. `spec.config_directory_args()` precedes the existing bound config parent in argv; use the selected native program and existing fingerprint, binding, cwd and spawn checks. |
| `openmw_config.rs`, `openmw_desktop.rs`, `installations.rs` setup/pick scope | Match `DeployCapability::Config(spec)` for config projection/binding and `SettingsCapability::ConfigFile(spec)` for the settings route. `ConfigSpec::file()` and `ConfigFileSpec::filename()` supply the reviewed basename. Choose picker/scope by capability and keep reviewed installation key and purpose bound to the handle; do not broaden it to arbitrary paths. Keep binding/review/publication in workspace. |
| `settings.rs`, `profiles.rs`, `installations.rs` settings availability | `PluginCapability::PluginsTxt` selects the existing plugin and load-order implementation; `ContentList(spec)` uses `content_key()` and `groundcover_key()` for config projection. `SettingsCapability::Ini(files)` supplies baseline, group and managed INI names; `settings_directory()` supplies the existing settings-root label. `ConfigFile(_)` must not enter the file settings route. Move title-specific parsing and defaults to games feature modules; keep effect and profile transactions in workspace. |
| `saves.rs`, `file_index.rs` | Match `SaveCapability` independently of deploy/launch. Keep store-to-root resolution in the reviewed save corpus; do not merge Steam and GOG roots or introduce an OpenMW save route. `archives()` is metadata in this stage; don't change BSA/BA2 inventory behavior here. |
| `installations.rs::map_import`, `installers.rs`, `content_edits.rs`, `tools.rs`, `wizards.rs` | Route existing game rules through games feature modules rather than adding key switches. Don't infer archive layout from archive format, or installer support from the title: installer detection is currently archive-driven. `tools()` declares reviewed tool associations; don't silently change existing tool admission as part of moving the declarations. |

`GameDefinition`, `definition()` and `registered_definitions()` temporarily
project the built-in registry for existing callers. Its old flags and empty
strings are not a template for new code. Retire the projection before adding
non-Steam titles. The strict `DefinitionRegistry` for local JSON still owns
its schema and validation; it does not yet select a built-in capability set.
The shared `Request::games()` constructor is available; no CLI verb, desktop
command, UI consumer, or expanded game catalog ships in this stage.

Behavioral references: the handler base/family separation, discovery,
registry and native OpenMW launch informed the title/feature split. MO2's
`game_features.cpp` and `gamefeaturesproxy.cpp` resolve features for the
managed `IPluginGame` by type. Stage 1 uses explicit Rust registration and
enum payloads, not dynamic handler discovery or inheritance. No reference
code was copied.
