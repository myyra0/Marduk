//! Deployment planning, commit, restore and status services.
//!
//! The core sees checked intents, ownership tokens and stable outcomes. Every
//! native read, gate and effect is supplied by [`DeploymentInputs`]; this module
//! never names a syscall or a filesystem path.

use std::collections::BTreeMap;

use crate::ids::{ModId, ProfileId, ProfileRevision};
use crate::profiles::ProfileSnapshot;
use crate::recovery::{
    BackupRef, BarrierOutcome, Claim, CopyEffects, EffectOutcome, Evidence, Finalize, Journal,
    Observation, PreImage, PreparedStep, StepDirection, StepOutput, StepPhase, StepSpec,
};
use crate::resolve::{
    resolve_files, CanonicalTarget, NativeTarget, ResolveError, ResolvedFiles, ResolvedInputs,
    ReviewedRoute, RootIntent, RouteReason,
};
use crate::root_identity::{Fingerprint, NativeIdentity, RootError, RootIdentity};
use crate::targets::{RelativePath, RootRole, TargetFile};

macro_rules! checked_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u64);

        impl $name {
            /// Only positive signed-64-bit identities are portable.
            pub fn try_from_u64(value: u64) -> Result<Self, DeployError> {
                if value == 0 || value > i64::MAX as u64 {
                    return Err(DeployError::Io);
                }
                Ok(Self(value))
            }

            pub fn get(self) -> u64 {
                self.0
            }
        }
    };
}

checked_id!(PlanId);
checked_id!(OperationId);
checked_id!(GenerationId);

/// How one reviewed plan publishes its files.
///
/// `Copy` remains the default for the M1 callers that predate the deployment
/// mode boundary; `LinuxHardlink` is selected explicitly and recorded with the
/// plan. Copy is never offered as a deployment mode once the client boundary
/// names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeploymentMode {
    Copy,
    LinuxHardlink,
}

impl DeploymentMode {
    /// The durable token stored with a plan, operation and sealed step.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::LinuxHardlink => "linux_hardlink",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "copy" => Some(Self::Copy),
            "linux_hardlink" => Some(Self::LinuxHardlink),
            _ => None,
        }
    }
}

/// Whether the plan also writes the verified settings roles.
///
/// `Full` is recorded for a future qualified settings route; no current client
/// may request it. It stays distinct from `AssetsOnly` so a recorded plan can
/// never be re-read as the other choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeploymentSettings {
    Full,
    AssetsOnly,
}

impl DeploymentSettings {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::AssetsOnly => "assets_only",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "full" => Some(Self::Full),
            "assets_only" => Some(Self::AssetsOnly),
            _ => None,
        }
    }
}

impl Default for DeploymentSettings {
    fn default() -> Self {
        Self::AssetsOnly
    }
}

/// The two verified settings directory identities a `full` plan writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsRoots {
    pub plugins: RootIdentity,
    pub ini: RootIdentity,
}

/// The settings roots and deployed profile recorded with a generation and a
/// restore operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsRecord {
    pub roots: SettingsRoots,
    pub profile: ProfileId,
}

/// One reviewed profile settings file. The bytes are the reviewed payload that
/// Apply publishes without re-deriving it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsFile {
    pub role: RootRole,
    pub relative: RelativePath,
    pub sha256: [u8; 32],
    pub len: u64,
    pub bytes: Vec<u8>,
}

/// Everything Preview reviewed for the settings roles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsInputs {
    pub roots: SettingsRoots,
    /// Files in deployment order: `PluginSettings` then `GameIni`, each by path.
    pub files: Vec<SettingsFile>,
    /// Digest of the reviewed source inputs (profile INIs, `loadorder.txt`, ccc
    /// and the root identities). Apply rechecks it instead of re-deriving the
    /// generated payload.
    pub seal: [u8; 32],
}

/// The content identity of one generated settings payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsDigest {
    pub sha256: [u8; 32],
    pub len: u64,
}

/// One reviewed settings payload and its exact content identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsPayload {
    pub bytes: Vec<u8>,
    pub sha256: [u8; 32],
    pub len: u64,
}

/// The reviewed publication source of one intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntentPayload {
    Library(SourceRef),
    Settings(SettingsPayload),
    LockedSettings(SettingsPayload),
    Timestamped {
        source: Option<SourceRef>,
        unix_seconds: u64,
    },
}

/// Copy-stage metadata, applied before the staged fingerprint is sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageMetadata {
    ReadOnly,
    Modified(u64),
}

