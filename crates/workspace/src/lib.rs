//! Shared client assembly for the CLI and the desktop shell.
//!
//! One [`Workspace`] owns the catalog, the operation journal and the platform
//! binding surface. Clients send typed [`Request`] values and receive one
//! [`Envelope`]; no storage, native or UI type crosses the wire.
//!
//! Operations that would need a qualified native effect port are refused with
//! a typed unavailable reason. They never report simulated success. Recovery is
//! reachable because a crash can leave recorded pending work that must be
//! reconciled.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

mod launch;
mod requests;
mod selection;

pub use launch::{
    LaunchCleanup, LaunchDiscard, LaunchExecutable, LaunchIntent, LaunchProcess, LaunchRecord,
    LaunchSetting,
};
use launch::{LaunchIdArgs, LaunchPreviewArgs};
pub use selection::{Purpose, Selection, SelectionId};
use selection::{SelectionStore, Source};

use marduk_core::deployment::{
    DeployError, DeploymentMode, DeploymentSettings, IntentPayload, OperationId, OperationKind,
    OperationStatus, Phase, PlanId, PreState, SettingsFile, SettingsInputs, SettingsRoots,
    StepEvent,
};
use marduk_core::ids::{MemberId, ProfileId, ProfileRevision};
use marduk_core::import::NamedProfile;
use marduk_core::import::{
    ArchiveError, BeginImport, ImportError, ImportId, ImportMapping, ImportTarget, LimitKind,
    PreparedImport,
};
use marduk_core::profiles::ProfileSnapshot;
use marduk_core::recovery::{BackupRef, BackupSlot, CopyEffects, Journal, StepDirection};
use marduk_core::root_identity::{NativeIdentity, RootError, RootIdentity, UnsupportedReason};
use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::skyrim_se;
use marduk_games::{DEFAULT_GAME_KEY, GameDefinition, GameTarget, definition};
use marduk_platform::{DeploymentOwner, InstallationBinding};
use marduk_storage::Catalog;
use marduk_storage::library::{QuarantineReason, ReconcileReport};
use marduk_storage::native_effects::NativeEffects;
use marduk_storage::operation_journal::OperationJournal;
use marduk_storage::operation_journal::SelectedInstallation;
use marduk_storage::private_views::PrivateViewStore;
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Bundle identifier that fixes the desktop and CLI data root.
///
/// The Tauri bundle identifier is this value. The workspace adds the `m2`
/// generation segment to `app.path().app_data_dir()` before opening the
/// catalog.
pub const APP_IDENTIFIER: &str = "com.marduk.desktop";

/// The one physical publication mode offered on Linux.
pub const LINUX_HARDLINK: &str = "linux_hardlink";
/// The managed-launch route on Linux.
pub const LINUX_PRIVATE_VIEW: &str = "linux_private_view";
/// The managed-launch route on Windows.
pub const WINDOWS_USVFS: &str = "windows_usvfs";
/// The default settings choice: no settings role is written.
pub const ASSETS_ONLY: &str = "assets_only";
/// The settings choice that writes the verified plugin/INI roles. It requires
/// verified settings roots and never falls back to assets-only.
pub const FULL_SETTINGS: &str = "full";

/// The platform whose supported mode matrix a client should show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Linux,
    Windows,
    Other,
}

pub fn host_platform() -> Platform {
    if cfg!(target_os = "linux") {
        Platform::Linux
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Other
    }
}

/// The modes this platform supports, one per kind of work.
///
/// `physical` is the mode `deploy_preview` accepts for Deploy/Restore;
/// `managed` is the route managed Play/tool uses. A missing entry is an
/// explained absence, never a substitute: Copy is not a mode on any platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeMatrix {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physical: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed: Option<String>,
}

impl ModeMatrix {
    pub fn for_platform(platform: Platform) -> Self {
        match platform {
            Platform::Linux => Self {
                physical: Some(LINUX_HARDLINK.to_owned()),
                managed: Some(LINUX_PRIVATE_VIEW.to_owned()),
            },
            Platform::Windows => Self {
                physical: None,
                managed: Some(WINDOWS_USVFS.to_owned()),
            },
            Platform::Other => Self {
                physical: None,
                managed: None,
            },
        }
    }
}

/// The matrix for the platform this client is running on.
pub fn host_modes() -> ModeMatrix {
    ModeMatrix::for_platform(host_platform())
}

/// The physical mode a client may request, or the typed reason none exists.
///
/// The CLI and desktop clients call this so neither can offer a mode the
/// platform does not support.
pub fn physical_mode() -> Result<&'static str, WireError> {
    match host_platform() {
        Platform::Linux => Ok(LINUX_HARDLINK),
        Platform::Windows | Platform::Other => Err(physical_unsupported()),
    }
}

/// Normalize the client settings choice.
///
/// Both contract choices are named; omission and an unknown token are
/// `InvalidRequest`. `full` is resolved against verified settings roots later,
/// before a plan exists, and is never converted to assets-only.
pub fn deploy_settings(token: &str) -> Result<&'static str, WireError> {
    match token {
        ASSETS_ONLY => Ok(ASSETS_ONLY),
        FULL_SETTINGS => Ok(FULL_SETTINGS),
        _ => Err(WireError::new(Code::InvalidRequest)),
    }
}

#[cfg(target_os = "linux")]
fn default_view_wrapper() -> &'static str {
    marduk_platform::linux_view::WRAPPER
}

#[cfg(not(target_os = "linux"))]
fn default_view_wrapper() -> &'static str {
    "bwrap"
}

/// Join the OS data directory with [`APP_IDENTIFIER`] and the `m2` generation
/// segment. Pure so tests can check the frozen layout without touching the
/// process environment.
pub fn app_data_root_in(data_dir: &Path) -> PathBuf {
    data_dir.join(APP_IDENTIFIER).join("m2")
}

/// The one application data root used by every client.
///
/// `<dirs::data_dir()>/com.marduk.desktop/m2`. `dirs::data_dir()` is the Windows
/// known-folder roaming data directory (not the `APPDATA` environment
/// variable); on Linux a relative `XDG_DATA_HOME` is ignored in favour of
/// `$HOME/.local/share`. The Tauri shell must join the same `m2` segment to
/// `app.path().app_data_dir()`; no client may derive a different location.
pub fn app_data_root() -> Result<PathBuf, WireError> {
    dirs::data_dir()
        .map(|base| app_data_root_in(&base))
        .ok_or_else(|| WireError::new(Code::Storage))
}

/// Resolve a persisted game key. An unknown key is a typed refusal, never a
/// substitution with the default game.
fn game(key: &str) -> Result<&'static GameDefinition, WireError> {
    definition(key).ok_or_else(|| WireError::new(Code::TargetUnavailable))
}

