//! The frozen client wire vocabulary.
//!
//! Request operation names, the request/envelope pair, the stable error codes
//! and every response DTO clients decode live here. Handlers, engine state and
//! the request argument shapes stay in the crate root.

use schemars::JsonSchema;
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use crate::ModeMatrix;
pub use marduk_games::title::TitleSource as GameCatalogSource;
use marduk_games::title::{
    ArchiveCapability, DeployCapability, LaunchCapability, PluginCapability, SaveCapability,
    SettingsCapability, Title,
};

/// Request operation names. These are internal wire names, not CLI verbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Setup,
    Status,
    Games,
    ScanInstallations,
    ListInstallations,
    SelectInstallation,
    GameReconfigurePreview,
    GameReconfigureApply,
    ImportPreview,
    ImportApply,
    ReinstallPreview,
    ImportDiscard,
    Order,
    ListProfiles,
    ProfileView,
    SelectProfile,
    CreateProfile,
    CopyProfile,
    EditProfile,
    RemoveProfile,
    EditModlist,
    GroupPreview,
    GroupApply,
    ProfileTransferPreview,
    ProfileTransferApply,
    PluginView,
    PluginEdit,
    LightFlagsPreview,
    LightFlagsApply,
    GroundcoverView,
    GroundcoverEdit,
    ArchiveView,
    FileIndex,
    FileMapExport,
    FileMutationPreview,
    FileMutationApply,
    FilePreview,
    DeployPreview,
    DeployApply,
    Restore,
    Recover,
    Operation,
    LaunchPreview,
    LaunchApply,
    LaunchStatus,
    LaunchList,
    LaunchCleanup,
    LaunchDiscard,
    LaunchTools,
    LaunchToolAdd,
    OutputList,
    OutputPromotePreview,
    OutputPromoteApply,
    OverwriteList,
    OverwriteChangePreview,
    OverwriteChangeApply,
    ToolPreview,
    ToolApply,
    LocalWizardPreview,
    LocalWizardApply,
    OpenFolder,
    InstallerOpen,
    InstallerGet,
    InstallerUpdate,
    InstallerResume,
    InstallerPreview,
    InstallerApply,
    InstallerClose,
    SaveLocations,
    SaveEntries,
    SaveChangePreview,
    SaveChangeApply,
    SupportSnapshot,
    SupportExportPreview,
    SupportExportApply,
    SupportExports,
    SupportClear,
}

/// One client request: `{op,args}`. Each handler decodes only its own args.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub op: Op,
    #[serde(default = "empty_args")]
    pub args: Value,
}

impl Request {
    pub fn new(op: Op, args: Value) -> Self {
        Self { op, args }
    }
}

fn empty_args() -> Value {
    Value::Object(serde_json::Map::new())
}

/// Stable wire result. Exactly one envelope per invocation.
#[derive(Clone, Debug)]
pub enum Envelope<T> {
    Ok { result: T },
    Error { error: WireError },
}

impl<T: Serialize> Serialize for Envelope<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        match self {
            Self::Ok { result } => {
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("result", result)?;
            }
            Self::Error { error } => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("error", error)?;
            }
        }
        map.end()
    }
}

impl<T> Envelope<T> {
    pub fn ok(result: T) -> Self {
        Self::Ok { result }
    }

    pub fn error(error: WireError) -> Self {
        Self::Error { error }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok { .. })
    }
}

/// Stable client error codes. The strings are part of the client contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
pub enum Code {
    InvalidRequest,
    InvalidName,
    InvalidOrder,
    MissingPrerequisite,
    StalePlan,
    MemberNotFound,
    Busy,
    UnknownImport,
    ImportNotPrepared,
    StageChanged,
    StageUnavailable,
    Storage,
    UnsupportedCatalog,
    InvalidContainer,
    UnsupportedContainer,
    DuplicateRawName,
    UnsupportedEntry,
    UnsafeName,
    ConflictingNames,
    LimitExceeded,
    CorruptEntry,
    MissingEntry,
    InvalidPath,
    UnsupportedInstaller,
    MissingInput,
    StaleDraft,
    OptionUnavailable,
    TargetCollision,
    TargetUnavailable,
    UnsupportedTarget,
    ActiveDeployment,
    RecoveryConflict,
    UnknownOperation,
    NoActiveDeployment,
    LaunchFailed,
    ToolFailed,
    Io,
    InvalidProfileFile,
    ProfileLocked,
    ProfileInUse,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "InvalidRequest",
            Self::InvalidName => "InvalidName",
            Self::InvalidOrder => "InvalidOrder",
            Self::MissingPrerequisite => "MissingPrerequisite",
            Self::StalePlan => "StalePlan",
            Self::MemberNotFound => "MemberNotFound",
            Self::Busy => "Busy",
            Self::UnknownImport => "UnknownImport",
            Self::ImportNotPrepared => "ImportNotPrepared",
            Self::StageChanged => "StageChanged",
            Self::StageUnavailable => "StageUnavailable",
            Self::Storage => "Storage",
            Self::UnsupportedCatalog => "UnsupportedCatalog",
            Self::InvalidContainer => "InvalidContainer",
            Self::UnsupportedContainer => "UnsupportedContainer",
            Self::DuplicateRawName => "DuplicateRawName",
            Self::UnsupportedEntry => "UnsupportedEntry",
            Self::UnsafeName => "UnsafeName",
            Self::ConflictingNames => "ConflictingNames",
            Self::LimitExceeded => "LimitExceeded",
            Self::CorruptEntry => "CorruptEntry",
            Self::MissingEntry => "MissingEntry",
            Self::InvalidPath => "InvalidPath",
            Self::UnsupportedInstaller => "UnsupportedInstaller",
            Self::MissingInput => "MissingInput",
            Self::StaleDraft => "StaleDraft",
            Self::OptionUnavailable => "OptionUnavailable",
            Self::TargetCollision => "TargetCollision",
            Self::TargetUnavailable => "TargetUnavailable",
            Self::UnsupportedTarget => "UnsupportedTarget",
            Self::ActiveDeployment => "ActiveDeployment",
            Self::RecoveryConflict => "RecoveryConflict",
            Self::UnknownOperation => "UnknownOperation",
            Self::NoActiveDeployment => "NoActiveDeployment",
            Self::LaunchFailed => "LaunchFailed",
            Self::ToolFailed => "ToolFailed",
            Self::Io => "Io",
            Self::InvalidProfileFile => "InvalidProfileFile",
            Self::ProfileLocked => "ProfileLocked",
            Self::ProfileInUse => "ProfileInUse",
        }
    }
}