impl StageMetadata {
    pub fn matches(self, metadata: &crate::root_identity::FileMetadata) -> bool {
        use crate::root_identity::FileMetadata;
        match (self, metadata) {
            (Self::ReadOnly, FileMetadata::Linux { mode, .. }) => mode & 0o222 == 0,
            (Self::ReadOnly, FileMetadata::Windows { attributes, .. }) => attributes & 1 != 0,
            (Self::Modified(seconds), FileMetadata::Linux { mtime, .. }) => {
                u64::try_from(mtime.0).ok() == Some(seconds) && mtime.1 == 0
            }
            (
                Self::Modified(seconds),
                FileMetadata::Windows {
                    last_write_100ns, ..
                },
            ) => {
                seconds
                    .checked_add(11_644_473_600)
                    .and_then(|seconds| seconds.checked_mul(10_000_000))
                    == u64::try_from(*last_write_100ns).ok()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeploymentPlan {
    pub id: PlanId,
    pub profile: ProfileId,
    pub revision: ProfileRevision,
    /// Seal of the reviewed live inventory; a synthetic port leaves it unset.
    pub inventory: Option<[u8; 32]>,
    pub installation: RootIdentity,
    pub data: RootIdentity,
    /// Verified settings roots for a `Full` plan; `None` for `AssetsOnly`.
    pub settings_roots: Option<SettingsRoots>,
    /// Digest of the reviewed settings inputs; `None` for `AssetsOnly`.
    pub settings_seal: Option<[u8; 32]>,
    pub mode: DeploymentMode,
    pub settings: DeploymentSettings,
    pub intents: Vec<FileIntent>,
}

/// One reviewed winner: the registered mod folder, the exact source spelling,
/// and the live bytes' identity, length and digest observed at review.
#[derive(Clone, Debug)]
pub struct SourceRef {
    pub mod_id: ModId,
    pub path: RelativePath,
    pub identity: RootIdentity,
    pub sha256: [u8; 32],
    pub len: u64,
}

/// A zero file identity for synthetic ports that have no live file to observe.
pub fn synthetic_source_identity() -> crate::root_identity::RootIdentity {
    crate::root_identity::RootIdentity::from_adapter_evidence(
        crate::root_identity::NativeIdentity::Linux {
            fs_magic: 0,
            fs_id: [0; 16],
            tree_id: None,
            ino: 0,
            birth: (0, 0),
        },
    )
}

impl SourceRef {
    /// A synthetic fixture binding with no live file identity. Production
    /// adapters supply the observed identity; only test ports use this.
    pub fn synthetic(mod_id: ModId, path: RelativePath, sha256: [u8; 32], len: u64) -> Self {
        Self {
            mod_id,
            path,
            identity: synthetic_source_identity(),
            sha256,
            len,
        }
    }
}

impl PartialEq for SourceRef {
    fn eq(&self, other: &Self) -> bool {
        self.mod_id == other.mod_id
            && self.path.as_str() == other.path.as_str()
            && self.identity == other.identity
            && self.sha256 == other.sha256
            && self.len == other.len
    }
}

impl Eq for SourceRef {}

/// A plan intent bound to the exact parent identity and leaf spelling observed
/// at preview. Comparison is textual plus the portable parent evidence; it is
/// not a live path.
#[derive(Clone, Debug)]
pub struct BoundTarget {
    pub target: TargetFile,
    pub parent: RootIdentity,
    pub leaf: String,
}

impl PartialEq for BoundTarget {
    fn eq(&self, other: &Self) -> bool {
        self.target.root == other.target.root
            && self.target.relative.as_str() == other.target.relative.as_str()
            && self.parent == other.parent
            && self.leaf == other.leaf
    }
}

impl Eq for BoundTarget {}

/// Whether two bound settings targets name the same reviewed object.
///
/// A settings root is proved separately by `DeploymentInputs::verify_settings`,
/// so its recorded parent identity is not part of the leaf binding. This keeps
/// a catalog written before the settings-parent binding was corrected usable
/// for Restore; Data targets still require the full parent identity.
pub fn same_bound_target(left: &BoundTarget, right: &BoundTarget) -> bool {
    if left.target.root.is_settings() {
        left.target.root == right.target.root
            && left.target.relative == right.target.relative
            && left.leaf == right.leaf
    } else {
        left == right
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreState {
    Absent,
    Regular(Fingerprint),
}

#[derive(Clone, Debug)]
pub struct FileIntent {
    pub target: BoundTarget,
    pub payload: IntentPayload,
    pub original: PreState,
}

impl FileIntent {
    pub fn source(&self) -> Option<&SourceRef> {
        match &self.payload {
            IntentPayload::Library(source) => Some(source),
            IntentPayload::Timestamped { source, .. } => source.as_ref(),
            IntentPayload::Settings(_) | IntentPayload::LockedSettings(_) => None,
        }
    }

    pub fn settings_bytes(&self) -> Option<&[u8]> {
        match &self.payload {
            IntentPayload::Settings(payload) | IntentPayload::LockedSettings(payload) => {
                Some(&payload.bytes)
            }
            _ => None,
        }
    }

    pub fn stage_metadata(&self) -> Option<StageMetadata> {
        match self.payload {
            IntentPayload::LockedSettings(_) => Some(StageMetadata::ReadOnly),
            IntentPayload::Timestamped { unix_seconds, .. } => {
                Some(StageMetadata::Modified(unix_seconds))
            }
            _ => None,
        }
    }

    pub fn output(&self) -> Result<StepOutput, DeployError> {
        let (sha256, len) = match &self.payload {
            IntentPayload::Library(source) => return Ok(StepOutput::Source(source.clone())),
            IntentPayload::Settings(payload) | IntentPayload::LockedSettings(payload) => {
                (payload.sha256, payload.len)
            }
            IntentPayload::Timestamped {
                source: Some(source),
                ..
            } => (source.sha256, source.len),
            IntentPayload::Timestamped { source: None, .. } => match &self.original {
                PreState::Regular(original) => (original.sha256, original.len),
                PreState::Absent => return Err(DeployError::StalePlan),
            },
        };
        Ok(StepOutput::Settings(SettingsDigest { sha256, len }))
    }

    pub fn check_stage_metadata(&self, step: &PreparedStep) -> bool {
        self.stage_metadata().is_none_or(|metadata| {
            step.staged
                .as_ref()
                .is_some_and(|(_, fingerprint)| metadata.matches(&fingerprint.metadata))
        })
    }
}

#[derive(Default)]
pub struct DeploymentWrites {
    /// Generated payloads are copied, not linked to mutable library files.
    pub generated: Vec<(TargetFile, SettingsPayload)>,
    pub lock_plugins: bool,
    /// Timestamp-ordered Data plugins that need staging, including unmanaged
    /// originals whose bytes are copied without using a library source.
    pub timestamps: Vec<(RelativePath, u64)>,
}

impl DeploymentWrites {
    fn take_timestamp(&mut self, target: &TargetFile) -> Option<u64> {
        if target.root != RootRole::Data {
            return None;
        }
        let index = self
            .timestamps
            .iter()
            .position(|(path, _)| path == &target.relative)?;
        Some(self.timestamps.swap_remove(index).1)
    }
}

impl PartialEq for FileIntent {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
            && self.payload == other.payload
            && self.original == other.original
    }
}

impl Eq for FileIntent {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    Prepared,
    Applying,
    RollingBack,
    Restoring,
    Completed,
    RolledBack,
    Cancelled,
}

impl Phase {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::RolledBack | Self::Cancelled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeployError {
    StalePlan,
    ActiveDeployment,
    Busy,
    TargetUnavailable,
    InstallationConflict,
    UnsupportedTarget,
    InvalidPath,
    RecoveryConflict,
    Io,
    UnknownOperation,
    NoActiveDeployment,
    /// Duplicate or conflicting load order, a cycle, a late master, or a
    /// non-permutation plugin edit.
    InvalidOrder,
    /// An enabled plugin needs an absent or explicitly disabled master.
    MissingPrerequisite,
    /// The catalog was written by a layout this build does not own; its bytes
    /// are unchanged.
    UnsupportedCatalog,
}

impl DeployError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StalePlan => "stale_plan",
            Self::ActiveDeployment => "active_deployment",
            Self::Busy => "busy",
            Self::TargetUnavailable => "target_unavailable",
            Self::InstallationConflict => "installation_conflict",
            Self::UnsupportedTarget => "unsupported_target",
            Self::InvalidPath => "invalid_path",
            Self::RecoveryConflict => "recovery_conflict",
            Self::Io => "io",
            Self::UnknownOperation => "unknown_operation",
            Self::NoActiveDeployment => "no_active_deployment",
            Self::InvalidOrder => "invalid_order",
            Self::MissingPrerequisite => "missing_prerequisite",
            Self::UnsupportedCatalog => "unsupported_catalog",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    Deploy,
    Restore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationStatus {
    pub id: OperationId,
    pub kind: OperationKind,
    pub phase: Phase,
    pub generation: Option<GenerationId>,
    pub blocker: Option<DeployError>,
    pub retained: Vec<BackupRef>,
}

/// Trusted adapter seam for one deployment service call.
///
/// Guards own the acquired lease for the whole call. They precede every other
/// method; a recorded claim is served without acquiring anything.
pub trait DeploymentInputs: CopyEffects {
    type RootGuard;
    type LibraryGuard;

    fn try_root_gate(&mut self) -> Result<Self::RootGuard, DeployError>;
    fn try_library_gate(&mut self) -> Result<Self::LibraryGuard, DeployError>;
    /// Record that this step publishes generated bytes, so a reversal reuses
    /// the copy publication path its forward step used.
    fn mark_generated(&mut self, _op: OperationId, _ordinal: u32, _direction: StepDirection) {}
    fn prepare_deploy(
        &mut self,
        op: OperationId,
        ordinal: u32,
        spec: &StepSpec,
        intent: &FileIntent,
    ) -> Result<PreparedStep, DeployError> {
        if intent.stage_metadata().is_some() {
            return Err(DeployError::UnsupportedTarget);
        }
        self.prepare(
            op,
            ordinal,
            StepDirection::Forward,
            spec,
            intent.settings_bytes(),
        )
    }
    fn verify_root(
        &mut self,
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<(), DeployError>;
    /// Native adapters must reopen the journal's recorded locator and verify
    /// the exact pair. Synthetic ports may use their existing in-memory binding.
    fn verify_recovery_root(
        &mut self,
        installation: &RootIdentity,
        data: &RootIdentity,
        _locator: Option<&[u8]>,
    ) -> Result<(), DeployError> {
        self.verify_root(installation, data)
    }
    fn resolve_target(&mut self, target: &TargetFile) -> Result<BoundTarget, RootError>;
    fn profile_revision(&mut self, profile: ProfileId) -> Result<ProfileRevision, DeployError>;
    /// Seal of the live inventory the port would resolve now, or `None` for a
    /// synthetic port that has no live folder reader.
    fn reviewed_inventory(&mut self, _profile: ProfileId) -> Result<Option<[u8; 32]>, DeployError> {
        Ok(None)
    }
    fn source(&mut self, mod_id: ModId, path: &RelativePath) -> Result<SourceRef, DeployError>;
    /// Take the empty Data parents this preview created, in creation order. A
    /// synthetic port creates nothing.
    fn take_preview_parents(&mut self) -> Vec<(RelativePath, RootIdentity)> {
        Vec::new()
    }
    /// Verify both settings roots by native identity. Synthetic ports that never
    /// write settings accept the recorded roots.
    fn verify_settings(&mut self, _roots: &SettingsRoots) -> Result<(), DeployError> {
        Ok(())
    }
    /// Read one live settings leaf for save-back. A synthetic port has no live
    /// settings and refuses.
    fn read_settings(&mut self, _role: RootRole, _leaf: &str) -> Result<SettingsRead, DeployError> {
        Err(DeployError::UnsupportedTarget)
    }
    /// Durably write one live settings leaf into the deployed profile. `None`
    /// records absence. The checked sibling replacement retains the previous
    /// profile copy.
    fn write_profile_setting(
        &mut self,
        _profile: ProfileId,
        _role: RootRole,
        _leaf: &str,
        _bytes: Option<&[u8]>,
    ) -> Result<Option<String>, DeployError> {
        Err(DeployError::UnsupportedTarget)
    }
    /// Adopt the recorded mode for this call's effects. A different live mode
    /// is a typed refusal, never a substitution from one publication method to
    /// another. Synthetic ports have one mode and accept the recorded value.
    fn use_mode(&mut self, _mode: DeploymentMode) -> Result<(), DeployError> {
        Ok(())
    }
}

/// One live settings leaf observed for save-back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsRead {
    Absent,
    Regular {
        fingerprint: Fingerprint,
        bytes: Vec<u8>,
    },
}

pub(crate) fn map_root_error(error: RootError) -> DeployError {
    match error {
        RootError::TargetUnavailable => DeployError::TargetUnavailable,
        RootError::MissingParent | RootError::AmbiguousName | RootError::OutsideBoundary => {
            DeployError::InvalidPath
        }
        RootError::UnsupportedTarget(_) => DeployError::UnsupportedTarget,
        RootError::Io => DeployError::Io,
    }
}

fn map_resolve_error(error: ResolveError) -> DeployError {
    match error {
        ResolveError::DuplicateMember(_) | ResolveError::MissingManifest(_) => {
            DeployError::StalePlan
        }
        ResolveError::AliasedEntries { .. } | ResolveError::ConflictingTargetShape { .. } => {
            DeployError::InvalidPath
        }
    }
}

/// Restore executes `plugins.txt` first, then game INIs, then Data last.
pub(crate) fn restore_role_rank(role: RootRole) -> u8 {
    match role {
        RootRole::PluginSettings => 0,
        RootRole::GameIni => 1,
        RootRole::Data => 2,
        RootRole::GameRoot => 3,
        RootRole::UserData => 4,
    }
}

/// The exact native directory identity, as a comparison key.
///
/// [`RootIdentity`] deliberately has no ordering or hashing of its own; the
/// preview needs to group claims that start at the same physical directory.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NativeDirectoryKey {
    Linux {
        fs_magic: u64,
        fs_id: [u8; 16],
        tree_id: Option<u64>,
        ino: u64,
        birth: (i64, u32),
    },
    Windows {
        volume_serial: u64,
        file_id: [u8; 16],
        creation_100ns: i64,
    },
}

impl NativeDirectoryKey {
    fn of(identity: &RootIdentity) -> Self {
        match identity.evidence() {
            NativeIdentity::Linux {
                fs_magic,
                fs_id,
                tree_id,
                ino,
                birth,
            } => Self::Linux {
                fs_magic: *fs_magic,
                fs_id: *fs_id,
                tree_id: *tree_id,
                ino: *ino,
                birth: *birth,
            },
            NativeIdentity::Windows {
                volume_serial,
                file_id,
                creation_100ns,
            } => Self::Windows {
                volume_serial: *volume_serial,
                file_id: *file_id,
                creation_100ns: *creation_100ns,
            },
        }
    }
}

/// Whether a reviewed reason may route a file under the given role. A game-root
/// file always needs its own reviewed reason; settings roles never accept a
/// mod-file or game-root claim.
fn route_reason_fits(reason: RouteReason, role: RootRole) -> bool {
    match role {
        RootRole::Data | RootRole::UserData => reason == RouteReason::ModFile,
        RootRole::GameRoot => reason == RouteReason::ReviewedGameRootFile,
        RootRole::PluginSettings | RootRole::GameIni => reason == RouteReason::ProfileSettings,
    }
}

/// Refuse a path map whose claims collide on the same native directory: the
/// same physical leaf from two routes, or one route needing a leaf as a file
/// while another needs it as a directory.
///
/// `comparison_tail` is the adapter's comparison key, so its components are
/// compared as supplied. Equal-looking tails under different directory
/// identities are independent targets.
fn refuse_physical_collisions(intents: &[RootIntent]) -> Result<(), DeployError> {
    let mut tails: BTreeMap<(NativeDirectoryKey, Vec<String>), usize> = BTreeMap::new();
    for (index, intent) in intents.iter().enumerate() {
        let key = (
            NativeDirectoryKey::of(&intent.native.directory),
            intent
                .native
                .comparison_tail
                .as_str()
                .split('/')
                .map(str::to_owned)
                .collect(),
        );
        if tails.insert(key, index).is_some() {
            return Err(DeployError::InvalidPath);
        }
    }
    for key in tails.keys() {
        let (directory, components) = key;
        for depth in 1..components.len() {
            let ancestor = (directory.clone(), components[..depth].to_vec());
            if tails.contains_key(&ancestor) {
                return Err(DeployError::InvalidPath);
            }
        }
    }
    Ok(())
}

/// Review the named path map for physical deployment without preparing effects.
///
/// Every requested target needs an exact reviewed route in the same `(role,
/// normalized relative path)`; the route's reason must fit that role. Each
/// target is then inspected once, and the resulting native directory and leaf
/// evidence must not collide with another claimed target. Refusals happen
/// before any effect is prepared.
pub fn deploy_preview(
    targets: &[TargetFile],
    routes: &[ReviewedRoute],
    mut inspect: impl FnMut(&TargetFile) -> Result<NativeTarget, RootError>,
) -> Result<Vec<RootIntent>, DeployError> {
    let mut by_target: BTreeMap<CanonicalTarget, &TargetFile> = BTreeMap::new();
    for target in targets {
        if by_target
            .insert(CanonicalTarget::of(target), target)
            .is_some()
        {
            return Err(DeployError::InvalidPath);
        }
    }

    let mut reasons: BTreeMap<CanonicalTarget, RouteReason> = BTreeMap::new();
    for route in routes {
        let key = CanonicalTarget::of(&route.target);
        let target = by_target.get(&key).ok_or(DeployError::UnsupportedTarget)?;
        if !route_reason_fits(route.reason, target.root) {
            return Err(DeployError::UnsupportedTarget);
        }
        if reasons.insert(key, route.reason).is_some() {
            return Err(DeployError::InvalidPath);
        }
    }
    if reasons.len() != by_target.len() {
        return Err(DeployError::UnsupportedTarget);
    }

    let mut intents = Vec::with_capacity(by_target.len());
    for (key, target) in &by_target {
        let reason = reasons[key];
        let native = inspect(target).map_err(map_root_error)?;
        intents.push(RootIntent {
            target: (*target).clone(),
            reason,
            native,
        });
    }

    refuse_physical_collisions(&intents)?;
    Ok(intents)
}

/// Review the same named path map for private launch.
pub fn launch_preview(
    targets: &[TargetFile],
    routes: &[ReviewedRoute],
    inspect: impl FnMut(&TargetFile) -> Result<NativeTarget, RootError>,
) -> Result<Vec<RootIntent>, DeployError> {
    deploy_preview(targets, routes, inspect)
}

/// Validate the exact snapshot, roots, sources and destinations, then persist a
/// plan. No file is written and no operation is claimed; the adapter may create
/// missing empty destination directories so the reviewed parent identity is the
/// directory the effect will use ([ADR 0012](../../../docs/adr/0012-preview-parent-creation.md)).
///
/// This M1 entry point records [`DeploymentMode::Copy`]. The explicit-mode
/// boundary is [`preview_deployment_mode`].
pub fn preview_deployment<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
    installation: &RootIdentity,
    data: &RootIdentity,
) -> Result<DeploymentPlan, DeployError> {
    preview_deployment_mode(
        journal,
        port,
        profile,
        inputs,
        installation,
        data,
        DeploymentMode::Copy,
        DeploymentSettings::AssetsOnly,
    )
}

/// [`preview_deployment`] that records the reviewed publication mode and
/// settings choice.
pub fn preview_deployment_mode<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
    installation: &RootIdentity,
    data: &RootIdentity,
    mode: DeploymentMode,
    settings: DeploymentSettings,
) -> Result<DeploymentPlan, DeployError> {
    preview_deployment_with_settings(
        journal,
        port,
        profile,
        inputs,
        installation,
        data,
        mode,
        settings,
        None,
    )
}

/// Preview one plan, including the verified settings roles for `Full`.
///
/// `settings` is required for a `Full` plan and refused without it: there is no
/// assets-only substitution. `AssetsOnly` never records a settings intent even
/// when inputs are supplied.
#[allow(clippy::too_many_arguments)]
pub fn preview_deployment_with_settings<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
    installation: &RootIdentity,
    data: &RootIdentity,
    mode: DeploymentMode,
    settings: DeploymentSettings,
    settings_inputs: Option<SettingsInputs>,
) -> Result<DeploymentPlan, DeployError> {
    let resolved = resolve_files(profile, inputs).map_err(map_resolve_error);
    preview_resolved(
        journal,
        port,
        profile,
        inputs.inventory,
        installation,
        data,
        mode,
        settings,
        settings_inputs,
        resolved.as_ref().map_err(|&error| error),
        DeploymentWrites::default(),
    )
}

/// [`preview_deployment_with_settings`] that also binds reviewed per-file
/// winners. The candidates stay in priority order; only the selected candidate
/// becomes each overridden target's source and spelling.
#[allow(clippy::too_many_arguments)]
pub fn preview_deployment_with_resolution<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    profile: &ProfileSnapshot,
    inventory: Option<[u8; 32]>,
    installation: &RootIdentity,
    data: &RootIdentity,
    mode: DeploymentMode,
    settings: DeploymentSettings,
    settings_inputs: Option<SettingsInputs>,
    resolved: &ResolvedFiles,
) -> Result<DeploymentPlan, DeployError> {
    preview_resolved(
        journal,
        port,
        profile,
        inventory,
        installation,
        data,
        mode,
        settings,
        settings_inputs,
        Ok(resolved),
        DeploymentWrites::default(),
    )
}

/// Review generated copies and staged metadata in the same deployment transaction.
#[allow(clippy::too_many_arguments)]
pub fn preview_deployment_with_generated<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    profile: &ProfileSnapshot,
    inventory: Option<[u8; 32]>,
    installation: &RootIdentity,
    data: &RootIdentity,
    mode: DeploymentMode,
    settings: DeploymentSettings,
    settings_inputs: Option<SettingsInputs>,
    resolved: &ResolvedFiles,
    writes: DeploymentWrites,
) -> Result<DeploymentPlan, DeployError> {
    preview_resolved(
        journal,
        port,
        profile,
        inventory,
        installation,
        data,
        mode,
        settings,
        settings_inputs,
        Ok(resolved),
        writes,
    )
}

