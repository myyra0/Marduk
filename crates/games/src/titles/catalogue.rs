//! Catalogue documents are validated before their descriptors are interned.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read},
    num::NonZeroU32,
    path::Path,
    sync::{Mutex, OnceLock},
};

use marduk_core::{
    root_identity::{DataRoot, GameLayout, MarkerGroup, MarkerRoot},
    targets::RelativePath,
};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor},
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    features::{
        bethesda::{OrderSource, PluginText},
        import_layout::{self, ImportLayout, ImportLayoutSpec, RootSuffix},
        layout::LayoutMapping,
        openmw,
    },
    saves::{BUNDLED_SAVE_PATH_DATA, SaveRoot, valid_extension},
    title::{
        ArchiveCapability, BethesdaPlugin, ConfigFileSpec, ConfigFormat, ConfigSpec,
        ContentListSpec, DeployCapability, ExternalProgramSpec, GameTarget, InstallerKind,
        LaunchCapability, PluginCapability, SaveCapability, SettingsCapability, StoreSpec, Title,
        TitleSource, ToolKind,
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    name: String,
    id: String,
    preset: Preset,
    folder: String,
    exe: Option<String>,
    data: Option<String>,
    saves: Option<Saves>,
    #[serde(default, deserialize_with = "steam_id")]
    steam: Option<u32>,
    launch: Option<Launch>,
    plugins: Option<Plugins>,
    settings: Option<Settings>,
    archives: Option<Archives>,
    markers: Option<Vec<Marker>>,
    #[serde(default, deserialize_with = "import_layout_document")]
    import_layout: Option<ImportLayoutDocument>,
}

struct ImportLayoutDocument {
    rule: Option<RootSuffixKind>,
    transform: Option<String>,
    suffix: Option<String>,
    directory: Option<String>,
    lowercase: Option<bool>,
    label: Option<ImportLabel>,
}

#[derive(Clone, Copy)]
enum RootSuffixKind {
    RootSuffix,
}

#[derive(Clone, Copy)]
enum ImportLabel {
    ReframeworkLua,
    FamilyLayout,
}

impl ImportLabel {
    fn mapping(self) -> LayoutMapping {
        match self {
            Self::ReframeworkLua => LayoutMapping::ReframeworkLua,
            Self::FamilyLayout => LayoutMapping::FamilyLayout,
        }
    }
}

const IMPORT_LAYOUT_FIELDS: &[&str] = &[
    "rule",
    "transform",
    "suffix",
    "directory",
    "lowercase",
    "label",
];

impl<'de> Deserialize<'de> for ImportLayoutDocument {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ImportLayoutVisitor)
    }
}

struct ImportLayoutVisitor;

impl<'de> Visitor<'de> for ImportLayoutVisitor {
    type Value = ImportLayoutDocument;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an import layout object")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut seen = HashSet::new();
        let mut document = ImportLayoutDocument {
            rule: None,
            transform: None,
            suffix: None,
            directory: None,
            lowercase: None,
            label: None,
        };
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                return Err(de::Error::custom(format!("duplicate field `{key}`")));
            }
            let value: Value = map.next_value()?;
            if value.is_null() {
                return Err(de::Error::custom(format!("`{key}` must not be null")));
            }
            match key.as_str() {
                "rule" => {
                    document.rule = Some(parse_rule(&value).map_err(de::Error::custom)?);
                }
                "transform" => {
                    document.transform =
                        Some(parse_string("transform", &value).map_err(de::Error::custom)?);
                }
                "suffix" => {
                    document.suffix =
                        Some(parse_string("suffix", &value).map_err(de::Error::custom)?);
                }
                "directory" => {
                    document.directory =
                        Some(parse_string("directory", &value).map_err(de::Error::custom)?);
                }
                "lowercase" => {
                    document.lowercase = Some(
                        value
                            .as_bool()
                            .ok_or_else(|| de::Error::custom("`lowercase` must be a boolean"))?,
                    );
                }
                "label" => {
                    document.label = Some(parse_label(&value).map_err(de::Error::custom)?);
                }
                _ => return Err(de::Error::unknown_field(&key, IMPORT_LAYOUT_FIELDS)),
            }
        }
        match (&document.rule, &document.transform) {
            (Some(_), Some(_)) => Err(de::Error::custom(
                "declare either `rule` or `transform`, not both",
            )),
            (None, None) => Err(de::Error::custom("expected `rule` or `transform`")),
            _ => Ok(document),
        }
    }
}