impl Serialize for Code {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The only detail shapes the client contract permits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Detail {
    Index { index: usize },
    Pair { first: usize, second: usize },
    Kind { kind: LimitKindDto },
    Reason { reason: ReasonDto },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum LimitKindDto {
    ArchiveBytes,
    DirectoryBytes,
    Entries,
    FileBytes,
    TotalBytes,
    DecoderMemory,
    /// Image source bytes: a loose file or one packed member.
    ImageBytes,
    /// Normalized preview image output.
    PreviewBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ReasonDto {
    MissingParent,
    AmbiguousName,
    OutsideBoundary,
    ObjectKind,
    Metadata,
    Sharing,
    Configuration,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WireError {
    pub code: Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
    /// Human-readable context for the typed refusal, such as the owning
    /// catalog root of a foreign deployment marker. Clients show it beside
    /// the stable code; they never branch on its wording.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl WireError {
    pub fn new(code: Code) -> Self {
        Self {
            code,
            detail: None,
            message: None,
        }
    }

    pub fn with_detail(code: Code, detail: Detail) -> Self {
        Self {
            code,
            detail: Some(detail),
            message: None,
        }
    }

    pub fn with_message(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            detail: None,
            message: Some(message.into()),
        }
    }
}

pub type Blocker = WireError;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub mod_id: String,
    pub enabled: bool,
    pub display_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub revision: String,
    pub members: Vec<Member>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Availability {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocker: Option<Blocker>,
}

/// One user catalogue file the reader refused. Only the file name is carried,
/// never the directory that contains it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueIssue {
    pub file: String,
    pub reason: String,
}

/// A catalogue entry, not an observation of an installation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-closed" = true), extend("x-marduk-field" = "game"))]
pub struct GameCapabilities {
    pub key: String,
    pub display_name: String,
    #[schemars(schema_with = "game_catalog_source_schema")]
    pub source: GameCatalogSource,
    pub deploy: GameDeployKind,
    pub launch: GameLaunchKind,
    pub plugin: GamePluginKind,
    pub settings: GameSettingsKind,
    pub save: GameSaveKind,
    pub archive: GameArchiveKind,
    pub availability: GameCatalogAvailability,
}

/// Expands one variant list into both the slice the schema walks and the
/// exhaustive token match. A new variant makes the match non-exhaustive, and
/// the single edit to this list adds it to the slice at the same time.
macro_rules! game_catalog_sources {
    ($($variant:path),+ $(,)?) => {
        const GAME_CATALOG_SOURCES: &[GameCatalogSource] = &[$($variant),+];

        fn game_catalog_source_token(source: GameCatalogSource) -> Value {
            match source {
                $($variant => {
                    serde_json::to_value(source).expect("catalog source serializes")
                })+
            }
        }
    };
}

game_catalog_sources!(GameCatalogSource::Builtin, GameCatalogSource::User);

/// `TitleSource` belongs to the game catalogue and carries no schema derive, so
/// its wire tokens come from the variants' own serialization rather than a
/// second spelling of the enum.
fn game_catalog_source_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let tokens: Vec<Value> = GAME_CATALOG_SOURCES
        .iter()
        .copied()
        .map(game_catalog_source_token)
        .collect();
    serde_json::json!({ "type": "string", "enum": tokens })
        .try_into()
        .expect("schema object")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameDeployKind {
    Files,
    Config,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameLaunchKind {
    InRoot,
    ExternalProgram,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GamePluginKind {
    PluginsTxt,
    ContentList,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameSettingsKind {
    Ini,
    ConfigFile,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameSaveKind {
    Documents,
    GameRelative,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameArchiveKind {
    Bsa,
    BsaBa2,
    /// BA2 containers only, with no BSA admission.
    Ba2,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameCatalogAvailability {
    NotEvaluated,
}

impl From<&Title> for GameCapabilities {
    fn from(title: &Title) -> Self {
        Self {
            key: title.key().to_owned(),
            display_name: title.display_name().to_owned(),
            source: title.source(),
            deploy: match title.deploy() {
                DeployCapability::Files => GameDeployKind::Files,
                DeployCapability::Config(_) => GameDeployKind::Config,
                DeployCapability::None => GameDeployKind::None,
            },
            launch: match title.launch() {
                LaunchCapability::InRoot(_) => GameLaunchKind::InRoot,
                LaunchCapability::ExternalProgram(_) => GameLaunchKind::ExternalProgram,
                LaunchCapability::None => GameLaunchKind::None,
            },
            plugin: match title.plugins() {
                PluginCapability::PluginsTxt(_) => GamePluginKind::PluginsTxt,
                PluginCapability::ContentList(_) => GamePluginKind::ContentList,
                PluginCapability::None => GamePluginKind::None,
            },
            settings: match title.settings() {
                SettingsCapability::Ini(_) | SettingsCapability::InRoot(_) => GameSettingsKind::Ini,
                SettingsCapability::ConfigFile(_) => GameSettingsKind::ConfigFile,
                SettingsCapability::None => GameSettingsKind::None,
            },
            save: match title.saves() {
                SaveCapability::Documents(_) => GameSaveKind::Documents,
                SaveCapability::GameRelative(_) => GameSaveKind::GameRelative,
                SaveCapability::None => GameSaveKind::None,
            },
            archive: match title.archives() {
                ArchiveCapability::Bsa => GameArchiveKind::Bsa,
                ArchiveCapability::BsaBa2 => GameArchiveKind::BsaBa2,
                ArchiveCapability::Ba2Only => GameArchiveKind::Ba2,
                ArchiveCapability::None => GameArchiveKind::None,
            },
            availability: GameCatalogAvailability::NotEvaluated,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    pub label: String,
}

/// One installation a scan may select. The handle, not the path, is the input.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "candidate"))]
pub struct InstallationCandidate {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub selection_id: String,
    pub game_key: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScanIssueKind {
    Unreadable,
    InvalidMetadata,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallationIssue {
    pub label: String,
    pub kind: ScanIssueKind,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "scan"))]
pub struct InstallationScan {
    pub candidates: Vec<InstallationCandidate>,
    pub issues: Vec<InstallationIssue>,
}

/// One registration in the ordered list. `settings.available` means the paths
/// were identified, not that they are qualified for a write.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "installation"))]
pub struct ListedInstallation {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    pub game_key: String,
    pub label: String,
    pub selected: bool,
    pub target: Availability,
    pub settings: Availability,
    /// Opaque revision of the recorded binding; pass it as `at` to a
    /// reconfiguration review.
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub revision: String,
}

/// The reviewed installation change. A rebind resolves to the same physical
/// game/data pair and never moves bytes; a relocation copies into a new owned
/// destination and publishes the record last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReconfigureKind {
    Rebind,
    Relocate,
    Replace,
}

/// The exact reviewed source tree a relocation copies. `sha256` is the
/// lowercase digest over the manifest entries sorted by path; apply refuses
/// when the source or destination no longer matches it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "manifest"))]
pub struct ReconfigureManifest {
    pub files: usize,
    pub bytes: u64,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub sha256: String,
}

/// One reviewed installation change. Preview binds the recorded binding and
/// the destination identity; apply is bound to this exact review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "reconfigure"))]
pub struct ReconfigurePreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    /// The recorded binding revision this review was made against.
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub at: String,
    pub kind: ReconfigureKind,
    pub current_label: String,
    pub destination_label: String,
    pub game_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<ReconfigureManifest>,
    /// A relocation never removes the accepted source; cleanup is separate.
    pub source_kept: bool,
}

/// The record after publication, with the revision a later review must use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "reconfigure"))]
pub struct ReconfigureResult {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub at: String,
    pub kind: ReconfigureKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<ReconfigureManifest>,
    pub source_kept: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Retained {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub operation_id: String,
    pub ordinal: u32,
    pub direction: Direction,
    pub slot: Slot,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Forward,
    Undo,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    Original,
    Step,
    Displaced,
    /// Detection-only location positively observed during recovery. It is a
    /// report location, never a publication destination.
    Alternate,
    Stage,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Deploy,
    Restore,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    pub kind: Kind,
    #[schemars(extend("x-marduk-parser" = "oneOf:PHASES"))]
    pub phase: String,
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-required" = true))]
    pub generation_id: Option<String>,
    #[schemars(extend("x-marduk-required" = true))]
    pub blocker: Option<Blocker>,
    pub retained: Vec<Retained>,
    /// Retained bytes with their role and operation-owned location.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_files: Vec<RetainedFile>,
    /// Recorded INI save-back attempts for a settings restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captures: Vec<CaptureView>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AvailabilitySet {
    pub target: Availability,
    pub import: Availability,
    pub deploy: Availability,
    pub restore: Availability,
}

/// What the one startup reconciliation did. It is computed when the
/// [`Workspace`] opens and never rerun per status load.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Reconciliation {
    /// Imports whose abandoned private snapshot was reclaimed at this open.
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub reclaimed: Vec<String>,
    /// Imports left untouched because the catalog could not prove them.
    pub quarantined: Vec<QuarantinedLeftover>,
    /// Number of entries in [`Self::quarantined`], for a count-only display.
    pub quarantined_count: usize,
}

/// One leftover import that reconciliation left in place. `reason` is a stable
/// token; clients may display it but never parse its prose.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuarantinedLeftover {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:QUARANTINE_REASONS"))]
    pub reason: String,
}

/// The catalog root a readable deployment marker records.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentInfo {
    pub owner: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "status"))]
pub struct WorkspaceStatus {
    #[schemars(extend("x-marduk-required" = true))]
    pub installation: Option<Installation>,
    /// The selected profile's mod projection, or `null` when the installation is
    /// unconfigured or the selected profile is unreadable (`profileError`).
    #[schemars(extend("x-marduk-required" = true))]
    pub profile: Option<Snapshot>,
    /// Why the selected profile could not be read. It never blocks Restore,
    /// Recover, operation reads or launch cleanup.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "parseProfileError"), extend("x-marduk-always" = true))]
    pub profile_error: Option<WireError>,
    /// The profile the active generation was deployed from, independent of the
    /// current selection.
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-required" = true))]
    pub active_profile_id: Option<String>,
    pub availability: AvailabilitySet,
    /// The supported mode matrix for this platform and the selected game. A
    /// game with no such route reports its mode as absent, exactly as a platform
    /// without one does. Clients show this instead of a method picker; Copy
    /// never appears here.
    pub modes: ModeMatrix,
    #[schemars(extend("x-marduk-required" = true))]
    pub pending: Option<Operation>,
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-required" = true))]
    pub active_generation_id: Option<String>,
    /// The selected installation's recorded launches that are not fully
    /// settled, so a client can offer Discard and Cleanup without guessing an
    /// id. Empty when nothing is outstanding.
    pub unresolved_launches: Vec<UnresolvedLaunch>,
    /// The owner of a readable marker, or `null` if no owner could be read.
    #[schemars(extend("x-marduk-required" = true))]
    pub deployment: Option<DeploymentInfo>,
    pub reconciliation: Reconciliation,
    /// User catalogue files the reader refused; empty when every file was read,
    /// so a client can clear a stale warning.
    #[schemars(extend("x-marduk-parser" = "optionalList"))]
    pub catalogue_issues: Vec<CatalogueIssue>,
    /// Durable Move receipts whose target committed and source is still pending,
    /// for the selected installation. Empty when nothing is outstanding.
    pub pending_transfers: Vec<PendingProfileTransfer>,
}

/// One recorded launch that still blocks a configuration change. The tokens are
/// the store's launch and cleanup states, shown but never parsed.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnresolvedLaunch {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub launch_id: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:LAUNCH_STATES"))]
    pub launch: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:CLEANUP_STATES"))]
    pub cleanup: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub role: Role,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Data,
    GameRoot,
    UserData,
    #[serde(rename = "plugin_settings")]
    PluginSettings,
    #[serde(rename = "game_ini")]
    GameIni,
}

impl Role {
    pub(super) fn of(role: marduk_core::targets::RootRole) -> Result<Self, WireError> {
        match role {
            marduk_core::targets::RootRole::Data => Ok(Self::Data),
            marduk_core::targets::RootRole::PluginSettings => Ok(Self::PluginSettings),
            marduk_core::targets::RootRole::GameIni => Ok(Self::GameIni),
            marduk_core::targets::RootRole::GameRoot => Ok(Self::GameRoot),
            marduk_core::targets::RootRole::UserData => Ok(Self::UserData),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileIndexRequest {
    pub installation_id: String,
    pub profile_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "scope"))]
pub struct FileIndexScope {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub revision: String,
    /// Opaque handle for the reviewed inventory/requirements snapshot.
    pub index_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModFile {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub member_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub mod_id: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[schemars(extend("x-marduk-field" = "origin"))]
pub enum FileOriginDto {
    Mod(ModFile),
    Archive {
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        member_id: String,
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        mod_id: String,
        archive: Target,
        entry: String,
    },
    CapturedOutput {
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        profile_id: String,
        source: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileIndexRow {
    pub target: Target,
    pub candidates: Vec<FileOriginDto>,
    pub winner: FileOriginDto,
    #[serde(default)]
    #[schemars(extend("x-marduk-default" = false))]
    pub warning_suppressed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileRequirement {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub owner_mod_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub required_mod_id: String,
    pub satisfied: bool,
    pub warning: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InvalidFileRule {
    pub target: Target,
    pub origin: ModFile,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "fileIndex"))]
pub struct FileIndexView {
    pub scope: FileIndexScope,
    pub loose: Vec<FileIndexRow>,
    pub packed: Vec<FileIndexRow>,
    pub requirements: Vec<FileRequirement>,
    #[serde(default)]
    #[schemars(extend("x-marduk-parser" = "optionalList"))]
    pub invalid_rules: Vec<InvalidFileRule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileMapExportRequest {
    pub scope: FileIndexScope,
    /// Explicit local CLI destination; `None` uses the profile's export root.
    pub output_dir: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileMapExport {
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileMapRow {
    pub target: Target,
    pub winner: FileOriginDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileMap {
    pub revision: String,
    pub files: Vec<FileMapRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileBlacklistKind {
    Deployment,
    ConflictWarning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileBlacklistMatch {
    File,
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[schemars(extend("x-marduk-field" = "change"))]
pub enum FileMutation {
    Replace {
        origin: ModFile,
        expected_sha256: String,
        replacement: Vec<u8>,
    },
    SetExclusion {
        origin: ModFile,
        excluded: bool,
    },
    SetOverride {
        target: Target,
        #[schemars(extend("x-marduk-always" = true))]
        origin: Option<ModFile>,
    },
    SetBlacklist {
        target: Target,
        rule: FileBlacklistKind,
        matches: FileBlacklistMatch,
        enabled: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileMutationPreviewRequest {
    pub scope: FileIndexScope,
    pub changes: Vec<FileMutation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileMutationPreview {
    pub scope: FileIndexScope,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    pub changes: Vec<FileMutation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileMutationApplyRequest {
    pub installation_id: String,
    pub plan_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileMutationApplied {
    pub scope: FileIndexScope,
}

/// One bounded read-only preview of an origin from the reviewed inventory.
///
/// `origin` is the exact entry ID a [`FileIndexView`] reported, never a
/// filesystem path. `generation` is monotonically increasing for the reviewed
/// snapshot: a replay or late reply at an already-used generation is refused
/// before anything is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilePreviewRequest {
    pub scope: FileIndexScope,
    pub generation: u64,
    pub origin: FileOriginDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    pub scope: FileIndexScope,
    pub generation: u64,
    pub origin: FileOriginDto,
    pub content: PreviewContent,
}

/// What a preview could show. An unavailable read still names its exact
/// reason; it never substitutes an empty or partial payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PreviewContent {
    Text {
        text: String,
    },
    Archive {
        archive: ArchivePreview,
    },
    /// A decoded image normalized to PNG so the client never decodes an
    /// arbitrary source format.
    ///
    /// `bytes` is the base64 of the encoded PNG named by `mime`
    /// (`image/png`), never a filesystem path. `width` and `height` are the
    /// decoded pixel dimensions.
    Image {
        mime: String,
        width: u32,
        height: u32,
        bytes: String,
    },
    Unavailable {
        reason: PreviewUnavailable,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "reason",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PreviewUnavailable {
    /// The bytes are not UTF-8 text, an archive or an image this build admits.
    UnsupportedFormat,
    /// The selected packed member is not in the admitted archive index.
    WrongMember,
    /// The origin was reviewed but its bytes are no longer present.
    Missing,
    /// The archive metadata, image header or image data could not be parsed.
    Corrupt,
    /// The text exceeds the preview payload budget.
    TextTooLarge { limit: u64, observed: u64 },
    /// A decoder or preview byte budget refused the input.
    LimitExceeded { kind: LimitKindDto },
    /// The image declares an edge or area beyond the preview budgets. The
    /// declared dimensions are reported so the client can show them.
    ImageTooLarge { width: u32, height: u32 },
}

/// Bounded metadata for one admitted archive. Entries are listed, never
/// extracted; `selected` is the exact member the origin named.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePreview {
    pub archive: Target,
    pub format: ArchivePreviewFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-strict" = true))]
    pub version: Option<u32>,
    pub entries: Vec<ArchivePreviewEntry>,
    pub total_bytes: u64,
    pub selected: ArchivePreviewEntry,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePreviewEntry {
    pub entry: String,
    pub len: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArchivePreviewFormat {
    Bsa,
    Ba2General,
    Ba2Texture,
    Zip,
    SevenZ,
    Rar,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    Profile,
    Group,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "profile"))]
pub struct ProfileHeader {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
    pub is_default: bool,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub at: String,
    /// Present only when the registered profile carries `group.toml`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ProfileKind>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProfileRowKind {
    Mod,
    Separator,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "row"))]
pub struct ProfileRow {
    pub kind: ProfileRowKind,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub member_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub mod_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "parseProperties"))]
    pub properties: Option<std::collections::BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub profile: ProfileHeader,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub modlist_at: String,
    pub rows: Vec<ProfileRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "owner"))]
pub struct GroupRowOwner {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub member_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "spec"))]
pub struct GroupSpecView {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub members: Vec<String>,
    pub exclusions: Vec<GroupRowOwner>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum GroupChange {
    Create {
        name: String,
        members: Vec<String>,
    },
    Edit {
        profile_id: String,
        /// Omit to review the published spec.
        #[serde(skip_serializing_if = "Option::is_none")]
        spec: Option<GroupSpecView>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupPreviewRequest {
    pub installation_id: String,
    pub change: GroupChange,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroupApplyRequest {
    pub installation_id: String,
    pub plan_id: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GroupRowStatus {
    Active,
    Disabled,
    Missing,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupEffectiveRow {
    pub owner: GroupRowOwner,
    pub owner_name: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub mod_id: String,
    pub name: String,
    pub status: GroupRowStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupCounts {
    pub effective_rows: usize,
    pub excluded_rows: usize,
    pub missing_owners: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupFileWinner {
    pub role: Role,
    pub path: String,
    pub owner: GroupRowOwner,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupPreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    pub spec: GroupSpecView,
    pub rows: Vec<GroupEffectiveRow>,
    pub counts: GroupCounts,
    pub winners: Vec<GroupFileWinner>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "group"))]
pub struct GroupPublished {
    pub profile: ProfileHeader,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub group_at: String,
    pub spec: GroupSpecView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProfileMoveMethod {
    Link,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileTransferKind {
    Link,
    Copy,
    Move { method: ProfileMoveMethod },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "transfer"))]
pub struct ProfileTransferScope {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub source_profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub source_member_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub target_profile_id: String,
    pub action: ProfileTransferKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub before_member_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileTransferPreviewRequest {
    pub installation_id: String,
    pub transfer: ProfileTransferScope,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "transferPreview"))]
pub struct ProfileTransferPreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    pub transfer: ProfileTransferScope,
    pub source_profile_name: String,
    pub target_profile_name: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub source_mod_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_member_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "pending"))]
pub struct PendingProfileTransfer {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub source_profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub source_member_id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub source_revision: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub target_profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub target_member_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub target_mod_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ProfileTransferApplyAction {
    Apply {
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        plan_id: String,
        transfer: ProfileTransferScope,
    },
    Finish {
        pending: PendingProfileTransfer,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileTransferApplyRequest {
    pub installation_id: String,
    pub action: ProfileTransferApplyAction,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[schemars(extend("x-marduk-field" = "transferOutcome"))]
pub enum ProfileTransferOutcome {
    Complete { target: ProfileView },
    TargetCommittedSourcePending { pending: PendingProfileTransfer },
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemovedProfile {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub removed_profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub selected_profile_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Discarded {
    #[schemars(extend("x-marduk-parser" = "parseTrue"))]
    pub discarded: bool,
}

/// A resolved, registered folder handed to the platform opener.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    #[schemars(extend("x-marduk-parser" = "parseTrue"))]
    pub opened: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub expected_revision: String,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub archive_sha256: String,
    #[schemars(extend("x-marduk-item-parser" = "parsePreviewFileTarget"))]
    pub files: Vec<Target>,
    #[schemars(extend("x-marduk-parser" = "oneOf:PREPARED_MAPPINGS"))]
    pub mapping: String,
}

/// Stable installer option identity: document ordinals, never a row position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "option"))]
pub struct InstallerOptionId {
    pub step: u16,
    pub group: u16,
    pub option: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallerFormatDto {
    Fomod,
    Bain,
    Bundle,
    MultiMod,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallerCardinalityDto {
    Any,
    All,
    ExactlyOne,
    AtMostOne,
    AtLeastOne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallerOptionStateDto {
    Required,
    Recommended,
    Optional,
    NotUsable,
    CouldBeUsable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallerPreviewUnavailable {
    Missing,
    OutsideStage,
    TooLarge,
    Undecodable,
    HiddenOption,
}

/// Preview image bytes are returned as bounded base64 data, never as a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum InstallerPreviewImage {
    Available { media_type: String, data: String },
    Unavailable { reason: InstallerPreviewUnavailable },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerOptionView {
    pub id: InstallerOptionId,
    pub label: String,
    pub state: InstallerOptionStateDto,
    /// The effective selection after required and conditional rules.
    pub selected: bool,
    /// Whether the client may change it.
    pub enabled: bool,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<InstallerPreviewImage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerGroupView {
    pub label: String,
    pub cardinality: InstallerCardinalityDto,
    pub options: Vec<InstallerOptionView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerStepView {
    pub label: String,
    pub groups: Vec<InstallerGroupView>,
}

/// One declared child of an independent multi-mod archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerChildView {
    pub index: usize,
    pub label: String,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum InstallerViolationView {
    ModuleDependencyUnsatisfied,
    OptionUnavailable {
        option: InstallerOptionId,
    },
    Cardinality {
        step: u16,
        group: u16,
        rule: InstallerCardinalityDto,
        selected: usize,
        available: usize,
    },
    NoOutputs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "installer"))]
pub struct InstallerSession {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub session_id: String,
    /// Present only when the draft is durable; BAIN and other
    /// non-reopenable routes carry `null`.
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-always" = true))]
    pub draft_id: Option<String>,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    /// Opaque draft revision required by the next update, preview or close.
    #[schemars(extend("x-marduk-parser" = "parseDecimal"))]
    pub at: String,
    pub format: InstallerFormatDto,
    pub steps: Vec<InstallerStepView>,
    pub children: Vec<InstallerChildView>,
    pub violations: Vec<InstallerViolationView>,
}

/// Explicit reviewed naming/collision choice. A relative toggle or overwrite
/// flag is not representable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[schemars(extend("x-marduk-field" = "target"))]
pub enum InstallerTarget {
    Append {
        name: String,
    },
    Replace {
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        member_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerPreviewFile {
    /// The admitted entry the bytes come from, within the archive stage.
    pub source: String,
    #[schemars(extend("x-marduk-parser" = "parsePreviewFileTarget"))]
    pub target: Target,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub sha256: String,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerPreviewChild {
    pub index: usize,
    pub target: InstallerTarget,
    pub files: Vec<InstallerPreviewFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerPreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub session_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseDecimal"))]
    pub at: String,
    /// The profile revision Apply revalidates; it never accepts another.
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub expected_revision: String,
    pub children: Vec<InstallerPreviewChild>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum InstallerChildOutcomeView {
    Complete {
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        import_id: String,
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        member_id: String,
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        mod_id: String,
        #[schemars(extend("x-marduk-parser" = "parseRevision"))]
        revision: String,
    },
    TargetCommittedSourcePending {
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        import_id: String,
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        member_id: String,
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        mod_id: String,
        #[schemars(extend("x-marduk-parser" = "parseRevision"))]
        revision: String,
    },
    Failed {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(extend("x-marduk-parser" = "parseId"))]
        import_id: Option<String>,
        error: WireError,
    },
    Unstarted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerChildResult {
    pub index: usize,
    pub target: InstallerTarget,
    pub outcome: InstallerChildOutcomeView,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerApply {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseDecimal"))]
    pub at: String,
    pub children: Vec<InstallerChildResult>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallerClosed {
    #[schemars(extend("x-marduk-parser" = "parseTrue"))]
    pub closed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFile {
    #[schemars(extend("x-marduk-parser" = "parsePreviewFileTarget"))]
    pub target: Target,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub winner: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub candidates: Vec<String>,
    pub needs_backup: bool,
}

/// Deployment preview shape. Phase B must produce it from the qualified effect
/// port and round-trip it through this DTO before the desktop shows Review.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-required" = true))]
    pub id: Option<String>,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub revision: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    pub label: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:PHYSICAL_MODES"))]
    pub mode: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:DEPLOY_SETTINGS"))]
    pub settings: String,
    pub files: Vec<PreviewFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overwrite_files: Vec<crate::OutputEntry>,
    /// The reviewed `plugins.txt` role for a `full` plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<PreviewSetting>,
    /// Reviewed INI roles in deployment order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ini: Vec<PreviewSetting>,
    /// Generated files reviewed for the installation's user-data root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(extend("x-marduk-field" = "userData"))]
    pub user_data: Vec<PreviewSetting>,
    /// Live comments and implicit plugin lines that were dropped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored_live_entries: Vec<String>,
    pub blockers: Vec<Blocker>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSetting {
    #[schemars(extend("x-marduk-parser" = "oneOf:PREVIEW_ROLES"))]
    pub role: Role,
    pub path: String,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub sha256: String,
    pub len: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub name: String,
    pub enabled: bool,
    pub implicit: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginLive {
    pub absent: bool,
    pub entries: Vec<PluginEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginView {
    /// Lowercase SHA-256 of the exact `loadorder.txt` bytes.
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub at: String,
    pub profile: Vec<PluginEntry>,
    pub live: PluginLive,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_flag_edits: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetainedFile {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub operation_id: String,
    pub ordinal: u32,
    pub direction: Direction,
    pub slot: Slot,
    pub role: Role,
    /// Absolute operation-owned location of the exact retained bytes.
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptureView {
    pub role: Role,
    pub path: String,
    pub phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retained: Option<String>,
}

/// Restore outcome shape. Phase B must produce both variants and cover their
/// round trip; phase A only returns the typed unsupported blocker.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "restore"))]
pub enum RestoreResult {
    Operation {
        operation: Operation,
    },
    NoActiveDeployment {
        #[schemars(extend("x-marduk-parser" = "oneOf:NO_ACTIVE_DEPLOYMENT_CODES"))]
        code: Code,
    },
}

/// Ordered progress hint sent on the per-operation Tauri channel.
///
/// It is never authoritative: clients refresh `status`/`operation` on a gap,
/// duplicate or disconnect and never claim completion from this value.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub operation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub sequence: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:PHASES"))]
    pub phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// Which store's reviewed save-path data applies to one installation. A
/// path-only setup has no recorded store identity, so the client names it and
/// only the matching bundled record can be selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveStore {
    Steam,
    Gog,
    Epic,
    Xbox,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveLocationKindDto {
    Native,
    Prefix,
    Manual,
    Profile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveAvailabilityDto {
    Available,
    Missing,
    Unavailable,
}

/// The discovered roots one save review is allowed to see. The Documents roots
/// are locators supplied by platform discovery; they locate inventory and never
/// authorize a write without a reviewed plan bound to these exact rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "scope"))]
pub struct SaveScope {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    /// The store whose reviewed relative save roots apply.
    pub store: SaveStore,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_documents: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix_documents: Option<String>,
    /// The user's explicit folder. It is never created by a read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "location"))]
pub struct SaveLocationDto {
    pub id: String,
    pub kind: SaveLocationKindDto,
    pub path: String,
    /// Observed availability. `missing` is reported, never repaired.
    pub availability: SaveAvailabilityDto,
    /// Observed directory identity. A change here makes a reviewed plan stale.
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "saveLocations"))]
pub struct SaveLocationsView {
    pub locations: Vec<SaveLocationDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveEntriesRequest {
    pub scope: SaveScope,
    pub location: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "entry"))]
pub struct SaveEntryDto {
    /// Exact file name relative to the location. No separator is synthesized.
    pub relative: String,
    /// Observed revision token. A different value means the entry changed.
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "saveEntries"))]
pub struct SaveEntriesView {
    pub location: String,
    pub availability: SaveAvailabilityDto,
    pub entries: Vec<SaveEntryDto>,
}

/// One reviewed entry identity. The installation and profile come from the
/// enclosing [`SaveScope`]; the location id, leaf name and revision pin the
/// exact observed object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "source"))]
pub struct SaveEntryRef {
    pub location: String,
    pub relative: String,
    pub revision: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveChangeKind {
    Copy,
    Move,
    Remove,
}

/// One child entry selected for a change. Copy and Move require a destination
/// location; Remove refuses one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(extend("x-marduk-field" = "change"))]
pub struct SaveChange {
    pub kind: SaveChangeKind,
    pub source: SaveEntryRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveChangePreviewRequest {
    pub scope: SaveScope,
    pub changes: Vec<SaveChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveChangePreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    /// The normalized review, echoing each selected child and destination.
    pub changes: Vec<SaveChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveChangeApplyRequest {
    pub installation_id: String,
    pub plan_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveCleanupStatus {
    /// The reviewed effect is complete.
    Applied,
    /// The target is complete and verified but source cleanup is unresolved.
    CleanupPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SaveCleanupReason {
    /// The source no longer matches the reviewed object; it is retained.
    SourceChanged,
    /// The source could not be moved to owned staging; it is retained.
    CleanupFailed,
    /// The published target is gone or changed; no re-copy is attempted.
    TargetUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "outcome"))]
pub struct SaveChangeOutcome {
    pub kind: SaveChangeKind,
    pub source: SaveEntryRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    pub status: SaveCleanupStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<SaveCleanupReason>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveChangeApplied {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    pub entries: Vec<SaveChangeOutcome>,
}

/// Allowlisted facts a support snapshot may disclose.
///
/// Unknown values are omitted rather than copied raw. `root_role` names the
/// app-owned role only (`app-data`); the resolved path never crosses the wire.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "facts"))]
pub struct SupportFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
    pub root_role: String,
    pub installations: u64,
    pub profiles: u64,
    pub mods: u64,
    pub enabled_mods: u64,
    pub pending_operation: bool,
    pub unresolved_launches: u64,
}

/// The bounded session-log tail inside one snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "log"))]
pub struct SupportLogTail {
    /// `session` when the active log existed, `none` when it did not.
    #[schemars(extend("x-marduk-parser" = "oneOf:SUPPORT_LOG_SOURCES"))]
    pub source: String,
    /// Bytes of log content in the reviewed tail after the UTF-8 boundary trim.
    pub tail_bytes: u64,
    /// Log bytes before the reviewed tail that were dropped by the budget.
    pub omitted_bytes: u64,
    pub truncated: bool,
}

/// One immutable reviewed snapshot. `text` is the exact UTF-8 the client
/// previews; local export and native clipboard Copy use these bytes, and a
/// refresh produces a new `snapshot_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "snapshot"))]
pub struct SupportSnapshot {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub snapshot_id: String,
    pub text: String,
    pub bytes: u64,
    pub facts: SupportFacts,
    pub log: SupportLogTail,
    /// Values replaced by a redaction marker while rendering the text.
    pub redactions: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupportExportPreviewRequest {
    pub snapshot_id: String,
    /// The normalized absolute destination the client reviewed.
    pub destination: String,
}

/// One export review bound to a stored snapshot and destination identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "exportPreview"))]
pub struct SupportExportPreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub snapshot_id: String,
    pub destination: String,
    pub bytes: u64,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub sha256: String,
    /// A regular file was present and reviewed for replacement.
    pub replaces: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupportExportApplyRequest {
    pub plan_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "exported"))]
pub struct SupportExported {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub snapshot_id: String,
    pub destination: String,
    pub bytes: u64,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub sha256: String,
}

/// The one state a reviewed export plan can be in.
///
/// `Reviewed` is a preview that wrote nothing. `Attempted` means apply started
/// and may already have reached the destination. `Published` is confirmed.
/// `Refused` is a known pre-publication refusal. The list is in-memory only,
/// so a process restart loses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SupportExportState {
    Reviewed,
    Attempted,
    Published,
    Refused,
}

/// One export plan the workspace reviewed, newest first in the history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "exportHistoryEntry"))]
pub struct SupportExportHistoryEntry {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub snapshot_id: String,
    pub destination: String,
    pub bytes: u64,
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
    pub sha256: String,
    pub state: SupportExportState,
}

/// The bounded in-memory export history. It contains no paths beyond the
/// reviewed destination text and no clipboard content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "exportHistory"))]
pub struct SupportExportHistory {
    pub entries: Vec<SupportExportHistoryEntry>,
}

/// The explicit log clear. Only manager-owned inactive logs are removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "clearResult"))]
pub struct SupportClearResult {
    pub removed: u64,
    /// Manager-owned logs deliberately kept, currently the active writer.
    pub retained: u64,
}

/// The renderer-visible selection. The path stays in Rust.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SelectionDto {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub selection_id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameArchiveState {
    Active,
    Inactive,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameArchiveRow {
    pub name: String,
    pub owner: String,
    pub state: GameArchiveState,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveView {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub installation_id: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    pub rows: Vec<GameArchiveRow>,
}

/// The desktop review destination. The renderer names one-use picker handles
/// only; raw path spellings stay on the CLI and are refused here.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ReconfigureDestinationDto {
    Rebind { selection_id: String },
    Relocate { selection_id: String },
    Replace { selection_id: String },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameConfigStatusDto {
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-always" = true))]
    pub installation_id: Option<String>,
    #[schemars(extend("x-marduk-parser" = "parseId"), extend("x-marduk-always" = true))]
    pub profile_id: Option<String>,
    #[schemars(extend("x-marduk-always" = true))]
    pub config_label: Option<String>,
    #[schemars(extend("x-marduk-always" = true))]
    pub program_label: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigBindReviewDto {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    pub label: String,
    pub bytes: u64,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigProjectCountsDto {
    pub data: usize,
    pub content: usize,
    pub groundcover: usize,
    pub fallback_archives: usize,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfigProjectReviewDto {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    pub counts: ConfigProjectCountsDto,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalLaunchReviewDto {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    pub argv: Vec<String>,
    pub cwd: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:NATIVE_ENCODINGS"))]
    pub encoding: &'static str,
}

#[derive(Serialize, JsonSchema)]
pub struct GameStartedDto {
    pub pid: u32,
}