#[allow(clippy::too_many_arguments)]
fn preview_resolved<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    profile: &ProfileSnapshot,
    inventory: Option<[u8; 32]>,
    installation: &RootIdentity,
    data: &RootIdentity,
    mode: DeploymentMode,
    settings: DeploymentSettings,
    settings_inputs: Option<SettingsInputs>,
    resolved: Result<&ResolvedFiles, DeployError>,
    mut writes: DeploymentWrites,
) -> Result<DeploymentPlan, DeployError> {
    port.use_mode(mode)?;
    port.verify_root(installation, data)?;
    let reviewed_settings = if settings == DeploymentSettings::Full {
        let reviewed = settings_inputs.ok_or(DeployError::UnsupportedTarget)?;
        port.verify_settings(&reviewed.roots)?;
        Some(reviewed)
    } else {
        None
    };
    if port.profile_revision(profile.id)? != profile.revision {
        return Err(DeployError::StalePlan);
    }

    let state = journal.root_state(data)?;
    if state.pending.is_some() {
        return Err(DeployError::Busy);
    }
    if state.active.is_some() {
        return Err(DeployError::ActiveDeployment);
    }

    let resolved = resolved?;
    if resolved.revision != profile.revision {
        return Err(DeployError::StalePlan);
    }

    let mut intents = Vec::with_capacity(resolved.entries.len());
    for entry in &resolved.entries {
        let winner = entry.winner().ok_or(DeployError::StalePlan)?;
        let bound = port.resolve_target(&entry.target).map_err(map_root_error)?;
        let source = port.source(winner.mod_id, &winner.input.relative)?;
        let original = match port.observe(&bound) {
            Observation::Absent => PreState::Absent,
            Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
            Observation::Unavailable(error) => return Err(map_root_error(error)),
        };
        let payload = match writes.take_timestamp(&entry.target) {
            Some(unix_seconds) => IntentPayload::Timestamped {
                source: Some(source),
                unix_seconds,
            },
            None => IntentPayload::Library(source),
        };
        intents.push(FileIntent {
            target: bound,
            payload,
            original,
        });
    }
    for (relative, unix_seconds) in writes.timestamps {
        let bound = port
            .resolve_target(&TargetFile {
                root: RootRole::Data,
                relative,
            })
            .map_err(map_root_error)?;
        let original = match port.observe(&bound) {
            Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
            Observation::Absent => return Err(DeployError::StalePlan),
            Observation::Unavailable(error) => return Err(map_root_error(error)),
        };
        intents.push(FileIntent {
            target: bound,
            payload: IntentPayload::Timestamped {
                source: None,
                unix_seconds,
            },
            original,
        });
    }

    let (settings_roots, settings_seal) = match reviewed_settings {
        Some(reviewed) => {
            let mut files = reviewed.files;
            files
                .sort_by_key(|file| (file.role.canonical_key(), file.relative.as_str().to_owned()));
            for file in files {
                if file.bytes.len() as u64 != file.len {
                    return Err(DeployError::UnsupportedTarget);
                }
                let target = TargetFile {
                    root: file.role,
                    relative: file.relative,
                };
                let bound = port.resolve_target(&target).map_err(map_root_error)?;
                let original = match port.observe(&bound) {
                    Observation::Absent => PreState::Absent,
                    Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
                    Observation::Unavailable(error) => return Err(map_root_error(error)),
                };
                let payload = SettingsPayload {
                    bytes: file.bytes,
                    sha256: file.sha256,
                    len: file.len,
                };
                let payload = if writes.lock_plugins && file.role == RootRole::PluginSettings {
                    IntentPayload::LockedSettings(payload)
                } else {
                    IntentPayload::Settings(payload)
                };
                intents.push(FileIntent {
                    target: bound,
                    payload,
                    original,
                });
            }
            (Some(reviewed.roots), Some(reviewed.seal))
        }
        None => (None, None),
    };

    for (target, payload) in writes.generated {
        if target.root.is_settings() || payload.bytes.len() as u64 != payload.len {
            return Err(DeployError::UnsupportedTarget);
        }
        let bound = port.resolve_target(&target).map_err(map_root_error)?;
        let original = match port.observe(&bound) {
            Observation::Absent => PreState::Absent,
            Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
            Observation::Unavailable(error) => return Err(map_root_error(error)),
        };
        intents.push(FileIntent {
            target: bound,
            payload: IntentPayload::Settings(payload),
            original,
        });
    }
    // A required generated game-root profile must be present before its
    // dependent library files (e.g. proxy DLLs) become visible.
    intents.sort_by_key(|intent| {
        !(matches!(intent.payload, IntentPayload::Settings(_))
            && matches!(
                intent.target.target.root,
                RootRole::Data | RootRole::GameRoot
            ))
    });

    journal.save_plan_full_with_preview_parents(
        profile.id,
        profile.revision,
        inventory,
        installation.clone(),
        data.clone(),
        settings_roots,
        settings_seal,
        mode,
        settings,
        intents,
        port.take_preview_parents(),
    )
}