fn parse_rule(value: &Value) -> Result<RootSuffixKind, String> {
    match value.as_str() {
        Some("root_suffix") => Ok(RootSuffixKind::RootSuffix),
        Some(other) => Err(format!("unknown layout rule `{other}`")),
        None => Err("`rule` must be a string".into()),
    }
}

fn parse_label(value: &Value) -> Result<ImportLabel, String> {
    match value.as_str() {
        Some("reframework_lua") => Ok(ImportLabel::ReframeworkLua),
        Some("family_layout") => Ok(ImportLabel::FamilyLayout),
        Some(other) => Err(format!("unknown label `{other}`")),
        None => Err("`label` must be a string".into()),
    }
}

fn parse_string(key: &str, value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("`{key}` must be a string"))
}

/// A present value must be an object. `Option` alone would read `null` as an
/// omission, which would silently accept a malformed declaration.
fn import_layout_document<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<ImportLayoutDocument>, D::Error> {
    ImportLayoutDocument::deserialize(input)
        .map(Some)
        .map_err(|error| serde::de::Error::custom(format!("import_layout: {error}")))
}

fn steam_id<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u32>, D::Error> {
    NonZeroU32::deserialize(input)
        .map(|id| Some(id.get()))
        .map_err(|error| serde::de::Error::custom(format!("steam: {error}")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(crate) enum Preset {
    #[serde(rename = "bethesda-classic@1")]
    BethesdaClassic,
    #[serde(rename = "bethesda-modern@1")]
    BethesdaModern,
    #[serde(rename = "openmw@1")]
    OpenMw,
    #[serde(rename = "re-engine@1")]
    ReEngine,
    #[serde(rename = "fromsoftware@1")]
    FromSoftware,
    #[serde(rename = "unity-bepinex@1")]
    UnityBepInEx,
    #[serde(rename = "unreal@1")]
    Unreal,
    #[serde(rename = "larian@1")]
    Larian,
    #[serde(rename = "plain-files@1")]
    PlainFiles,
    #[serde(rename = "data-only@1")]
    DataOnly,
}

const OPENMW_CONFIG: ConfigFileSpec = ConfigFileSpec {
    filename: "openmw.cfg",
};
const OPENMW_CONTENT: ContentListSpec = ContentListSpec {
    content_key: "content",
    groundcover_key: "groundcover",
};

impl Preset {
    fn deploy(self) -> DeployCapability {
        match self {
            Self::OpenMw => DeployCapability::Config(ConfigSpec {
                file: OPENMW_CONFIG,
                format: ConfigFormat::OpenMw,
            }),
            Self::DataOnly => DeployCapability::None,
            _ => DeployCapability::Files,
        }
    }

    fn data(self) -> &'static str {
        match self {
            Self::BethesdaClassic | Self::BethesdaModern => "Data",
            Self::OpenMw => "Data Files",
            _ => "install",
        }
    }

    fn launch(self, exe: Option<&'static str>) -> LaunchCapability {
        match self {
            Self::OpenMw => LaunchCapability::ExternalProgram(ExternalProgramSpec {
                config_arguments: openmw::CONFIG_DIRECTORY_ARGS,
            }),
            Self::DataOnly => LaunchCapability::None,
            _ => exe.map_or(LaunchCapability::None, LaunchCapability::InRoot),
        }
    }

    fn plugins(self) -> PluginCapability {
        match self {
            Self::BethesdaClassic => PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Timestamps,
            )),
            Self::BethesdaModern => PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::Starred,
                OrderSource::Text,
            )),
            Self::OpenMw => PluginCapability::ContentList(OPENMW_CONTENT),
            _ => PluginCapability::None,
        }
    }

    fn archives(self) -> ArchiveCapability {
        match self {
            Self::BethesdaClassic | Self::BethesdaModern | Self::OpenMw => ArchiveCapability::Bsa,
            _ => ArchiveCapability::None,
        }
    }

    fn behaviour(self) -> &'static dyn crate::behaviour::GameBehaviour {
        let tag = match self {
            Self::BethesdaClassic => "bethesda_classic",
            Self::BethesdaModern => "bethesda_modern",
            Self::OpenMw => "openmw",
            Self::ReEngine => "re_engine_invalidation",
            Self::FromSoftware => "fromsoftware_me3",
            Self::UnityBepInEx => "bepinex",
            Self::Unreal => "ue5",
            Self::Larian => "larian_bg3",
            Self::PlainFiles => "plain_files",
            Self::DataOnly => "data_only",
        };
        crate::behaviour::lookup_behaviour(tag).expect("registered behaviour plug")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct Marker {
    root: Root,
    any_of: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Root {
    Install,
    Data,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Launch {
    InRoot { program: String },
    ExternalProgram {},
    None {},
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Plugins {
    PluginsTxt {
        text: Text,
        order: Order,
    },
    ContentList {
        content_key: String,
        groundcover_key: String,
    },
    None {},
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Text {
    ActiveOnly,
    Starred,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Order {
    Text,
    Timestamps,
    TextUnlessTestFiles,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Settings {
    Ini {
        directory: String,
        names: Vec<String>,
    },
    InRoot {
        names: Vec<String>,
    },
    ConfigFile {
        filename: String,
    },
    None {},
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Saves {
    Documents { roots: Vec<SaveDocument> },
    GameRelative { roots: Vec<SaveDocument> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveDocument {
    relative: String,
    extensions: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Archives {
    Bsa,
    BsaBa2,
    Ba2Only,
    None,
}

// Enough for a title with many overrides while bounding reads of user files.
const MAX_DOCUMENT_BYTES: usize = 64 * 1024;

pub(super) fn load_catalogue(sources: &[(&str, &str)]) -> Result<Box<[Title]>, String> {
    let mut interner = Interner::default();
    let mut seen = HashSet::new();
    sources
        .iter()
        .map(|(filename, json)| {
            let (document, import_layout) = parse(filename, json, TitleSource::Builtin)?;
            if !seen.insert(document.id.to_ascii_lowercase()) {
                return Err(format!("{filename}: duplicate id `{}`", document.id));
            }
            Ok(document.expand(TitleSource::Builtin, &mut interner, import_layout))
        })
        .collect()
}

#[derive(Default)]
pub struct UserCatalogue {
    titles: Vec<&'static Title>,
    issues: Vec<String>,
}

impl UserCatalogue {
    pub fn titles(&self) -> &[&'static Title] {
        &self.titles
    }

    pub fn issues(&self) -> &[String] {
        &self.issues
    }
}

/// Read `<app-data>/games` without creating it. Individual refusals are reported
/// without dropping other files. The resulting descriptors are catalogue metadata.
pub fn load_user_catalogue(app_data: &Path) -> UserCatalogue {
    let mut result = UserCatalogue::default();
    let entries = match fs::read_dir(app_data.join("games")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return result,
        Err(error) => {
            result.issues.push(format!("games: {error}"));
            return result;
        }
    };
    let mut files = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry)
                if Path::new(&entry.file_name())
                    .extension()
                    .is_some_and(|ext| ext == "json") =>
            {
                files.push(entry);
            }
            Ok(_) => {}
            Err(error) => result.issues.push(format!("games: {error}")),
        }
    }
    files.sort_by_key(fs::DirEntry::file_name);
    let bundled: HashSet<_> = super::registered_titles()
        .iter()
        .map(|title| title.key().to_ascii_lowercase())
        .collect();
    let mut seen = HashSet::new();
    for file in files {
        match read_user(&file, &bundled, &mut seen) {
            Ok(title) => result.titles.push(title),
            Err(error) => result.issues.push(error),
        }
    }
    result
}

fn read_user(
    file: &fs::DirEntry,
    bundled: &HashSet<String>,
    seen: &mut HashSet<String>,
) -> Result<&'static Title, String> {
    let name = file.file_name();
    let filename = name
        .to_str()
        .ok_or_else(|| format!("{name:?}: invalid filename"))?;
    let error = |error: io::Error| format!("{filename}: {error}");
    if !file.file_type().map_err(error)?.is_file() {
        return Err(format!("{filename}: expected a regular file"));
    }
    let mut json = String::new();
    File::open(file.path())
        .map_err(error)?
        .take((MAX_DOCUMENT_BYTES + 1) as u64)
        .read_to_string(&mut json)
        .map_err(error)?;
    let (document, import_layout) = parse(filename, &json, TitleSource::User)?;
    let id = document.id.to_ascii_lowercase();
    if bundled.contains(&id) {
        return Err(format!("{filename}: id shadows a bundled title"));
    }
    if !seen.insert(id) {
        return Err(format!("{filename}: duplicate id `{}`", document.id));
    }
    let cache = USERS.get_or_init(|| Mutex::new(UserCache::default()));
    let mut cache = cache.lock().expect("catalogue interner poisoned");
    let digest = Sha256::digest(json.as_bytes()).into();
    let UserCache { titles, interner } = &mut *cache;
    Ok(*titles.entry(digest).or_insert_with(|| {
        Box::leak(Box::new(document.expand(
            TitleSource::User,
            interner,
            import_layout,
        )))
    }))
}

static USERS: OnceLock<Mutex<UserCache>> = OnceLock::new();

#[derive(Default)]
struct UserCache {
    titles: HashMap<[u8; 32], &'static Title>,
    interner: Interner,
}

fn parse(
    filename: &str,
    json: &str,
    source: TitleSource,
) -> Result<(Document, Option<ImportLayoutSpec>), String> {
    if json.len() > MAX_DOCUMENT_BYTES {
        return Err(format!(
            "{filename}: document exceeds {MAX_DOCUMENT_BYTES} bytes"
        ));
    }
    let document: Document =
        serde_json::from_str(json).map_err(|error| format!("{filename}: {error}"))?;
    let import_layout = document
        .validate(filename, source)
        .map_err(|error| format!("{filename}: {error}"))?;
    Ok((document, import_layout))
}

impl Document {
    fn validate(
        &self,
        filename: &str,
        source: TitleSource,
    ) -> Result<Option<ImportLayoutSpec>, String> {
        if !self
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !is_name(&self.id)
        {
            return Err("id: expected a portable title id".into());
        }
        if filename.strip_suffix(".json") != Some(self.id.as_str()) {
            return Err(format!("filename must be `{}.json`", self.id));
        }
        if self.name.trim().is_empty() {
            return Err("name: must not be blank".into());
        }
        if !is_name(&self.folder) {
            return Err("folder: expected a relative install folder name".into());
        }
        if self.data.as_deref().is_some_and(|path| !is_path(path)) {
            return Err("data: expected `install` or a relative folder".into());
        }
        if self.exe.as_deref().is_some_and(|path| !is_path(path)) {
            return Err("exe: expected a relative executable path".into());
        }
        match &self.markers {
            None if self.exe.is_none() => return Err("markers: required when exe is absent".into()),
            Some(groups)
                if groups.is_empty()
                    || groups.iter().any(|group| {
                        group.any_of.is_empty() || group.any_of.iter().any(|path| !is_path(path))
                    }) =>
            {
                return Err("markers: expected nonempty groups of relative paths".into());
            }
            _ => {}
        }
        let config = matches!(self.preset, Preset::OpenMw);
        match &self.launch {
            Some(Launch::InRoot { program }) if !is_path(program) => {
                return Err("launch: invalid relative program".into());
            }
            Some(Launch::InRoot { .. }) if config || matches!(self.preset, Preset::DataOnly) => {
                return Err("launch: an in-root program requires a file-deploy preset".into());
            }
            Some(Launch::ExternalProgram {}) if !config => {
                return Err("launch: external program requires config deployment".into());
            }
            _ => {}
        }
        if let Some(Plugins::ContentList {
            content_key,
            groundcover_key,
        }) = &self.plugins
            && (!config
                || content_key != OPENMW_CONTENT.content_key
                || groundcover_key != OPENMW_CONTENT.groundcover_key)
        {
            return Err("plugins: unsupported content list keys or preset".into());
        }
        match &self.settings {
            Some(Settings::Ini { directory, names })
                if !is_name(directory) || !ini_names(names) =>
            {
                return Err("settings: expected an INI directory and file names".into());
            }
            Some(Settings::InRoot { names }) if !ini_names(names) => {
                return Err("settings: expected INI file names".into());
            }
            Some(Settings::ConfigFile { filename })
                if !config || filename != OPENMW_CONFIG.filename =>
            {
                return Err("settings: config filename must match the preset".into());
            }
            _ => {}
        }
        let import_layout = self
            .import_layout
            .as_ref()
            .map(|value| self.validate_import_layout(value, source))
            .transpose()?;
        self.validate_saves(source)?;
        Ok(import_layout)
    }

    fn validate_import_layout(
        &self,
        value: &ImportLayoutDocument,
        source: TitleSource,
    ) -> Result<ImportLayoutSpec, String> {
        if source != TitleSource::Builtin {
            return Err("import_layout: bundled titles only".into());
        }
        let effective_data = self.data.as_deref().unwrap_or_else(|| self.preset.data());
        match (value.rule, value.transform.as_deref()) {
            (Some(RootSuffixKind::RootSuffix), None) => {
                let suffix = value
                    .suffix
                    .as_deref()
                    .ok_or_else(|| "import_layout: `suffix` is required".to_string())?;
                let directory = value
                    .directory
                    .as_deref()
                    .ok_or_else(|| "import_layout: `directory` is required".to_string())?;
                let lowercase = value
                    .lowercase
                    .ok_or_else(|| "import_layout: `lowercase` is required".to_string())?;
                let label = value
                    .label
                    .ok_or_else(|| "import_layout: `label` is required".to_string())?;
                import_layout::root_suffix_spec(
                    suffix,
                    directory,
                    lowercase,
                    label.mapping(),
                    effective_data,
                )
            }
            (None, Some(token)) => {
                if value.suffix.is_some()
                    || value.directory.is_some()
                    || value.lowercase.is_some()
                    || value.label.is_some()
                {
                    return Err("import_layout: a transform accepts no other fields".into());
                }
                import_layout::resolve_transform(token, source, self.preset, effective_data)
                    .map(ImportLayoutSpec::Named)
            }
            (Some(_), Some(_)) => {
                Err("import_layout: declare either `rule` or `transform`, not both".into())
            }
            (None, None) => Err("import_layout: expected `rule` or `transform`".into()),
        }
    }

    fn validate_saves(&self, source: TitleSource) -> Result<(), String> {
        let (documents, roots) = match &self.saves {
            Some(Saves::Documents { roots }) => (true, roots.as_slice()),
            Some(Saves::GameRelative { roots }) => (false, roots.as_slice()),
            None => (false, &[][..]),
        };
        if self.saves.is_some()
            && (roots.is_empty()
                || roots.iter().any(|root| {
                    !is_path(&root.relative)
                        || root.extensions.is_empty()
                        || root.extensions.iter().any(|ext| !valid_extension(ext))
                }))
        {
            return Err("saves: invalid save roots or extensions".into());
        }
        if source == TitleSource::Builtin {
            let reviewed: Vec<_> = BUNDLED_SAVE_PATH_DATA
                .iter()
                .filter(|record| record.game_key == self.id)
                .map(|record| record.root)
                .collect();
            let matches_review = if documents {
                reviewed.len() == roots.len()
                    && reviewed.iter().zip(roots).all(|(known, declared)| {
                        known.relative == declared.relative
                            && known
                                .extensions
                                .iter()
                                .copied()
                                .eq(declared.extensions.iter().map(String::as_str))
                    })
            } else {
                reviewed.is_empty()
            };
            if !matches_review {
                return Err("saves: Documents roots must match the reviewed save rows".into());
            }
        }
        Ok(())
    }

    fn expand(
        &self,
        source: TitleSource,
        interner: &mut Interner,
        import_layout: Option<ImportLayoutSpec>,
    ) -> Title {
        let exe = self.exe.as_deref().map(|exe| interner.intern(exe));
        let launch = match &self.launch {
            Some(Launch::InRoot { program }) => LaunchCapability::InRoot(interner.intern(program)),
            Some(Launch::ExternalProgram {}) => Preset::OpenMw.launch(exe),
            Some(Launch::None {}) => LaunchCapability::None,
            None => self.preset.launch(exe),
        };
        let plugins = match &self.plugins {
            Some(Plugins::PluginsTxt { text, order }) => {
                PluginCapability::PluginsTxt(BethesdaPlugin::new(
                    match text {
                        Text::ActiveOnly => PluginText::ActiveOnly,
                        Text::Starred => PluginText::Starred,
                    },
                    match order {
                        Order::Text => OrderSource::Text,
                        Order::Timestamps => OrderSource::Timestamps,
                        Order::TextUnlessTestFiles => OrderSource::TextUnlessTestFiles,
                    },
                ))
            }
            Some(Plugins::ContentList { .. }) => PluginCapability::ContentList(OPENMW_CONTENT),
            Some(Plugins::None {}) => PluginCapability::None,
            None => self.preset.plugins(),
        };
        let (settings, settings_directory) = match (&self.settings, self.preset) {
            (Some(Settings::Ini { directory, names }), _) => (
                SettingsCapability::Ini(interner.intern_slice(names)),
                interner.intern(directory),
            ),
            (Some(Settings::InRoot { names }), _) => {
                (SettingsCapability::InRoot(interner.intern_slice(names)), "")
            }
            (Some(Settings::ConfigFile { .. }) | None, Preset::OpenMw) => {
                (SettingsCapability::ConfigFile(OPENMW_CONFIG), "OpenMW")
            }
            _ => (SettingsCapability::None, ""),
        };
        let data = match self.data.as_deref().unwrap_or_else(|| self.preset.data()) {
            "install" => DataRoot::Install,
            name => DataRoot::Child(interner.intern(name)),
        };
        let markers = match &self.markers {
            Some(groups) => leak(
                groups
                    .iter()
                    .map(|group| MarkerGroup {
                        root: match group.root {
                            Root::Install => MarkerRoot::Install,
                            Root::Data => MarkerRoot::Data,
                        },
                        any_of: interner.intern_slice(&group.any_of),
                    })
                    .collect(),
            ),
            None => leak(vec![MarkerGroup::install(leak(vec![
                exe.expect("validated marker"),
            ]))]),
        };
        let import_layout = import_layout.map(|spec| match spec {
            ImportLayoutSpec::RootSuffix {
                suffix,
                directory,
                lowercase,
                label,
            } => ImportLayout::RootSuffix {
                rule: RootSuffix {
                    suffix: interner.intern(&suffix),
                    directory: interner.intern(&directory),
                    lowercase,
                },
                label,
            },
            ImportLayoutSpec::Named(transform) => ImportLayout::Named(transform),
        });
        let stores = self.stores(source);
        let key = interner.intern(&self.id);
        let (tools, installers): (&[_], &[_]) = match (source, key) {
            (TitleSource::Builtin, "skyrim_se") => (
                &[ToolKind::Skse64, ToolKind::XEdit],
                &[InstallerKind::Fomod, InstallerKind::Bain],
            ),
            (TitleSource::Builtin, super::MORROWIND_OPENMW_KEY) => {
                (&[], &[InstallerKind::Fomod, InstallerKind::Bain])
            }
            _ => (&[], &[]),
        };
        Title {
            key,
            display_name: interner.intern(&self.name),
            source,
            folder: Some(interner.intern(&self.folder)),
            steam_identity: self.steam,
            stores: leak(stores),
            layout: GameLayout { data, markers },
            installation_target: match launch {
                LaunchCapability::InRoot(program) => target(program),
                _ => exe.map_or(GameTarget::Windows, target),
            },
            deploy: self.preset.deploy(),
            launch,
            plugins,
            settings,
            settings_directory,
            saves: match &self.saves {
                Some(Saves::Documents { roots }) => {
                    SaveCapability::Documents(interner.intern_saves(roots))
                }
                Some(Saves::GameRelative { roots }) => {
                    SaveCapability::GameRelative(interner.intern_saves(roots))
                }
                None => SaveCapability::None,
            },
            archives: match self.archives {
                Some(Archives::Bsa) => ArchiveCapability::Bsa,
                Some(Archives::BsaBa2) => ArchiveCapability::BsaBa2,
                Some(Archives::Ba2Only) => ArchiveCapability::Ba2Only,
                Some(Archives::None) => ArchiveCapability::None,
                None => self.preset.archives(),
            },
            tools,
            installers,
            import_layout,
            behaviour: self.preset.behaviour(),
        }
    }

    fn stores(&self, source: TitleSource) -> Vec<StoreSpec> {
        // The reviewed store lanes predate catalogue v2. Steam identity does
        // not promote held editions or qualify manual selection by itself.
        match (source, self.id.as_str(), self.steam) {
            (_, _, None) | (TitleSource::Builtin, "nehrim" | "graveyard_keeper_2", _) => {
                vec![StoreSpec::Manual]
            }
            (TitleSource::Builtin, "fallout3" | "fallout3goty", Some(id)) => {
                vec![StoreSpec::Steam(id)]
            }
            (TitleSource::Builtin, "falloutnv", Some(22380)) => {
                vec![
                    StoreSpec::Steam(22380),
                    StoreSpec::Steam(22490),
                    StoreSpec::Manual,
                ]
            }
            (TitleSource::Builtin, "fallout76" | "starfield", Some(id)) => {
                vec![StoreSpec::Steam(id), StoreSpec::Manual]
            }
            (TitleSource::Builtin, _, Some(id))
                if matches!(
                    self.preset,
                    Preset::BethesdaClassic | Preset::BethesdaModern | Preset::OpenMw
                ) =>
            {
                vec![StoreSpec::Steam(id), StoreSpec::Manual]
            }
            (_, _, Some(id)) => vec![StoreSpec::Steam(id)],
        }
    }
}

fn ini_names(names: &[String]) -> bool {
    !names.is_empty() && names.iter().all(|name| is_name(name))
}

fn is_name(value: &str) -> bool {
    !value.contains('/') && is_path(value)
}

fn is_path(value: &str) -> bool {
    RelativePath::parse(value).is_ok()
}

fn target(program: &str) -> GameTarget {
    let extension = Path::new(program).extension().and_then(|ext| ext.to_str());
    if extension.is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        GameTarget::Windows
    } else {
        GameTarget::Native
    }
}

fn leak<T>(values: Vec<T>) -> &'static [T] {
    Box::leak(values.into_boxed_slice())
}

#[derive(Default)]
struct Interner {
    strings: HashSet<&'static str>,
}

impl Interner {
    fn intern(&mut self, value: &str) -> &'static str {
        if let Some(&existing) = self.strings.get(value) {
            return existing;
        }
        let value: &'static str = Box::leak(value.to_owned().into_boxed_str());
        self.strings.insert(value);
        value
    }

    fn intern_slice(&mut self, values: &[String]) -> &'static [&'static str] {
        leak(values.iter().map(|value| self.intern(value)).collect())
    }

    fn intern_saves(&mut self, roots: &[SaveDocument]) -> &'static [SaveRoot] {
        leak(
            roots
                .iter()
                .map(|root| SaveRoot {
                    relative: self.intern(&root.relative),
                    extensions: self.intern_slice(&root.extensions),
                })
                .collect(),
        )
    }
}