/// Request operation names. These are internal wire names, not CLI verbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Setup,
    Status,
    ScanInstallations,
    ListInstallations,
    SelectInstallation,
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
    PluginView,
    PluginEdit,
    DeployPreview,
    DeployApply,
    Restore,
    Recover,
    Operation,
    LaunchPreview,
    LaunchApply,
    LaunchStatus,
    LaunchCleanup,
    LaunchDiscard,
    OpenFolder,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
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
    TargetUnavailable,
    UnsupportedTarget,
    ActiveDeployment,
    RecoveryConflict,
    UnknownOperation,
    NoActiveDeployment,
    LaunchFailed,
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
            Self::TargetUnavailable => "TargetUnavailable",
            Self::UnsupportedTarget => "UnsupportedTarget",
            Self::ActiveDeployment => "ActiveDeployment",
            Self::RecoveryConflict => "RecoveryConflict",
            Self::UnknownOperation => "UnknownOperation",
            Self::NoActiveDeployment => "NoActiveDeployment",
            Self::LaunchFailed => "LaunchFailed",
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Detail {
    Index { index: usize },
    Pair { first: usize, second: usize },
    Kind { kind: LimitKindDto },
    Reason { reason: ReasonDto },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitKindDto {
    ArchiveBytes,
    DirectoryBytes,
    Entries,
    FileBytes,
    TotalBytes,
    DecoderMemory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasonDto {
    MissingParent,
    AmbiguousName,
    OutsideBoundary,
    ObjectKind,
    Metadata,
    Sharing,
    Configuration,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub mod_id: String,
    pub enabled: bool,
    pub display_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub revision: String,
    pub members: Vec<Member>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Availability {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocker: Option<Blocker>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    pub id: String,
    pub label: String,
}

/// One installation a scan may select. The handle, not the path, is the input.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationCandidate {
    pub selection_id: String,
    pub game_key: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanIssueKind {
    Unreadable,
    InvalidMetadata,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationIssue {
    pub label: String,
    pub kind: ScanIssueKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationScan {
    pub candidates: Vec<InstallationCandidate>,
    pub issues: Vec<InstallationIssue>,
}

/// One registration in the ordered list. `settings.available` means the paths
/// were identified, not that they are qualified for a write.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedInstallation {
    pub id: String,
    pub game_key: String,
    pub label: String,
    pub selected: bool,
    pub target: Availability,
    pub settings: Availability,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Retained {
    pub operation_id: String,
    pub ordinal: u32,
    pub direction: Direction,
    pub slot: Slot,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Forward,
    Undo,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Deploy,
    Restore,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub id: String,
    pub kind: Kind,
    pub phase: String,
    pub generation_id: Option<String>,
    pub blocker: Option<Blocker>,
    pub retained: Vec<Retained>,
    /// Retained bytes with their role and operation-owned location.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_files: Vec<RetainedFile>,
    /// Recorded INI save-back attempts for a settings restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captures: Vec<CaptureView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailabilitySet {
    pub target: Availability,
    pub import: Availability,
    pub deploy: Availability,
    pub restore: Availability,
}

/// What the one startup reconciliation did. It is computed when the
/// [`Workspace`] opens and never rerun per status load.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reconciliation {
    /// Imports whose abandoned private snapshot was reclaimed at this open.
    pub reclaimed: Vec<String>,
    /// Imports left untouched because the catalog could not prove them.
    pub quarantined: Vec<QuarantinedLeftover>,
    /// Number of entries in [`Self::quarantined`], for a count-only display.
    pub quarantined_count: usize,
}

/// One leftover import that reconciliation left in place. `reason` is a stable
/// token; clients may display it but never parse its prose.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantinedLeftover {
    pub id: String,
    pub reason: String,
}

/// The catalog root a readable deployment marker records.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentInfo {
    pub owner: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    pub installation: Option<Installation>,
    /// The selected profile's mod projection, or `null` when the installation is
    /// unconfigured or the selected profile is unreadable (`profileError`).
    pub profile: Option<Snapshot>,
    /// Why the selected profile could not be read. It never blocks Restore,
    /// Recover, operation reads or launch cleanup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_error: Option<WireError>,
    /// The profile the active generation was deployed from, independent of the
    /// current selection.
    pub active_profile_id: Option<String>,
    pub availability: AvailabilitySet,
    /// The supported mode matrix for this platform. Clients show this instead
    /// of a method picker; Copy never appears here.
    pub modes: ModeMatrix,
    pub pending: Option<Operation>,
    pub active_generation_id: Option<String>,
    /// The owner of a readable marker, or `null` if no owner could be read.
    pub deployment: Option<DeploymentInfo>,
    pub reconciliation: Reconciliation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub role: Role,
    pub path: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Data,
    #[serde(rename = "plugin_settings")]
    PluginSettings,
    #[serde(rename = "game_ini")]
    GameIni,
}

impl Role {
    fn of(role: marduk_core::targets::RootRole) -> Self {
        match role {
            marduk_core::targets::RootRole::Data => Self::Data,
            marduk_core::targets::RootRole::PluginSettings => Self::PluginSettings,
            marduk_core::targets::RootRole::GameIni => Self::GameIni,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileHeader {
    pub id: String,
    pub installation_id: String,
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
    pub is_default: bool,
    pub at: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileRowKind {
    Mod,
    Separator,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRow {
    pub kind: ProfileRowKind,
    pub member_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<std::collections::BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    pub profile: ProfileHeader,
    pub modlist_at: String,
    pub rows: Vec<ProfileRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedProfile {
    pub removed_profile_id: String,
    pub selected_profile_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Discarded {
    pub discarded: bool,
}

/// A resolved, registered folder handed to the platform opener.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub opened: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub id: String,
    pub profile_id: String,
    pub expected_revision: String,
    pub archive_sha256: String,
    pub files: Vec<Target>,
    pub mapping: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFile {
    pub target: Target,
    pub winner: String,
    pub candidates: Vec<String>,
    pub needs_backup: bool,
}

/// Deployment preview shape. Phase B must produce it from the qualified effect
/// port and round-trip it through this DTO before the desktop shows Review.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: Option<String>,
    pub profile_id: String,
    pub revision: String,
    pub installation_id: String,
    pub label: String,
    pub mode: String,
    pub settings: String,
    pub files: Vec<PreviewFile>,
    /// The reviewed `plugins.txt` role for a `full` plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugins: Option<PreviewSetting>,
    /// Reviewed INI roles in deployment order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ini: Vec<PreviewSetting>,
    /// Live comments and implicit plugin lines that were dropped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored_live_entries: Vec<String>,
    pub blockers: Vec<Blocker>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSetting {
    pub role: Role,
    pub path: String,
    pub sha256: String,
    pub len: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub name: String,
    pub enabled: bool,
    pub implicit: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginLive {
    pub absent: bool,
    pub entries: Vec<PluginEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginView {
    /// Lowercase SHA-256 of the exact `loadorder.txt` bytes.
    pub at: String,
    pub profile: Vec<PluginEntry>,
    pub live: PluginLive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetainedFile {
    pub operation_id: String,
    pub ordinal: u32,
    pub direction: Direction,
    pub slot: Slot,
    pub role: Role,
    /// Absolute operation-owned location of the exact retained bytes.
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum RestoreResult {
    Operation { operation: Operation },
    NoActiveDeployment { code: Code },
}

/// Ordered progress hint sent on the per-operation Tauri channel.
///
/// It is never authoritative: clients refresh `status`/`operation` on a gap,
/// duplicate or disconnect and never claim completion from this value.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub operation_id: String,
    pub sequence: String,
    pub phase: String,
}

/// The one wire token for a core phase, or nothing when the phase has no
/// ordered-hint meaning on the client.
fn phase_token(phase: Phase) -> Option<&'static str> {
    match phase {
        Phase::Preparing => Some("preparing"),
        Phase::Applying => Some("applying"),
        Phase::Restoring => Some("restoring"),
        Phase::Completed => Some("completed"),
        Phase::RolledBack => Some("rolled_back"),
        Phase::Prepared | Phase::RollingBack | Phase::Cancelled => None,
    }
}

/// Number the engine's transitions for one write.
///
/// The first operation the engine reports is this call's operation; an event
/// for any other operation is not part of this channel and is dropped. The
/// sink cannot influence the operation: [`Self::emit`] returns nothing.
struct ProgressFeed<S: FnMut(Progress)> {
    operation: Option<OperationId>,
    sequence: u64,
    sink: S,
}

impl<S: FnMut(Progress)> ProgressFeed<S> {
    fn new(sink: S) -> Self {
        Self {
            operation: None,
            sequence: 0,
            sink,
        }
    }

    fn emit(&mut self, event: StepEvent) {
        let operation = *self.operation.get_or_insert(event.operation);
        if operation != event.operation {
            return;
        }
        let Some(phase) = phase_token(event.phase) else {
            return;
        };
        self.sequence += 1;
        (self.sink)(Progress {
            operation_id: decimal(operation.get()),
            sequence: decimal(self.sequence),
            phase: phase.to_owned(),
        });
    }
}

/// The exact reviewed bytes behind one settings seal. The same values are read
/// once to build the payload and to compute the seal, so Preview and Apply can
/// never attest different bytes for the same payload.
struct SettingsSources {
    loadorder: Vec<u8>,
    ccc: Option<Vec<u8>>,
    ini: Vec<(&'static str, Option<Vec<u8>>)>,
}

/// One shared client service over the authoritative catalog and journal.
pub struct Workspace {
    /// Absolute catalog root. Also the owner recorded in the installation's
    /// deployment marker.
    app_data: PathBuf,
    catalog: Catalog,
    journal: OperationJournal,
    views: PrivateViewStore,
    /// The wrapper the Linux bound private route is probed and spawned with.
    view_wrapper: PathBuf,
    /// The bundled USVFS artifact directory the Windows route loads. Only
    /// composition can set it; no client request carries a path.
    usvfs_artifacts: Option<PathBuf>,
    /// Settings roles the proof lane supplies instead of the live user profile.
    settings_roles: Option<Vec<(String, PathBuf)>>,
    /// Per-registration settings directories for synthetic witnesses.
    proof_settings: BTreeMap<u64, marduk_platform::steam::SettingsPaths>,
    /// Proof seam: fail the next live save-back.
    proof_capture_failure: std::sync::atomic::AtomicBool,
    /// Proof seam: run immediately before a public effect.
    proof_before_effect: Option<fn()>,
    /// Proof seam: record resolved folder opens instead of launching a file
    /// manager.
    proof_folder_opens: Option<Vec<PathBuf>>,
    /// The launch target the proof lane selects instead of the game definition.
    game_target: Option<GameTarget>,
    /// Explicit Steam client roots and evidence for the proof lane.
    steam_clients: Option<Vec<PathBuf>>,
    steam_probe: Option<marduk_platform::steam::SteamProbe>,
    selections: SelectionStore,
    reconciliation: Reconciliation,
}

/// Upper bound on the TES4 record body read from a managed plugin.
///
/// Managed plugin facts are the header flags and `MAST` subrecords. A declared
/// body above this bound is refused instead of read.
const MAX_PLUGIN_RECORD_BYTES: u64 = 16 * 1024 * 1024;

/// Read the TES4 header and its declared record body, nothing after it.
fn read_plugin_header<R: Read>(mut reader: R) -> Result<Vec<u8>, ()> {
    let mut header = [0u8; 24];
    reader.read_exact(&mut header).map_err(|_| ())?;
    if &header[..4] != b"TES4" {
        return Err(());
    }
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as u64;
    if size > MAX_PLUGIN_RECORD_BYTES {
        return Err(());
    }
    let mut bytes = Vec::with_capacity((24 + size) as usize);
    bytes.extend_from_slice(&header);
    reader.take(size).read_to_end(&mut bytes).map_err(|_| ())?;
    if bytes.len() as u64 != 24 + size {
        return Err(());
    }
    Ok(bytes)
}

impl Workspace {
    /// Open the shared state under the application data root.
    ///
    /// M1 is one client and one catalog per installation, so nothing outside
    /// this root participates in ownership; the installation marker names the
    /// catalog that deployed there.
    pub fn open(app_data: &Path) -> Result<Self, WireError> {
        let app_data =
            std::path::absolute(app_data).map_err(|_| WireError::new(Code::InvalidPath))?;
        let mut catalog = Catalog::open(&app_data).map_err(import_error)?;
        // Reclaim catalog-office leftovers exactly once per open, before any
        // command is served. A failure is the open's failure: a client must
        // never get a workspace whose abandoned imports are unaccounted for,
        // and this path never deletes anything the catalog refused to reclaim.
        let reconciliation = reconciliation(catalog.reconcile().map_err(import_error)?);
        let journal = OperationJournal::open(&app_data).map_err(deploy_error)?;
        let views = PrivateViewStore::open(&app_data).map_err(deploy_error)?;
        Ok(Self {
            app_data,
            catalog,
            journal,
            views,
            view_wrapper: PathBuf::from(default_view_wrapper()),
            usvfs_artifacts: None,
            settings_roles: None,
            proof_settings: BTreeMap::new(),
            proof_capture_failure: std::sync::atomic::AtomicBool::new(false),
            proof_before_effect: None,
            proof_folder_opens: None,
            game_target: None,
            steam_clients: None,
            steam_probe: None,
            selections: SelectionStore::new(),
            reconciliation,
        })
    }

    /// Record one native picker result and mint the only handle the renderer
    /// may see. Archive inputs are opened now, and an installation binds its
    /// verified identity pair now, so a later command consumes the exact object
    /// that was picked instead of rebinding a pathname.
    pub fn remember_selection(
        &mut self,
        purpose: Purpose,
        path: PathBuf,
    ) -> Result<SelectionId, WireError> {
        match purpose {
            Purpose::Archive => self.selections.insert_archive(path),
            Purpose::Installation => {
                // Make the locator absolute but never resolve its links: the
                // native binder must see and refuse a redirected picker root,
                // and consumption re-binds this same spelling.
                let resolved =
                    std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
                let layout = game(DEFAULT_GAME_KEY)?.layout;
                let binding =
                    marduk_platform::bind_installation(&resolved, &layout).map_err(root_error)?;
                let (installation, data) = binding.identities();
                self.selections
                    .insert_installation(resolved, installation.clone(), data.clone())
            }
        }
    }

    /// Dispatch one request. One result per invocation.
    pub fn dispatch(&mut self, request: Request) -> Envelope<Value> {
        match self.handle(request) {
            Ok(result) => Envelope::ok(result),
            Err(error) => Envelope::error(error),
        }
    }

    /// Dispatch one write request with an ordered progress sink.
    ///
    /// Only apply and restore stream, and only they reach this entry; any other
    /// request is refused so a client cannot wait for hints that never arrive.
    pub fn dispatch_streaming(
        &mut self,
        request: Request,
        progress: impl FnMut(Progress),
    ) -> Envelope<Value> {
        let result = match request.op {
            Op::DeployApply => decode::<DeployApplyArgs>(request.args).and_then(|args| {
                let plan = PlanId::try_from_u64(parse_id(&args.plan_id)?)
                    .map_err(|_| WireError::new(Code::InvalidRequest))?;
                json(self.deploy_apply_with_progress(plan, progress)?)
            }),
            Op::Restore => decode::<InstallationArgs>(request.args).and_then(|args| {
                let installation = parse_id(&args.installation_id)?;
                json(self.restore_with_progress(installation, progress)?)
            }),
            _ => Err(WireError::new(Code::InvalidRequest)),
        };
        match result {
            Ok(result) => Envelope::ok(result),
            Err(error) => Envelope::error(error),
        }
    }

    fn handle(&mut self, request: Request) -> Result<Value, WireError> {
        match request.op {
            Op::Setup => {
                let args: SetupArgs = decode(request.args)?;
                let (selection, steam_library) = args.selection()?;
                let selected = self.setup(selection, steam_library.as_deref())?;
                Ok(json(self.status_from(Some(selected))?)?)
            }
            Op::Status => {
                let _: NoArgs = decode(request.args)?;
                Ok(json(self.status()?)?)
            }
            Op::ScanInstallations => {
                let _: NoArgs = decode(request.args)?;
                let roots = marduk_platform::steam::client_roots();
                Ok(json(self.scan_installations_at(&roots)?)?)
            }
            Op::ListInstallations => {
                let _: NoArgs = decode(request.args)?;
                Ok(json(self.list_installations()?)?)
            }
            Op::SelectInstallation => {
                let args: SelectInstallationArgs = decode(request.args)?;
                let id = parse_id(&args.installation_id)?;
                let selected = self.select_installation(id)?;
                Ok(json(self.status_from(Some(selected))?)?)
            }
            Op::ImportPreview => {
                let args: ImportPreviewArgs = decode(request.args)?;
                Ok(json(self.import_preview(
                    args.selection()?,
                    args.profile_id,
                    args.at,
                    args.target.into_target()?,
                )?)?)
            }
            Op::ImportApply => {
                let args: ImportApplyArgs = decode(request.args)?;
                Ok(json(self.import_apply(args)?)?)
            }
            Op::ReinstallPreview => {
                let args: ReinstallPreviewArgs = decode(request.args)?;
                Ok(json(self.reinstall_preview(args)?)?)
            }
            Op::ImportDiscard => {
                let args: ImportApplyArgs = decode(request.args)?;
                let id = ImportId::try_from_u64(parse_id(&args.import_id)?)
                    .map_err(|_| WireError::new(Code::InvalidRequest))?;
                self.catalog.discard_import(id).map_err(import_error)?;
                Ok(json(Discarded { discarded: true })?)
            }
            Op::Order => {
                let args: OrderArgs = decode(request.args)?;
                Ok(json(self.order(args)?)?)
            }
            Op::ListProfiles => {
                let args: InstallationArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                Ok(json(self.list_profiles(installation)?)?)
            }
            Op::ProfileView => {
                let args: ProfileArgs = decode(request.args)?;
                let profile = parse_id(&args.profile_id)?;
                Ok(json(self.profile_result(profile)?)?)
            }
            Op::SelectProfile => {
                let args: SelectProfileArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                let profile = parse_id(&args.profile_id)?;
                Ok(json(self.select_profile(installation, profile)?)?)
            }
            Op::CreateProfile => {
                let args: CreateProfileArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                Ok(json(self.create_profile(installation, &args.name)?)?)
            }
            Op::CopyProfile => {
                let args: CopyProfileArgs = decode(request.args)?;
                let profile = parse_id(&args.profile_id)?;
                Ok(json(self.copy_profile(profile, &args.name)?)?)
            }
            Op::EditProfile => {
                let args: EditProfileArgs = decode(request.args)?;
                let profile = parse_id(&args.profile_id)?;
                Ok(json(self.edit_profile(profile, &args.at, args.patch)?)?)
            }
            Op::RemoveProfile => {
                let args: RemoveProfileArgs = decode(request.args)?;
                let profile = parse_id(&args.profile_id)?;
                Ok(json(self.remove_profile(profile, &args.at)?)?)
            }
            Op::EditModlist => {
                let args: EditModlistArgs = decode(request.args)?;
                let profile = parse_id(&args.profile_id)?;
                Ok(json(self.edit_modlist(profile, &args.at, args.edit)?)?)
            }
            Op::PluginView => {
                let args: PluginViewArgs = decode(request.args)?;
                Ok(json(self.plugin_view(
                    parse_id(&args.installation_id)?,
                    parse_id(&args.profile_id)?,
                )?)?)
            }
            Op::PluginEdit => {
                let args: PluginEditArgs = decode(request.args)?;
                Ok(json(self.plugin_edit(
                    parse_id(&args.installation_id)?,
                    parse_id(&args.profile_id)?,
                    &args.at,
                    &args.entries,
                )?)?)
            }
            Op::DeployPreview => {
                let args: DeployPreviewArgs = decode(request.args)?;
                let revision = parse_revision(&args.at_revision)?;
                let mode = parse_deployment_mode(&args.mode)?;
                let settings = deploy_settings(&args.settings)?;
                Ok(json(self.deploy_preview(revision, mode, settings)?)?)
            }
            Op::DeployApply => {
                let args: DeployApplyArgs = decode(request.args)?;
                let plan = PlanId::try_from_u64(parse_id(&args.plan_id)?)
                    .map_err(|_| WireError::new(Code::InvalidRequest))?;
                Ok(json(self.deploy_apply(plan)?)?)
            }
            Op::Restore => {
                let args: InstallationArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                Ok(json(self.restore_with_progress(installation, |_| {})?)?)
            }
            Op::Recover => {
                let args: InstallationArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                Ok(json(self.recover_pending(installation)?)?)
            }
            Op::Operation => {
                let args: OperationArgs = decode(request.args)?;
                Ok(json(self.operation(args)?)?)
            }
            Op::LaunchPreview => {
                let args: LaunchPreviewArgs = decode(request.args)?;
                Ok(json(self.launch_preview(args)?)?)
            }
            Op::LaunchApply => {
                let args: LaunchIdArgs = decode(request.args)?;
                Ok(json(self.launch_apply(args)?)?)
            }
            Op::LaunchStatus => {
                let args: LaunchIdArgs = decode(request.args)?;
                Ok(json(self.launch_status(args)?)?)
            }
            Op::LaunchCleanup => {
                let args: LaunchIdArgs = decode(request.args)?;
                Ok(json(self.launch_cleanup(args)?)?)
            }
            Op::LaunchDiscard => {
                let args: LaunchIdArgs = decode(request.args)?;
                Ok(json(self.launch_discard(args)?)?)
            }
            Op::OpenFolder => {
                let args: OpenFolderArgs = decode(request.args)?;
                Ok(json(self.open_folder(args)?)?)
            }
        }
    }

    fn setup(
        &mut self,
        selection: Selection,
        steam_library: Option<&Path>,
    ) -> Result<SelectedInstallation, WireError> {
        let (path, picked) = match selection {
            Selection::CliPath(path) => (path, None),
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Installation)? {
                Source::Installation(picked) => (picked.path.clone(), Some(picked)),
                Source::Archive(_) => return Err(WireError::new(Code::InvalidRequest)),
            },
        };
        if path.as_os_str().is_empty() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        // The locator is durable, so resolve it once and use that exact path
        // for both the bind and the journal record. A relative path must never
        // become the stored location.
        let selection =
            std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let game_key = picked.as_ref().map_or_else(
            || DEFAULT_GAME_KEY.to_owned(),
            |picked| picked.game_key.clone(),
        );
        let game = game(&game_key)?;
        let binding =
            marduk_platform::bind_installation(&selection, &game.layout).map_err(root_error)?;
        let (installation, data) = binding.identities();
        if picked
            .as_ref()
            .is_some_and(|picked| picked.installation != *installation || picked.data != *data)
        {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let steamapps = match (picked.as_ref(), steam_library) {
            (Some(picked), _) => picked.steamapps.clone(),
            (None, Some(library)) => Some(verify_steam_library(library, installation, game)?),
            (None, None) => None,
        };
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let selected = self
            .journal
            .select_verified_game_installation(
                &selection,
                &game_key,
                steamapps.as_deref(),
                installation,
                data,
            )
            .map_err(deploy_error)?;
        self.selection_changed(previous.as_ref(), &selected);
        self.ensure_default_profile(&selected)?;
        Ok(selected)
    }

    /// Report Steam's read-only observations and mint one-use handles for the
    /// candidates that bind as this game. Nothing is registered or selected.
    fn scan_installations_at(
        &mut self,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        let game = game(DEFAULT_GAME_KEY)?;
        let scan = marduk_platform::steam::scan_libraries(client_roots, game.steam_app_id);
        let mut candidates = Vec::new();
        let mut pairs: Vec<(RootIdentity, RootIdentity)> = Vec::new();
        for install in scan.installs {
            if candidates.len() >= selection::MAX_SELECTIONS {
                break;
            }
            let Ok(binding) = marduk_platform::bind_installation(&install.root, &game.layout)
            else {
                continue;
            };
            let (installation, data) = binding.identities();
            if pairs
                .iter()
                .any(|(known, known_data)| known == installation && known_data == data)
            {
                continue;
            }
            let selection_id = self.selections.insert_installation_for(
                game.key,
                install.root,
                installation.clone(),
                data.clone(),
                Some(install.steamapps),
            )?;
            pairs.push((installation.clone(), data.clone()));
            candidates.push(InstallationCandidate {
                selection_id: selection_id.to_string(),
                game_key: game.key.to_owned(),
                label: game.display_name.to_owned(),
            });
        }
        let issues = scan
            .issues
            .into_iter()
            .map(|issue| InstallationIssue {
                label: issue.path.display().to_string(),
                kind: match issue.kind {
                    marduk_platform::steam::SteamIssueKind::Unreadable => ScanIssueKind::Unreadable,
                    marduk_platform::steam::SteamIssueKind::InvalidMetadata => {
                        ScanIssueKind::InvalidMetadata
                    }
                },
            })
            .collect();
        Ok(InstallationScan { candidates, issues })
    }

    /// Synthetic scan with explicit client roots.
    #[doc(hidden)]
    pub fn proof_scan_installations(
        &mut self,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        self.scan_installations_at(client_roots)
    }

    /// Every registration in stable id order. Availability is observed now and
    /// never persisted.
    fn list_installations(&mut self) -> Result<Vec<ListedInstallation>, WireError> {
        let records = self.journal.installations().map_err(deploy_error)?;
        let mut listed = Vec::with_capacity(records.len());
        for record in records {
            let game = game(&record.game_key)?;
            let target = match marduk_platform::reopen_installation(
                &record.locator,
                &game.layout,
                &record.installation,
                &record.data,
            ) {
                Ok(_) => Availability {
                    available: true,
                    blocker: None,
                },
                Err(error) => Availability {
                    available: false,
                    blocker: Some(root_error(error)),
                },
            };
            let settings = match record.steamapps.as_deref().and_then(|steamapps| {
                marduk_platform::steam::settings_paths(
                    steamapps,
                    game.steam_app_id,
                    game.settings_directory,
                )
            }) {
                Some(_) => Availability {
                    available: true,
                    blocker: None,
                },
                None => Availability {
                    available: false,
                    blocker: Some(WireError::with_message(
                        Code::TargetUnavailable,
                        "settings paths are unavailable; run Skyrim once from Steam and retry registration",
                    )),
                },
            };
            listed.push(ListedInstallation {
                id: decimal(record.id),
                game_key: record.game_key,
                label: label(&record.locator),
                selected: record.selected,
                target,
                settings,
            });
        }
        Ok(listed)
    }

    /// Change only the selected registration. The record's files and journal
    /// are untouched even when its root is currently unavailable.
    fn select_installation(&mut self, id: u64) -> Result<SelectedInstallation, WireError> {
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let selected = self
            .journal
            .select_installation(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
        self.selection_changed(previous.as_ref(), &selected);
        Ok(selected)
    }

    fn selection_changed(
        &mut self,
        before: Option<&SelectedInstallation>,
        after: &SelectedInstallation,
    ) {
        if before.map(|selected| selected.id) != Some(after.id) {
            self.selections.discard(Purpose::Installation);
        }
    }

    /// The selected profile of the selected installation.
    fn current_profile(&mut self) -> Result<ProfileId, WireError> {
        let selected = self.selected_pair()?;
        let profile = self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
        Ok(ProfileId::new(profile))
    }

    fn list_profiles(&mut self, installation: u64) -> Result<Vec<ProfileHeader>, WireError> {
        let headers = self
            .catalog
            .profile_headers(installation)
            .map_err(import_error)?;
        Ok(headers.into_iter().map(profile_header_dto).collect())
    }

    fn profile_result(&mut self, profile: u64) -> Result<ProfileView, WireError> {
        let view = self.catalog.profile_view(profile).map_err(import_error)?;
        Ok(profile_view_dto(view))
    }

    fn select_profile(
        &mut self,
        installation: u64,
        profile: u64,
    ) -> Result<ProfileView, WireError> {
        let view = self
            .catalog
            .select_profile(installation, profile)
            .map_err(import_error)?;
        Ok(profile_view_dto(view))
    }

    fn create_profile(&mut self, installation: u64, name: &str) -> Result<ProfileView, WireError> {
        let selected = self.installation(installation)?;
        let inis = self.profile_seed(&selected)?;
        let view = self
            .catalog
            .create_profile(installation, name, &inis)
            .map_err(import_error)?;
        Ok(profile_view_dto(view))
    }

    fn copy_profile(&mut self, profile: u64, name: &str) -> Result<ProfileView, WireError> {
        let view = self
            .catalog
            .copy_profile(profile, name)
            .map_err(import_error)?;
        Ok(profile_view_dto(view))
    }

    fn edit_profile(
        &mut self,
        profile: u64,
        at: &str,
        patch: HeaderPatchArgs,
    ) -> Result<ProfileHeader, WireError> {
        let header = self
            .catalog
            .edit_profile(
                profile,
                at,
                marduk_storage::library::HeaderPatch {
                    name: patch.name,
                    hidden: patch.hidden,
                    locked: patch.locked,
                },
            )
            .map_err(edit_error)?;
        Ok(profile_header_dto(header))
    }

    fn remove_profile(&mut self, profile: u64, at: &str) -> Result<RemovedProfile, WireError> {
        let (removed, selected) = self
            .catalog
            .remove_profile(profile, at)
            .map_err(edit_error)?;
        Ok(RemovedProfile {
            removed_profile_id: decimal(removed),
            selected_profile_id: decimal(selected),
        })
    }

    fn edit_modlist(
        &mut self,
        profile: u64,
        at: &str,
        edit: EditArgs,
    ) -> Result<ProfileView, WireError> {
        let view = self
            .catalog
            .edit_modlist(profile, at, edit.into_edit()?)
            .map_err(edit_error)?;
        Ok(profile_view_dto(view))
    }

    /// The INIs a new profile starts from: the installation's staged baseline,
    /// captured once from a verified unowned binding.
    ///
    /// Capture runs under the root then library gate, stages a complete
    /// temporary directory and publishes it no-replace. Every registered
    /// installation that resolves to the same settings directories must be
    /// unowned, not only the one being configured.
    fn profile_seed(
        &mut self,
        selected: &SelectedInstallation,
    ) -> Result<Vec<(String, Vec<u8>)>, WireError> {
        let game = game(&selected.game_key)?;
        let baselines_path = self.app_data.join("profiles/baselines");
        let name = decimal(selected.id);
        let baseline_path = baselines_path.join(&name);
        if baseline_path.is_dir() {
            return Ok(read_baseline(&baseline_path, game.ini_files));
        }
        // An unavailable binding is not permission to capture.
        let binding = match self.reopen(selected) {
            Ok(binding) => binding,
            Err(_) => return Ok(Vec::new()),
        };
        let Some(steamapps) = selected.steamapps.as_deref() else {
            return Ok(Vec::new());
        };
        let Some(paths) = marduk_platform::steam::settings_paths(
            steamapps,
            game.steam_app_id,
            game.settings_directory,
        ) else {
            return Ok(Vec::new());
        };

        let _root = self.catalog.root_lock().map_err(import_error)?;
        let _library = self.catalog.lock().map_err(import_error)?;
        if baseline_path.is_dir() {
            return Ok(read_baseline(&baseline_path, game.ini_files));
        }
        let Ok(ini_identity) = marduk_platform::effects::directory_identity(&paths.ini) else {
            return Ok(Vec::new());
        };
        let Ok(plugins_identity) = marduk_platform::effects::directory_identity(&paths.plugins)
        else {
            return Ok(Vec::new());
        };
        if !matches!(
            binding
                .deployment_owner(self.catalog.id())
                .map_err(deploy_error)?,
            marduk_platform::DeploymentOwner::Vacant
        ) || self.baseline_conflict(&ini_identity, &plugins_identity)?
        {
            return Ok(Vec::new());
        }
        let root = marduk_platform::open_private_directory(&self.app_data).map_err(root_error)?;
        let profiles =
            marduk_platform::open_private_child_directory(&root, "profiles").map_err(root_error)?;
        let baselines = marduk_platform::open_private_child_directory(&profiles, "baselines")
            .map_err(root_error)?;

        // Stage one complete directory beside the final name, then publish it
        // without replacing. A partial capture never becomes the baseline.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let cleanup = |path: &Path| {
            let _ = fs::remove_dir_all(path);
        };
        // Create a fresh staging directory: an old temp is never reopened and
        // published as an empty or stale baseline.
        let mut attempt = 0;
        let (temp_name, temp_path, staged) = loop {
            attempt += 1;
            let candidate = format!(
                ".{name}.tmp-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let path = baselines_path.join(&candidate);
            match fs::create_dir(&path) {
                Ok(()) => {
                    match marduk_platform::open_private_child_directory_existing(
                        &baselines, &candidate,
                    ) {
                        Ok(directory) => break (candidate, path, directory),
                        Err(error) => {
                            cleanup(&path);
                            // RootError carries no OS detail; the step name is the diagnostic.
                            return Err(WireError::with_message(
                                Code::Io,
                                format!("open the staged baseline directory: {error}"),
                            ));
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 8 => {
                    continue;
                }
                Err(error) => {
                    return Err(io_error("create a staged baseline directory", &error));
                }
            }
        };
        let mut seeded = Vec::new();
        for ini in game.ini_files {
            let source = paths.ini.join(ini);
            if let Ok(bytes) = fs::read(&source) {
                if let Err(error) = write_seed(&staged, ini, &bytes) {
                    cleanup(&temp_path);
                    return Err(error);
                }
                seeded.push(((*ini).to_owned(), bytes));
            }
        }
        if let Err(error) = marduk_platform::effects::sync_bound_directory(&staged, &temp_path) {
            cleanup(&temp_path);
            // RootError carries no OS detail; the step name is the diagnostic.
            return Err(WireError::with_message(
                Code::Io,
                format!("flush the staged baseline directory: {error}"),
            ));
        }
        drop(staged);
        if let Err(error) = marduk_platform::effects::move_noreplace_in(
            &baselines,
            &baselines_path,
            &temp_name,
            &name,
        ) {
            cleanup(&temp_path);
            return Err(io_error("publish the baseline directory", &error));
        }
        marduk_platform::effects::sync_bound_directory(&baselines, &baselines_path)
            .map_err(root_error)?;
        Ok(seeded)
    }

    /// Whether another registered installation that resolves to the same
    /// settings directories already carries an owned or foreign marker.
    fn baseline_conflict(
        &mut self,
        target_ini: &marduk_core::root_identity::RootIdentity,
        target_plugins: &marduk_core::root_identity::RootIdentity,
    ) -> Result<bool, WireError> {
        for record in self.journal.installations().map_err(deploy_error)? {
            let Ok(definition) = game(&record.game_key) else {
                continue;
            };
            let Some(steamapps) = record.steamapps.as_deref() else {
                continue;
            };
            let Some(paths) = marduk_platform::steam::settings_paths(
                steamapps,
                definition.steam_app_id,
                definition.settings_directory,
            ) else {
                continue;
            };
            let Ok(ini_identity) = marduk_platform::effects::directory_identity(&paths.ini) else {
                continue;
            };
            let Ok(plugins_identity) = marduk_platform::effects::directory_identity(&paths.plugins)
            else {
                continue;
            };
            if ini_identity != *target_ini || plugins_identity != *target_plugins {
                continue;
            }
            let Ok(binding) = marduk_platform::reopen_installation(
                &record.locator,
                &definition.layout,
                &record.installation,
                &record.data,
            ) else {
                continue;
            };
            if !matches!(
                binding
                    .deployment_owner(self.catalog.id())
                    .map_err(deploy_error)?,
                marduk_platform::DeploymentOwner::Vacant
            ) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Create the installation's Default when neither a profile nor a selection
    /// exists yet. A failure leaves the installation registered.
    fn ensure_default_profile(&mut self, selected: &SelectedInstallation) -> Result<(), WireError> {
        if self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
            .is_some()
        {
            return Ok(());
        }
        let inis = self.profile_seed(selected)?;
        self.catalog
            .create_profile(selected.id, "Default", &inis)
            .map_err(import_error)?;
        Ok(())
    }

    fn status(&mut self) -> Result<WorkspaceStatus, WireError> {
        let selected = self.journal.selected_installation().map_err(deploy_error)?;
        self.status_from(selected)
    }

    fn status_from(
        &mut self,
        selected: Option<SelectedInstallation>,
    ) -> Result<WorkspaceStatus, WireError> {
        // The selected profile is a projection over editable documents. A bad
        // document never blocks status, Restore, Recover or operation reads.
        let mut profile = None;
        let mut profile_error = None;
        let mut active_profile_id = None;

        let mut installation = None;
        let mut target = Availability {
            available: false,
            blocker: Some(WireError::new(Code::TargetUnavailable)),
        };
        let mut pending = None;
        let mut active_generation_id = None;
        let mut deployment = None;
        // Client deploy/restore is available only where the recorded pair still
        // reopens, both roots sit on a volume the record proves, and the app and
        // game roots share a rename domain. The locator's volume class alone is
        // not evidence. No bound installation has no proven pair.
        let mut effects = Availability {
            available: false,
            blocker: Some(unsupported_effect()),
        };

        if let Some(selected) = selected {
            match self.reopen(&selected) {
                Ok(binding) => {
                    target = Availability {
                        available: true,
                        blocker: None,
                    };
                    (effects, deployment) = self.deployment_state(&selected, &binding);
                }
                Err(error) => {
                    target.blocker = Some(error.clone());
                    effects.blocker = Some(error);
                }
            }
            let SelectedInstallation {
                id,
                locator,
                pending: pending_status,
                active_generation,
                ..
            } = selected;

            installation = Some(Installation {
                id: decimal(id),
                label: label(&locator),
            });
            active_generation_id = active_generation.map(decimal);
            pending = pending_status.map(operation);
            active_profile_id = self
                .journal
                .active_profile(&selected.data)
                .map_err(deploy_error)?
                .map(|profile| decimal(profile.get()));
            match self.catalog.selected_profile(id).map_err(import_error)? {
                Some(selected_profile) => {
                    match self.catalog.named_profile(ProfileId::new(selected_profile)) {
                        Ok(named) => profile = Some(snapshot_dto(named)),
                        Err(error) => {
                            let mut error = import_error(error);
                            if error.code == Code::InvalidProfileFile {
                                // Name the profile's header document so a client
                                // can offer "open profile document" even when the
                                // failing sibling is the modlist.
                                let header = self
                                    .app_data
                                    .join("profiles")
                                    .join(decimal(selected_profile))
                                    .join("profile.toml");
                                let detail = error.message.take().unwrap_or_default();
                                error.message = Some(format!(
                                    "{}: the profile is unreadable ({detail})",
                                    header.display()
                                ));
                            }
                            profile_error = Some(error);
                        }
                    }
                }
                None => {}
            }
        }

        let import = if self.catalog.stage_available() {
            Availability {
                available: true,
                blocker: None,
            }
        } else {
            Availability {
                available: false,
                blocker: Some(WireError::new(Code::StageUnavailable)),
            }
        };

        Ok(WorkspaceStatus {
            installation,
            profile,
            profile_error,
            active_profile_id,
            availability: AvailabilitySet {
                target,
                import,
                deploy: effects.clone(),
                restore: effects,
            },
            modes: host_modes(),
            pending,
            active_generation_id,
            deployment,
            reconciliation: self.reconciliation.clone(),
        })
    }

    fn import_preview(
        &mut self,
        selection: Selection,
        profile_id: String,
        at_revision: String,
        target: ImportTarget,
    ) -> Result<Prepared, WireError> {
        let revision = parse_revision(&at_revision)?;
        let profile = ProfileId::new(parse_id(&profile_id)?);
        // The preview binds the profile the client is looking at; an import for
        // another installation's selection could never be applied.
        if self.current_profile()? != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        // Validate the token and stage before consuming the picker handle, so a
        // refused preview leaves the selected file available.
        if !self.catalog.stage_available() {
            return Err(WireError::new(Code::StageUnavailable));
        }
        // Lock and both documents are validated before consuming the handle.
        if self
            .catalog
            .profile_view(profile.get())
            .map_err(import_error)?
            .header
            .locked
        {
            return Err(WireError::new(Code::ProfileLocked));
        }
        if self.catalog.profile_token(profile).map_err(import_error)? != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let input = match selection {
            Selection::CliPath(path) => {
                File::open(&path).map_err(|error| io_error("open the chosen archive", &error))?
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Archive)? {
                Source::Archive(file) => file,
                Source::Installation(_) => return Err(WireError::new(Code::InvalidRequest)),
            },
        };
        let plan = BeginImport {
            profile,
            expected_revision: revision,
            target,
        };
        let prepared = self
            .catalog
            .prepare_import_mapped(input, plan, map_import)
            .map_err(import_error)?;
        Ok(prepared_dto(prepared))
    }

    fn reinstall_preview(&mut self, args: ReinstallPreviewArgs) -> Result<Prepared, WireError> {
        let revision = parse_revision(&args.at)?;
        let profile = ProfileId::new(parse_id(&args.profile_id)?);
        let member = MemberId::new(parse_id(&args.member_id)?);
        if self.current_profile()? != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        if !self.catalog.stage_available() {
            return Err(WireError::new(Code::StageUnavailable));
        }
        if self
            .catalog
            .profile_view(profile.get())
            .map_err(import_error)?
            .header
            .locked
        {
            return Err(WireError::new(Code::ProfileLocked));
        }
        if self.catalog.profile_token(profile).map_err(import_error)? != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        self.catalog
            .ensure_member(profile, member.get())
            .map_err(import_error)?;
        let expected = self
            .catalog
            .member_import_digest(profile, member)
            .map_err(import_error)?;
        let input = match args.selection()? {
            Selection::CliPath(path) => {
                File::open(&path).map_err(|error| io_error("open the chosen archive", &error))?
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Archive)? {
                Source::Archive(file) => file,
                Source::Installation(_) => return Err(WireError::new(Code::InvalidRequest)),
            },
        };
        let plan = BeginImport {
            profile,
            expected_revision: revision,
            target: ImportTarget::Replace { member },
        };
        let prepared = self
            .catalog
            .prepare_reinstall_mapped(input, plan, expected, map_import)
            .map_err(import_error)?;
        Ok(prepared_dto(prepared))
    }

    fn import_apply(&mut self, args: ImportApplyArgs) -> Result<Snapshot, WireError> {
        let id = ImportId::try_from_u64(parse_id(&args.import_id)?)
            .map_err(|_| WireError::new(Code::InvalidRequest))?;
        // Publication stays inside the app-owned library: the adapter re-observes
        // the staged bytes before the catalog records visible membership.
        let snapshot = self.catalog.publish_import(id).map_err(import_error)?;
        let names = self.catalog.import_result_names(id).map_err(import_error)?;
        Ok(snapshot_dto(NamedProfile { snapshot, names }))
    }

    fn order(&mut self, args: OrderArgs) -> Result<Snapshot, WireError> {
        let revision = parse_revision(&args.at_revision)?;
        let members = args
            .member_ids
            .iter()
            .map(|value| parse_id(value).map(MemberId::new))
            .collect::<Result<Vec<_>, _>>()?;
        let profile = self.current_profile()?;
        let named = self
            .catalog
            .order(profile, revision, &members)
            .map_err(edit_error)?;
        Ok(snapshot_dto(named))
    }

    /// The verified settings directories for one registration, preferring the
    /// proof lane's explicit pair over the live Steam route.
    fn settings_paths_for(
        &self,
        installation_id: u64,
        steamapps: Option<&Path>,
        game: &GameDefinition,
    ) -> Option<marduk_platform::steam::SettingsPaths> {
        if let Some(paths) = self.proof_settings.get(&installation_id) {
            return Some(paths.clone());
        }
        if let Some(roles) = &self.settings_roles {
            let plugins = roles
                .iter()
                .find(|(name, _)| name == "PluginSettings")
                .map(|(_, path)| path.clone());
            let ini = roles
                .iter()
                .find(|(name, _)| name == "GameIni")
                .map(|(_, path)| path.clone());
            if let (Some(plugins), Some(ini)) = (plugins, ini) {
                return Some(marduk_platform::steam::SettingsPaths { plugins, ini });
            }
        }
        steamapps.and_then(|steamapps| {
            marduk_platform::steam::settings_paths(
                steamapps,
                game.steam_app_id,
                game.settings_directory,
            )
        })
    }

    fn selected_settings_paths(
        &self,
        selected: &SelectedInstallation,
        game: &GameDefinition,
    ) -> Result<marduk_platform::steam::SettingsPaths, WireError> {
        self.settings_paths_for(selected.id, selected.steamapps.as_deref(), game)
            .ok_or_else(full_settings_unsupported)
    }

    /// Settings paths for an already-recorded full plan or generation.
    ///
    /// Preview reports a missing settings route as an unsupported
    /// configuration; Apply, Restore and Recover operate on recorded work, so a
    /// route that no longer resolves is an unavailable target.
    fn recorded_settings_paths(
        &self,
        selected: &SelectedInstallation,
        game: &GameDefinition,
    ) -> Result<marduk_platform::steam::SettingsPaths, WireError> {
        self.settings_paths_for(selected.id, selected.steamapps.as_deref(), game)
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// The live plugin settings directory alone. The read-only plugin view does
    /// not need the INI side.
    fn settings_plugin_dir_for(
        &self,
        installation_id: u64,
        steamapps: Option<&Path>,
        game: &GameDefinition,
    ) -> Option<PathBuf> {
        if let Some(paths) = self.proof_settings.get(&installation_id) {
            return Some(paths.plugins.clone());
        }
        if let Some(roles) = &self.settings_roles {
            return roles
                .iter()
                .find(|(name, _)| name == "PluginSettings")
                .map(|(_, path)| path.clone());
        }
        steamapps.and_then(|steamapps| {
            marduk_platform::steam::plugin_settings_path(
                steamapps,
                game.steam_app_id,
                game.settings_directory,
            )
        })
    }

    /// The label of another registration that resolves to either settings
    /// directory identity. A `full` route refuses before any write.
    fn settings_shared_label(
        &mut self,
        selected: &SelectedInstallation,
        paths: &marduk_platform::steam::SettingsPaths,
    ) -> Result<Option<String>, WireError> {
        let plugins = match marduk_platform::effects::directory_identity(&paths.plugins) {
            Ok(identity) => identity,
            Err(_) => return Ok(None),
        };
        let ini = match marduk_platform::effects::directory_identity(&paths.ini) {
            Ok(identity) => identity,
            Err(_) => return Ok(None),
        };
        for record in self.journal.installations().map_err(deploy_error)? {
            if record.id == selected.id {
                continue;
            }
            let Ok(definition) = game(&record.game_key) else {
                continue;
            };
            let Some(other) =
                self.settings_paths_for(record.id, record.steamapps.as_deref(), definition)
            else {
                continue;
            };
            let other_plugins = marduk_platform::effects::directory_identity(&other.plugins).ok();
            let other_ini = marduk_platform::effects::directory_identity(&other.ini).ok();
            if other_plugins.as_ref() == Some(&plugins) || other_ini.as_ref() == Some(&ini) {
                return Ok(Some(label(&record.locator)));
            }
        }
        Ok(None)
    }

    fn settings_refusal(label: String) -> WireError {
        WireError::with_message(
            Code::Busy,
            format!("settings are owned by another registration: {label}"),
        )
    }

    /// Read the raw reviewed settings inputs once.
    ///
    /// The seal and the payload are derived from these exact values; Apply
    /// re-reads the same inputs and recomputes the seal the same way.
    fn read_settings_sources(
        &mut self,
        selected: &SelectedInstallation,
        game: &GameDefinition,
        profile: ProfileId,
    ) -> Result<SettingsSources, WireError> {
        let loadorder = self
            .catalog
            .read_loadorder(profile.get())
            .map_err(import_error)?;
        let ccc = match fs::read(selected.locator.join("Skyrim.ccc")) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(io_error("read Skyrim.ccc", &error)),
        };
        let directory = self
            .catalog
            .profile_path_for(profile.get())
            .map_err(import_error)?;
        let mut ini = Vec::new();
        for name in game.ini_files {
            let bytes = match fs::read(directory.join(name)) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(io_error("read a profile settings file", &error)),
            };
            ini.push((*name, bytes));
        }
        Ok(SettingsSources {
            loadorder,
            ccc,
            ini,
        })
    }

    /// The seal of the exact reviewed settings inputs.
    fn settings_current_seal(
        &mut self,
        selected: &SelectedInstallation,
        game: &GameDefinition,
        profile: ProfileId,
        inventory: Option<[u8; 32]>,
    ) -> Result<[u8; 32], WireError> {
        let sources = self.read_settings_sources(selected, game, profile)?;
        Ok(settings_seal(profile, &sources, inventory))
    }

    /// Compute the reviewed settings payloads and reviewed seal for one plan.
    fn reviewed_settings(
        &mut self,
        selected: &SelectedInstallation,
        game: &GameDefinition,
        profile: ProfileId,
        snapshot: &ProfileSnapshot,
        inputs: &marduk_core::resolve::ResolvedInputs,
    ) -> Result<(SettingsInputs, Vec<String>), WireError> {
        let paths = self.selected_settings_paths(selected, game)?;
        if let Some(label) = self.settings_shared_label(selected, &paths)? {
            return Err(Self::settings_refusal(label));
        }
        let binding = marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini)
            .map_err(|_| full_settings_unsupported())?;
        let roots = SettingsRoots {
            plugins: binding.identities().0.clone(),
            ini: binding.identities().1.clone(),
        };
        let sources = self.read_settings_sources(selected, game, profile)?;
        let loadorder = skyrim_se::parse_loadorder(&sources.loadorder).map_err(plugin_error)?;
        let ccc = sources.ccc.as_deref().unwrap_or(&[]);
        let implicit = skyrim_se::implicit_plugins(ccc).map_err(plugin_error)?;
        let managed = self.managed_plugins(snapshot, inputs)?;

        let live_path = binding
            .resolve_leaf(
                RootRole::PluginSettings,
                &RelativePath::parse(game.plugin_file).unwrap(),
            )
            .map_err(root_error)?
            .path;
        let live = match fs::read(&live_path) {
            Ok(bytes) => skyrim_se::parse_plugins_txt(&bytes).map_err(plugin_error)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => skyrim_se::LivePlugins {
                entries: Vec::new(),
                ignored: Vec::new(),
            },
            Err(error) => return Err(io_error("read the live plugin list", &error)),
        };
        let generated = skyrim_se::generate_plugins_txt(&loadorder, &managed, &live, &implicit)
            .map_err(plugin_error)?;

        let mut files = Vec::new();
        files.push(settings_file(
            RootRole::PluginSettings,
            game.plugin_file,
            generated.bytes,
        ));
        for (name, bytes) in &sources.ini {
            if let Some(bytes) = bytes {
                files.push(settings_file(RootRole::GameIni, name, bytes.clone()));
            }
        }
        // The seal is computed from the exact bytes that built the payload, not
        // from a second read.
        let seal = settings_seal(profile, &sources, inputs.inventory);
        Ok((
            SettingsInputs { roots, files, seal },
            generated.ignored_live,
        ))
    }

    fn mod_plugin_path(
        &self,
        mod_id: marduk_core::ids::ModId,
        relative: &RelativePath,
    ) -> Result<PathBuf, WireError> {
        let mut path = self.app_data.join("mods").join(mod_id.get().to_string());
        for component in relative.as_str().split('/') {
            path = resolve_component(&path, component).map_err(|_| {
                WireError::with_message(
                    Code::UnsupportedTarget,
                    format!("the reviewed plugin {relative:?} is unavailable"),
                )
            })?;
        }
        Ok(path)
    }

    /// The profile plugin rows and `at` token. It reads only the profile
    /// loadorder and the reviewed inventory; the live file is not consulted.
    fn plugin_rows(
        &mut self,
        selected: &SelectedInstallation,
        profile_id: u64,
    ) -> Result<(String, Vec<PluginEntry>), WireError> {
        let profile = ProfileId::new(profile_id);
        let snapshot = self
            .catalog
            .named_profile(profile)
            .map_err(import_error)?
            .snapshot;
        let inputs = self
            .catalog
            .deployment_inputs(profile)
            .map_err(import_error)?;
        let loadorder_bytes = self
            .catalog
            .read_loadorder(profile_id)
            .map_err(import_error)?;
        let loadorder = skyrim_se::parse_loadorder(&loadorder_bytes).map_err(plugin_error)?;
        let ccc = match fs::read(selected.locator.join("Skyrim.ccc")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(io_error("read Skyrim.ccc", &error)),
        };
        let implicit = skyrim_se::implicit_plugins(&ccc).map_err(plugin_error)?;
        let managed = self.managed_plugins(&snapshot, &inputs)?;
        let rows = skyrim_se::effective_plugins(&loadorder, &managed, &implicit);
        Ok((
            sha256_hex(&loadorder_bytes),
            rows.into_iter()
                .map(|row| PluginEntry {
                    name: row.name,
                    enabled: row.enabled,
                    implicit: row.implicit,
                })
                .collect(),
        ))
    }

    fn plugin_view(
        &mut self,
        installation_id: u64,
        profile_id: u64,
    ) -> Result<PluginView, WireError> {
        let selected = self.installation(installation_id)?;
        let view = self
            .catalog
            .profile_view(profile_id)
            .map_err(import_error)?;
        if view.header.installation_id != installation_id {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let game = game(&selected.game_key)?;
        let (at, profile) = self.plugin_rows(&selected, profile_id)?;
        let directory = self
            .settings_plugin_dir_for(selected.id, selected.steamapps.as_deref(), game)
            .ok_or_else(full_settings_unsupported)?;
        let live_path = marduk_platform::settings::live_leaf(&directory, game.plugin_file)
            .map_err(root_error)?;
        let live = match fs::read(&live_path) {
            Ok(bytes) => {
                let parsed = skyrim_se::parse_plugins_txt(&bytes).map_err(plugin_error)?;
                PluginLive {
                    absent: false,
                    entries: parsed
                        .entries
                        .into_iter()
                        .map(|entry| PluginEntry {
                            name: entry.name,
                            enabled: entry.enabled,
                            implicit: false,
                        })
                        .collect(),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => PluginLive {
                absent: true,
                entries: Vec::new(),
            },
            Err(error) => return Err(io_error("read the live plugin list", &error)),
        };
        Ok(PluginView { at, profile, live })
    }

    fn plugin_edit(
        &mut self,
        installation_id: u64,
        profile_id: u64,
        at: &str,
        entries: &[PluginEntryArgs],
    ) -> Result<PluginView, WireError> {
        let selected = self.installation(installation_id)?;
        let view = self
            .catalog
            .profile_view(profile_id)
            .map_err(import_error)?;
        if view.header.installation_id != installation_id {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let (current_at, current_rows) = self.plugin_rows(&selected, profile_id)?;
        if current_at != at {
            return Err(WireError::new(Code::StalePlan));
        }
        let current = PluginView {
            at: current_at,
            profile: current_rows,
            live: PluginLive {
                absent: true,
                entries: Vec::new(),
            },
        };
        let implicit_names: std::collections::BTreeSet<String> = current
            .profile
            .iter()
            .filter(|row| row.implicit)
            .map(|row| row.name.to_ascii_lowercase())
            .collect();
        let expected: std::collections::BTreeSet<String> = current
            .profile
            .iter()
            .filter(|row| !row.implicit)
            .map(|row| row.name.to_ascii_lowercase())
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut ordered = Vec::with_capacity(entries.len());
        for entry in entries {
            let key = entry.name.to_ascii_lowercase();
            if implicit_names.contains(&key) || !seen.insert(key.clone()) {
                return Err(WireError::new(Code::InvalidOrder));
            }
            ordered.push(skyrim_se::LoadOrderEntry {
                name: entry.name.clone(),
                enabled: entry.enabled,
            });
        }
        if seen != expected {
            return Err(WireError::new(Code::InvalidOrder));
        }
        let bytes = skyrim_se::render_loadorder(&ordered);
        self.catalog
            .write_loadorder(profile_id, at, &bytes)
            .map_err(edit_error)?;
        self.plugin_view(installation_id, profile_id)
    }

    fn managed_plugins(
        &self,
        snapshot: &ProfileSnapshot,
        inputs: &marduk_core::resolve::ResolvedInputs,
    ) -> Result<Vec<skyrim_se::ManagedPlugin>, WireError> {
        let resolved = marduk_core::resolve::resolve_files(snapshot, inputs)
            .map_err(|_| WireError::new(Code::StalePlan))?;
        let mut winners: BTreeMap<String, u64> = BTreeMap::new();
        for entry in &resolved.entries {
            if entry.target.root != RootRole::Data || entry.target.relative.as_str().contains('/') {
                continue;
            }
            if !is_plugin_name(entry.target.relative.as_str()) {
                continue;
            }
            if let Some(candidate) = entry.candidates.last() {
                winners.insert(
                    entry.target.relative.as_str().to_ascii_lowercase(),
                    candidate.mod_id.get(),
                );
            }
        }
        let mut managed = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for member in snapshot.members.iter().filter(|member| member.enabled) {
            let Some(manifest) = inputs.manifests.get(&member.mod_id) else {
                continue;
            };
            for target in manifest {
                if target.root != RootRole::Data || target.relative.as_str().contains('/') {
                    continue;
                }
                let name = target.relative.as_str();
                if !is_plugin_name(name) {
                    continue;
                }
                let key = name.to_ascii_lowercase();
                if winners.get(&key) != Some(&member.mod_id.get()) || !seen.insert(key) {
                    continue;
                }
                let path = self.mod_plugin_path(member.mod_id, &target.relative)?;
                let file = File::open(&path).map_err(|_| {
                    WireError::with_message(
                        Code::UnsupportedTarget,
                        format!("the reviewed plugin {name} could not be read"),
                    )
                })?;
                let bytes = read_plugin_header(file).map_err(|_| {
                    WireError::with_message(
                        Code::UnsupportedTarget,
                        format!("the reviewed plugin {name} has no readable TES4 header"),
                    )
                })?;
                let facts = skyrim_se::read_plugin_facts(&bytes).map_err(|_| {
                    WireError::with_message(
                        Code::UnsupportedTarget,
                        format!("the reviewed plugin {name} has no readable TES4 header"),
                    )
                })?;
                managed.push(skyrim_se::ManagedPlugin {
                    name: name.to_owned(),
                    facts,
                });
            }
        }
        Ok(managed)
    }

    /// Resolve one registered folder and hand it to the platform opener.
    ///
    /// No request carries a path: every arm starts from the catalog root or a
    /// registered installation/profile/mod identity, re-verifies it, and
    /// refuses before the opener is called.
    fn open_folder(&mut self, args: OpenFolderArgs) -> Result<Opened, WireError> {
        let OpenFolderArgs {
            kind,
            installation_id,
            profile_id,
            mod_id,
        } = args;
        let path = match kind {
            OpenFolderKind::Library => {
                if installation_id.is_some() || profile_id.is_some() || mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                openable_directory(self.catalog.root().join("mods"))?
            }
            OpenFolderKind::Game => {
                if profile_id.is_some() || mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let selected = self.folder_installation(installation_id.as_deref())?;
                // A moved or replaced locator must not hand the new directory at
                // the recorded path to the opener; re-prove the recorded pair
                // first, as deploy does.
                self.reopen(&selected)?;
                openable_directory(selected.locator)?
            }
            OpenFolderKind::Profile => {
                if mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let profile_id = profile_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let selected = self.folder_installation(installation_id.as_deref())?;
                let profile = parse_id(&profile_id)?;
                self.require_profile_owner(&selected, profile)?;
                let path = self
                    .catalog
                    .profile_path_for(profile)
                    .map_err(import_error)?;
                openable_directory(path)?
            }
            OpenFolderKind::Mod => {
                if installation_id.is_some() || profile_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let mod_id = mod_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let path = self
                    .catalog
                    .mod_path_for(parse_id(&mod_id)?)
                    .map_err(import_error)?;
                openable_directory(path)?
            }
            OpenFolderKind::Settings => {
                if mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let installation_id =
                    installation_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let profile_id = profile_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let selected = self.folder_installation(Some(&installation_id))?;
                let profile = parse_id(&profile_id)?;
                self.require_profile_owner(&selected, profile)?;
                let active = self
                    .journal
                    .active_profile(&selected.data)
                    .map_err(deploy_error)?;
                if selected.active_generation.is_some() && active == Some(ProfileId::new(profile)) {
                    let game = game(&selected.game_key)?;
                    let directory = self
                        .settings_plugin_dir_for(selected.id, selected.steamapps.as_deref(), game)
                        .ok_or_else(full_settings_unsupported)?;
                    openable_directory(directory)?
                } else {
                    let path = self
                        .catalog
                        .profile_path_for(profile)
                        .map_err(import_error)?;
                    openable_directory(path)?
                }
            }
        };
        if let Some(opens) = self.proof_folder_opens.as_mut() {
            opens.push(path);
        } else {
            marduk_platform::open_folder(&path).map_err(root_error)?;
        }
        Ok(Opened { opened: true })
    }

    fn folder_installation(
        &mut self,
        installation_id: Option<&str>,
    ) -> Result<SelectedInstallation, WireError> {
        let selected = self
            .journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if let Some(raw) = installation_id {
            if parse_id(raw)? != selected.id {
                return Err(WireError::new(Code::InvalidRequest));
            }
        }
        Ok(selected)
    }

    fn require_profile_owner(
        &self,
        selected: &SelectedInstallation,
        profile: u64,
    ) -> Result<(), WireError> {
        if self
            .catalog
            .profile_installation_id(profile)
            .map_err(import_error)?
            != selected.id
        {
            return Err(WireError::new(Code::InvalidRequest));
        }
        Ok(())
    }

    fn deploy_preview(
        &mut self,
        revision: ProfileRevision,
        mode: DeploymentMode,
        settings: &'static str,
    ) -> Result<Preview, WireError> {
        let selected = self.selected_pair()?;
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        // The client surface accepts only the one physical mode this platform
        // offers. A refused mode names the route; nothing is written and no
        // Copy publication is substituted.
        if mode != DeploymentMode::LinuxHardlink || !cfg!(target_os = "linux") {
            return Err(physical_unsupported());
        }
        self.preview_plan(selected, &binding, revision, mode, settings)
    }

    fn preview_plan(
        &mut self,
        selected: SelectedInstallation,
        binding: &InstallationBinding,
        revision: ProfileRevision,
        mode: DeploymentMode,
        settings: &'static str,
    ) -> Result<Preview, WireError> {
        self.require_native_effects(&selected, binding)?;
        let requested =
            DeploymentSettings::parse(settings).ok_or_else(full_settings_unsupported)?;
        let game = game(&selected.game_key)?;
        let settings_paths = if requested == DeploymentSettings::Full {
            Some(self.selected_settings_paths(&selected, game)?)
        } else {
            None
        };
        let mut port = self.native_effects(&selected, mode, settings_paths)?;
        let profile = self.current_profile()?;
        let named = self.catalog.named_profile(profile).map_err(import_error)?;
        if named.snapshot.revision != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let inputs = self
            .catalog
            .deployment_inputs(profile)
            .map_err(import_error)?;
        let (settings_inputs, ignored_live_entries) = if requested == DeploymentSettings::Full {
            let (reviewed, ignored) =
                self.reviewed_settings(&selected, game, profile, &named.snapshot, &inputs)?;
            (Some(reviewed), ignored)
        } else {
            (None, Vec::new())
        };
        let plan = marduk_core::deployment::preview_deployment_with_settings(
            &mut self.journal,
            &mut port,
            &named.snapshot,
            &inputs,
            &selected.installation,
            &selected.data,
            mode,
            requested,
            settings_inputs,
        )
        .map_err(deploy_error)?;
        // Rebuild the candidate list from the same resolver inputs. The plan
        // carries only the winning source, so this is where losing candidates
        // (including two members that share one installed revision) stay
        // visible in the preview.
        let resolved = marduk_core::resolve::resolve_files(&named.snapshot, &inputs)
            .map_err(|_| WireError::new(Code::StalePlan))?;
        let files = plan
            .intents
            .iter()
            .filter(|intent| intent.target.target.root == RootRole::Data)
            .map(|intent| {
                let source = intent
                    .source()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                let entry = resolved
                    .entries
                    .iter()
                    .find(|entry| {
                        entry.target.relative.as_str() == intent.target.target.relative.as_str()
                    })
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                let winner = entry
                    .candidates
                    .last()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                if winner.mod_id != source.mod_id {
                    return Err(WireError::new(Code::StalePlan));
                }
                Ok(PreviewFile {
                    target: Target {
                        role: Role::Data,
                        path: intent.target.target.relative.as_str().to_owned(),
                    },
                    winner: decimal(winner.member.get()),
                    candidates: entry
                        .candidates
                        .iter()
                        .map(|candidate| decimal(candidate.member.get()))
                        .collect(),
                    needs_backup: matches!(intent.original, PreState::Regular(_)),
                })
            })
            .collect::<Result<Vec<_>, WireError>>()?;
        let mut plugins = None;
        let mut ini = Vec::new();
        for intent in &plan.intents {
            let IntentPayload::Settings(payload) = &intent.payload else {
                continue;
            };
            let setting = PreviewSetting {
                role: Role::of(intent.target.target.root),
                path: intent.target.target.relative.as_str().to_owned(),
                sha256: hex(&payload.sha256),
                len: payload.len,
            };
            match intent.target.target.root {
                RootRole::PluginSettings => plugins = Some(setting),
                RootRole::GameIni => ini.push(setting),
                RootRole::Data => {}
            }
        }
        Ok(Preview {
            id: Some(decimal(plan.id.get())),
            profile_id: decimal(plan.profile.get()),
            revision: plan.revision.to_hex(),
            installation_id: decimal(selected.id),
            label: label(&selected.locator),
            mode: plan.mode.as_str().to_owned(),
            settings: plan.settings.as_str().to_owned(),
            files,
            plugins,
            ini,
            ignored_live_entries,
            blockers: Vec::new(),
        })
    }

    fn deploy_apply(&mut self, plan: PlanId) -> Result<Operation, WireError> {
        self.deploy_apply_with_progress(plan, |_| {})
    }

    fn deploy_apply_with_progress(
        &mut self,
        plan: PlanId,
        progress: impl FnMut(Progress),
    ) -> Result<Operation, WireError> {
        let mut feed = ProgressFeed::new(progress);
        // A recorded claim is a durable answer, independent of the live root.
        if let Some(status) = self.journal.claimed(plan).map_err(deploy_error)? {
            if let Some(event) = StepEvent::terminal(&status) {
                feed.emit(event);
            }
            return Ok(operation(status));
        }
        let selected = self.selected_pair()?;
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        self.require_native_effects(&selected, &binding)?;
        // The recorded mode decides the effect method; the live request never
        // substitutes one publication for another.
        let stored = self
            .journal
            .plan(plan)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if stored.installation != selected.installation || stored.data != selected.data {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        // The plan belongs to the profile selected at Preview. A selection
        // change is stale even when the replacement profile is byte-identical.
        let current = self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if current != stored.profile.get() {
            return Err(WireError::new(Code::StalePlan));
        }
        let game = game(&selected.game_key)?;
        let settings_paths = if stored.settings == DeploymentSettings::Full {
            let paths = self.recorded_settings_paths(&selected, game)?;
            if let Some(label) = self.settings_shared_label(&selected, &paths)? {
                return Err(Self::settings_refusal(label));
            }
            let seal =
                self.settings_current_seal(&selected, game, stored.profile, stored.inventory)?;
            if stored.settings_roots.is_none() || stored.settings_seal != Some(seal) {
                return Err(WireError::new(Code::StalePlan));
            }
            Some(paths)
        } else {
            None
        };
        let mut port = self.native_effects(&selected, stored.mode, settings_paths)?;
        // Validate the reviewed revision, inventory, targets and sources before
        // publishing an owned marker: a refused plan must not leave one behind.
        marduk_core::deployment::preflight_deployment(&mut self.journal, &mut port, plan)
            .map_err(deploy_error)?;
        if let DeploymentOwner::Foreign(owner) = binding
            .claim_deployment(self.catalog.id(), &self.app_data)
            .map_err(deploy_error)?
        {
            return Err(foreign_deployment(&owner));
        }
        let committed = marduk_core::deployment::commit_deployment_with_progress(
            &mut self.journal,
            &mut port,
            plan,
            || false,
            |event| feed.emit(event),
        );
        self.clear_marker_if_idle(&binding, &selected)?;
        let status = committed.map_err(deploy_error)?;
        Ok(self.operation_with_reports(status, &mut port))
    }

    fn restore_generation(&mut self) -> Result<RestoreResult, WireError> {
        let selected = self.selected_pair()?;
        self.restore_with_progress(selected.id, |_| {})
    }

    /// Restore the recorded generation of the requested installation.
    ///
    /// The route reopens that installation's own recorded locator and root
    /// identities; the current UI selection is not consulted and cannot
    /// redirect the restore.
    fn restore_with_progress(
        &mut self,
        installation_id: u64,
        progress: impl FnMut(Progress),
    ) -> Result<RestoreResult, WireError> {
        let mut feed = ProgressFeed::new(progress);
        let selected = self.installation(installation_id)?;
        let binding = self.reopen(&selected);
        let owner = binding
            .as_ref()
            .ok()
            .map(|binding| self.marker_owner(binding))
            .transpose()?;
        // Answer the no-work and pending cases from the journal before the
        // effects gate. A clean root is `NoActiveDeployment`, not an unavailable
        // volume, and a pending Restore reports its tracked status.
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if let Some(op) = state.pending {
            self.journal
                .verify_pending_pair(op, &selected.installation, &selected.data)
                .map_err(deploy_error)?;
            let status = self
                .journal
                .status(op)
                .map_err(deploy_error)?
                .ok_or_else(|| deploy_error(DeployError::UnknownOperation))?;
            if status.kind == OperationKind::Restore {
                if let Some(event) = StepEvent::terminal(&status) {
                    feed.emit(event);
                }
                return Ok(RestoreResult::Operation {
                    operation: operation(status),
                });
            }
            return Err(deploy_error(DeployError::Busy));
        }
        if state.active.is_none() {
            if let Ok(binding) = &binding
                && matches!(owner, Some(DeploymentOwner::Owned(_)))
            {
                self.clear_marker(binding)?;
            }
            return Ok(RestoreResult::NoActiveDeployment {
                code: Code::NoActiveDeployment,
            });
        }
        let binding = binding?;
        self.require_native_effects(&selected, &binding)?;
        let generation = state.active.expect("an active generation was checked");
        let record = self.journal.generation(generation).map_err(deploy_error)?;
        let game = game(&selected.game_key)?;
        let settings_paths = if record.settings.is_some() {
            Some(self.recorded_settings_paths(&selected, game)?)
        } else {
            None
        };
        let mut port = self.native_effects(&selected, record.mode, settings_paths)?;
        match marduk_core::deployment::restore_with_progress(
            &mut self.journal,
            &mut port,
            &selected.installation,
            &selected.data,
            |event| {
                if event.phase != Phase::Completed {
                    feed.emit(event);
                }
            },
        ) {
            Ok(status) => {
                if status.phase == Phase::Completed {
                    self.clear_marker(&binding)?;
                    feed.emit(StepEvent::terminal(&status).expect("completed restore"));
                }
                Ok(RestoreResult::Operation {
                    operation: self.operation_with_reports(status, &mut port),
                })
            }
            Err(DeployError::NoActiveDeployment) => Ok(RestoreResult::NoActiveDeployment {
                code: Code::NoActiveDeployment,
            }),
            Err(error) => Err(deploy_error(error)),
        }
    }

    fn selected_pair(&mut self) -> Result<SelectedInstallation, WireError> {
        self.journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// The requested installation's recorded locator and roots.
    fn installation(&mut self, id: u64) -> Result<SelectedInstallation, WireError> {
        self.journal
            .installation(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// The effects availability and the marker owner for one installation.
    ///
    /// A marker owned by another catalog is the dominant fact: this client may
    /// neither deploy nor restore, and the blocker names the owner.
    fn deployment_state(
        &self,
        selected: &SelectedInstallation,
        binding: &InstallationBinding,
    ) -> (Availability, Option<DeploymentInfo>) {
        match binding
            .deployment_owner(self.catalog.id())
            .map_err(deploy_error)
        {
            Ok(DeploymentOwner::Foreign(owner)) => (
                Availability {
                    available: false,
                    blocker: Some(foreign_deployment(&owner)),
                },
                Some(deployment_info(&owner)),
            ),
            Ok(owner) => {
                let blocker = if ModeMatrix::for_platform(host_platform()).physical.is_none() {
                    Some(physical_unsupported())
                } else {
                    self.require_native_effects(selected, binding).err()
                };
                (
                    Availability {
                        available: blocker.is_none(),
                        blocker,
                    },
                    marker_owner(owner),
                )
            }
            Err(error) => (
                Availability {
                    available: false,
                    blocker: Some(error),
                },
                None,
            ),
        }
    }

    fn marker_owner(&self, binding: &InstallationBinding) -> Result<DeploymentOwner, WireError> {
        match binding
            .deployment_owner(self.catalog.id())
            .map_err(deploy_error)?
        {
            DeploymentOwner::Foreign(owner) => Err(foreign_deployment(&owner)),
            owner => Ok(owner),
        }
    }

    fn clear_marker(&self, binding: &InstallationBinding) -> Result<(), WireError> {
        binding
            .clear_deployment(self.catalog.id())
            .map_err(|error| {
                WireError::with_message(
                    deploy_error(error).code,
                    "could not clear the deployment marker; retry recovery",
                )
            })
    }

    fn clear_marker_if_idle(
        &mut self,
        binding: &InstallationBinding,
        selected: &SelectedInstallation,
    ) -> Result<(), WireError> {
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.pending.is_none() && state.active.is_none() {
            self.clear_marker(binding)?;
        }
        Ok(())
    }

    /// One decision point for a new client-visible deploy or restore. A
    /// locator's volume class alone is not evidence: the recorded pair must
    /// reopen with its supported layout, both roots must sit on a proven
    /// volume, and the app and game roots must share a rename domain or the
    /// staged object cannot be renamed onto the target.
    fn require_native_effects(
        &self,
        selected: &SelectedInstallation,
        binding: &InstallationBinding,
    ) -> Result<(), WireError> {
        if !marduk_platform::deploy_volume_qualified(&self.app_data)
            || !marduk_platform::deploy_volume_qualified(&selected.locator)
        {
            return Err(unsupported_effect());
        }
        let app =
            marduk_platform::effects::directory_identity(&self.app_data).map_err(root_error)?;
        if !same_rename_domain(&app, binding.identities().0) {
            return Err(unsupported_effect());
        }
        Ok(())
    }

    fn reopen(&self, selected: &SelectedInstallation) -> Result<InstallationBinding, WireError> {
        let game = game(&selected.game_key)?;
        marduk_platform::reopen_installation(
            &selected.locator,
            &game.layout,
            &selected.installation,
            &selected.data,
        )
        .map_err(root_error)
    }

    fn native_effects(
        &self,
        selected: &SelectedInstallation,
        mode: DeploymentMode,
        settings: Option<marduk_platform::steam::SettingsPaths>,
    ) -> Result<NativeEffects, WireError> {
        let game = game(&selected.game_key)?;
        let mut port = NativeEffects::open_with_mode_and_settings(
            &self.app_data,
            &selected.locator,
            game.layout,
            mode,
            settings,
        )
        .map_err(deploy_error)?;
        if self
            .proof_capture_failure
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            port.proof_fail_next_capture();
        }
        if let Some(hook) = self.proof_before_effect {
            port.proof_before_effect(hook);
        }
        Ok(port)
    }

    /// Proof-lane preview that bypasses the client availability gate.
    ///
    /// Client deploy and restore are available where the record proves the
    /// composition, but witnesses also need the same catalog, journal and
    /// adapter composition on an unqualified root to check its typed refusals
    /// and recorded answers. The adapter itself refuses an unqualified volume
    /// with a typed error, so this lane cannot simulate a write.
    #[doc(hidden)]
    pub fn proof_preview_deployment(
        &mut self,
        revision: ProfileRevision,
    ) -> Result<Preview, WireError> {
        // The proof lane keeps the internal Copy primitive for synthetic
        // witnesses. It is not a client route: `deploy_preview` rejects Copy.
        let selected = self.selected_pair()?;
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        self.preview_plan(
            selected,
            &binding,
            revision,
            DeploymentMode::Copy,
            ASSETS_ONLY,
        )
    }

    /// Synthetic Apply, see [`Self::proof_preview_deployment`].
    #[doc(hidden)]
    pub fn proof_apply_deployment(&mut self, plan: PlanId) -> Result<Operation, WireError> {
        self.deploy_apply(plan)
    }

    /// Synthetic Restore, see [`Self::proof_preview_deployment`].
    #[doc(hidden)]
    pub fn proof_restore(&mut self) -> Result<RestoreResult, WireError> {
        self.restore_generation()
    }

    /// Restart reconciliation behind the [`Op::Recover`] wire route.
    ///
    /// `Recover` settles an already-recorded pending operation and creates no
    /// work; the availability rule is owned by `docs/contracts/m1-clients.md`.
    fn recover_pending(&mut self, installation_id: u64) -> Result<Option<Operation>, WireError> {
        let selected = self.installation(installation_id)?;
        let binding = self.reopen(&selected)?;
        let owner = self.marker_owner(&binding)?;
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.pending.is_none() {
            if state.active.is_none() && matches!(owner, DeploymentOwner::Owned(_)) {
                self.clear_marker(&binding)?;
            }
            return Ok(None);
        }
        self.require_native_effects(&selected, &binding)?;
        let pending = state.pending.expect("a pending operation was checked");
        let mode = self.journal.operation_mode(pending).map_err(deploy_error)?;
        let game = game(&selected.game_key)?;
        let settings_paths = if self
            .journal
            .operation_settings(pending)
            .map_err(deploy_error)?
            .is_some()
        {
            Some(self.recorded_settings_paths(&selected, game)?)
        } else {
            None
        };
        let mut port = self.native_effects(&selected, mode, settings_paths)?;
        let recovered = marduk_core::recovery::recover_pending(
            &mut self.journal,
            &mut port,
            &selected.installation,
            &selected.data,
        );
        match recovered {
            Ok(status) => {
                // Completed recovery may have rolled the deployment back, so an
                // idle journal now means nothing is deployed and the marker is
                // this catalog's leftover.
                if matches!(owner, DeploymentOwner::Owned(_)) {
                    self.clear_marker_if_idle(&binding, &selected)?;
                }
                Ok(status.map(|status| self.operation_with_reports(status, &mut port)))
            }
            Err(error) => Err(deploy_error(error)),
        }
    }

    /// Synthetic restart reconciliation, see [`Self::proof_preview_deployment`].
    #[doc(hidden)]
    pub fn proof_recover_pending(&mut self) -> Result<Option<Operation>, WireError> {
        let selected = self.selected_pair()?;
        self.recover_pending(selected.id)
    }

    /// Name the wrapper used by the bound private route. Only the frozen
    /// refusal witnesses call this; a client never supplies a path.
    #[doc(hidden)]
    pub fn proof_set_view_wrapper(&mut self, program: PathBuf) {
        self.view_wrapper = program;
    }

    /// Bind the bundled USVFS artifact directory for Windows private launches.
    ///
    /// Composition calls this with `resource_dir()/resources/usvfs`; the proof
    /// lane calls it with the same packaged directory. No request field can set
    /// it, so a client cannot redirect the loaded runtime.
    pub fn set_usvfs_artifacts(&mut self, directory: PathBuf) {
        self.usvfs_artifacts = Some(directory);
    }

    /// Supply the settings roles for a synthetic installation. Only the proof
    /// lane calls this; a real client resolves them from its registration.
    #[doc(hidden)]
    pub fn proof_set_settings_roles(&mut self, roles: Vec<(String, PathBuf)>) {
        self.settings_roles = Some(roles);
    }

    /// Supply verified settings directories for one synthetic registration.
    #[doc(hidden)]
    pub fn proof_set_settings_paths(
        &mut self,
        installation_id: u64,
        plugins: PathBuf,
        ini: PathBuf,
    ) {
        self.proof_settings.insert(
            installation_id,
            marduk_platform::steam::SettingsPaths { plugins, ini },
        );
    }

    /// Fail the next live save-back once.
    #[doc(hidden)]
    pub fn proof_fail_next_capture(&mut self) {
        self.proof_capture_failure
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Run a hook immediately before a public effect.
    #[doc(hidden)]
    pub fn proof_set_before_effect(&mut self, hook: fn()) {
        self.proof_before_effect = Some(hook);
    }

    /// Record resolved folder opens instead of launching a file manager.
    #[doc(hidden)]
    pub fn proof_record_folder_opens(&mut self) {
        self.proof_folder_opens = Some(Vec::new());
    }

    /// The paths the proof lane would have opened, in request order.
    #[doc(hidden)]
    pub fn proof_opened_folders(&self) -> Option<&[PathBuf]> {
        self.proof_folder_opens.as_deref()
    }

    /// Select the launch target for a synthetic fixture. Production always uses
    /// the game definition; the proof lane keeps the native route covered with
    /// an inert executable.
    #[doc(hidden)]
    pub fn proof_set_game_target(&mut self, target: GameTarget) {
        self.game_target = Some(target);
    }

    /// Supply disposable Steam client roots and client evidence for a synthetic
    /// Steam/Proton route. No client request can reach this.
    #[doc(hidden)]
    pub fn proof_set_steam_route_inputs(
        &mut self,
        client_roots: Vec<PathBuf>,
        probe: marduk_platform::steam::SteamProbe,
    ) {
        self.steam_clients = Some(client_roots);
        self.steam_probe = Some(probe);
    }

    /// The launch target for this definition, including the proof override.
    pub(crate) fn launch_target(&self, definition: &GameDefinition) -> GameTarget {
        self.game_target.unwrap_or(definition.target)
    }

    /// Build the client operation DTO plus the operation-owned locations of
    /// retained settings bytes and recorded save-back attempts.
    fn operation_with_reports(
        &mut self,
        status: OperationStatus,
        port: &mut NativeEffects,
    ) -> Operation {
        let id = status.id;
        let mut dto = operation(status.clone());
        let Ok(steps) = self.journal.steps(id) else {
            return dto;
        };
        for retained in &status.retained {
            let row = steps
                .iter()
                .find(|row| row.prepared.ordinal == retained.ordinal());
            let Some(row) = row else {
                continue;
            };
            let step = match retained.direction() {
                StepDirection::Forward => &row.prepared,
                StepDirection::Undo => match &row.undo {
                    Some(undo) => undo,
                    None => continue,
                },
            };
            let Some(path) = port.retained_location(step, *retained) else {
                continue;
            };
            dto.retained_files.push(RetainedFile {
                operation_id: decimal(id.get()),
                ordinal: retained.ordinal(),
                direction: match retained.direction() {
                    StepDirection::Forward => Direction::Forward,
                    StepDirection::Undo => Direction::Undo,
                },
                slot: match retained.slot() {
                    BackupSlot::Original => Slot::Original,
                    BackupSlot::Step => Slot::Step,
                    BackupSlot::Displaced => Slot::Displaced,
                    BackupSlot::AlternateDisplaced => Slot::Alternate,
                    BackupSlot::StageDisplaced => Slot::Stage,
                },
                role: Role::of(step.spec.target.target.root),
                path: path.display().to_string(),
            });
        }
        dto.captures = self.capture_views(id);
        dto
    }

    fn capture_views(&mut self, id: OperationId) -> Vec<CaptureView> {
        self.journal
            .captures(id)
            .unwrap_or_default()
            .into_iter()
            .map(|capture| CaptureView {
                role: Role::of(capture.role),
                path: capture.leaf,
                phase: capture.phase.as_str().to_owned(),
                retained: capture.retained,
            })
            .collect()
    }

    fn operation(&mut self, args: OperationArgs) -> Result<Operation, WireError> {
        let id = marduk_core::deployment::OperationId::try_from_u64(parse_id(&args.operation_id)?)
            .map_err(|_| WireError::new(Code::InvalidRequest))?;
        let status = Journal::status(&mut self.journal, id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::UnknownOperation))?;
        let mut dto = operation(status);
        dto.captures = self.capture_views(id);
        Ok(dto)
    }
}

/// CLI names a path, the desktop shell names a handle. Requiring exactly one
/// keeps a renderer-supplied path out of the desktop request entirely.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetupArgs {
    #[serde(default)]
    game_dir: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
    #[serde(default)]
    steam_library: Option<String>,
}

impl SetupArgs {
    fn selection(&self) -> Result<(Selection, Option<PathBuf>), WireError> {
        let steam_library = match &self.steam_library {
            Some(path) if path.is_empty() => return Err(WireError::new(Code::InvalidRequest)),
            Some(path) => Some(PathBuf::from(path)),
            None => None,
        };
        match (&self.game_dir, &self.selection_id) {
            (Some(path), None) if !path.is_empty() => {
                Ok((Selection::CliPath(PathBuf::from(path)), steam_library))
            }
            // The desktop route already carries a verified library on its
            // one-use handle; a second explicit library is refused rather than
            // merged.
            (None, Some(id)) if steam_library.is_none() => {
                Ok((Selection::Desktop(SelectionId::parse(id)?), None))
            }
            _ => Err(WireError::new(Code::InvalidRequest)),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectInstallationArgs {
    installation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportPreviewArgs {
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
    profile_id: String,
    at: String,
    target: ImportTargetArgs,
}

impl ImportPreviewArgs {
    fn selection(&self) -> Result<Selection, WireError> {
        match (&self.archive, &self.selection_id) {
            (Some(path), None) if !path.is_empty() => Ok(Selection::CliPath(PathBuf::from(path))),
            (None, Some(id)) => Ok(Selection::Desktop(SelectionId::parse(id)?)),
            _ => Err(WireError::new(Code::InvalidRequest)),
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ImportTargetArgs {
    Append { name: String },
    Replace { member_id: String },
}

impl ImportTargetArgs {
    fn into_target(self) -> Result<ImportTarget, WireError> {
        match self {
            Self::Append { name } => Ok(ImportTarget::Append { display_name: name }),
            Self::Replace { member_id } => Ok(ImportTarget::Replace {
                member: MemberId::new(parse_id(&member_id)?),
            }),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReinstallPreviewArgs {
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
    profile_id: String,
    at: String,
    member_id: String,
}

impl ReinstallPreviewArgs {
    fn selection(&self) -> Result<Selection, WireError> {
        match (&self.archive, &self.selection_id) {
            (Some(path), None) if !path.is_empty() => Ok(Selection::CliPath(PathBuf::from(path))),
            (None, Some(id)) => Ok(Selection::Desktop(SelectionId::parse(id)?)),
            _ => Err(WireError::new(Code::InvalidRequest)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportApplyArgs {
    import_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OrderArgs {
    at_revision: String,
    member_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeployPreviewArgs {
    at_revision: String,
    /// Required contract mode name. There is no omitted-mode default and Copy
    /// is not a mode.
    mode: String,
    /// Required `full` or `assets_only`; no omitted default.
    settings: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InstallationArgs {
    installation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeployApplyArgs {
    plan_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OperationArgs {
    operation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProfileArgs {
    profile_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectProfileArgs {
    installation_id: String,
    profile_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateProfileArgs {
    installation_id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CopyProfileArgs {
    profile_id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EditProfileArgs {
    profile_id: String,
    at: String,
    patch: HeaderPatchArgs,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeaderPatchArgs {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    hidden: Option<bool>,
    #[serde(default)]
    locked: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoveProfileArgs {
    profile_id: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EditModlistArgs {
    profile_id: String,
    at: String,
    edit: EditArgs,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginViewArgs {
    installation_id: String,
    profile_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginEntryArgs {
    name: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginEditArgs {
    installation_id: String,
    profile_id: String,
    at: String,
    entries: Vec<PluginEntryArgs>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OpenFolderKind {
    Library,
    Game,
    Profile,
    Mod,
    Settings,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenFolderArgs {
    kind: OpenFolderKind,
    installation_id: Option<String>,
    profile_id: Option<String>,
    mod_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum EditArgs {
    SetMember {
        member_id: String,
        patch: RowPatchArgs,
    },
    SetEnabled {
        member_ids: Vec<String>,
        enabled: bool,
    },
    Remove {
        member_ids: Vec<String>,
    },
    CreateEmpty {
        name: String,
    },
    AddSeparator {
        name: String,
    },
    SetSeparator {
        member_id: String,
        patch: SeparatorPatchArgs,
    },
    RemoveSeparator {
        member_id: String,
    },
    Reorder {
        member_ids: Vec<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RowPatchArgs {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    properties: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SeparatorPatchArgs {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    locked: Option<bool>,
}

impl EditArgs {
    fn into_edit(self) -> Result<marduk_storage::library::ModlistEdit, WireError> {
        use marduk_storage::library::{ModlistEdit, RowPatch, SeparatorPatch};
        Ok(match self {
            Self::SetMember { member_id, patch } => ModlistEdit::SetMember {
                member_id: parse_id(&member_id)?,
                patch: RowPatch {
                    name: patch.name,
                    enabled: patch.enabled,
                    notes: patch.notes,
                    url: patch.url,
                    properties: patch.properties,
                },
            },
            Self::SetEnabled {
                member_ids,
                enabled,
            } => ModlistEdit::SetEnabled {
                member_ids: parse_ids(&member_ids)?,
                enabled,
            },
            Self::Remove { member_ids } => ModlistEdit::Remove {
                member_ids: parse_ids(&member_ids)?,
            },
            Self::CreateEmpty { name } => ModlistEdit::CreateEmpty { name },
            Self::AddSeparator { name } => ModlistEdit::AddSeparator { name },
            Self::SetSeparator { member_id, patch } => ModlistEdit::SetSeparator {
                member_id: parse_id(&member_id)?,
                patch: SeparatorPatch {
                    name: patch.name,
                    locked: patch.locked,
                },
            },
            Self::RemoveSeparator { member_id } => ModlistEdit::RemoveSeparator {
                member_id: parse_id(&member_id)?,
            },
            Self::Reorder { member_ids } => ModlistEdit::Reorder {
                member_ids: parse_ids(&member_ids)?,
            },
        })
    }
}

fn parse_ids(values: &[String]) -> Result<Vec<u64>, WireError> {
    values.iter().map(|value| parse_id(value)).collect()
}

fn decode<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, WireError> {
    serde_json::from_value(args).map_err(|_| WireError::new(Code::InvalidRequest))
}

fn json<T: Serialize>(value: T) -> Result<Value, WireError> {
    serde_json::to_value(value).map_err(|_| WireError::new(Code::Storage))
}

fn decimal(value: u64) -> String {
    value.to_string()
}

fn is_plugin_name(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, extension)| {
            extension.eq_ignore_ascii_case("esp")
                || extension.eq_ignore_ascii_case("esm")
                || extension.eq_ignore_ascii_case("esl")
        })
        .unwrap_or(false)
        && !name.contains('/')
}

fn settings_file(role: RootRole, name: &str, bytes: Vec<u8>) -> SettingsFile {
    SettingsFile {
        role,
        relative: RelativePath::parse(name)
            .expect("a game settings name is one ordinary component"),
        sha256: sha256(&bytes),
        len: bytes.len() as u64,
        bytes,
    }
}

/// Digest the exact reviewed settings inputs. Preview and Apply both call this
/// over bytes read by [`Workspace::read_settings_sources`], so one byte order
/// protects the reviewed payload.
fn settings_seal(
    profile: ProfileId,
    sources: &SettingsSources,
    inventory: Option<[u8; 32]>,
) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"marduk-settings-seal-v1");
    digest.update(profile.get().to_le_bytes());
    digest.update(&sources.loadorder);
    match &sources.ccc {
        Some(bytes) => {
            digest.update([1]);
            digest.update(bytes);
        }
        None => digest.update([0]),
    }
    for (name, bytes) in &sources.ini {
        digest.update(name.as_bytes());
        match bytes {
            Some(bytes) => {
                digest.update([1]);
                digest.update(bytes);
            }
            None => digest.update([0]),
        }
    }
    match inventory {
        Some(inventory) => {
            digest.update([1]);
            digest.update(inventory);
        }
        None => digest.update([0]),
    }
    digest.finalize().into()
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(bytes);
    digest.finalize().into()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

fn plugin_error(error: skyrim_se::PluginError) -> WireError {
    match error {
        skyrim_se::PluginError::InvalidOrder => WireError::new(Code::InvalidOrder),
        skyrim_se::PluginError::MissingPrerequisite => WireError::new(Code::MissingPrerequisite),
        skyrim_se::PluginError::UnsupportedTarget => WireError::new(Code::UnsupportedTarget),
    }
}

/// Resolve one installed component by its exact spelling or a unique
/// case-insensitive match. Two aliases are refused.
fn resolve_component(directory: &Path, component: &str) -> Result<PathBuf, ()> {
    let exact = directory.join(component);
    match fs::symlink_metadata(&exact) {
        Ok(_) => return Ok(exact),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(()),
    }
    let mut found = None;
    for entry in fs::read_dir(directory).map_err(|_| ())? {
        let entry = entry.map_err(|_| ())?;
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(component))
        {
            if found.is_some() {
                return Err(());
            }
            found = Some(name);
        }
    }
    found.map(|name| directory.join(name)).ok_or(())
}

fn parse_revision(value: &str) -> Result<ProfileRevision, WireError> {
    ProfileRevision::parse_hex(value).ok_or_else(|| WireError::new(Code::InvalidRequest))
}

fn parse_id(value: &str) -> Result<u64, WireError> {
    parse_decimal(value, false)
}

fn parse_decimal(value: &str, allow_zero: bool) -> Result<u64, WireError> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WireError::new(Code::InvalidRequest));
    }
    if value.len() > 1 && value.starts_with('0') {
        return Err(WireError::new(Code::InvalidRequest));
    }
    let parsed: u64 = value
        .parse()
        .map_err(|_| WireError::new(Code::InvalidRequest))?;
    if (!allow_zero && parsed == 0) || parsed > i64::MAX as u64 {
        return Err(WireError::new(Code::InvalidRequest));
    }
    Ok(parsed)
}

fn label(locator: &Path) -> String {
    locator
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("installation")
        .to_owned()
}

fn profile_header_dto(header: marduk_storage::library::ProfileHeaderRecord) -> ProfileHeader {
    ProfileHeader {
        id: decimal(header.id),
        installation_id: decimal(header.installation_id),
        name: header.name,
        hidden: header.hidden,
        locked: header.locked,
        is_default: header.is_default,
        at: header.at,
    }
}

fn profile_view_dto(view: marduk_storage::library::ProfileViewRecord) -> ProfileView {
    ProfileView {
        profile: profile_header_dto(view.header),
        modlist_at: view.modlist_at,
        rows: view
            .rows
            .into_iter()
            .map(|row| match row.kind {
                marduk_storage::library::ProfileRowKind::Mod => ProfileRow {
                    kind: ProfileRowKind::Mod,
                    member_id: decimal(row.member_id),
                    mod_id: row.mod_id.map(decimal),
                    name: row.name,
                    enabled: Some(row.enabled),
                    notes: Some(row.notes),
                    url: Some(row.url),
                    properties: (!row.properties.is_empty()).then_some(row.properties),
                    locked: None,
                },
                marduk_storage::library::ProfileRowKind::Separator => ProfileRow {
                    kind: ProfileRowKind::Separator,
                    member_id: decimal(row.member_id),
                    mod_id: None,
                    name: row.name,
                    enabled: None,
                    notes: None,
                    url: None,
                    properties: None,
                    locked: Some(row.locked),
                },
            })
            .collect(),
    }
}

/// Write one captured baseline file inside the checked baseline directory and
/// flush it before the profile is seeded from it.
fn write_seed(directory: &File, name: &str, bytes: &[u8]) -> Result<(), WireError> {
    use std::io::Write as _;
    let target = marduk_platform::private_child_path(directory, name).map_err(root_error)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| io_error("create a captured baseline file", &error))?;
    file.write_all(bytes)
        .map_err(|error| io_error("write a captured baseline file", &error))?;
    file.flush()
        .map_err(|error| io_error("flush a captured baseline file", &error))?;
    file.sync_all()
        .map_err(|error| io_error("sync a captured baseline file", &error))?;
    Ok(())
}

/// Read the staged baseline INIs an existing profile starts from.
fn read_baseline(directory: &Path, inis: &[&str]) -> Vec<(String, Vec<u8>)> {
    let mut seeded = Vec::new();
    for ini in inis {
        if let Ok(bytes) = fs::read(directory.join(ini)) {
            seeded.push(((*ini).to_owned(), bytes));
        }
    }
    seeded
}

fn snapshot_dto(named: NamedProfile) -> Snapshot {
    let NamedProfile { snapshot, names } = named;
    let members = snapshot
        .members
        .into_iter()
        .map(|member| {
            let display_name = names
                .get(&member.id)
                .cloned()
                .unwrap_or_else(|| decimal(member.id.get()));
            Member {
                id: decimal(member.id.get()),
                mod_id: decimal(member.mod_id.get()),
                enabled: member.enabled,
                display_name,
            }
        })
        .collect();
    Snapshot {
        id: decimal(snapshot.id.get()),
        revision: snapshot.revision.to_hex(),
        members,
    }
}

fn prepared_dto(prepared: PreparedImport) -> Prepared {
    Prepared {
        id: decimal(prepared.id.get()),
        profile_id: decimal(prepared.profile.get()),
        expected_revision: prepared.expected_revision.to_hex(),
        archive_sha256: hex(&prepared.archive_sha256),
        files: prepared
            .files
            .into_iter()
            .map(|file| Target {
                role: Role::Data,
                path: file.relative.as_str().to_owned(),
            })
            .collect(),
        mapping: prepared.mapping,
    }
}

/// The game-owned layout rules, expressed as the adapter-neutral mapping the
/// staging seam consumes.
fn map_import(entries: &[RelativePath]) -> Result<ImportMapping, ImportError> {
    use marduk_games::skyrim_se::LayoutError;
    match marduk_games::skyrim_se::map_layout(entries) {
        Ok(layout) => {
            let mut files = layout.files;
            files.sort_by_key(|file| file.source);
            Ok(ImportMapping {
                label: layout.mapping.as_str().to_owned(),
                targets: files.into_iter().map(|file| file.target).collect(),
            })
        }
        Err(LayoutError::InvalidPath) => Err(ImportError::InvalidPath),
        Err(LayoutError::UnsupportedInstaller) => Err(ImportError::UnsupportedInstaller),
    }
}

fn reconciliation(report: ReconcileReport) -> Reconciliation {
    let quarantined: Vec<QuarantinedLeftover> = report
        .quarantined
        .into_iter()
        .map(|entry| QuarantinedLeftover {
            id: decimal(entry.id.get()),
            reason: quarantine_reason(entry.reason).to_owned(),
        })
        .collect();
    Reconciliation {
        quarantined_count: quarantined.len(),
        reclaimed: report
            .reclaimed
            .into_iter()
            .map(|id| decimal(id.get()))
            .collect(),
        quarantined,
    }
}

/// Stable reason tokens for the client contract.
fn quarantine_reason(reason: QuarantineReason) -> &'static str {
    reason.as_str()
}

fn operation(status: OperationStatus) -> Operation {
    Operation {
        id: decimal(status.id.get()),
        kind: match status.kind {
            OperationKind::Deploy => Kind::Deploy,
            OperationKind::Restore => Kind::Restore,
        },
        phase: phase(status.phase).to_owned(),
        generation_id: status.generation.map(|value| decimal(value.get())),
        blocker: status.blocker.map(|error| {
            let error = deploy_error(error);
            Blocker {
                code: error.code,
                detail: error.detail,
                message: error.message,
            }
        }),
        retained: status.retained.into_iter().filter_map(retained).collect(),
        retained_files: Vec::new(),
        captures: Vec::new(),
    }
}

fn retained(retained: BackupRef) -> Option<Retained> {
    let slot = match retained.slot() {
        BackupSlot::Original => Slot::Original,
        BackupSlot::Step => Slot::Step,
        BackupSlot::Displaced => Slot::Displaced,
        BackupSlot::AlternateDisplaced => Slot::Alternate,
        BackupSlot::StageDisplaced => Slot::Stage,
    };
    Some(Retained {
        operation_id: decimal(retained.operation().get()),
        ordinal: retained.ordinal(),
        direction: match retained.direction() {
            StepDirection::Forward => Direction::Forward,
            StepDirection::Undo => Direction::Undo,
        },
        slot,
    })
}

fn phase(phase: Phase) -> &'static str {
    match phase {
        Phase::Preparing => "preparing",
        Phase::Prepared => "prepared",
        Phase::Applying => "applying",
        Phase::RollingBack => "rolling_back",
        Phase::Restoring => "restoring",
        Phase::Completed => "completed",
        Phase::RolledBack => "rolled_back",
        Phase::Cancelled => "cancelled",
    }
}

/// The same rename-domain comparison the effect adapter applies to its stage
/// and target parents: matching filesystem magic and id, plus the Btrfs tree
/// when present. Windows compares the volume serial. The mount view is a
/// session property and is not part of the comparison.
fn same_rename_domain(app: &RootIdentity, installation: &RootIdentity) -> bool {
    match (app.evidence(), installation.evidence()) {
        (
            NativeIdentity::Linux {
                fs_magic: app_magic,
                fs_id: app_id,
                tree_id: app_tree,
                ..
            },
            NativeIdentity::Linux {
                fs_magic: installation_magic,
                fs_id: installation_id,
                tree_id: installation_tree,
                ..
            },
        ) => {
            app_magic == installation_magic
                && app_id == installation_id
                && app_tree == installation_tree
        }
        (
            NativeIdentity::Windows {
                volume_serial: app_volume,
                ..
            },
            NativeIdentity::Windows {
                volume_serial: installation_volume,
                ..
            },
        ) => app_volume == installation_volume,
        _ => false,
    }
}

/// No proven client deploy route exists for this configuration, so no plan can
/// be bound, no game file can be observed and no restore can run through
/// `dispatch`.
fn unsupported_effect() -> WireError {
    WireError::with_detail(
        Code::UnsupportedTarget,
        Detail::Reason {
            reason: ReasonDto::Configuration,
        },
    )
}

/// The one wire token a client may request for physical work.
///
/// `copy` and every private-route token are refused here, before a plan or a
/// write exists. There is no default mode.
fn parse_deployment_mode(token: &str) -> Result<DeploymentMode, WireError> {
    match token {
        LINUX_HARDLINK => Ok(DeploymentMode::LinuxHardlink),
        other => Err(unselectable_mode(other)),
    }
}

fn unselectable_mode(token: &str) -> WireError {
    let message = match ModeMatrix::for_platform(host_platform()).physical {
        Some(mode) => format!("{token} is not a deployment mode; the supported mode is {mode}"),
        None => format!(
            "{token} is not a deployment mode; this platform has no physical mode and uses managed Play"
        ),
    };
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some(message),
    }
}

/// A settings transfer this boundary cannot perform. The message names the
/// unqualified route instead of offering a silent assets-only fallback.
fn full_settings_unsupported() -> WireError {
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some(
            "full settings transfer requires a verified plugins.txt/INI settings route; register the installation from Steam or request assets_only explicitly"
                .to_owned(),
        ),
    }
}

/// A physical route this platform does not offer. The message names the route
/// and the supported alternative; it never proposes Copy.
fn physical_unsupported() -> WireError {
    let message = match ModeMatrix::for_platform(host_platform()).managed {
        Some(managed) => format!(
            "{LINUX_HARDLINK}: physical deployment is not offered on this platform; use managed Play ({managed})"
        ),
        None => format!("{LINUX_HARDLINK}: physical deployment is not offered on this platform"),
    };
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some(message),
    }
}

/// The typed refusal for a marker owned by another catalog root. The message
/// names the owner so a client can say "deployed by another configuration"
/// instead of showing a bare Busy.
fn foreign_deployment(owner: &Path) -> WireError {
    WireError::with_message(
        Code::ActiveDeployment,
        format!(
            "this installation is deployed by another configuration: {}",
            owner.display()
        ),
    )
}

fn deployment_info(owner: &Path) -> DeploymentInfo {
    DeploymentInfo {
        owner: owner.display().to_string(),
    }
}

fn marker_owner(owner: DeploymentOwner) -> Option<DeploymentInfo> {
    match owner {
        DeploymentOwner::Vacant => None,
        DeploymentOwner::Owned(owner) | DeploymentOwner::Foreign(owner) => {
            Some(deployment_info(&owner))
        }
    }
}

/// Attach the failing step to an I/O refusal. The stable wire code is unchanged.
fn io_error(context: &str, error: &std::io::Error) -> WireError {
    WireError::with_message(Code::Io, format!("{context}: {error}"))
}

fn import_error(error: ImportError) -> WireError {
    match error {
        ImportError::InvalidName => WireError::new(Code::InvalidName),
        ImportError::StalePlan => WireError::new(Code::StalePlan),
        ImportError::MemberNotFound => WireError::new(Code::MemberNotFound),
        ImportError::Busy => WireError::new(Code::Busy),
        ImportError::UnknownImport => WireError::new(Code::UnknownImport),
        ImportError::ImportNotPrepared => WireError::new(Code::ImportNotPrepared),
        ImportError::StageChanged => WireError::new(Code::StageChanged),
        ImportError::StageUnavailable => WireError::new(Code::StageUnavailable),
        ImportError::ProfileLocked => WireError::new(Code::ProfileLocked),
        ImportError::ProfileInUse => WireError::new(Code::ProfileInUse),
        ImportError::UnsupportedTarget => WireError::new(Code::UnsupportedTarget),
        ImportError::InvalidRequest => WireError::new(Code::InvalidRequest),
        ImportError::UnknownProfile => WireError::new(Code::InvalidRequest),
        ImportError::TargetUnavailable => WireError::new(Code::TargetUnavailable),
        ImportError::InvalidPath => WireError::new(Code::InvalidPath),
        ImportError::UnsupportedInstaller => WireError::new(Code::UnsupportedInstaller),
        ImportError::Io => WireError::new(Code::Io),
        ImportError::InvalidProfileFile { path } => {
            WireError::with_message(Code::InvalidProfileFile, path)
        }
        ImportError::ProfileUncertain {
            path,
            retained_output,
        } => WireError::with_message(
            Code::Io,
            format!(
                "{path}: the new document could not be confirmed; the previous bytes are retained at {retained_output}"
            ),
        ),
        ImportError::Archive(error) => archive_error(error),
        ImportError::Storage => WireError::new(Code::Storage),
    }
}

fn edit_error(error: marduk_core::import::ProfileEditError) -> WireError {
    use marduk_core::import::ProfileEditError;
    match error {
        ProfileEditError::StalePlan => WireError::new(Code::StalePlan),
        ProfileEditError::InvalidOrder => WireError::new(Code::InvalidOrder),
        ProfileEditError::InvalidRequest => WireError::new(Code::InvalidRequest),
        ProfileEditError::ProfileLocked => WireError::new(Code::ProfileLocked),
        ProfileEditError::ProfileInUse => WireError::new(Code::ProfileInUse),
        ProfileEditError::Busy => WireError::new(Code::Busy),
        ProfileEditError::UnknownProfile => WireError::new(Code::InvalidRequest),
        ProfileEditError::InvalidProfileFile { path } => {
            WireError::with_message(Code::InvalidProfileFile, path)
        }
        ProfileEditError::Uncertain {
            path,
            retained_output,
        } => WireError::with_message(
            Code::Io,
            format!(
                "{path}: the new document could not be confirmed; the previous bytes are retained at {retained_output}"
            ),
        ),
        ProfileEditError::Storage => WireError::new(Code::Storage),
    }
}

/// Verify a user-named `steamapps` directory against the bound game root.
///
/// The library must already exist as an ordinary absolute directory. Its
/// manifest must name a game root with the same identity as the bound
/// installation, so a stale or unrelated library cannot be recorded.
fn verify_steam_library(
    steamapps: &Path,
    installation: &RootIdentity,
    game: &GameDefinition,
) -> Result<PathBuf, WireError> {
    // Absolutize a relative spelling before any identity or scan check, the
    // same way the game path is resolved. A missing/mismatched manifest still
    // refuses below, and nothing is registered on refusal.
    let steamapps =
        std::path::absolute(steamapps).map_err(|_| WireError::new(Code::InvalidPath))?;
    // `directory_identity` opens every component without following a link, so a
    // redirected library or missing directory is refused here.
    let library_identity = marduk_platform::effects::directory_identity(&steamapps)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    let parent = steamapps
        .parent()
        .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
    // The verified Steam reader owns manifest parsing. The parent is the client
    // root whose `steamapps` child is the user-named library.
    let scan = marduk_platform::steam::scan_libraries(&[parent.to_path_buf()], game.steam_app_id);
    let install = scan
        .installs
        .into_iter()
        .find(|install| {
            marduk_platform::effects::directory_identity(&install.steamapps)
                .is_ok_and(|identity| identity == library_identity)
        })
        .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
    let root_identity = marduk_platform::effects::directory_identity(&install.root)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    if root_identity != *installation {
        return Err(WireError::new(Code::TargetUnavailable));
    }
    Ok(install.steamapps)
}

fn deploy_error(error: DeployError) -> WireError {
    match error {
        DeployError::StalePlan => WireError::new(Code::StalePlan),
        DeployError::ActiveDeployment => WireError::new(Code::ActiveDeployment),
        DeployError::Busy => WireError::new(Code::Busy),
        DeployError::TargetUnavailable => WireError::new(Code::TargetUnavailable),
        DeployError::UnsupportedTarget => WireError::new(Code::UnsupportedTarget),
        DeployError::InvalidPath => WireError::new(Code::InvalidPath),
        DeployError::InvalidOrder => WireError::new(Code::InvalidOrder),
        DeployError::MissingPrerequisite => WireError::new(Code::MissingPrerequisite),
        DeployError::RecoveryConflict => WireError::new(Code::RecoveryConflict),
        DeployError::UnknownOperation => WireError::new(Code::UnknownOperation),
        DeployError::NoActiveDeployment => WireError::new(Code::NoActiveDeployment),
        DeployError::Io => WireError::new(Code::Io),
    }
}

/// A registered folder is an existing ordinary directory. The platform's
/// no-follow identity proves every component and rejects a symlink, Windows
/// junction or non-directory, so the opener cannot be redirected outside the
/// registered tree. There is no fallback path.
fn openable_directory(path: PathBuf) -> Result<PathBuf, WireError> {
    marduk_platform::effects::directory_identity(&path)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    Ok(path)
}

fn root_error(error: RootError) -> WireError {
    match error {
        RootError::TargetUnavailable => WireError::new(Code::TargetUnavailable),
        RootError::MissingParent => WireError::with_detail(
            Code::InvalidPath,
            Detail::Reason {
                reason: ReasonDto::MissingParent,
            },
        ),
        RootError::AmbiguousName => WireError::with_detail(
            Code::InvalidPath,
            Detail::Reason {
                reason: ReasonDto::AmbiguousName,
            },
        ),
        RootError::OutsideBoundary => WireError::with_detail(
            Code::InvalidPath,
            Detail::Reason {
                reason: ReasonDto::OutsideBoundary,
            },
        ),
        RootError::UnsupportedTarget(reason) => WireError::with_detail(
            Code::UnsupportedTarget,
            Detail::Reason {
                reason: reason_dto(reason),
            },
        ),
        RootError::Io => WireError::new(Code::Io),
    }
}

fn reason_dto(reason: UnsupportedReason) -> ReasonDto {
    match reason {
        UnsupportedReason::ObjectKind => ReasonDto::ObjectKind,
        UnsupportedReason::Metadata => ReasonDto::Metadata,
        UnsupportedReason::Sharing => ReasonDto::Sharing,
        UnsupportedReason::Configuration => ReasonDto::Configuration,
    }
}

fn archive_error(error: ArchiveError) -> WireError {
    match error {
        ArchiveError::InvalidContainer => WireError::new(Code::InvalidContainer),
        ArchiveError::UnsupportedContainer => WireError::new(Code::UnsupportedContainer),
        ArchiveError::DuplicateRawName => WireError::new(Code::DuplicateRawName),
        ArchiveError::UnsupportedEntry { index } => {
            WireError::with_detail(Code::UnsupportedEntry, Detail::Index { index })
        }
        ArchiveError::UnsafeName { index } => {
            WireError::with_detail(Code::UnsafeName, Detail::Index { index })
        }
        ArchiveError::ConflictingNames { first, second } => {
            WireError::with_detail(Code::ConflictingNames, Detail::Pair { first, second })
        }
        ArchiveError::LimitExceeded { kind } => WireError::with_detail(
            Code::LimitExceeded,
            Detail::Kind {
                kind: match kind {
                    LimitKind::ArchiveBytes => LimitKindDto::ArchiveBytes,
                    LimitKind::DirectoryBytes => LimitKindDto::DirectoryBytes,
                    LimitKind::Entries => LimitKindDto::Entries,
                    LimitKind::FileBytes => LimitKindDto::FileBytes,
                    LimitKind::TotalBytes => LimitKindDto::TotalBytes,
                    LimitKind::DecoderMemory => LimitKindDto::DecoderMemory,
                },
            },
        ),
        ArchiveError::CorruptEntry { index } => {
            WireError::with_detail(Code::CorruptEntry, Detail::Index { index })
        }
        ArchiveError::MissingEntry { index } => {
            WireError::with_detail(Code::MissingEntry, Detail::Index { index })
        }
        ArchiveError::Io => WireError::new(Code::Io),
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut output, "{byte:02x}").expect("writing to a string cannot fail");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(slot: BackupSlot) -> BackupRef {
        BackupRef::from_record(
            marduk_core::deployment::OperationId::try_from_u64(7).unwrap(),
            2,
            StepDirection::Undo,
            slot,
        )
    }

    fn event(operation: OperationId, phase: Phase, completed: u64, total: u64) -> StepEvent {
        StepEvent {
            operation,
            phase,
            completed,
            total,
        }
    }

    #[test]
    fn progress_feed_numbers_one_operation_and_drops_foreign_events() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let operation = OperationId::try_from_u64(9).unwrap();
        let foreign = OperationId::try_from_u64(10).unwrap();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut feed = ProgressFeed::new(move |progress| sink.borrow_mut().push(progress));

        for event in [
            event(operation, Phase::Preparing, 0, 2),
            event(foreign, Phase::Applying, 1, 2),
            event(operation, Phase::Applying, 1, 2),
            event(operation, Phase::Applying, 2, 2),
            event(operation, Phase::Completed, 2, 2),
        ] {
            feed.emit(event);
        }

        let seen = seen.borrow();
        assert_eq!(
            seen.iter()
                .map(|progress| progress.operation_id.as_str())
                .collect::<Vec<_>>(),
            ["9", "9", "9", "9"],
            "every hint names this call's operation"
        );
        assert_eq!(
            seen.iter()
                .map(|progress| progress.sequence.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "3", "4"],
            "sequence is monotonic from 1 and a foreign event consumes none"
        );
        assert_eq!(
            seen.iter()
                .map(|progress| progress.phase.as_str())
                .collect::<Vec<_>>(),
            ["preparing", "applying", "applying", "completed"]
        );
    }

    #[test]
    fn a_sink_that_stops_accepting_cannot_change_what_the_feed_reports() {
        use std::cell::Cell;
        use std::rc::Rc;

        // A client whose channel is gone stops accepting after the first hint.
        let calls = Rc::new(Cell::new(0usize));
        let recorded = Rc::new(Cell::new(0usize));
        let sink_calls = Rc::clone(&calls);
        let sink_recorded = Rc::clone(&recorded);
        let mut feed = ProgressFeed::new(move |_| {
            sink_calls.set(sink_calls.get() + 1);
            if sink_calls.get() == 1 {
                sink_recorded.set(1);
            }
            // Later sends fail in the desktop adapter; the feed has nothing to
            // propagate and must keep reporting the operation's transitions.
        });
        let operation = OperationId::try_from_u64(11).unwrap();

        feed.emit(event(operation, Phase::Preparing, 0, 2));
        feed.emit(event(operation, Phase::Applying, 1, 2));
        feed.emit(event(operation, Phase::Completed, 2, 2));

        // Every transition still reached the sink; the sink's own refusal to
        // record one is not an operation failure and is never retried.
        assert_eq!(calls.get(), 3);
        assert_eq!(recorded.get(), 1);
    }

    #[test]
    fn code_strings_serialize_through_one_table() {
        let codes = [
            Code::InvalidRequest,
            Code::InvalidName,
            Code::InvalidOrder,
            Code::StalePlan,
            Code::MemberNotFound,
            Code::Busy,
            Code::UnknownImport,
            Code::ImportNotPrepared,
            Code::StageChanged,
            Code::StageUnavailable,
            Code::Storage,
            Code::InvalidContainer,
            Code::UnsupportedContainer,
            Code::DuplicateRawName,
            Code::UnsupportedEntry,
            Code::UnsafeName,
            Code::ConflictingNames,
            Code::LimitExceeded,
            Code::CorruptEntry,
            Code::MissingEntry,
            Code::InvalidPath,
            Code::TargetUnavailable,
            Code::UnsupportedTarget,
            Code::ActiveDeployment,
            Code::RecoveryConflict,
            Code::UnknownOperation,
            Code::NoActiveDeployment,
            Code::LaunchFailed,
            Code::Io,
        ];
        for code in codes {
            assert_eq!(
                serde_json::to_value(code).unwrap(),
                Value::String(code.as_str().to_owned())
            );
            assert_eq!(
                serde_json::from_value::<Code>(serde_json::to_value(code).unwrap()).unwrap(),
                code
            );
        }
    }

    #[test]
    fn envelope_ok_is_derived_from_the_variant() {
        assert_eq!(
            serde_json::to_value(Envelope::ok(7)).unwrap(),
            serde_json::json!({ "ok": true, "result": 7 })
        );
        assert_eq!(
            serde_json::to_value(Envelope::<()>::error(WireError::new(Code::StalePlan))).unwrap(),
            serde_json::json!({ "ok": false, "error": { "code": "StalePlan" } })
        );
    }

    #[test]
    fn order_failures_keep_their_stable_codes() {
        use marduk_core::import::ProfileEditError;
        assert_eq!(
            edit_error(ProfileEditError::InvalidOrder),
            WireError::new(Code::InvalidOrder)
        );
        assert_eq!(
            edit_error(ProfileEditError::StalePlan),
            WireError::new(Code::StalePlan)
        );
    }

    #[test]
    fn reconciliation_projects_ids_and_stable_reason_tokens() {
        use marduk_storage::library::QuarantinedImport;
        let id = |value| ImportId::try_from_u64(value).unwrap();
        let report = ReconcileReport {
            prepared: Vec::new(),
            reclaimed: vec![id(7)],
            quarantined: vec![
                QuarantinedImport {
                    id: id(8),
                    reason: QuarantineReason::OwnershipMissing,
                },
                QuarantinedImport {
                    id: id(9),
                    reason: QuarantineReason::StageChanged,
                },
                QuarantinedImport {
                    id: id(10),
                    reason: QuarantineReason::StageUnavailable,
                },
                QuarantinedImport {
                    id: id(11),
                    reason: QuarantineReason::Published,
                },
            ],
        };

        let dto = reconciliation(report);
        assert_eq!(dto.reclaimed, ["7"]);
        assert_eq!(dto.quarantined_count, 4);
        assert_eq!(
            dto.quarantined
                .iter()
                .map(|entry| (entry.id.as_str(), entry.reason.as_str()))
                .collect::<Vec<_>>(),
            [
                ("8", "ownership_missing"),
                ("9", "stage_changed"),
                ("10", "stage_unavailable"),
                ("11", "published"),
            ]
        );
    }

    #[test]
    fn alternate_displacement_is_a_distinct_reported_location() {
        let dto = retained(backup(BackupSlot::AlternateDisplaced)).unwrap();
        assert_eq!(
            serde_json::to_value(dto).unwrap()["slot"],
            serde_json::Value::String("alternate".into())
        );
        for (slot, expected) in [
            (BackupSlot::Original, Slot::Original),
            (BackupSlot::Step, Slot::Step),
            (BackupSlot::Displaced, Slot::Displaced),
        ] {
            let dto = retained(backup(slot)).unwrap();
            assert_eq!(
                serde_json::to_value(dto).unwrap()["slot"],
                serde_json::to_value(expected).unwrap()
            );
        }
    }

    #[test]
    fn stage_displacement_is_reported_as_stage() {
        let dto = retained(backup(BackupSlot::StageDisplaced)).unwrap();
        assert_eq!(serde_json::to_value(dto).unwrap()["slot"], "stage");
    }

    #[test]
    fn app_data_root_is_the_identifier_under_the_os_data_directory() {
        let root = app_data_root_in(Path::new("/var/lib/user-data"));
        assert_eq!(
            root,
            Path::new("/var/lib/user-data")
                .join(APP_IDENTIFIER)
                .join("m2")
        );
    }

    /// A reader that refuses to deliver a byte past a declared record body.
    struct BoundedReader<'a> {
        data: &'a [u8],
        position: usize,
        limit: usize,
    }

    impl std::io::Read for BoundedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.position >= self.limit {
                if self.position < self.data.len() {
                    return Err(std::io::Error::other("read past the declared record body"));
                }
                return Ok(0);
            }
            let end = self.limit.min(self.position + buf.len());
            let len = end - self.position;
            buf[..len].copy_from_slice(&self.data[self.position..end]);
            self.position = end;
            Ok(len)
        }
    }

    #[test]
    fn plugin_header_read_stops_at_the_declared_record_body() {
        let mut body = Vec::new();
        body.extend_from_slice(b"MAST");
        body.extend_from_slice(&(5u16).to_le_bytes());
        body.extend_from_slice(b"Base\0");
        let mut plugin = b"TES4".to_vec();
        plugin.extend_from_slice(&(body.len() as u32).to_le_bytes());
        plugin.extend_from_slice(&0x201u32.to_le_bytes());
        plugin.extend_from_slice(&0u32.to_le_bytes());
        plugin.extend_from_slice(&[0u8; 8]);
        plugin.extend_from_slice(&body);
        let declared = plugin.len();
        // A large trailing payload after the declared record must not be read.
        plugin.extend_from_slice(&vec![0xAA; 1024 * 1024]);

        let header = read_plugin_header(BoundedReader {
            data: &plugin,
            position: 0,
            limit: declared,
        })
        .expect("the declared header is read");
        assert_eq!(header.len(), declared);
        let facts = skyrim_se::read_plugin_facts(&header).expect("the header parses");
        assert!(facts.master);
        assert!(facts.esl);
        assert_eq!(facts.masters, ["Base"]);

        let mut oversized = b"TES4".to_vec();
        oversized.extend_from_slice(&((MAX_PLUGIN_RECORD_BYTES + 1) as u32).to_le_bytes());
        oversized.extend_from_slice(&[0u8; 16]);
        assert!(read_plugin_header(std::io::Cursor::new(oversized)).is_err());
        assert!(read_plugin_header(std::io::Cursor::new(b"TES4".to_vec())).is_err());
        let mut wrong_magic = b"TES3".to_vec();
        wrong_magic.extend_from_slice(&[0u8; 20]);
        assert!(read_plugin_header(std::io::Cursor::new(wrong_magic)).is_err());
    }
}

/// Rust-generated client wire fixtures.
///
/// The desktop transport tests parse these files, so the committed JSON is
/// produced by the same serialization the commands return. Regenerate with
/// `MDUK_WRITE_WIRE_FIXTURES=1 cargo test -p marduk-workspace wire_fixture`
/// after changing a DTO, then rerun without the variable to verify the check.
#[cfg(test)]
mod wire_fixture {
    use super::*;

    const LARGE_A: &str = "9007199254740993";
    const LARGE_B: &str = "9007199254740995";
    const LARGE_C: &str = "9007199254740997";
    const LARGE_D: &str = "9007199254740999";
    const LARGE_E: &str = "9007199254741001";
    const LARGE_F: &str = "9007199254741003";
    const LARGE_G: &str = "9007199254741009";
    const LARGE_H: &str = "9007199254741011";
    const LARGE_I: &str = "9007199254741013";
    const LARGE_J: &str = "9007199254741015";
    const LARGE_K: &str = "9007199254741017";
    const LARGE_L: &str = "9007199254741019";
    const LARGE_M: &str = "9007199254741021";
    const DEFAULT_AT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DEFAULT_MODLIST_AT: &str =
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const TESTING_AT: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    const TESTING_MODLIST_AT: &str =
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const REVISION: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn fixtures() -> Vec<(&'static str, Value)> {
        vec![
            ("status.json", ok(status_fixture())),
            ("snapshot.json", ok(snapshot_fixture())),
            ("installation-scan.json", ok(installation_scan_fixture())),
            ("installations.json", ok(installations_fixture())),
            ("profile-headers.json", ok(profile_headers_fixture())),
            ("profile-view.json", ok(profile_view_fixture())),
            (
                "profile-view-testing.json",
                ok(profile_view_testing_fixture()),
            ),
            ("operation.json", ok(operation_fixture())),
            ("prepared.json", ok(prepared_fixture())),
            ("preview.json", ok(preview_fixture())),
            (
                "progress.json",
                serde_json::to_value(progress_fixture()).unwrap(),
            ),
            (
                "restore-no-active.json",
                ok(RestoreResult::NoActiveDeployment {
                    code: Code::NoActiveDeployment,
                }),
            ),
            (
                "error-stale-plan.json",
                serde_json::to_value(Envelope::<()>::error(WireError::new(Code::StalePlan)))
                    .unwrap(),
            ),
            (
                "error-invalid-path.json",
                serde_json::to_value(Envelope::<()>::error(WireError::with_detail(
                    Code::InvalidPath,
                    Detail::Reason {
                        reason: ReasonDto::MissingParent,
                    },
                )))
                .unwrap(),
            ),
            (
                "error-limit.json",
                serde_json::to_value(Envelope::<()>::error(WireError::with_detail(
                    Code::LimitExceeded,
                    Detail::Kind {
                        kind: LimitKindDto::Entries,
                    },
                )))
                .unwrap(),
            ),
        ]
    }

    fn ok<T: Serialize>(result: T) -> Value {
        serde_json::to_value(Envelope::ok(result)).unwrap()
    }

    fn snapshot_fixture() -> Snapshot {
        Snapshot {
            id: LARGE_B.to_owned(),
            revision: REVISION.to_owned(),
            members: vec![
                Member {
                    id: LARGE_C.to_owned(),
                    mod_id: LARGE_D.to_owned(),
                    enabled: true,
                    display_name: "Base textures".to_owned(),
                },
                Member {
                    id: LARGE_E.to_owned(),
                    mod_id: LARGE_F.to_owned(),
                    enabled: false,
                    display_name: "Weather overhaul".to_owned(),
                },
            ],
        }
    }

    fn operation_fixture() -> Operation {
        Operation {
            id: "9223372036854775801".to_owned(),
            kind: Kind::Restore,
            phase: "completed".to_owned(),
            generation_id: Some("9223372036854775802".to_owned()),
            blocker: None,
            retained: vec![
                Retained {
                    operation_id: "9223372036854775701".to_owned(),
                    ordinal: 3,
                    direction: Direction::Undo,
                    slot: Slot::Displaced,
                },
                Retained {
                    operation_id: "9223372036854775702".to_owned(),
                    ordinal: 4,
                    direction: Direction::Forward,
                    slot: Slot::Alternate,
                },
            ],
            retained_files: Vec::new(),
            captures: Vec::new(),
        }
    }

    fn status_fixture() -> WorkspaceStatus {
        WorkspaceStatus {
            installation: Some(Installation {
                id: LARGE_A.to_owned(),
                label: "Skyrim Special Edition".to_owned(),
            }),
            profile: Some(snapshot_fixture()),
            profile_error: None,
            active_profile_id: Some(LARGE_B.to_owned()),
            modes: ModeMatrix {
                physical: Some(LINUX_HARDLINK.to_owned()),
                managed: Some(LINUX_PRIVATE_VIEW.to_owned()),
            },
            availability: AvailabilitySet {
                target: Availability {
                    available: true,
                    blocker: None,
                },
                import: Availability {
                    available: false,
                    blocker: Some(WireError::new(Code::StageUnavailable)),
                },
                deploy: Availability {
                    available: false,
                    blocker: Some(WireError::with_detail(
                        Code::UnsupportedTarget,
                        Detail::Reason {
                            reason: ReasonDto::Configuration,
                        },
                    )),
                },
                restore: Availability {
                    available: false,
                    blocker: Some(WireError::with_detail(
                        Code::UnsupportedTarget,
                        Detail::Reason {
                            reason: ReasonDto::Configuration,
                        },
                    )),
                },
            },
            pending: Some(Operation {
                id: "9223372036854775803".to_owned(),
                kind: Kind::Deploy,
                phase: "applying".to_owned(),
                generation_id: Some("9223372036854775804".to_owned()),
                blocker: Some(WireError::new(Code::RecoveryConflict)),
                retained: vec![Retained {
                    operation_id: "9223372036854775805".to_owned(),
                    ordinal: 2,
                    direction: Direction::Forward,
                    slot: Slot::Original,
                }],
                retained_files: Vec::new(),
                captures: Vec::new(),
            }),
            active_generation_id: Some("9223372036854775804".to_owned()),
            deployment: Some(DeploymentInfo {
                owner: "/home/user/.local/share/com.marduk.desktop".to_owned(),
            }),
            reconciliation: Reconciliation {
                reclaimed: vec![LARGE_B.to_owned()],
                quarantined: vec![QuarantinedLeftover {
                    id: LARGE_C.to_owned(),
                    reason: "stage_changed".to_owned(),
                }],
                quarantined_count: 1,
            },
        }
    }

    fn installation_scan_fixture() -> InstallationScan {
        InstallationScan {
            candidates: vec![InstallationCandidate {
                selection_id: LARGE_J.to_owned(),
                game_key: "skyrim_se".to_owned(),
                label: "Skyrim Special Edition".to_owned(),
            }],
            issues: vec![
                InstallationIssue {
                    label: "/games/library".to_owned(),
                    kind: ScanIssueKind::Unreadable,
                },
                InstallationIssue {
                    label: "/games/secondary".to_owned(),
                    kind: ScanIssueKind::InvalidMetadata,
                },
            ],
        }
    }

    fn installations_fixture() -> Vec<ListedInstallation> {
        vec![
            ListedInstallation {
                id: LARGE_A.to_owned(),
                game_key: "skyrim_se".to_owned(),
                label: "Skyrim Special Edition".to_owned(),
                selected: true,
                target: Availability {
                    available: true,
                    blocker: None,
                },
                settings: Availability {
                    available: true,
                    blocker: None,
                },
            },
            ListedInstallation {
                id: LARGE_G.to_owned(),
                game_key: "skyrim_se".to_owned(),
                label: "Skyrim SE (second library)".to_owned(),
                selected: false,
                target: Availability {
                    available: false,
                    blocker: Some(WireError::new(Code::TargetUnavailable)),
                },
                settings: Availability {
                    available: true,
                    blocker: None,
                },
            },
        ]
    }

    fn default_profile_header() -> ProfileHeader {
        ProfileHeader {
            id: LARGE_B.to_owned(),
            installation_id: LARGE_A.to_owned(),
            name: "Default".to_owned(),
            hidden: false,
            locked: false,
            is_default: true,
            at: DEFAULT_AT.to_owned(),
        }
    }

    fn testing_profile_header() -> ProfileHeader {
        ProfileHeader {
            id: LARGE_H.to_owned(),
            installation_id: LARGE_A.to_owned(),
            name: "Testing".to_owned(),
            hidden: false,
            locked: false,
            is_default: false,
            at: TESTING_AT.to_owned(),
        }
    }

    fn profile_headers_fixture() -> Vec<ProfileHeader> {
        vec![default_profile_header(), testing_profile_header()]
    }

    fn profile_view_fixture() -> ProfileView {
        ProfileView {
            profile: default_profile_header(),
            modlist_at: DEFAULT_MODLIST_AT.to_owned(),
            rows: vec![
                ProfileRow {
                    kind: ProfileRowKind::Mod,
                    member_id: LARGE_C.to_owned(),
                    mod_id: Some(LARGE_D.to_owned()),
                    name: "Base textures".to_owned(),
                    enabled: Some(true),
                    notes: Some("Installed from a reviewed archive.".to_owned()),
                    url: Some(String::new()),
                    properties: Some(std::collections::BTreeMap::new()),
                    locked: None,
                },
                ProfileRow {
                    kind: ProfileRowKind::Separator,
                    member_id: LARGE_I.to_owned(),
                    mod_id: None,
                    name: "Interface".to_owned(),
                    enabled: None,
                    notes: None,
                    url: None,
                    properties: None,
                    locked: Some(false),
                },
                ProfileRow {
                    kind: ProfileRowKind::Mod,
                    member_id: LARGE_E.to_owned(),
                    mod_id: Some(LARGE_F.to_owned()),
                    name: "Weather overhaul".to_owned(),
                    enabled: Some(false),
                    notes: Some(String::new()),
                    url: Some(String::new()),
                    properties: None,
                    locked: None,
                },
            ],
        }
    }

    fn profile_view_testing_fixture() -> ProfileView {
        ProfileView {
            profile: testing_profile_header(),
            modlist_at: TESTING_MODLIST_AT.to_owned(),
            rows: vec![
                ProfileRow {
                    kind: ProfileRowKind::Mod,
                    member_id: LARGE_K.to_owned(),
                    mod_id: Some(LARGE_L.to_owned()),
                    name: "Testing texture pack".to_owned(),
                    enabled: Some(true),
                    notes: Some("Only in Testing.".to_owned()),
                    url: Some(String::new()),
                    properties: None,
                    locked: None,
                },
                ProfileRow {
                    kind: ProfileRowKind::Separator,
                    member_id: LARGE_M.to_owned(),
                    mod_id: None,
                    name: "Test fixtures".to_owned(),
                    enabled: None,
                    notes: None,
                    url: None,
                    properties: None,
                    locked: Some(false),
                },
            ],
        }
    }

    fn prepared_fixture() -> Prepared {
        Prepared {
            id: "9223372036854775702".to_owned(),
            profile_id: "1".to_owned(),
            expected_revision: REVISION.to_owned(),
            archive_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_owned(),
            files: vec![
                Target {
                    role: Role::Data,
                    path: "textures/winner.dds".to_owned(),
                },
                Target {
                    role: Role::Data,
                    path: "meshes/only-a.nif".to_owned(),
                },
            ],
            mapping: "data".to_owned(),
        }
    }

    fn progress_fixture() -> Progress {
        Progress {
            operation_id: "9223372036854775801".to_owned(),
            sequence: "9007199254741009".to_owned(),
            phase: "applying".to_owned(),
        }
    }

    fn preview_fixture() -> Preview {
        Preview {
            id: Some("9223372036854775703".to_owned()),
            profile_id: "1".to_owned(),
            revision: REVISION.to_owned(),
            installation_id: LARGE_A.to_owned(),
            label: "Skyrim Special Edition".to_owned(),
            mode: LINUX_HARDLINK.to_owned(),
            settings: ASSETS_ONLY.to_owned(),
            files: vec![PreviewFile {
                target: Target {
                    role: Role::Data,
                    path: "textures/winner.dds".to_owned(),
                },
                winner: LARGE_E.to_owned(),
                candidates: vec![LARGE_C.to_owned(), LARGE_E.to_owned()],
                needs_backup: true,
            }],
            plugins: None,
            ini: Vec::new(),
            ignored_live_entries: Vec::new(),
            blockers: vec![
                WireError::with_detail(
                    Code::InvalidPath,
                    Detail::Reason {
                        reason: ReasonDto::MissingParent,
                    },
                ),
                WireError::new(Code::TargetUnavailable),
            ],
        }
    }

    fn fixture_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/transport/fixtures")
    }

    #[test]
    fn committed_wire_fixtures_are_rust_serialized() {
        let dir = fixture_dir();
        let write = std::env::var_os("MDUK_WRITE_WIRE_FIXTURES").is_some();
        if write {
            std::fs::create_dir_all(&dir).unwrap();
        }
        for (name, value) in fixtures() {
            let path = dir.join(name);
            if write {
                let text = serde_json::to_string_pretty(&value).unwrap();
                std::fs::write(&path, format!("{text}\n")).unwrap();
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_else(|_| {
                panic!(
                    "missing {name}; run MDUK_WRITE_WIRE_FIXTURES=1 \
                     cargo test -p marduk-workspace committed_wire_fixtures_are_rust_serialized"
                )
            });
            let committed: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(committed, value, "{name} drifted from the Rust DTOs");
        }
    }

    #[test]
    fn preview_fixture_names_members_not_installed_revisions() {
        let dir = fixture_dir();
        let read = |name: &str| -> Value {
            let text = std::fs::read_to_string(dir.join(name)).unwrap();
            serde_json::from_str::<Value>(&text).unwrap()["result"].clone()
        };
        let preview: Preview = serde_json::from_value(read("preview.json")).unwrap();
        let snapshot: Snapshot = serde_json::from_value(read("snapshot.json")).unwrap();
        let members: std::collections::BTreeSet<&str> = snapshot
            .members
            .iter()
            .map(|member| member.id.as_str())
            .collect();
        let mods: std::collections::BTreeSet<&str> = snapshot
            .members
            .iter()
            .map(|member| member.mod_id.as_str())
            .collect();
        for file in &preview.files {
            assert!(
                members.contains(file.winner.as_str()),
                "{} is not a member id",
                file.winner
            );
            for candidate in &file.candidates {
                assert!(
                    members.contains(candidate.as_str()),
                    "{candidate} is not a member id"
                );
                assert!(
                    !mods.contains(candidate.as_str()),
                    "{candidate} is a mod id, not a member id"
                );
            }
        }
    }

    #[test]
    fn fixture_results_deserialize_into_client_dtos() {
        let result = |value: Value| value["result"].clone();

        let status: WorkspaceStatus = serde_json::from_value(result(ok(status_fixture()))).unwrap();
        let profile = status.profile.as_ref().unwrap();
        assert_eq!(profile.revision, REVISION.to_owned());
        assert_eq!(profile.members[0].id, LARGE_C);
        assert_eq!(status.pending.unwrap().retained[0].ordinal, 2);

        let _: Snapshot = serde_json::from_value(result(ok(snapshot_fixture()))).unwrap();
        let _: Operation = serde_json::from_value(result(ok(operation_fixture()))).unwrap();
        let _: Prepared = serde_json::from_value(result(ok(prepared_fixture()))).unwrap();
        let _: Preview = serde_json::from_value(result(ok(preview_fixture()))).unwrap();
        let progress: Progress = serde_json::from_value(result(ok(progress_fixture()))).unwrap();
        assert_eq!(progress.sequence, "9007199254741009");
        let restore: RestoreResult =
            serde_json::from_value(result(ok(RestoreResult::NoActiveDeployment {
                code: Code::NoActiveDeployment,
            })))
            .unwrap();
        assert!(matches!(restore, RestoreResult::NoActiveDeployment { .. }));
    }
}