/// One transition the engine actually reaches during an apply or restore.
///
/// `completed`/`total` count durable steps only; they are 0 for a replayed
/// claim, which prepared no steps. A client treats this as a hint, never as
/// authoritative state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepEvent {
    pub operation: OperationId,
    pub phase: Phase,
    pub completed: u64,
    pub total: u64,
}

impl StepEvent {
    fn at(operation: OperationId, phase: Phase, completed: u64, total: u64) -> Self {
        Self {
            operation,
            phase,
            completed,
            total,
        }
    }

    /// The terminal answer of a claim this call did not execute, when that
    /// answer has a client-visible phase.
    ///
    /// Counts are 0: no step ran in this call. A cancelled claim has no wire
    /// phase and yields `None`.
    pub fn terminal(status: &OperationStatus) -> Option<Self> {
        matches!(status.phase, Phase::Completed | Phase::RolledBack).then(|| Self {
            operation: status.id,
            phase: status.phase,
            completed: 0,
            total: 0,
        })
    }
}

/// Report the recorded terminal answer of a claim this call did not execute.
fn replay_terminal(status: &OperationStatus, progress: &mut impl FnMut(StepEvent)) {
    if let Some(event) = StepEvent::terminal(status) {
        progress(event);
    }
}

/// Validate a reviewed plan without claiming it or writing an effect.
///
/// Apply calls this before it publishes the owned marker, so a stale or
/// refused plan leaves no owned marker in the crash window. The checks are the
/// same ones [`commit_deployment_with_progress`] repeats under its own gates.
pub fn preflight_deployment<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    id: PlanId,
) -> Result<(), DeployError> {
    // A recorded claim is a durable answer; do not re-validate it.
    if journal.claimed(id)?.is_some() {
        return Ok(());
    }
    let plan = journal.plan(id)?.ok_or(DeployError::StalePlan)?;
    port.use_mode(plan.mode)?;
    let _root = port.try_root_gate()?;
    if journal.claimed(id)?.is_some() {
        return Ok(());
    }
    let state = journal.root_state(&plan.data)?;
    if state.pending.is_some() {
        return Err(DeployError::Busy);
    }
    if state.active.is_some() {
        return Err(DeployError::ActiveDeployment);
    }
    port.verify_root(&plan.installation, &plan.data)?;
    let _library = port.try_library_gate()?;
    validate_reviewed_plan(journal, port, &plan)
}

