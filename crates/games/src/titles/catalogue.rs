//! Schema-1 loader for the bundled title catalogue.
//!
//! Bundled documents are compiled in and validated once. The loader owns the
//! `'static` strings and slices a [`Title`] declares, so the public descriptor
//! type keeps its current shape.

use std::collections::HashMap;

use marduk_core::root_identity::{DataRoot, GameLayout, MarkerGroup, MarkerRoot};
use serde::Deserialize;
use serde_json::Value;

use crate::features::bethesda::{OrderSource, PluginText};
use crate::features::openmw;
use crate::saves::{BUNDLED_SAVE_PATH_DATA, SaveRoot};
use crate::title::{
    ArchiveCapability, BethesdaPlugin, ConfigFileSpec, ConfigFormat, ConfigSpec, ContentListSpec,
    DeployCapability, ExternalProgramSpec, GameTarget, InstallerKind, LaunchCapability,
    PluginCapability, SaveCapability, SettingsCapability, StoreSpec, Title, ToolKind,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogueDocument {
    schema: Value,
    titles: Vec<TitleDocument>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TitleDocument {
    key: String,
    display_name: String,
    stores: Vec<StoreDocument>,
    layout: LayoutDocument,
    installation_target: String,
    deploy: DeployDocument,
    launch: LaunchDocument,
    plugins: PluginsDocument,
    settings: SettingsDocument,
    settings_directory: String,
    saves: SavesDocument,
    archives: ArchivesDocument,
    tools: Vec<String>,
    installers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoreDocument {
    kind: String,
    id: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutDocument {
    data: DataDocument,
    markers: Vec<MarkerDocument>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DataDocument {
    kind: String,
    name: Option<String>,
    names: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkerDocument {
    root: String,
    any_of: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeployDocument {
    kind: String,
    filename: Option<String>,
    format: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LaunchDocument {
    kind: String,
    program: Option<String>,
    config_arguments: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PluginsDocument {
    kind: String,
    text: Option<String>,
    order: Option<String>,
    content_key: Option<String>,
    groundcover_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsDocument {
    kind: String,
    names: Option<Vec<String>>,
    filename: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavesDocument {
    kind: String,
    roots: Option<Vec<SaveRootDocument>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRootDocument {
    relative: String,
    extensions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchivesDocument {
    kind: String,
}

/// Parse and validate every supplied document, in the supplied order.
pub(super) fn load_catalogue(sources: &[(&str, &str)]) -> Result<Box<[Title]>, String> {
    let mut interner = Interner::default();
    let mut titles = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (source, json) in sources {
        let document: CatalogueDocument =
            serde_json::from_str(json).map_err(|error| format!("{source}: {error}"))?;
        if document.schema.as_u64() != Some(1) {
            return Err(format!(
                "{source}: schema {} is not supported (expected 1)",
                document.schema
            ));
        }
        for title in document.titles {
            let title =
                build_title(title, &mut interner).map_err(|error| format!("{source}: {error}"))?;
            // Built-in keys keep their reviewed spelling, but two keys that
            // differ only by case are the same identity to a filesystem.
            if !seen.insert(title.key().to_ascii_lowercase()) {
                return Err(format!("{source}: duplicate title key `{}`", title.key()));
            }
            titles.push(title);
        }
    }
    Ok(titles.into_boxed_slice())
}

fn build_title(document: TitleDocument, interner: &mut Interner) -> Result<Title, String> {
    if !valid_title_key(&document.key) {
        return Err(format!("key: invalid title key `{}`", document.key));
    }
    if document.display_name.trim().is_empty() {
        return Err("display_name: a title name must not be blank".into());
    }
    let key = interner.intern(&document.key);
    let display_name = interner.intern(&document.display_name);
    let stores = build_stores(document.stores)?;
    let layout = build_layout(document.layout, interner)?;
    let installation_target = match document.installation_target.as_str() {
        "native" => GameTarget::Native,
        "windows" => GameTarget::Windows,
        other => return Err(format!("installation_target: unknown target `{other}`")),
    };
    let deploy = build_deploy(document.deploy, interner)?;
    let launch = build_launch(document.launch, deploy, interner)?;
    let plugins = build_plugins(document.plugins, deploy, interner)?;
    let settings = build_settings(document.settings, deploy, interner)?;
    let settings_directory =
        build_settings_directory(document.settings_directory.as_str(), settings, interner)?;
    let saves = build_saves(document.saves, key, interner)?;
    let archives = build_archives(document.archives)?;
    let tools = build_tools(document.tools)?;
    let installers = build_installers(document.installers)?;

    Ok(Title {
        key,
        display_name,
        stores: leak(stores),
        layout,
        installation_target,
        deploy,
        launch,
        plugins,
        settings,
        settings_directory,
        saves,
        archives,
        tools: leak(tools),
        installers: leak(installers),
    })
}

fn build_stores(stores: Vec<StoreDocument>) -> Result<Vec<StoreSpec>, String> {
    if stores.is_empty() {
        return Err("stores: at least one store is required".into());
    }
    let mut specs = Vec::with_capacity(stores.len());
    for store in stores {
        let spec = match store.kind.as_str() {
            "steam" => {
                let id = match store.id {
                    Some(Value::Number(number)) => number
                        .as_u64()
                        .and_then(|value| u32::try_from(value).ok())
                        .filter(|value| *value != 0),
                    _ => None,
                };
                let Some(id) = id else {
                    return Err("stores: invalid Steam id".into());
                };
                StoreSpec::Steam(id)
            }
            "manual" => {
                if store.id.is_some() {
                    return Err("stores: a manual store must not declare an id".into());
                }
                StoreSpec::Manual
            }
            other => return Err(format!("stores: unknown store kind `{other}`")),
        };
        if specs.contains(&spec) {
            return Err("stores: duplicate store".into());
        }
        specs.push(spec);
    }
    Ok(specs)
}

fn build_layout(document: LayoutDocument, interner: &mut Interner) -> Result<GameLayout, String> {
    let data = match document.data.kind.as_str() {
        "install" => {
            if document.data.name.is_some() || document.data.names.is_some() {
                return Err("layout: install data root takes no name".into());
            }
            DataRoot::Install
        }
        "child" => {
            let Some(name) = document.data.name else {
                return Err("layout: child data root needs a name".into());
            };
            if document.data.names.is_some() {
                return Err("layout: child data root takes one name".into());
            }
            if !valid_relative(&name) {
                return Err(format!("layout: invalid data root name `{name}`"));
            }
            DataRoot::Child(interner.intern(&name))
        }
        "alternatives" => {
            let Some(names) = document.data.names else {
                return Err("layout: alternatives data root needs names".into());
            };
            if document.data.name.is_some() {
                return Err("layout: alternatives data root takes names".into());
            }
            if names.is_empty() || names.len() > marduk_core::root_identity::MAX_DATA_ALTERNATIVES {
                return Err("layout: invalid number of data root alternatives".into());
            }
            for name in &names {
                if !valid_relative(name) {
                    return Err(format!("layout: invalid data root name `{name}`"));
                }
            }
            DataRoot::Alternatives(interner.intern_slice(&names))
        }
        other => return Err(format!("layout: unknown data root kind `{other}`")),
    };

    if document.markers.is_empty() {
        return Err("layout: at least one marker group is required".into());
    }
    let mut markers = Vec::with_capacity(document.markers.len());
    for marker in document.markers {
        let root = match marker.root.as_str() {
            "install" => MarkerRoot::Install,
            "data" => MarkerRoot::Data,
            other => return Err(format!("layout: unknown marker root `{other}`")),
        };
        if marker.any_of.is_empty() {
            return Err("layout: marker any_of must not be empty".into());
        }
        for name in &marker.any_of {
            if !valid_nested_path(name) {
                return Err(format!("layout: invalid marker name `{name}`"));
            }
        }
        markers.push(MarkerGroup {
            root,
            any_of: interner.intern_slice(&marker.any_of),
        });
    }

    let layout = GameLayout {
        data,
        markers: leak(markers),
    };
    layout
        .validate()
        .map_err(|_| "layout: descriptor exceeds the model's bounds".to_string())?;
    Ok(layout)
}

fn build_deploy(
    document: DeployDocument,
    interner: &mut Interner,
) -> Result<DeployCapability, String> {
    match document.kind.as_str() {
        "files" => {
            if document.filename.is_some() || document.format.is_some() {
                return Err("deploy: file deployment takes no config fields".into());
            }
            Ok(DeployCapability::Files)
        }
        "config" => {
            let Some(filename) = document.filename else {
                return Err("deploy: config deployment needs a filename".into());
            };
            if !valid_file_name(&filename) {
                return Err(format!("deploy: invalid config filename `{filename}`"));
            }
            let format = match document.format.as_deref() {
                Some("open_mw") => ConfigFormat::OpenMw,
                Some(other) => return Err(format!("deploy: unknown config format `{other}`")),
                None => return Err("deploy: config deployment needs a format".into()),
            };
            Ok(DeployCapability::Config(ConfigSpec {
                file: ConfigFileSpec {
                    filename: interner.intern(&filename),
                },
                format,
            }))
        }
        "none" => {
            if document.filename.is_some() || document.format.is_some() {
                return Err("deploy: no deployment takes no config fields".into());
            }
            Ok(DeployCapability::None)
        }
        other => Err(format!("deploy: unknown kind `{other}`")),
    }
}

fn build_launch(
    document: LaunchDocument,
    deploy: DeployCapability,
    interner: &mut Interner,
) -> Result<LaunchCapability, String> {
    match document.kind.as_str() {
        "in_root" => {
            let Some(program) = document.program else {
                return Err("launch: in-root launch needs a program".into());
            };
            if document.config_arguments.is_some() {
                return Err("launch: in-root launch takes no config arguments".into());
            }
            if !valid_nested_path(&program) {
                return Err(format!("launch: invalid program `{program}`"));
            }
            Ok(LaunchCapability::InRoot(interner.intern(&program)))
        }
        "external_program" => {
            if document.program.is_some() {
                return Err("launch: external launch takes no program".into());
            }
            if !matches!(deploy, DeployCapability::Config(_)) {
                return Err("launch: external launch requires config deployment".into());
            }
            let Some(arguments) = document.config_arguments else {
                return Err("launch: external launch needs config arguments".into());
            };
            if arguments != openmw::CONFIG_DIRECTORY_ARGS {
                return Err("launch: unsupported config arguments".into());
            }
            Ok(LaunchCapability::ExternalProgram(ExternalProgramSpec {
                config_arguments: interner.intern_slice(&arguments),
            }))
        }
        "none" => {
            if document.program.is_some() || document.config_arguments.is_some() {
                return Err("launch: no launch takes no program or arguments".into());
            }
            Ok(LaunchCapability::None)
        }
        other => Err(format!("launch: unknown kind `{other}`")),
    }
}

fn build_plugins(
    document: PluginsDocument,
    deploy: DeployCapability,
    interner: &mut Interner,
) -> Result<PluginCapability, String> {
    match document.kind.as_str() {
        "plugins_txt" => {
            if document.content_key.is_some() || document.groundcover_key.is_some() {
                return Err("plugins: plugin text takes no content keys".into());
            }
            let text = match document.text.as_deref() {
                Some("active_only") => PluginText::ActiveOnly,
                Some("starred") => PluginText::Starred,
                Some(other) => return Err(format!("plugins: unknown text mode `{other}`")),
                None => return Err("plugins: plugin text needs a text mode".into()),
            };
            let order = match document.order.as_deref() {
                Some("text") => OrderSource::Text,
                Some("timestamps") => OrderSource::Timestamps,
                Some("text_unless_test_files") => OrderSource::TextUnlessTestFiles,
                Some(other) => return Err(format!("plugins: unknown order source `{other}`")),
                None => return Err("plugins: plugin text needs an order source".into()),
            };
            Ok(PluginCapability::PluginsTxt(BethesdaPlugin::new(
                text, order,
            )))
        }
        "content_list" => {
            if document.text.is_some() || document.order.is_some() {
                return Err("plugins: content list takes no text or order".into());
            }
            if !matches!(deploy, DeployCapability::Config(_)) {
                return Err("plugins: content list requires config deployment".into());
            }
            let Some(content_key) = document.content_key else {
                return Err("plugins: content list needs a content key".into());
            };
            let Some(groundcover_key) = document.groundcover_key else {
                return Err("plugins: content list needs a groundcover key".into());
            };
            if content_key.is_empty() || groundcover_key.is_empty() {
                return Err("plugins: content list keys must not be empty".into());
            }
            Ok(PluginCapability::ContentList(ContentListSpec {
                content_key: interner.intern(&content_key),
                groundcover_key: interner.intern(&groundcover_key),
            }))
        }
        "none" => {
            if document.text.is_some()
                || document.order.is_some()
                || document.content_key.is_some()
                || document.groundcover_key.is_some()
            {
                return Err("plugins: no plugins takes no plugin fields".into());
            }
            Ok(PluginCapability::None)
        }
        other => Err(format!("plugins: unknown kind `{other}`")),
    }
}

fn build_settings(
    document: SettingsDocument,
    deploy: DeployCapability,
    interner: &mut Interner,
) -> Result<SettingsCapability, String> {
    match document.kind.as_str() {
        "ini" | "in_root" => {
            if document.filename.is_some() {
                return Err("settings: INI settings take no filename".into());
            }
            let Some(names) = document.names else {
                return Err("settings: INI settings need names".into());
            };
            if names.is_empty() {
                return Err("settings: INI settings need at least one name".into());
            }
            for name in &names {
                if !valid_file_name(name) {
                    return Err(format!("settings: invalid INI name `{name}`"));
                }
            }
            let names = interner.intern_slice(&names);
            if document.kind == "ini" {
                Ok(SettingsCapability::Ini(names))
            } else {
                Ok(SettingsCapability::InRoot(names))
            }
        }
        "config_file" => {
            if document.names.is_some() {
                return Err("settings: config-file settings take no names".into());
            }
            let Some(filename) = document.filename else {
                return Err("settings: config-file settings need a filename".into());
            };
            if !valid_file_name(&filename) {
                return Err(format!("settings: invalid config filename `{filename}`"));
            }
            let DeployCapability::Config(config) = deploy else {
                return Err("settings: config file settings require config deployment".into());
            };
            if config.file().filename() != filename {
                return Err(format!(
                    "settings: config file `{filename}` does not match deployment `{}`",
                    config.file().filename()
                ));
            }
            Ok(SettingsCapability::ConfigFile(ConfigFileSpec {
                filename: interner.intern(&filename),
            }))
        }
        "none" => {
            if document.names.is_some() || document.filename.is_some() {
                return Err("settings: no settings takes no settings fields".into());
            }
            Ok(SettingsCapability::None)
        }
        other => Err(format!("settings: unknown kind `{other}`")),
    }
}

fn build_settings_directory(
    value: &str,
    settings: SettingsCapability,
    interner: &mut Interner,
) -> Result<&'static str, String> {
    if value.trim().is_empty() {
        if matches!(settings, SettingsCapability::Ini(_)) {
            return Err("settings_directory: INI settings need a non-empty directory".into());
        }
        return Ok(interner.intern(""));
    }
    if !valid_relative(value) {
        return Err(format!("settings_directory: invalid directory `{value}`"));
    }
    Ok(interner.intern(value))
}

fn build_saves(
    document: SavesDocument,
    key: &'static str,
    interner: &mut Interner,
) -> Result<SaveCapability, String> {
    let reviewed = || -> Vec<SaveRoot> {
        BUNDLED_SAVE_PATH_DATA
            .iter()
            .filter(|record| record.game_key == key)
            .map(|record| *record.root)
            .collect()
    };
    match document.kind.as_str() {
        "documents" | "game_relative" => {
            let Some(roots) = document.roots else {
                return Err("saves: a save location needs roots".into());
            };
            if roots.is_empty() {
                return Err("saves: a save location needs at least one root".into());
            }
            let mut built = Vec::with_capacity(roots.len());
            for root in roots {
                let relative = interner.intern(&root.relative);
                let extensions = interner.intern_slice(&root.extensions);
                let root = SaveRoot::new(relative, extensions)
                    .map_err(|_| format!("saves: invalid save root `{relative}`"))?;
                built.push(root);
            }
            let built = leak(built);
            if document.kind == "documents" {
                let expected = reviewed();
                let unreviewed_fixture = expected.is_empty() && review_exempt(key);
                if built != expected.as_slice() && !unreviewed_fixture {
                    return Err("saves: Documents roots must match the reviewed save rows".into());
                }
                Ok(SaveCapability::Documents(built))
            } else {
                if !reviewed().is_empty() {
                    return Err("saves: reviewed rows are Documents, not game-relative".into());
                }
                Ok(SaveCapability::GameRelative(built))
            }
        }
        "none" => {
            if document.roots.is_some() {
                return Err("saves: no saves takes no roots".into());
            }
            if !reviewed().is_empty() {
                return Err("saves: reviewed save rows exist for this key".into());
            }
            Ok(SaveCapability::None)
        }
        other => Err(format!("saves: unknown kind `{other}`")),
    }
}

/// Only the catalogue loader tests may declare Documents roots that
/// `BUNDLED_SAVE_PATH_DATA` does not review: their one-off key is not a
/// built-in title. Shipped builds exempt nothing.
#[cfg(test)]
fn review_exempt(key: &str) -> bool {
    key == "catalogue_fixture"
}

#[cfg(not(test))]
fn review_exempt(_key: &str) -> bool {
    false
}

fn build_archives(document: ArchivesDocument) -> Result<ArchiveCapability, String> {
    match document.kind.as_str() {
        "none" => Ok(ArchiveCapability::None),
        "bsa" => Ok(ArchiveCapability::Bsa),
        "bsa_ba2" => Ok(ArchiveCapability::BsaBa2),
        "ba2_only" => Ok(ArchiveCapability::Ba2Only),
        other => Err(format!("archives: unknown kind `{other}`")),
    }
}

fn build_tools(tools: Vec<String>) -> Result<Vec<ToolKind>, String> {
    tools
        .into_iter()
        .map(|tool| match tool.as_str() {
            "skse64" => Ok(ToolKind::Skse64),
            "xedit" => Ok(ToolKind::XEdit),
            other => Err(format!("tools: unknown tool `{other}`")),
        })
        .collect()
}

fn build_installers(installers: Vec<String>) -> Result<Vec<InstallerKind>, String> {
    installers
        .into_iter()
        .map(|installer| match installer.as_str() {
            "fomod" => Ok(InstallerKind::Fomod),
            "bain" => Ok(InstallerKind::Bain),
            other => Err(format!("installers: unknown installer `{other}`")),
        })
        .collect()
}

/// A bundled key is the reviewed identity a client passes back, so it keeps
/// its declared spelling. Local definition keys stay lowercase-only; this
/// loader accepts the reviewed mixed-case built-in spellings without folding
/// any lookup.
fn valid_title_key(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn valid_relative(value: &str) -> bool {
    if value.is_empty()
        || value.starts_with('/')
        || value.starts_with('\\')
        || value.contains(':')
        || value.bytes().any(|byte| byte < 0x20)
    {
        return false;
    }
    value
        .split(|character| character == '/' || character == '\\')
        .all(|component| !component.is_empty() && component != "." && component != "..")
}

/// An install-relative file no deeper than the declared path: one or more
/// `/`-separated components, each a plain file name. No absolute prefix,
/// backslash separator, drive or empty/`.`/`..` component survives.
fn valid_nested_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.contains(':')
        && !value.bytes().any(|byte| byte < 0x20)
        && value
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
}

fn valid_file_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains(['/', '\\', ':'])
        && !value.bytes().any(|byte| byte < 0x20)
}

fn leak<T>(values: Vec<T>) -> &'static [T] {
    Box::leak(values.into_boxed_slice())
}

#[derive(Default)]
struct Interner {
    strings: HashMap<String, &'static str>,
}

impl Interner {
    fn intern(&mut self, value: &str) -> &'static str {
        if let Some(&existing) = self.strings.get(value) {
            return existing;
        }
        let leaked: &'static str = Box::leak(value.to_owned().into_boxed_str());
        self.strings.insert(value.to_owned(), leaked);
        leaked
    }

    fn intern_slice(&mut self, values: &[String]) -> &'static [&'static str] {
        let mut leaked = Vec::with_capacity(values.len());
        for value in values {
            leaked.push(self.intern(value));
        }
        leak(leaked)
    }
}