/// Re-observe the reviewed revision, inventory, destinations and sources.
fn validate_reviewed_plan<J: Journal, P: DeploymentInputs>(
    _journal: &mut J,
    port: &mut P,
    plan: &DeploymentPlan,
) -> Result<(), DeployError> {
    if port.profile_revision(plan.profile)? != plan.revision {
        return Err(DeployError::StalePlan);
    }
    // A positive seal means the plan was reviewed from a live folder inventory.
    // Re-observe it now: a file added, removed or renamed after review is stale
    // even when it would not have won a target.
    if let Some(reviewed) = plan.inventory {
        match port.reviewed_inventory(plan.profile)? {
            Some(current) if current == reviewed => {}
            _ => return Err(DeployError::StalePlan),
        }
    }

    if let Some(roots) = &plan.settings_roots {
        port.verify_settings(roots)?;
    }
    // Every destination and source is validated before a private snapshot or a
    // public mutation. A changed original refuses the whole plan.
    for intent in &plan.intents {
        let bound = port
            .resolve_target(&intent.target.target)
            .map_err(map_root_error)?;
        if !same_bound_target(&bound, &intent.target) {
            return Err(DeployError::TargetUnavailable);
        }
        let observed = match port.observe(&bound) {
            Observation::Absent => PreState::Absent,
            Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
            Observation::Unavailable(error) => return Err(map_root_error(error)),
        };
        if observed != intent.original {
            return Err(DeployError::RecoveryConflict);
        }
        if let Some(reviewed) = intent.source() {
            let source = port.source(reviewed.mod_id, &reviewed.path)?;
            if (&source.identity, source.sha256, source.len)
                != (&reviewed.identity, reviewed.sha256, reviewed.len)
            {
                return Err(DeployError::StalePlan);
            }
        }
    }
    Ok(())
}

/// Claim and execute a reviewed deployment plan in canonical target order.
///
/// A recorded claim is returned before gates, revisions or effects are touched.
/// An ambiguous SQL acknowledgement is reopened and inspected, never retried as
/// a new effect.
pub fn commit_deployment<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    id: PlanId,
    cancelled: impl FnMut() -> bool,
) -> Result<OperationStatus, DeployError> {
    commit_deployment_with_progress(journal, port, id, cancelled, |_| {})
}

/// [`commit_deployment`] that reports each transition the engine reaches.
pub fn commit_deployment_with_progress<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    id: PlanId,
    cancelled: impl FnMut() -> bool,
    progress: impl FnMut(StepEvent),
) -> Result<OperationStatus, DeployError> {
    commit_deployment_with_progress_and_archive(journal, port, id, cancelled, progress, |_, _| {
        Ok(())
    })
}

/// [`commit_deployment_with_progress`] with one adapter hook that runs after
/// every file placement has been validated and immediately before the
/// deployment is finalized.
///
/// The hook receives the claimed operation id. A hook error leaves the
/// operation `Applying` (or blocked with the reported cause) so recovery can
/// roll back the placed files and the hook's own recorded effects.
pub fn commit_deployment_with_progress_and_archive<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    id: PlanId,
    mut cancelled: impl FnMut() -> bool,
    mut progress: impl FnMut(StepEvent),
    mut hook: impl FnMut(&mut J, OperationId) -> Result<(), DeployError>,
) -> Result<OperationStatus, DeployError> {
    if let Some(status) = journal.claimed(id)? {
        replay_terminal(&status, &mut progress);
        return Ok(status);
    }

    let plan = journal.plan(id)?.ok_or(DeployError::StalePlan)?;
    port.use_mode(plan.mode)?;
    let _root = port.try_root_gate()?;

    // Recheck under the exclusive lease; another client may have claimed it.
    if let Some(status) = journal.claimed(id)? {
        replay_terminal(&status, &mut progress);
        return Ok(status);
    }

    let state = journal.root_state(&plan.data)?;
    if state.pending.is_some() {
        return Err(DeployError::Busy);
    }
    if state.active.is_some() {
        return Err(DeployError::ActiveDeployment);
    }
    port.verify_root(&plan.installation, &plan.data)?;

    let _library = port.try_library_gate()?;
    validate_reviewed_plan(journal, port, &plan)?;

    let op = journal.claim(Claim::Deploy(plan.clone()))?;
    let mut steps = Vec::with_capacity(plan.intents.len());
    for (ordinal, intent) in plan.intents.iter().enumerate() {
        let ordinal = u32::try_from(ordinal).map_err(|_| DeployError::Io)?;
        let spec = StepSpec {
            target: intent.target.clone(),
            original: PreImage {
                observation: intent.original.clone(),
                backup: None,
            },
            pre: intent.original.clone(),
            output: intent.output()?,
        };
        match port.prepare_deploy(op, ordinal, &spec, intent) {
            Ok(step) if intent.check_stage_metadata(&step) => steps.push(step),
            Ok(_) => {
                let _ = journal.finish(op, Finalize::Cancelled);
                return Err(DeployError::UnsupportedTarget);
            }
            Err(error) => {
                let _ = journal.finish(op, Finalize::Cancelled);
                return Err(error);
            }
        }
    }

    if let Err(error) = journal.seal(op, steps.clone()) {
        let _ = journal.finish(op, Finalize::Cancelled);
        return Err(error);
    }

    // Cancellation is supported only before the public-write phase.
    if cancelled() {
        return finish(journal, op, Finalize::Cancelled);
    }

    validate_prepared(journal, port, op, &steps)?;
    progress(StepEvent::at(op, Phase::Preparing, 0, steps.len() as u64));
    journal.set_phase(op, Phase::Prepared, Phase::Applying)?;
    drop(_library);

    for (completed, step) in steps.iter().enumerate() {
        journal.record_step(
            op,
            step.ordinal,
            StepPhase::Ready,
            StepPhase::Attempting,
            None,
        )?;
        inspect_effect_ready(journal, port, op, step)?;
        let outcome = execute(port, step)?;
        settle_forward(journal, port, op, step, outcome)?;
        progress(StepEvent::at(
            op,
            Phase::Applying,
            completed as u64 + 1,
            steps.len() as u64,
        ));
    }

    // Recheck every visible target, consumed stage and retained pre-image
    // without pretending later external edits are excluded.
    for step in &steps {
        let evidence = crate::recovery::inspect_checked(journal, port, step)?;
        if let Err(error) = crate::recovery::check_post(port, step, &evidence) {
            journal.block(op, Some(error))?;
            return Err(error);
        }
    }

    if let Err(error) = hook(journal, op) {
        journal.block(op, Some(error))?;
        return Err(error);
    }

    let status = finish(journal, op, Finalize::DeployCommitted)?;
    progress(StepEvent::at(
        op,
        status.phase,
        steps.len() as u64,
        steps.len() as u64,
    ));
    Ok(status)
}

/// Restore the committed generation in reverse canonical order.
///
/// With no active generation this is a typed no-op and no operation is
/// allocated. A pending Restore reports its tracked status instead of starting
/// a second one.
pub fn restore<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    installation: &RootIdentity,
    data: &RootIdentity,
) -> Result<OperationStatus, DeployError> {
    restore_with_progress(journal, port, installation, data, |_| {})
}

/// [`restore`] that reports each transition the engine reaches.
pub fn restore_with_progress<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    installation: &RootIdentity,
    data: &RootIdentity,
    progress: impl FnMut(StepEvent),
) -> Result<OperationStatus, DeployError> {
    restore_with_progress_and_archive(journal, port, installation, data, progress, |_, _| Ok(()))
}

/// [`restore_with_progress`] with one adapter hook that runs after the restore
/// phase is durable and its settings have been captured, immediately before the
/// first reverse file placement.
///
/// The hook receives the claimed Restore operation id. A hook error blocks and
/// leaves the pending restore with its originals; no reverse placement runs.
pub fn restore_with_progress_and_archive<J: Journal, P: DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    installation: &RootIdentity,
    data: &RootIdentity,
    mut progress: impl FnMut(StepEvent),
    mut hook: impl FnMut(&mut J, OperationId) -> Result<(), DeployError>,
) -> Result<OperationStatus, DeployError> {
    let _root = port.try_root_gate()?;
    port.verify_root(installation, data)?;

    let state = journal.root_state(data)?;
    if let Some(op) = state.pending {
        journal.verify_pending_pair(op, installation, data)?;
        let status = journal.status(op)?.ok_or(DeployError::UnknownOperation)?;
        if status.kind == OperationKind::Restore {
            replay_terminal(&status, &mut progress);
            return Ok(status);
        }
        return Err(DeployError::Busy);
    }
    let generation = state.active.ok_or(DeployError::NoActiveDeployment)?;
    let record = journal.generation(generation)?;
    port.use_mode(record.mode)?;
    if let Some(settings) = &record.settings {
        port.verify_settings(&settings.roots)?;
    }

    let _library = port.try_library_gate()?;

    // Build every reverse step and validate originals and current managed
    // identities before claiming or touching a destination. Settings leaves are
    // tolerant: the observed live state is the step pre-image so an edited live
    // file is displaced and retained rather than refused. The executed order is
    // the oracle's settings restore order: `plugins.txt`, then INIs, then Data.
    let mut restore: Vec<(StepSpec, u32)> = Vec::with_capacity(record.steps.len());
    for row in record.steps.iter().rev() {
        let forward = &row.prepared;
        let managed = expected_post_state(forward);
        let settings = forward.spec.target.target.root.is_settings()
            || matches!(forward.spec.output, StepOutput::Settings(_));
        let bound = port
            .resolve_target(&forward.spec.target.target)
            .map_err(map_root_error)?;
        if !same_bound_target(&bound, &forward.spec.target) {
            return Err(DeployError::TargetUnavailable);
        }
        let observed = match port.observe_step(forward) {
            Observation::Absent => PreState::Absent,
            Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
            Observation::Unavailable(error) => return Err(map_root_error(error)),
        };
        let pre = if settings {
            observed
        } else {
            if !restore_pre_matches(forward, &observed) {
                return Err(DeployError::RecoveryConflict);
            }
            let PreState::Regular(managed_fingerprint) = &managed else {
                return Err(DeployError::RecoveryConflict);
            };
            PreState::Regular(managed_fingerprint.clone())
        };

        let original = forward.spec.original.clone();
        let output = match &original.observation {
            PreState::Absent => StepOutput::Absent,
            PreState::Regular(fingerprint) => {
                let at = original.backup.ok_or(DeployError::RecoveryConflict)?;
                port.validate_backup_for(&forward.spec.target, at, fingerprint)?;
                StepOutput::Original(at)
            }
        };
        restore.push((
            StepSpec {
                target: forward.spec.target.clone(),
                original,
                pre,
                output,
            },
            forward.ordinal,
        ));
    }
    restore.sort_by_key(|(spec, _)| restore_role_rank(spec.target.target.root));

    let op = journal.claim(Claim::Restore {
        installation: installation.clone(),
        data: data.clone(),
        generation,
        settings: record.settings.clone(),
    })?;

    let mut steps = Vec::with_capacity(restore.len());
    for (spec, ordinal) in restore {
        let forward_generated = record
            .steps
            .iter()
            .find(|row| row.prepared.ordinal == ordinal)
            .is_some_and(|row| matches!(row.prepared.spec.output, StepOutput::Settings(_)));
        if forward_generated {
            port.mark_generated(op, ordinal, StepDirection::Forward);
        }
        match port.prepare(op, ordinal, StepDirection::Forward, &spec, None) {
            Ok(step) => steps.push(step),
            Err(error) => {
                let _ = journal.finish(op, Finalize::Cancelled);
                return Err(error);
            }
        }
    }

    if let Err(error) = journal.seal(op, steps.clone()) {
        let _ = journal.finish(op, Finalize::Cancelled);
        return Err(error);
    }
    validate_prepared(journal, port, op, &steps)?;
    progress(StepEvent::at(op, Phase::Preparing, 0, steps.len() as u64));
    journal.set_phase(op, Phase::Prepared, Phase::Restoring)?;
    drop(_library);

    // Save back every touched live INI before the first live restore write. A
    // failed capture leaves the game bytes live and a blocked pending operation
    // that `recover` retries.
    if let Some(settings) = &record.settings {
        let prepared: Vec<_> = steps.iter().map(|step| step.clone()).collect();
        if let Err(error) =
            crate::recovery::capture_settings(journal, port, op, settings, &prepared)
        {
            journal.block(op, Some(DeployError::Io))?;
            return Err(error);
        }
    }

    if let Err(error) = hook(journal, op) {
        journal.block(op, Some(error))?;
        return Err(error);
    }

    for (completed, step) in steps.iter().enumerate() {
        journal.record_step(
            op,
            step.ordinal,
            StepPhase::Ready,
            StepPhase::Attempting,
            None,
        )?;
        let evidence = inspect_effect_ready(journal, port, op, step)?;
        if step.spec.pre == PreState::Absent
            && matches!(step.spec.output, StepOutput::Absent)
            && matches!(step.staged, None)
            && crate::recovery::matches_post(step, &evidence)
        {
            // The recorded original is absence and the live leaf is already
            // absent: the settings restore step is skipped after proving the
            // settled state.
            journal.record_step(
                op,
                step.ordinal,
                StepPhase::Attempting,
                StepPhase::Applied,
                Some(evidence),
            )?;
            progress(StepEvent::at(
                op,
                Phase::Restoring,
                completed as u64 + 1,
                steps.len() as u64,
            ));
            continue;
        }
        let outcome = execute(port, step)?;
        settle_forward(journal, port, op, step, outcome)?;
        progress(StepEvent::at(
            op,
            Phase::Restoring,
            completed as u64 + 1,
            steps.len() as u64,
        ));
    }

    for step in &steps {
        let evidence = crate::recovery::inspect_checked(journal, port, step)?;
        if let Err(error) = crate::recovery::check_post(port, step, &evidence) {
            journal.block(op, Some(error))?;
            return Err(error);
        }
    }

    let status = finish(journal, op, Finalize::RestoreCompleted)?;
    if status.phase == Phase::Completed {
        reclaim_finalized_links(port, &steps);
    }
    progress(StepEvent::at(
        op,
        status.phase,
        steps.len() as u64,
        steps.len() as u64,
    ));
    Ok(status)
}

/// Release operation-owned working links that finalized steps left on public
/// names.
///
/// A hardlink restore or rollback publishes from the operation's stage, so the
/// public name holds a second link until that stage is removed. The operation is
/// already final: a cleanup failure leaves the published bytes and the terminal
/// status intact and is recorded as a residual, never a rollback. Forward deploy
/// stages are never reclaimed; they are the frozen published working source.
pub(crate) fn reclaim_finalized_links<'a, P: CopyEffects>(
    port: &mut P,
    steps: impl IntoIterator<Item = &'a PreparedStep>,
) {
    for step in steps {
        if step.staged.is_some() {
            port.reclaim_working_link(step);
        }
    }
}

/// Inspect a step at the per-step apply boundary. An unreadable target is a
/// typed blocker: the checked exchange cannot prove its precondition from a
/// failed read, so no effect may run and no displacement may be attributed.
///
/// The full precondition is repeated here, not only readability: a stage or
/// backup changed after the operation-wide preflight must block this effect
/// before any later step mutates the install.
fn inspect_effect_ready<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    step: &PreparedStep,
) -> Result<Evidence, DeployError> {
    let evidence = crate::recovery::inspect_checked(journal, port, step)?;
    if let Some(error) = crate::recovery::target_error(&evidence) {
        journal.block(op, Some(error))?;
        return Err(error);
    }
    if let Err(error) = crate::recovery::check_pre(port, step, &evidence) {
        journal.block(op, Some(error))?;
        return Err(error);
    }
    Ok(evidence)
}

fn validate_prepared<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    steps: &[PreparedStep],
) -> Result<(), DeployError> {
    for step in steps {
        let evidence = crate::recovery::inspect_checked(journal, port, step)?;
        if let Err(error) = crate::recovery::check_pre(port, step, &evidence) {
            journal.block(op, Some(error))?;
            return Err(error);
        }
    }
    Ok(())
}

pub fn operation_status<J: Journal>(
    journal: &mut J,
    id: OperationId,
) -> Result<OperationStatus, DeployError> {
    journal.status(id)?.ok_or(DeployError::UnknownOperation)
}

/// Execute one prepared forward (or restore) step through the checked port.
///
/// An invalid step shape is an internal invariant failure, not a native
/// capability result, so it fails with a stable `Io` code.
pub(crate) fn execute<P: CopyEffects>(
    port: &mut P,
    step: &PreparedStep,
) -> Result<EffectOutcome, DeployError> {
    let outcome = match (&step.spec.pre, &step.spec.output, step.staged.as_ref()) {
        (
            PreState::Absent,
            StepOutput::Source(_) | StepOutput::Settings(_) | StepOutput::Original(_),
            Some((stage, _)),
        ) => port.publish_new_absent(&step.spec.target, *stage),
        (
            PreState::Regular(expected),
            StepOutput::Source(_) | StepOutput::Settings(_),
            Some((stage, _)),
        ) => {
            port.replace_existing_retain_displaced(&step.spec.target, expected, *stage, step.retain)
        }
        (PreState::Regular(expected), StepOutput::Original(_), Some((stage, _))) => {
            port.replace_existing_retain_displaced(&step.spec.target, expected, *stage, step.retain)
        }
        (PreState::Regular(expected), StepOutput::Absent, _) => {
            port.detach_existing_retain(&step.spec.target, expected, step.retain)
        }
        _ => return Err(DeployError::Io),
    };
    Ok(outcome)
}

/// Execute the recorded undo step: restore the step pre-image or detach a
/// managed creation.
pub(crate) fn execute_undo<P: CopyEffects>(
    port: &mut P,
    undo: &PreparedStep,
) -> Result<EffectOutcome, DeployError> {
    let outcome = match (&undo.spec.pre, &undo.spec.output, undo.staged.as_ref()) {
        (PreState::Regular(expected), StepOutput::Original(_), Some((stage, _))) => {
            port.replace_existing_retain_displaced(&undo.spec.target, expected, *stage, undo.retain)
        }
        (PreState::Regular(expected), StepOutput::Absent, _) => {
            port.detach_existing_retain(&undo.spec.target, expected, undo.retain)
        }
        _ => return Err(DeployError::Io),
    };
    Ok(outcome)
}

/// Fully settled evidence: expected target, consumed stage and the exact
/// retained pre-image (or explicit absence).
pub(crate) fn validate_settled(
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    if !crate::recovery::matches_post(step, evidence) {
        return Err(DeployError::RecoveryConflict);
    }
    Ok(())
}

/// The observation this prepared step promises after a successful effect.
pub(crate) fn expected_post(step: &PreparedStep) -> Observation {
    match &step.staged {
        Some((_, fingerprint)) => Observation::Regular(fingerprint.clone()),
        None => Observation::Absent,
    }
}

/// The pre/post state form of [`expected_post`], for comparisons with recorded
/// intents rather than live evidence.
pub(crate) fn expected_post_state(step: &PreparedStep) -> PreState {
    match &step.staged {
        Some((_, fingerprint)) => PreState::Regular(fingerprint.clone()),
        None => PreState::Absent,
    }
}

/// Whether a restore may start from the observed target.
///
/// Copy requires the exact sealed fingerprint. A hardlink publication keeps the
/// working inode as the public name, so an in-place edit by the game changes the
/// bytes but not the recorded inode; that edit is retained and the original
/// bytes are restored. A different inode is a foreign replacement and refuses.
fn restore_pre_matches(step: &PreparedStep, observed: &PreState) -> bool {
    match (expected_post_state(step), observed) {
        (PreState::Absent, PreState::Absent) => true,
        (PreState::Regular(managed), PreState::Regular(actual)) => {
            actual == &managed
                || (step.mode == DeploymentMode::LinuxHardlink
                    && actual.identity == managed.identity)
        }
        _ => false,
    }
}

pub(crate) fn settle_forward<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    step: &PreparedStep,
    outcome: EffectOutcome,
) -> Result<(), DeployError> {
    let evidence = effect_evidence(journal, port, op, step, outcome)?;
    match port.durability_barrier(step, &evidence) {
        BarrierOutcome::Durable(evidence) => {
            crate::recovery::check_displacements(journal, port, step, &evidence)?;
            if let Err(error) = validate_settled(step, &evidence) {
                journal.block(op, Some(error))?;
                return Err(error);
            }
            journal.record_step(
                op,
                step.ordinal,
                StepPhase::Attempting,
                StepPhase::Applied,
                Some(evidence),
            )
        }
        BarrierOutcome::Unavailable(error) => {
            let error = map_root_error(error);
            journal.block(op, Some(error))?;
            Err(error)
        }
        BarrierOutcome::Ambiguous(evidence) => {
            crate::recovery::check_displacements(journal, port, step, &evidence)?;
            journal.block(op, Some(DeployError::Io))?;
            Err(DeployError::Io)
        }
    }
}

pub(crate) fn effect_evidence<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    step: &PreparedStep,
    outcome: EffectOutcome,
) -> Result<Evidence, DeployError> {
    // A success/ambiguity/conflict receipt is not an inventory of private
    // slots. Observe those independently, including the reserved alternate.
    let inspected = crate::recovery::inspect_checked(journal, port, step);
    if let EffectOutcome::Observed(evidence)
    | EffectOutcome::Conflict(evidence)
    | EffectOutcome::Ambiguous(evidence) = &outcome
    {
        let canonical = crate::recovery::preserve_canonical_displacement(journal, step, evidence)?;
        let stage = crate::recovery::preserve_stage_displacement(journal, port, step, evidence)?;
        if canonical || stage {
            return Err(DeployError::RecoveryConflict);
        }
    }
    match outcome {
        EffectOutcome::Observed(evidence) => {
            inspected?;
            if let Err(error) = validate_settled(step, &evidence) {
                journal.block(op, Some(error))?;
                return Err(error);
            }
            Ok(evidence)
        }
        EffectOutcome::Displaced { evidence, at } => {
            if at != step.retain || validate_settled(step, &evidence).is_err() {
                journal.block_displacement(op, step, at, &evidence)?;
                inspected?;
                return Err(DeployError::RecoveryConflict);
            }
            inspected?;
            Ok(evidence)
        }
        EffectOutcome::Conflict(_) => {
            inspected?;
            journal.block(op, Some(DeployError::RecoveryConflict))?;
            Err(DeployError::RecoveryConflict)
        }
        EffectOutcome::Unavailable(error) => {
            inspected?;
            let error = map_root_error(error);
            journal.block(op, Some(error))?;
            Err(error)
        }
        EffectOutcome::Ambiguous(_) => {
            inspected?;
            journal.block(op, Some(DeployError::Io))?;
            Err(DeployError::Io)
        }
    }
}

/// One durable finalize, with ambiguous SQL acknowledgement reopened and
/// inspected rather than repeated.
pub(crate) fn finish<J: Journal>(
    journal: &mut J,
    op: OperationId,
    how: Finalize,
) -> Result<OperationStatus, DeployError> {
    match journal.finish(op, how) {
        Ok(status) => Ok(status),
        Err(DeployError::Io) => {
            journal.reopen()?;
            match journal.status(op)? {
                Some(status)
                    if match how {
                        Finalize::DeployCommitted => {
                            status.kind == OperationKind::Deploy && status.phase == Phase::Completed
                        }
                        Finalize::RestoreCompleted => {
                            status.kind == OperationKind::Restore
                                && status.phase == Phase::Completed
                        }
                        Finalize::RolledBack => status.phase == Phase::RolledBack,
                        Finalize::Cancelled => status.phase == Phase::Cancelled,
                    } =>
                {
                    Ok(status)
                }
                Some(status) if status.phase.is_terminal() => Err(DeployError::Io),
                Some(_) => {
                    journal.block(op, Some(DeployError::Io))?;
                    Err(DeployError::Io)
                }
                None => Err(DeployError::Io),
            }
        }
        Err(error) => Err(error),
    }
}
