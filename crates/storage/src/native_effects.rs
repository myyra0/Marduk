//! Native checked copy adapter for qualified volumes.
//!
//! The journal owns the durable operation; this adapter owns the live
//! installation binding, the operation gates and the native effect session. It
//! is composed by the workspace only when both roots carry recorded runtime
//! evidence ([`marduk_platform::effects::volume_qualified`]); an unqualified root
//! is a typed refusal before any private or public write. The availability list
//! and refusal rule are owned by `docs/research/m1-native-results.md` and
//! `docs/contracts/m1-recovery.md`.
//!
//! Every public effect re-proves the bound root pair and re-observes the target
//! and operation-owned slots; an error is classified from fresh evidence, never
//! treated as "no change" (`docs/contracts/m1-recovery.md`). A recorded locator
//! mismatch is refused; the adapter never silently re-binds another installation.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use marduk_core::deployment::{
    BoundTarget, DeployError, DeploymentInputs, DeploymentMode, OperationId, PreState,
    SettingsRead, SettingsRoots, SourceRef,
};
use marduk_core::ids::{ModId, ProfileId, ProfileRevision};
use marduk_core::recovery::{
    Artifact, BackupRef, BackupSlot, BarrierOutcome, CopyEffects, EffectOutcome, Evidence,
    InterruptedExchange, Observation, PreImage, PreparedStep, StageRef, StepDirection, StepOutput,
    StepSpec, matches_interrupted_exchange, matches_post, matches_pre,
};
use marduk_core::resolve::NativeTarget;
use marduk_core::root_identity::{
    FileMetadata, Fingerprint, GameLayout, NativeIdentity, RootError, RootIdentity,
    TargetObservation, UnsupportedReason,
};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_platform::effects;
use marduk_platform::{GateError, InstallationBinding, WriterGate, WriterGuard};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

/// A test seam for observing the order of private durability work relative to
/// public effects. Recording is off unless a test asks for it.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProofEvent {
    /// `sync_directory_chain` fsynced this directory.
    Synced(PathBuf),
    /// A public publish, replace or detach was about to run.
    PublicEffect,
}

/// Test seams for a native session, empty in production.
pub(crate) struct ProofHooks {
    pub(crate) events: Option<Vec<ProofEvent>>,
    pub(crate) after_prepare: Option<fn(StepDirection)>,
    /// The next live capture refuses like a failed flush.
    pub(crate) fail_capture: bool,
    /// Run just before a public effect.
    pub(crate) before_effect: Option<fn()>,
}

impl Default for ProofHooks {
    fn default() -> Self {
        Self {
            events: None,
            after_prepare: None,
            fail_capture: false,
            before_effect: None,
        }
    }
}

/// Borrowed view over the proof seams of one [`NativeEffects`].
pub struct Proof<'a> {
    effects: &'a mut NativeEffects,
}

impl Proof<'_> {
    /// Test seam for a failed capture write.
    pub fn fail_next_capture(&mut self) {
        self.effects.proof.fail_capture = true;
    }

    /// Test seam that runs immediately before a public effect.
    pub fn before_effect(&mut self, hook: fn()) {
        self.effects.proof.before_effect = Some(hook);
    }

    /// Start recording [`ProofEvent`]s. Only tests call this.
    pub fn record_events(&mut self) {
        self.effects.proof.events = Some(Vec::new());
    }

    /// The recorded events, when recording was enabled.
    pub fn events(&self) -> Option<&[ProofEvent]> {
        self.effects.proof.events.as_deref()
    }

    /// Witness the cut after artifacts are flushed but before the caller records them.
    pub fn after_prepare(&mut self, hook: fn(StepDirection)) {
        self.effects.proof.after_prepare = Some(hook);
    }

    /// Run the real directory chain against an alternate library spelling.
    /// The witness uses this to reproduce a data root reached by a symlink
    /// without making the production entry point accept a redirected root.
    pub fn sync_chain_with_library_spelling(
        &mut self,
        directory: &Path,
        library_spelling: &Path,
    ) -> Result<(), RootError> {
        self.effects.library = library_spelling.to_path_buf();
        self.effects.sync_directory_chain(directory)
    }
}

pub struct TransformedSource {
    pub original: RelativePath,
    pub original_sha256: [u8; 32],
    pub artifact: PathBuf,
}

/// Live native effect session for one deployment or recovery call.
pub struct NativeEffects {
    root_handle: File,
    locator: PathBuf,
    admission_layout: Option<GameLayout>,
    binding: Arc<InstallationBinding>,
    #[cfg(target_os = "linux")]
    preview_parents: Option<Vec<(RelativePath, RootIdentity)>>,
    #[cfg(target_os = "linux")]
    game_preview_parents: Option<Vec<(RelativePath, RootIdentity)>>,
    /// The recorded publication mode. Effects branch on it; a plan or operation
    /// for another mode is refused instead of substituted.
    mode: DeploymentMode,
    /// The pinned `effects` directory. Operation-directory chains are created
    /// beneath this handle so a pre-existing redirect cannot receive writes.
    effects: File,
    private: PathBuf,
    /// Pins the catalog leaf for `profile_revision`, which SQLite opens by
    /// pathname. The handle is re-proved after that open.
    catalog: marduk_platform::PrivateFile,
    /// The app-owned root as the pinned handle resolves it, not the spelling
    /// the caller supplied. Directory fsyncs stop here.
    resolved_root: PathBuf,
    library: PathBuf,
    transformed_sources: Option<BTreeMap<(ModId, String), TransformedSource>>,
    transforms_dir: Option<PathBuf>,
    root_gate: WriterGate,
    library_gate: WriterGate,
    /// The staged fingerprint for each inspected step. Effects need it to
    /// distinguish "stage untouched" from "stage displaced the target". The
    /// value is copied from the sealed step whenever recovery or apply inspects
    /// it, so a restart does not depend on the map that `prepare` built.
    staged: BTreeMap<(u64, u32, StepDirection), Fingerprint>,
    /// The approved library file a hardlink step publishes. It is not an
    /// operation-owned copy; the map lets restart-time evidence resolve the
    /// sealed source without re-reading the plan.
    sources: BTreeMap<(u64, u32, StepDirection), PathBuf>,
    /// Test seams, empty in production.
    proof: ProofHooks,
    /// The reviewed settings directories this session may write. `None` is an
    /// assets-only session and refuses every settings effect.
    settings_paths: Option<marduk_platform::steam::SettingsPaths>,
    settings: Option<marduk_platform::settings::SettingsBinding>,
    user_data: Option<InstallationBinding>,
    /// The root role of each prepared/inspected step, so operation-owned slots
    /// and backups resolve beside the right root after restart.
    roles: BTreeMap<(u64, u32, StepDirection), RootRole>,
    /// Steps whose output is generated bytes (a `Settings` payload), which
    /// publish as a copy with a displaced original even under a hardlink mode.
    bytes: BTreeSet<(u64, u32, bool)>,
}

/// One resolved public target a native effect names.
struct EffectTarget {
    directory: File,
    path: PathBuf,
    parent_identity: RootIdentity,
    leaf: String,
}

impl std::fmt::Debug for NativeEffects {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("NativeEffects(..)")
    }
}

fn resolve_installation_target<'a>(
    binding: &'a InstallationBinding,
    role: RootRole,
    path: &RelativePath,
) -> Result<marduk_platform::ResolvedTarget<'a>, RootError> {
    let (installation, data) = binding.identities();
    if (role == RootRole::GameRoot || (role == RootRole::Data && installation == data))
        && path
            .as_str()
            .split('/')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case(marduk_platform::DEPLOYMENT_MARKER))
    {
        return Err(RootError::UnsupportedTarget(
            UnsupportedReason::Configuration,
        ));
    }
    match role {
        RootRole::Data => marduk_platform::resolve_existing_parent(binding, path),
        RootRole::GameRoot => marduk_platform::resolve_game_parent(binding, path),
        _ => Err(RootError::UnsupportedTarget(
            UnsupportedReason::Configuration,
        )),
    }
}

/// Inspect the installation-side target without creating parents.
pub fn inspect_installation_target(
    binding: &InstallationBinding,
    target: &TargetFile,
) -> Result<NativeTarget, RootError> {
    binding.verify()?;
    let path = target.relative.as_str();
    let mut prefix = path;
    loop {
        let relative = RelativePath::parse(prefix).map_err(|_| RootError::OutsideBoundary)?;
        match resolve_installation_target(binding, target.root, &relative) {
            Ok(resolved) => {
                #[cfg(any(target_os = "linux", windows))]
                if marduk_platform::existing_file_leaf(&resolved)? && prefix != path {
                    return Err(RootError::UnsupportedTarget(UnsupportedReason::ObjectKind));
                }
                let tail = &path[prefix.rfind('/').map_or(0, |index| index + 1)..];
                return Ok(NativeTarget {
                    directory: resolved.parent_identity().clone(),
                    comparison_tail: RelativePath::parse(&tail.to_ascii_lowercase())
                        .map_err(|_| RootError::OutsideBoundary)?,
                });
            }
            Err(RootError::MissingParent)
                if matches!(target.root, RootRole::Data | RootRole::GameRoot)
                    && prefix.contains('/') =>
            {
                prefix = prefix
                    .rsplit_once('/')
                    .expect("contains parent separator")
                    .0;
            }
            Err(error) => return Err(error),
        }
    }
}

/// The operation-owned directory beneath an effects root. One spelling for the
/// live adapter and for readers that only have the app data root.
fn operation_dir(
    effects: &Path,
    operation: u64,
    ordinal: u32,
    direction: StepDirection,
) -> PathBuf {
    effects
        .join("ops")
        .join(operation.to_string())
        .join(ordinal.to_string())
        .join(match direction {
            StepDirection::Forward => "forward",
            StepDirection::Undo => "undo",
        })
}

/// The leaf name of one operation-owned slot. The live adapter and the
/// app-data reader share this spelling so the two cannot drift.
fn slot_name(slot: BackupSlot) -> &'static str {
    match slot {
        BackupSlot::Original => "original",
        BackupSlot::Step => "step",
        BackupSlot::AlternateDisplaced => "alternate",
        BackupSlot::StageDisplaced => "stage",
        BackupSlot::Displaced => "displaced",
    }
}

/// The operation-owned location of one retained slot for a data or game-root
/// step, read from the app data root alone.
///
/// It mirrors what a live adapter reports for the same slot: a `displaced` slot
/// falls back to `stage`, and an absent artifact is not a receipt. Settings
/// roles keep their slots beside the settings root, so callers must not pass
/// them here.
pub fn retained_slot_path(app_data: &Path, at: BackupRef) -> Option<PathBuf> {
    let directory = operation_dir(
        &app_data.join("effects"),
        at.operation().get(),
        at.ordinal(),
        at.direction(),
    );
    let slot = |slot: BackupSlot| {
        let path = directory.join(slot_name(slot));
        fs::symlink_metadata(&path).ok().map(|_| path)
    };
    match at.slot() {
        BackupSlot::Displaced => {
            slot(BackupSlot::Displaced).or_else(|| slot(BackupSlot::StageDisplaced))
        }
        other => slot(other),
    }
}

impl NativeEffects {
    /// Bind the selected installation and prepare the app-owned effect area.
    ///
    /// Both roots are checked against the availability record
    /// (`marduk_core::qualification`). A refused volume returns
    /// `UnsupportedTarget` before the binding is opened or any directory is
    /// created. This entry point keeps the M1 copy mode; the workspace selects
    /// the recorded mode with [`Self::open_with_mode`].
    pub fn open(app_data: &Path, locator: &Path, layout: GameLayout) -> Result<Self, DeployError> {
        Self::open_with_mode(app_data, locator, layout, DeploymentMode::Copy)
    }

    /// Bind the selected installation for the recorded publication mode.
    ///
    /// A hardlink session is only meaningful where the platform implements the
    /// link primitive; another platform refuses the mode before the binding is
    /// opened, and no copy publication is substituted.
    pub fn open_with_mode(
        app_data: &Path,
        locator: &Path,
        layout: GameLayout,
        mode: DeploymentMode,
    ) -> Result<Self, DeployError> {
        Self::open_with_mode_and_settings(app_data, locator, layout, mode, None)
    }

    /// Bind a session that may also write the verified settings roles.
    pub fn open_with_mode_and_settings(
        app_data: &Path,
        locator: &Path,
        layout: GameLayout,
        mode: DeploymentMode,
        settings_paths: Option<marduk_platform::steam::SettingsPaths>,
    ) -> Result<Self, DeployError> {
        Self::check_availability(app_data, locator, mode)?;
        let binding = marduk_platform::bind_installation(locator, &layout).map_err(map_root)?;
        Self::bind(
            app_data,
            locator,
            Some(layout),
            Arc::new(binding),
            mode,
            settings_paths,
        )
    }

    /// Prepare effects for an already reopened installation without rediscovering it.
    pub fn from_binding(
        app_data: &Path,
        locator: &Path,
        binding: Arc<InstallationBinding>,
        mode: DeploymentMode,
        settings_paths: Option<marduk_platform::steam::SettingsPaths>,
    ) -> Result<Self, DeployError> {
        Self::check_availability(app_data, locator, mode)?;
        binding.verify().map_err(map_root)?;
        Self::bind(app_data, locator, None, binding, mode, settings_paths)
    }

    fn check_availability(
        app_data: &Path,
        locator: &Path,
        mode: DeploymentMode,
    ) -> Result<(), DeployError> {
        if mode == DeploymentMode::LinuxHardlink && cfg!(not(target_os = "linux")) {
            return Err(DeployError::UnsupportedTarget);
        }
        if !effects::volume_qualified(app_data) || !effects::volume_qualified(locator) {
            return Err(DeployError::UnsupportedTarget);
        }
        Ok(())
    }

    fn bind(
        app_data: &Path,
        locator: &Path,
        admission_layout: Option<GameLayout>,
        binding: Arc<InstallationBinding>,
        mode: DeploymentMode,
        settings_paths: Option<marduk_platform::steam::SettingsPaths>,
    ) -> Result<Self, DeployError> {
        let root_handle =
            marduk_platform::open_private_directory(app_data).map_err(|_| DeployError::Io)?;
        let effects_directory =
            marduk_platform::open_private_child_directory(&root_handle, "effects")
                .map_err(|_| DeployError::Io)?;
        let private = marduk_platform::private_child_path(&root_handle, "effects")
            .map_err(|_| DeployError::Io)?;
        let catalog =
            marduk_platform::open_or_create_private_file(&root_handle, crate::schema::CATALOG_FILE)
                .map_err(|_| DeployError::Io)?;
        let resolved_root = private
            .parent()
            .map(Path::to_path_buf)
            .ok_or(DeployError::Io)?;
        let root_gate =
            WriterGate::open_at(&root_handle, crate::schema::ROOT_LOCK_FILE).map_err(gate_error)?;
        let library_gate =
            WriterGate::open_at(&root_handle, crate::schema::LOCK_FILE).map_err(gate_error)?;
        Ok(Self {
            root_handle,
            locator: locator.to_path_buf(),
            admission_layout,
            binding,
            #[cfg(target_os = "linux")]
            preview_parents: None,
            #[cfg(target_os = "linux")]
            game_preview_parents: None,
            mode,
            effects: effects_directory,
            private,
            catalog,
            resolved_root,
            library: app_data.to_path_buf(),
            transformed_sources: None,
            transforms_dir: None,
            root_gate,
            library_gate,
            staged: BTreeMap::new(),
            sources: BTreeMap::new(),
            proof: ProofHooks::default(),
            settings_paths,
            settings: None,
            user_data: None,
            roles: BTreeMap::new(),
            bytes: BTreeSet::new(),
        })
    }

    #[cfg(target_os = "linux")]
    pub fn record_preview_parents(&mut self) {
        self.preview_parents = Some(Vec::new());
        self.game_preview_parents = Some(Vec::new());
    }

    #[cfg(target_os = "linux")]
    pub fn take_game_preview_parents(&mut self) -> Vec<(RelativePath, RootIdentity)> {
        self.game_preview_parents.take().unwrap_or_default()
    }

    pub fn set_transforms_dir(&mut self, dir: PathBuf) {
        self.transforms_dir = Some(dir);
    }

    pub fn set_transformed_sources(
        &mut self,
        sources: BTreeMap<(ModId, String), TransformedSource>,
    ) {
        self.transformed_sources = Some(sources);
    }

    pub fn has_transformed_source(&self, mod_id: ModId, path: &RelativePath) -> bool {
        self.transformed_sources.as_ref().is_some_and(|sources| {
            sources.contains_key(&(mod_id, path.as_str().to_ascii_lowercase()))
        })
    }

    pub fn seal_transform_inputs(
        &self,
        inventory: Option<[u8; 32]>,
    ) -> Result<Option<[u8; 32]>, DeployError> {
        let Some(sources) = self
            .transformed_sources
            .as_ref()
            .filter(|sources| !sources.is_empty())
        else {
            return Ok(inventory);
        };
        let mut seal = Sha256::new();
        seal.update(b"marduk-transform-inputs-v1");
        seal.update(inventory.ok_or(DeployError::StalePlan)?);
        for ((mod_id, _), source) in sources {
            let path = self.library_source_path(*mod_id, &source.original)?;
            let live = self.source_fingerprint(&path)?;
            if live.sha256 != source.original_sha256 {
                return Err(DeployError::StalePlan);
            }
            seal.update(mod_id.get().to_le_bytes());
            seal.update((source.original.as_str().len() as u64).to_le_bytes());
            seal.update(source.original.as_str().as_bytes());
            seal.update(crate::operation_journal::encode_root(
                &RootIdentity::from_adapter_evidence(live.identity),
            ));
            seal.update(live.len.to_le_bytes());
            seal.update(live.sha256);
        }
        Ok(Some(seal.finalize().into()))
    }

    pub fn set_user_data(&mut self, binding: InstallationBinding) {
        self.user_data = Some(binding);
    }

    pub fn inspect_target(&self, target: &TargetFile) -> Result<NativeTarget, RootError> {
        if target.root == RootRole::UserData {
            let binding = self
                .user_data
                .as_ref()
                .ok_or(RootError::TargetUnavailable)?;
            return inspect_installation_target(
                binding,
                &TargetFile {
                    root: RootRole::Data,
                    relative: target.relative.clone(),
                },
            );
        }
        inspect_installation_target(&self.binding, target)
    }

    /// Borrow the proof seams. Only tests call this.
    #[doc(hidden)]
    pub fn proof(&mut self) -> Proof<'_> {
        Proof { effects: self }
    }

    fn trace(&mut self, event: ProofEvent) {
        if let Some(events) = &mut self.proof.events {
            events.push(event);
        }
    }

    fn op_dir(&self, operation: u64, ordinal: u32, direction: StepDirection) -> PathBuf {
        operation_dir(&self.private, operation, ordinal, direction)
    }

    /// Create the operation directory through the pinned `effects` handle and
    /// re-prove the pathname still names that directory before any artifact is
    /// created or opened beneath it. A pre-existing link at `ops` or any
    /// operation component is refused here instead of being followed.
    fn bind_operation_directory(
        &self,
        operation: u64,
        ordinal: u32,
        direction: StepDirection,
    ) -> Result<(PathBuf, File), DeployError> {
        let operation_text = operation.to_string();
        let ordinal_text = ordinal.to_string();
        let direction_text = match direction {
            StepDirection::Forward => "forward",
            StepDirection::Undo => "undo",
        };
        marduk_platform::verify_private_directory(&self.private, &self.effects)
            .map_err(map_root)?;
        let handle = marduk_platform::open_private_child_chain(
            &self.effects,
            &["ops", &operation_text, &ordinal_text, direction_text],
        )
        .map_err(map_root)?;
        let path = self.op_dir(operation, ordinal, direction);
        marduk_platform::verify_private_directory(&path, &handle).map_err(map_root)?;
        Ok((path, handle))
    }

    fn role_of(&self, op: u64, ordinal: u32, direction: StepDirection) -> RootRole {
        self.roles
            .get(&(op, ordinal, direction))
            .copied()
            .unwrap_or(RootRole::Data)
    }

    fn remember_role(&mut self, step: &PreparedStep) {
        self.roles.insert(
            (step.op.get(), step.ordinal, step.direction),
            step.spec.target.target.root,
        );
        if matches!(step.spec.output, StepOutput::Settings(_))
            || (self.hardlink() && step.mode == DeploymentMode::Copy)
        {
            self.bytes.insert((
                step.op.get(),
                step.ordinal,
                step.direction == StepDirection::Undo,
            ));
        }
    }

    fn is_bytes(&self, op: u64, ordinal: u32, direction: StepDirection) -> bool {
        self.bytes
            .contains(&(op, ordinal, direction == StepDirection::Undo))
    }

    fn settings_root(&self, role: RootRole) -> Option<PathBuf> {
        if role == RootRole::UserData {
            return self.user_data.as_ref().map(InstallationBinding::data_path);
        }
        let paths = self.settings_paths.as_ref()?;
        match role {
            RootRole::PluginSettings => Some(paths.plugins.clone()),
            RootRole::GameIni => Some(paths.ini.clone()),
            RootRole::Data | RootRole::GameRoot | RootRole::UserData => None,
        }
    }

    /// Operation-owned slot beside the settings root. It lives in the root's
    /// parent so a publication is a same-volume namespace move, never a
    /// cross-volume copy and never an entry inside the game's settings folder.
    fn settings_op_dir(
        &self,
        role: RootRole,
        op: u64,
        ordinal: u32,
        direction: StepDirection,
    ) -> Option<PathBuf> {
        let root = self.settings_root(role)?;
        let parent = root.parent()?;
        Some(
            parent
                .join(format!(".marduk-settings-{}-{}", role.as_str(), op))
                .join(ordinal.to_string())
                .join(match direction {
                    StepDirection::Forward => "forward",
                    StepDirection::Undo => "undo",
                }),
        )
    }

    fn settings_stage_path(
        &self,
        role: RootRole,
        op: u64,
        ordinal: u32,
        direction: StepDirection,
    ) -> Option<PathBuf> {
        Some(
            self.settings_op_dir(role, op, ordinal, direction)?
                .join("stage"),
        )
    }

    /// Create the operation-owned settings slot directory beside the recorded
    /// root. Each component is a real directory; an existing link is refused.
    fn ensure_settings_operation_dir(
        &self,
        role: RootRole,
        op: u64,
        ordinal: u32,
        direction: StepDirection,
    ) -> Result<(PathBuf, File), DeployError> {
        if role.is_settings() {
            self.settings
                .as_ref()
                .ok_or(DeployError::UnsupportedTarget)?
                .verify()
                .map_err(map_root)?;
        } else {
            self.user_data
                .as_ref()
                .ok_or(DeployError::UnsupportedTarget)?
                .verify()
                .map_err(map_root)?;
        }
        let directory = self
            .settings_op_dir(role, op, ordinal, direction)
            .ok_or(DeployError::TargetUnavailable)?;
        let op_base = directory
            .parent()
            .and_then(Path::parent)
            .ok_or(DeployError::TargetUnavailable)?;
        for component in [
            op_base.to_path_buf(),
            op_base.join(ordinal.to_string()),
            directory.clone(),
        ] {
            match fs::symlink_metadata(&component) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                Ok(_) => return Err(DeployError::RecoveryConflict),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::create_dir(&component).map_err(|_| DeployError::Io)?;
                }
                Err(_) => return Err(DeployError::Io),
            }
        }
        let handle = effects::open_directory(&directory).map_err(map_root)?;
        Ok((directory, handle))
    }

    fn sync_settings_chain(&self, directory: &Path) -> Result<(), DeployError> {
        let mut current = Some(directory);
        let mut levels = 0;
        while let Some(path) = current {
            if effects::directory_identity(path).is_ok() {
                effects::sync_directory(path).map_err(map_root)?;
            }
            levels += 1;
            if levels >= 4 {
                break;
            }
            current = path.parent();
        }
        Ok(())
    }

    fn write_settings_stage(
        &self,
        path: &Path,
        bytes: &[u8],
        digest: &marduk_core::deployment::SettingsDigest,
        read_only: bool,
    ) -> Result<Fingerprint, DeployError> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    DeployError::RecoveryConflict
                } else {
                    DeployError::Io
                }
            })?;
        let written = (|| {
            file.write_all(bytes)?;
            if read_only {
                let mut permissions = file.metadata()?.permissions();
                permissions.set_readonly(true);
                file.set_permissions(permissions)?;
            }
            file.sync_all()
        })();
        if written.is_err() {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(DeployError::Io);
        }
        // Windows fingerprints with `FILE_SHARE_READ`; the open write handle
        // would deny that second open as a sharing violation.
        drop(file);
        match artifact(path) {
            Artifact::Regular(fingerprint)
                if fingerprint.len == digest.len && fingerprint.sha256 == digest.sha256 =>
            {
                Ok(fingerprint)
            }
            Artifact::Regular(_) | Artifact::Unsupported(_) => Err(DeployError::RecoveryConflict),
            Artifact::Absent | Artifact::Unavailable => Err(DeployError::Io),
        }
    }

    fn stage_path(&self, at: StageRef) -> PathBuf {
        let key = (at.operation().get(), at.ordinal(), at.direction());
        if let Some(source) = self.sources.get(&key) {
            return source.clone();
        }
        let role = self.role_of(key.0, key.1, key.2);
        if role.is_settings() || self.is_bytes(key.0, key.1, key.2) {
            if let Some(path) = self.settings_stage_path(role, key.0, key.1, key.2) {
                return path;
            }
        }
        self.op_dir(at.operation().get(), at.ordinal(), at.direction())
            .join("stage")
    }

    /// Resolve and remember the approved library file for a linked Source step.
    /// A non-Source step keeps its operation-owned stage. The cache is rebuilt
    /// on every inspection, so a restarted adapter resolves the same object.
    fn remember_source(&mut self, step: &PreparedStep) {
        let key = (step.op.get(), step.ordinal, step.direction);
        match (&step.spec.output, self.hardlink()) {
            (StepOutput::Source(source), true) => {
                match self.source_path(source.mod_id, &source.path) {
                    Ok(path) => {
                        self.sources.insert(key, path);
                    }
                    Err(_) => {
                        self.sources.remove(&key);
                    }
                }
            }
            _ => {
                self.sources.remove(&key);
            }
        }
    }

    fn quarantine_unrecorded_slots(
        &self,
        path: &Path,
        directory: &File,
        op: OperationId,
        ordinal: u32,
        direction: StepDirection,
    ) -> Result<(), DeployError> {
        let mut checked = false;
        for slot in ["original", "step", "stage", "displaced", "alternate"] {
            match fs::symlink_metadata(path.join(slot)) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(DeployError::RecoveryConflict),
            }
            if !checked {
                if crate::operation_journal::has_prepared_artifacts(
                    &self.catalog_connection()?,
                    op,
                    ordinal,
                    direction,
                )? {
                    return Err(DeployError::RecoveryConflict);
                }
                checked = true;
            }
            for suffix in 0_u64.. {
                let quarantine = format!("{slot}.quarantine-{suffix}");
                match effects::move_noreplace_in(directory, path, slot, &quarantine) {
                    Ok(()) => break,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(_) => return Err(DeployError::RecoveryConflict),
                }
            }
        }
        if checked {
            effects::sync_bound_directory(directory, path).map_err(map_root)?;
        }
        Ok(())
    }

    fn backup_path(&self, at: BackupRef) -> PathBuf {
        let role = self.role_of(at.operation().get(), at.ordinal(), at.direction());
        let directory = if role.is_settings()
            || self.is_bytes(at.operation().get(), at.ordinal(), at.direction())
        {
            self.settings_op_dir(role, at.operation().get(), at.ordinal(), at.direction())
                .unwrap_or_else(|| self.op_dir(at.operation().get(), at.ordinal(), at.direction()))
        } else {
            self.op_dir(at.operation().get(), at.ordinal(), at.direction())
        };
        directory.join(slot_name(at.slot()))
    }

    fn source_path(&self, mod_id: ModId, relative: &RelativePath) -> Result<PathBuf, DeployError> {
        if let Some(sources) = &self.transformed_sources
            && let Some(source) = sources.get(&(mod_id, relative.as_str().to_ascii_lowercase()))
        {
            return Ok(source.artifact.clone());
        }
        match self.library_source_path(mod_id, relative) {
            Err(DeployError::StalePlan) if self.transformed_sources.is_none() => self
                .transforms_dir
                .as_ref()
                .and_then(|transforms| {
                    let base = transforms.join(mod_id.get().to_string());
                    effects::resolve_existing_spelling(&base, relative.as_str()).ok()
                })
                .ok_or(DeployError::StalePlan),
            result => result,
        }
    }

    fn library_source_path(
        &self,
        mod_id: ModId,
        relative: &RelativePath,
    ) -> Result<PathBuf, DeployError> {
        let mod_segment = mod_id.get().to_string();
        let base = self.library.join("mods").join(&mod_segment);
        match effects::resolve_existing_spelling(&base, relative.as_str()) {
            Ok(path) => Ok(path),
            Err(RootError::AmbiguousName) => Err(DeployError::InvalidPath),
            Err(_) => Err(DeployError::StalePlan),
        }
    }

    fn source_fingerprint(&self, path: &Path) -> Result<Fingerprint, DeployError> {
        if self.hardlink() {
            effects::fingerprint_linked_path(path)
        } else {
            effects::fingerprint_path(path)
        }
        .map_err(|error| match error {
            RootError::TargetUnavailable => DeployError::StalePlan,
            RootError::UnsupportedTarget(_) => DeployError::UnsupportedTarget,
            RootError::Io => DeployError::Io,
            _ => DeployError::InvalidPath,
        })
    }

    fn resolved(
        &self,
        target: &BoundTarget,
    ) -> Result<marduk_platform::ResolvedTarget<'_>, RootError> {
        self.binding.verify()?;
        let resolved = self.resolve_physical_target(&target.target)?;
        if resolved.parent_identity() != &target.parent {
            return Err(RootError::OutsideBoundary);
        }
        if resolved.leaf() != target.leaf {
            // A detached leaf has no entry to spell, so the platform reports
            // the planned spelling instead of the sealed native one. That
            // absent name is the recorded object, so it is inside the
            // boundary. An object that still exists under another casing is a
            // substituted target and stays refused.
            match marduk_platform::observe_target(&resolved) {
                Ok(TargetObservation::Absent) => {}
                Ok(_) => return Err(RootError::OutsideBoundary),
                Err(error) => return Err(error),
            }
        }
        Ok(resolved)
    }

    fn resolve_physical_target(
        &self,
        target: &TargetFile,
    ) -> Result<marduk_platform::ResolvedTarget<'_>, RootError> {
        // The Windows read-only resolver is used by launch review, not a native
        // game-root publisher. Existing Copy fixtures remain Data/settings only.
        if cfg!(not(target_os = "linux")) && target.root == RootRole::GameRoot {
            return Err(RootError::UnsupportedTarget(
                UnsupportedReason::Configuration,
            ));
        }
        if target.root == RootRole::UserData {
            let user = self
                .user_data
                .as_ref()
                .ok_or(RootError::TargetUnavailable)?;
            user.verify()?;
            return marduk_platform::resolve_existing_parent(user, &target.relative);
        }
        resolve_installation_target(&self.binding, target.root, &target.relative).map_err(|error| {
            match (target.root, error) {
                (RootRole::GameRoot, RootError::MissingParent) => {
                    RootError::UnsupportedTarget(UnsupportedReason::Configuration)
                }
                (_, other) => other,
            }
        })
    }

    /// The target pathname a public effect or resume must name.
    ///
    /// The resolved path spells the leaf from the live entry, or the planned
    /// spelling when the leaf is absent. The bound target holds the native
    /// spelling the object was detached under, so naming the recorded spelling
    /// moves the same object instead of creating a second casing beside it.
    fn effect_path(
        resolved: &marduk_platform::ResolvedTarget<'_>,
        target: &BoundTarget,
    ) -> PathBuf {
        resolved.public_path().with_file_name(&target.leaf)
    }

    /// Open the pinned catalog read-only and re-prove the leaf after SQLite
    /// follows the pathname.
    fn open_catalog(&self, flags: OpenFlags) -> Result<Connection, DeployError> {
        let path = self
            .catalog
            .path(&self.root_handle)
            .map_err(|_| DeployError::Io)?;
        let connection =
            Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)
                .map_err(|_| DeployError::Io)?;
        self.catalog
            .verify(&self.root_handle)
            .map_err(|_| DeployError::Io)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|_| DeployError::Io)?;
        Ok(connection)
    }

    fn catalog_connection(&self) -> Result<Connection, DeployError> {
        self.open_catalog(OpenFlags::SQLITE_OPEN_READ_ONLY)
    }

    /// Hold the identity-proven parent handle across the public effect.
    ///
    /// Linux consumes the descriptor directly (`renameat2` is descriptor-
    /// relative). The Win32 primitives move by pathname and do not use the
    /// handle, so the parent identity is re-proved from the pathname
    /// immediately before the call while the original handle stays open and
    /// keeps denying delete sharing. Reopening the parent here would release
    /// that pin and admit replacement. The re-proof-to-syscall window is the
    /// accepted final-window substitution.
    fn effect_directory(
        target_directory: File,
        target_path: &Path,
        target_parent_identity: &RootIdentity,
    ) -> Result<File, RootError> {
        #[cfg(windows)]
        {
            let parent = target_path.parent().ok_or(RootError::TargetUnavailable)?;
            if &effects::directory_identity(parent)? != target_parent_identity {
                return Err(RootError::OutsideBoundary);
            }
        }
        #[cfg(not(windows))]
        let _ = (target_path, target_parent_identity);
        Ok(target_directory)
    }

    fn hardlink(&self) -> bool {
        self.mode == DeploymentMode::LinuxHardlink
    }

    /// Observe a public target on the generic checked route: exactly one link.
    ///
    /// A hardlink session must not accept an arbitrary pre-existing two-link
    /// file as an ordinary original, so link-aware observation is reserved for
    /// sealed step evidence where the recorded stage alias is proved first
    /// ([`Self::observe_step_into`], [`Self::evidence_for`]).
    fn observe_resolved(&self, target: &BoundTarget) -> Observation {
        self.observe_with_alias(target, false)
    }

    /// Observe a target that a sealed step names, allowing its recorded second
    /// link. Only call this where the caller proves the stage alias.
    fn observe_linked_resolved(&self, target: &BoundTarget) -> Observation {
        self.observe_with_alias(target, true)
    }

    fn observe_with_alias(&self, target: &BoundTarget, linked: bool) -> Observation {
        match self.resolved(target) {
            Ok(resolved) => {
                let observed = if linked {
                    observe_linked(&resolved)
                } else {
                    marduk_platform::observe_target(&resolved)
                };
                match observed {
                    Ok(TargetObservation::Absent) => Observation::Absent,
                    Ok(TargetObservation::Regular { fingerprint }) => {
                        Observation::Regular(canonical_fingerprint(self.mode, fingerprint))
                    }
                    Ok(TargetObservation::Unsupported { reason }) => {
                        Observation::Unavailable(RootError::UnsupportedTarget(reason))
                    }
                    Err(error) => Observation::Unavailable(error),
                }
            }
            Err(error) => Observation::Unavailable(error),
        }
    }

    fn observe_bound(&self, target: &BoundTarget) -> Observation {
        if target.target.root.is_settings() {
            return self.observe_settings(target);
        }
        if self.hardlink() && target.target.root == RootRole::UserData {
            return self.observe_linked_resolved(target);
        }
        self.observe_resolved(target)
    }

    fn observe_settings(&self, target: &BoundTarget) -> Observation {
        let Some(binding) = self.settings.as_ref() else {
            return Observation::Unavailable(RootError::UnsupportedTarget(
                UnsupportedReason::Configuration,
            ));
        };
        let resolved = match binding.resolve_leaf(target.target.root, &target.target.relative) {
            Ok(resolved) => resolved,
            Err(error) => return Observation::Unavailable(error),
        };
        match fs::symlink_metadata(&resolved.path) {
            Ok(metadata) if metadata.file_type().is_symlink() => Observation::Unavailable(
                RootError::UnsupportedTarget(UnsupportedReason::ObjectKind),
            ),
            Ok(_) => match effects::fingerprint_path(&resolved.path) {
                Ok(fingerprint) => Observation::Regular(fingerprint),
                Err(RootError::UnsupportedTarget(reason)) => {
                    Observation::Unavailable(RootError::UnsupportedTarget(reason))
                }
                Err(_) => Observation::Unavailable(RootError::Io),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Observation::Absent,
            Err(_) => Observation::Unavailable(RootError::Io),
        }
    }

    /// The directory, pathname, parent identity and spelling a public effect
    /// names. Settings leaves resolve inside their verified root; Data leaves
    /// use the installation binding exactly as before.
    fn effect_target(&self, target: &BoundTarget) -> Result<EffectTarget, RootError> {
        if target.target.root.is_settings() {
            let binding = self.settings.as_ref().ok_or(RootError::UnsupportedTarget(
                UnsupportedReason::Configuration,
            ))?;
            let resolved = binding.resolve_leaf(target.target.root, &target.target.relative)?;
            let root = self
                .settings_root(target.target.root)
                .ok_or(RootError::TargetUnavailable)?;
            return Ok(EffectTarget {
                directory: effects::open_directory(&root)?,
                path: resolved.path,
                parent_identity: resolved.parent,
                leaf: resolved.leaf,
            });
        }
        let resolved = self.resolved(target)?;
        Ok(EffectTarget {
            directory: resolved.parent_dir()?,
            path: Self::effect_path(&resolved, target),
            parent_identity: resolved.parent_identity().clone(),
            leaf: target.leaf.clone(),
        })
    }

    /// Observe a target that the caller expects to hold `expected`. The
    /// observation reports the object; the caller's fingerprint comparison
    /// decides whether it is the recorded one. A hardlink session may observe a
    /// recorded publication through its working link.
    fn observe_expected(&self, target: &BoundTarget, expected: &Fingerprint) -> Observation {
        let _ = expected;
        if target.target.root.is_settings() {
            return self.observe_bound(target);
        }
        if self.hardlink() {
            self.observe_linked_resolved(target)
        } else {
            self.observe_resolved(target)
        }
    }

    /// Observe the target a sealed step currently promises: the recorded
    /// pre-image before the effect and the sealed staged inode after it. Only
    /// the staged inode may carry the step's own stage as its second link; the
    /// pre-image is authorized by its recorded identity.
    fn observe_step_into(&mut self, step: &PreparedStep) -> Observation {
        self.remember_role(step);
        if step.spec.target.target.root.is_settings()
            || self.is_bytes(step.op.get(), step.ordinal, step.direction)
        {
            return self.observe_bound(&step.spec.target);
        }
        self.remember_source(step);
        let staged = step.staged.as_ref().map(|(_, fingerprint)| fingerprint);
        let pre = match &step.spec.pre {
            PreState::Regular(fingerprint) => Some(fingerprint),
            PreState::Absent => None,
        };
        if !self.hardlink() {
            return match pre {
                Some(fingerprint) => self.observe_expected(&step.spec.target, fingerprint),
                None => self.observe_bound(&step.spec.target),
            };
        }
        let observed = self.observe_linked_resolved(&step.spec.target);
        if let (Observation::Regular(actual), Some(fingerprint)) = (&observed, staged) {
            if actual.identity == fingerprint.identity {
                let stage_path =
                    self.stage_path(StageRef::from_record(step.op, step.ordinal, step.direction));
                if !linked_alias(&stage_path, &fingerprint.identity) {
                    return Observation::Unavailable(RootError::UnsupportedTarget(
                        UnsupportedReason::Metadata,
                    ));
                }
            }
        }
        observed
    }

    /// Observe the target and both operation-owned slots. An exchange leaves
    /// the actually displaced object in the stage slot, so the slot's contents
    /// distinguish "stage untouched" from "displaced target retained". A
    /// hardlink session keeps the stage as the second link of the published
    /// inode, so its stage slot stays present and is never read as a displaced
    /// copy.
    fn evidence_for(
        &self,
        target: &BoundTarget,
        op: OperationId,
        ordinal: u32,
        direction: StepDirection,
        exchange: bool,
        staged: Option<&Fingerprint>,
        expected: Option<&Fingerprint>,
    ) -> Evidence {
        let role = target.target.root;
        let bytes = self.is_bytes(op.get(), ordinal, direction);
        let linked = self.hardlink() && !role.is_settings() && !bytes;
        let directory = if role.is_settings() || bytes {
            self.settings_op_dir(role, op.get(), ordinal, direction)
                .unwrap_or_else(|| self.op_dir(op.get(), ordinal, direction))
        } else {
            self.op_dir(op.get(), ordinal, direction)
        };
        let stage_path = self.stage_path(StageRef::from_record(op, ordinal, direction));
        let stage_observation = if linked {
            linked_artifact(&stage_path)
        } else {
            artifact(&stage_path)
        };
        let displaced = if linked {
            linked_artifact(&directory.join("displaced"))
        } else {
            artifact(&directory.join("displaced"))
        };
        let (stage, retained) = if linked {
            (stage_observation, displaced)
        } else if exchange {
            exchange_slots(stage_observation, displaced, staged, expected)
        } else {
            (stage_observation, displaced)
        };
        let target = if linked {
            let observed = self.observe_linked_resolved(target);
            // A published inode is credited only while the stage still names
            // the same inode with exactly two links. A pre-effect observation
            // of the unmanaged original is a different identity and is
            // authorized by the recorded pre-image instead.
            if let (Observation::Regular(actual), Some(fingerprint)) = (&observed, staged) {
                if actual.identity == fingerprint.identity
                    && !linked_alias(&stage_path, &fingerprint.identity)
                {
                    return Evidence {
                        target: Observation::Unavailable(RootError::UnsupportedTarget(
                            UnsupportedReason::Metadata,
                        )),
                        stage,
                        retained,
                    };
                }
            }
            observed
        } else {
            self.observe_bound(target)
        };
        Evidence {
            target,
            stage,
            retained,
        }
    }

    fn evidence_for_step(&self, step: &PreparedStep) -> Evidence {
        let exchange = matches!(step.spec.pre, PreState::Regular(_)) && step.staged.is_some();
        let expected = match &step.spec.pre {
            PreState::Regular(fingerprint) => Some(fingerprint),
            PreState::Absent => None,
        };
        self.evidence_for(
            &step.spec.target,
            step.op,
            step.ordinal,
            step.direction,
            exchange,
            step.staged.as_ref().map(|(_, fingerprint)| fingerprint),
            expected,
        )
    }

    fn validate_backup_inner(
        &self,
        at: BackupRef,
        expected: &Fingerprint,
    ) -> Result<(), DeployError> {
        // A hardlink-session step pre-image is another name of the pre-effect
        // object, so its link count moves with the target. The copy and the
        // linked name are both valid backups: the copy compares by bytes and
        // metadata, the linked name additionally proves the recorded identity
        // while a second name exists. The canonical count keeps the metadata
        // comparison exact for a name that just lost its sibling.
        let role = self.role_of(at.operation().get(), at.ordinal(), at.direction());
        if self.hardlink()
            && !role.is_settings()
            && !self.is_bytes(at.operation().get(), at.ordinal(), at.direction())
        {
            return match effects::fingerprint_linked_path(&self.backup_path(at)) {
                Ok(observed) => {
                    let canonical = canonical_fingerprint(self.mode, observed.clone());
                    let linked = link_count(&observed.metadata) > 1;
                    if canonical.len == expected.len
                        && canonical.sha256 == expected.sha256
                        && canonical.metadata == expected.metadata
                        && (!linked || observed.identity == expected.identity)
                    {
                        Ok(())
                    } else {
                        Err(DeployError::RecoveryConflict)
                    }
                }
                Err(RootError::TargetUnavailable) => Err(DeployError::TargetUnavailable),
                Err(RootError::UnsupportedTarget(_)) => Err(DeployError::UnsupportedTarget),
                Err(_) => Err(DeployError::Io),
            };
        }
        match effects::fingerprint_path(&self.backup_path(at)) {
            Ok(actual)
                if actual.len == expected.len
                    && actual.sha256 == expected.sha256
                    && actual.metadata == expected.metadata =>
            {
                Ok(())
            }
            Ok(_) => Err(DeployError::RecoveryConflict),
            Err(RootError::TargetUnavailable) => Err(DeployError::TargetUnavailable),
            Err(RootError::UnsupportedTarget(_)) => Err(DeployError::UnsupportedTarget),
            Err(_) => Err(DeployError::Io),
        }
    }

    /// Copy `source` to a new artifact at `destination`, then prove its shape.
    ///
    /// The artifact is always created fresh: `copy_file` opens the destination
    /// with `CREATE_NEW` and flushes the file before returning, so a slot that
    /// already holds anything — including matching bytes — is
    /// [`DeployError::RecoveryConflict`], never adopted as this operation's work.
    fn ensure_copy(
        &self,
        source: &Path,
        destination: &Path,
        len: u64,
        sha256: [u8; 32],
        metadata: Option<&FileMetadata>,
    ) -> Result<Fingerprint, DeployError> {
        effects::copy_file(source, destination).map_err(copy_error)?;
        match artifact(destination) {
            Artifact::Regular(fingerprint)
                if fingerprint.len == len
                    && fingerprint.sha256 == sha256
                    && metadata.is_none_or(|expected| fingerprint.metadata == *expected) =>
            {
                Ok(fingerprint)
            }
            Artifact::Regular(_) | Artifact::Unsupported(_) => Err(DeployError::RecoveryConflict),
            Artifact::Absent | Artifact::Unavailable => Err(DeployError::Io),
        }
    }

    /// Retain `source` as a second name at `destination`, then prove the slot
    /// holds the same object and bytes.
    ///
    /// A hardlink-session step pre-image is the object the effect will displace,
    /// already owned by the operation through the public name. Linking it costs
    /// no data blocks; `source` and the app-owned backup share the deployment's
    /// link domain. The slot must be fresh, so an existing name is a conflict
    /// and never adopted as this operation's work.
    fn ensure_link(
        &self,
        source: &Path,
        destination: &Path,
        expected: &Fingerprint,
    ) -> Result<Fingerprint, DeployError> {
        effects::link_file(source, destination).map_err(copy_error)?;
        match linked_artifact(destination) {
            Artifact::Regular(actual) if actual == *expected => Ok(actual),
            Artifact::Regular(_) | Artifact::Unsupported(_) => Err(DeployError::RecoveryConflict),
            Artifact::Absent | Artifact::Unavailable => Err(DeployError::Io),
        }
    }

    fn publish_absent(&mut self, target: &BoundTarget, staged: StageRef) -> EffectOutcome {
        let key = (
            staged.operation().get(),
            staged.ordinal(),
            staged.direction(),
        );
        let Some(staged_fingerprint) = self.staged.get(&key).cloned() else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if self.hardlink()
            && !target.target.root.is_settings()
            && !self.is_bytes(
                staged.operation().get(),
                staged.ordinal(),
                staged.direction(),
            )
        {
            return self.publish_absent_linked(target, staged, staged_fingerprint);
        }
        let stage_path = self.stage_path(staged);
        let stage_directory = stage_path
            .parent()
            .expect("operation-owned stage has a parent")
            .to_path_buf();

        match self.observe_bound(target) {
            Observation::Unavailable(error) => return EffectOutcome::Unavailable(error),
            _ => {}
        }
        if artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone()) {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                false,
                Some(&staged_fingerprint),
                None,
            ));
        }

        let layout = match self.effect_target(target) {
            Ok(layout) => layout,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let EffectTarget {
            directory: target_directory,
            path: target_path,
            parent_identity: target_parent_identity,
            leaf,
        } = layout;
        let observed_after = self.observe_bound(target);
        if observed_after != Observation::Absent
            || artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone())
        {
            let evidence = self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                false,
                Some(&staged_fingerprint),
                None,
            );
            return match observed_after {
                Observation::Unavailable(error) => EffectOutcome::Unavailable(error),
                Observation::Absent => EffectOutcome::Unavailable(RootError::Io),
                _ => EffectOutcome::Conflict(evidence),
            };
        }
        let Ok(stage_parent) = effects::directory_identity(&stage_directory) else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if !same_rename_domain(&stage_parent, &target_parent_identity) {
            return EffectOutcome::Unavailable(RootError::OutsideBoundary);
        }
        let stage_dir = match effects::open_directory(&stage_directory) {
            Ok(directory) => directory,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let target_dir =
            match Self::effect_directory(target_directory, &target_path, &target_parent_identity) {
                Ok(directory) => directory,
                Err(error) => return EffectOutcome::Unavailable(error),
            };

        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = effects::publish(
            &stage_dir,
            "stage",
            &target_dir,
            &leaf,
            &stage_path,
            &target_path,
        );
        let evidence = self.evidence_for(
            target,
            staged.operation(),
            staged.ordinal(),
            staged.direction(),
            false,
            Some(&staged_fingerprint),
            None,
        );

        if result.is_err() {
            return match &evidence.target {
                Observation::Unavailable(error) => EffectOutcome::Unavailable(*error),
                Observation::Absent
                    if evidence.stage == Artifact::Regular(staged_fingerprint.clone())
                        && evidence.retained == Artifact::Absent =>
                {
                    EffectOutcome::Conflict(evidence)
                }
                Observation::Absent => EffectOutcome::Ambiguous(evidence),
                // The staged bytes at the public name mean the move applied
                // despite the reported error; that is not a conflict.
                Observation::Regular(actual) if *actual == staged_fingerprint => {
                    EffectOutcome::Ambiguous(evidence)
                }
                Observation::Regular(_) => EffectOutcome::Conflict(evidence),
            };
        }
        if evidence.target == Observation::Regular(staged_fingerprint)
            && evidence.stage == Artifact::Absent
            && evidence.retained == Artifact::Absent
        {
            EffectOutcome::Observed(evidence)
        } else {
            EffectOutcome::Ambiguous(evidence)
        }
    }

    /// Publish a new target as a second name for the operation-owned stage.
    ///
    /// The stage stays: it is the recorded working source. A target that
    /// appeared fails `linkat` without replacement, and a cross-device link is
    /// a typed refusal, never a copy.
    #[cfg(target_os = "linux")]
    fn publish_absent_linked(
        &mut self,
        target: &BoundTarget,
        staged: StageRef,
        staged_fingerprint: Fingerprint,
    ) -> EffectOutcome {
        let stage_path = self.stage_path(staged);
        let stage_directory = stage_path
            .parent()
            .expect("operation-owned stage has a parent")
            .to_path_buf();

        match self.observe_bound(target) {
            Observation::Unavailable(error) => return EffectOutcome::Unavailable(error),
            Observation::Regular(_) => {
                return EffectOutcome::Conflict(self.evidence_for(
                    target,
                    staged.operation(),
                    staged.ordinal(),
                    staged.direction(),
                    false,
                    Some(&staged_fingerprint),
                    None,
                ));
            }
            Observation::Absent => {}
        }
        if linked_artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone()) {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                false,
                Some(&staged_fingerprint),
                None,
            ));
        }

        let layout = match self.effect_target(target) {
            Ok(layout) => layout,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let EffectTarget {
            directory: target_directory,
            path: target_path,
            parent_identity: target_parent_identity,
            leaf,
        } = layout;
        if self.observe_bound(target) != Observation::Absent
            || linked_artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone())
        {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                false,
                Some(&staged_fingerprint),
                None,
            ));
        }
        let Ok(stage_parent) = effects::directory_identity(&stage_directory) else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if !same_rename_domain(&stage_parent, &target_parent_identity) {
            return EffectOutcome::Unavailable(RootError::OutsideBoundary);
        }
        let stage_dir = match effects::open_directory(&stage_directory) {
            Ok(directory) => directory,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let target_dir =
            match Self::effect_directory(target_directory, &target_path, &target_parent_identity) {
                Ok(directory) => directory,
                Err(error) => return EffectOutcome::Unavailable(error),
            };

        let Some(stage_name) = stage_path.file_name().and_then(|name| name.to_str()) else {
            return EffectOutcome::Unavailable(RootError::UnsupportedTarget(
                UnsupportedReason::Metadata,
            ));
        };
        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = effects::link_publish(
            &stage_dir,
            stage_name,
            &target_dir,
            &leaf,
            &stage_path,
            &target_path,
        );
        let evidence = self.evidence_for(
            target,
            staged.operation(),
            staged.ordinal(),
            staged.direction(),
            false,
            Some(&staged_fingerprint),
            None,
        );
        if result.is_err() {
            return match &evidence.target {
                Observation::Unavailable(error) => EffectOutcome::Unavailable(*error),
                // The link applied despite the reported error: the staged bytes
                // are at the public name.
                Observation::Regular(actual) if *actual == staged_fingerprint => {
                    EffectOutcome::Ambiguous(evidence)
                }
                _ => EffectOutcome::Conflict(evidence),
            };
        }
        if evidence.target == Observation::Regular(staged_fingerprint.clone())
            && evidence.stage == Artifact::Regular(staged_fingerprint)
            && evidence.retained == Artifact::Absent
        {
            EffectOutcome::Observed(evidence)
        } else {
            EffectOutcome::Ambiguous(evidence)
        }
    }

    /// A linked publication on a platform without the link primitive. The
    /// recorded hardlink mode is a typed refusal here; no copy is substituted.
    #[cfg(not(target_os = "linux"))]
    fn publish_absent_linked(
        &mut self,
        _target: &BoundTarget,
        _staged: StageRef,
        _staged_fingerprint: Fingerprint,
    ) -> EffectOutcome {
        EffectOutcome::Unavailable(RootError::UnsupportedTarget(UnsupportedReason::Metadata))
    }

    /// Replace an existing target with a link to the operation-owned stage.
    ///
    /// The target is retained first and the stage linked onto the vacated name.
    /// A cut between those calls is the interrupted-exchange shape, which the
    /// journal resumes with a link. The stage is never consumed.
    #[cfg(target_os = "linux")]
    fn exchange_target_linked(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        staged: StageRef,
        retain: BackupRef,
        staged_fingerprint: Fingerprint,
    ) -> EffectOutcome {
        if retain
            != BackupRef::from_record(
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                BackupSlot::Displaced,
            )
        {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                true,
                Some(&staged_fingerprint),
                Some(expected),
            ));
        }
        let stage_path = self.stage_path(staged);
        let stage_directory = stage_path
            .parent()
            .expect("operation-owned stage has a parent")
            .to_path_buf();
        let retain_path = self.backup_path(retain);

        if linked_artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone()) {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                true,
                Some(&staged_fingerprint),
                Some(expected),
            ));
        }
        let layout = match self.effect_target(target) {
            Ok(layout) => layout,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let EffectTarget {
            directory: target_directory,
            path: target_path,
            parent_identity: target_parent_identity,
            leaf,
        } = layout;
        let resuming = self.observe_bound(target) == Observation::Absent
            && linked_artifact(&stage_path) == Artifact::Regular(staged_fingerprint.clone())
            && linked_artifact(&retain_path) == Artifact::Regular(expected.clone());
        let pre_matches = match self.observe_expected(target, expected) {
            Observation::Regular(actual) => {
                actual == *expected || actual.identity == expected.identity
            }
            Observation::Unavailable(error) => return EffectOutcome::Unavailable(error),
            _ => false,
        };
        if !resuming && !pre_matches {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                true,
                Some(&staged_fingerprint),
                Some(expected),
            ));
        }
        let Ok(stage_parent) = effects::directory_identity(&stage_directory) else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if !same_rename_domain(&stage_parent, &target_parent_identity) {
            return EffectOutcome::Unavailable(RootError::OutsideBoundary);
        }
        let stage_dir = match effects::open_directory(&stage_directory) {
            Ok(directory) => directory,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let target_dir =
            match Self::effect_directory(target_directory, &target_path, &target_parent_identity) {
                Ok(directory) => directory,
                Err(error) => return EffectOutcome::Unavailable(error),
            };

        let Some(stage_name) = stage_path.file_name().and_then(|name| name.to_str()) else {
            return EffectOutcome::Unavailable(RootError::UnsupportedTarget(
                UnsupportedReason::Metadata,
            ));
        };
        let retain_path = self.backup_path(retain);
        let Some(retain_directory) = retain_path.parent() else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        let Ok(retain_dir) = effects::open_directory(retain_directory) else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = effects::link_replace(
            &stage_dir,
            stage_name,
            &target_dir,
            &leaf,
            &retain_dir,
            "displaced",
            &stage_path,
            &target_path,
        );
        let evidence = self.evidence_for(
            target,
            staged.operation(),
            staged.ordinal(),
            staged.direction(),
            true,
            Some(&staged_fingerprint),
            Some(expected),
        );
        match result {
            Err(_) => match &evidence.target {
                Observation::Unavailable(error) => EffectOutcome::Unavailable(*error),
                // The retain rename may have completed before a failed link;
                // recovery resumes that exact interrupted shape.
                _ => EffectOutcome::Ambiguous(evidence),
            },
            Ok(()) => {
                if evidence.target == Observation::Regular(staged_fingerprint.clone())
                    && evidence.stage == Artifact::Regular(staged_fingerprint)
                {
                    match &evidence.retained {
                        Artifact::Regular(actual) if actual.identity == expected.identity => {
                            EffectOutcome::Observed(evidence)
                        }
                        Artifact::Regular(_) => EffectOutcome::Displaced {
                            evidence,
                            at: retain,
                        },
                        _ => EffectOutcome::Ambiguous(evidence),
                    }
                } else {
                    EffectOutcome::Ambiguous(evidence)
                }
            }
        }
    }

    /// A linked exchange on a platform without the link primitive. The recorded
    /// hardlink mode is a typed refusal here; the target is not copied over.
    #[cfg(not(target_os = "linux"))]
    fn exchange_target_linked(
        &mut self,
        _target: &BoundTarget,
        _expected: &Fingerprint,
        _staged: StageRef,
        _retain: BackupRef,
        _staged_fingerprint: Fingerprint,
    ) -> EffectOutcome {
        EffectOutcome::Unavailable(RootError::UnsupportedTarget(UnsupportedReason::Metadata))
    }

    fn exchange_target(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        staged: StageRef,
        retain: BackupRef,
    ) -> EffectOutcome {
        let key = (
            staged.operation().get(),
            staged.ordinal(),
            staged.direction(),
        );
        let Some(staged_fingerprint) = self.staged.get(&key).cloned() else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if self.hardlink()
            && !target.target.root.is_settings()
            && !self.is_bytes(
                staged.operation().get(),
                staged.ordinal(),
                staged.direction(),
            )
        {
            return self.exchange_target_linked(
                target,
                expected,
                staged,
                retain,
                staged_fingerprint,
            );
        }
        if retain
            != BackupRef::from_record(
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                BackupSlot::Displaced,
            )
        {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                true,
                Some(&staged_fingerprint),
                Some(expected),
            ));
        }
        let stage_path = self.stage_path(staged);
        let stage_directory = stage_path
            .parent()
            .expect("operation-owned stage has a parent")
            .to_path_buf();

        match self.observe_bound(target) {
            Observation::Unavailable(error) => return EffectOutcome::Unavailable(error),
            _ => {}
        }
        if artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone()) {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                true,
                Some(&staged_fingerprint),
                Some(expected),
            ));
        }

        let layout = match self.effect_target(target) {
            Ok(layout) => layout,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let EffectTarget {
            directory: target_directory,
            path: target_path,
            parent_identity: target_parent_identity,
            leaf,
        } = layout;
        // A cut after the first rename leaves the target absent, the staged
        // bytes still in the stage slot and the displaced original in the
        // canonical intermediate. That exact shape is resumed, not treated as a
        // missing pre-image.
        let resuming = self.observe_bound(target) == Observation::Absent
            && artifact(&stage_path) == Artifact::Regular(staged_fingerprint.clone())
            && artifact(&self.backup_path(retain)) == Artifact::Regular(expected.clone());
        if !resuming
            && (self.observe_bound(target) != Observation::Regular(expected.clone())
                || artifact(&stage_path) != Artifact::Regular(staged_fingerprint.clone()))
        {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                staged.operation(),
                staged.ordinal(),
                staged.direction(),
                true,
                Some(&staged_fingerprint),
                Some(expected),
            ));
        }
        let Ok(stage_parent) = effects::directory_identity(&stage_directory) else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if !same_rename_domain(&stage_parent, &target_parent_identity) {
            return EffectOutcome::Unavailable(RootError::OutsideBoundary);
        }
        let stage_dir = match effects::open_directory(&stage_directory) {
            Ok(directory) => directory,
            Err(error) => return EffectOutcome::Unavailable(error),
        };

        // The displaced object is retained in the canonical `displaced` slot;
        // the stage slot is vacated onto the target.
        let retain_path = self.backup_path(retain);
        let target_dir =
            match Self::effect_directory(target_directory, &target_path, &target_parent_identity) {
                Ok(directory) => directory,
                Err(error) => return EffectOutcome::Unavailable(error),
            };
        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = effects::replace(
            &stage_dir,
            "stage",
            &target_dir,
            &leaf,
            &stage_path,
            &target_path,
            &retain_path,
        );
        let evidence = self.evidence_for(
            target,
            staged.operation(),
            staged.ordinal(),
            staged.direction(),
            true,
            Some(&staged_fingerprint),
            Some(expected),
        );

        if let Err(error) = result {
            if matches!(error, RootError::UnsupportedTarget(_)) {
                return EffectOutcome::Unavailable(error);
            }
            return match evidence.target {
                Observation::Unavailable(error) => EffectOutcome::Unavailable(error),
                _ if evidence.target == Observation::Regular(expected.clone())
                    && evidence.stage == Artifact::Regular(staged_fingerprint.clone())
                    && evidence.retained == Artifact::Absent =>
                {
                    EffectOutcome::Conflict(evidence)
                }
                _ => EffectOutcome::Ambiguous(evidence),
            };
        }
        if evidence.target == Observation::Regular(staged_fingerprint)
            && evidence.stage == Artifact::Absent
        {
            match &evidence.retained {
                Artifact::Regular(actual) if actual == expected => {
                    return EffectOutcome::Observed(evidence);
                }
                // A report may name only bytes that are actually retained;
                // absent bytes are an unproven outcome, not a displacement.
                Artifact::Regular(_) => {
                    return EffectOutcome::Displaced {
                        evidence,
                        at: retain,
                    };
                }
                _ => return EffectOutcome::Ambiguous(evidence),
            }
        }
        EffectOutcome::Ambiguous(evidence)
    }

    fn detach(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        retain: BackupRef,
    ) -> EffectOutcome {
        if retain.slot() != BackupSlot::Displaced {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                retain.operation(),
                retain.ordinal(),
                retain.direction(),
                false,
                None,
                Some(expected),
            ));
        }
        let displaced_path = self.backup_path(retain);
        let displaced_directory = displaced_path
            .parent()
            .expect("operation-owned retain has a parent")
            .to_path_buf();

        match self.observe_expected(target, expected) {
            Observation::Unavailable(error) => return EffectOutcome::Unavailable(error),
            _ => {}
        }
        if artifact(&displaced_path) != Artifact::Absent {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                retain.operation(),
                retain.ordinal(),
                retain.direction(),
                false,
                None,
                Some(expected),
            ));
        }

        let layout = match self.effect_target(target) {
            Ok(layout) => layout,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let EffectTarget {
            directory: target_directory,
            path: target_path,
            parent_identity: target_parent_identity,
            leaf,
        } = layout;
        let expected_observed = match self.observe_expected(target, expected) {
            Observation::Regular(actual) => {
                actual == *expected || (self.hardlink() && actual.identity == expected.identity)
            }
            Observation::Unavailable(error) => return EffectOutcome::Unavailable(error),
            _ => false,
        };
        if !expected_observed || artifact(&displaced_path) != Artifact::Absent {
            return EffectOutcome::Conflict(self.evidence_for(
                target,
                retain.operation(),
                retain.ordinal(),
                retain.direction(),
                false,
                None,
                Some(expected),
            ));
        }
        let Ok(displaced_parent) = effects::directory_identity(&displaced_directory) else {
            return EffectOutcome::Unavailable(RootError::TargetUnavailable);
        };
        if !same_rename_domain(&target_parent_identity, &displaced_parent) {
            return EffectOutcome::Unavailable(RootError::OutsideBoundary);
        }
        let displaced_dir = match effects::open_directory(&displaced_directory) {
            Ok(directory) => directory,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let target_dir =
            match Self::effect_directory(target_directory, &target_path, &target_parent_identity) {
                Ok(directory) => directory,
                Err(error) => return EffectOutcome::Unavailable(error),
            };

        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = effects::detach(
            &target_dir,
            &leaf,
            &displaced_dir,
            "displaced",
            &target_path,
            &displaced_path,
        );
        let evidence = self.evidence_for(
            target,
            retain.operation(),
            retain.ordinal(),
            retain.direction(),
            false,
            None,
            Some(expected),
        );

        if result.is_err() {
            return match evidence.target {
                Observation::Unavailable(error) => EffectOutcome::Unavailable(error),
                _ if evidence.target == Observation::Regular(expected.clone())
                    && evidence.stage == Artifact::Absent
                    && evidence.retained == Artifact::Absent =>
                {
                    EffectOutcome::Conflict(evidence)
                }
                _ => EffectOutcome::Ambiguous(evidence),
            };
        }
        let retained_ok = match &evidence.retained {
            Artifact::Regular(actual) => {
                actual == expected || (self.hardlink() && actual.identity == expected.identity)
            }
            _ => false,
        };
        if evidence.target == Observation::Absent
            && evidence.stage == Artifact::Absent
            && retained_ok
        {
            EffectOutcome::Observed(evidence)
        } else {
            EffectOutcome::Ambiguous(evidence)
        }
    }

    /// Flush an operation directory and every ancestor up to the resolved
    /// app-owned root. This fsyncs each directory entry; on Windows it reports
    /// `FlushFileBuffers` only, which is not a documented namespace barrier. The
    /// caller's spelling of the root may be relative or redirected; the bound
    /// comes from the pinned handle, so a directory outside that root is refused
    /// rather than walking to `/`.
    fn sync_directory_chain(&mut self, directory: &Path) -> Result<(), RootError> {
        if !directory.starts_with(&self.resolved_root) {
            return Err(RootError::OutsideBoundary);
        }
        effects::sync_directory(directory)?;
        self.trace(ProofEvent::Synced(directory.to_path_buf()));
        let mut current = directory.parent();
        while let Some(path) = current {
            effects::sync_directory(path)?;
            self.trace(ProofEvent::Synced(path.to_path_buf()));
            if path == self.resolved_root || path.parent().is_none() {
                break;
            }
            current = path.parent();
        }
        Ok(())
    }

    fn sync_effect(&mut self, step: &PreparedStep) -> Result<(), RootError> {
        let role = step.spec.target.target.root;
        if role.is_settings()
            || (role == RootRole::UserData
                && self.is_bytes(step.op.get(), step.ordinal, step.direction))
        {
            let directory = self
                .settings_op_dir(role, step.op.get(), step.ordinal, step.direction)
                .ok_or(RootError::TargetUnavailable)?;
            effects::sync_directory(&directory)?;
            let root = self
                .settings_root(role)
                .ok_or(RootError::TargetUnavailable)?;
            effects::sync_directory(&root)?;
            return Ok(());
        }
        let directory = self.op_dir(step.op.get(), step.ordinal, step.direction);
        // No post-effect file flush. Retained bytes (the displaced original)
        // were stable before this effect and were never opened for write, so a
        // read-only original is satisfiable. Every copy this process wrote was
        // flushed by `copy_file`; the namespace change is covered by the
        // directory barriers below.
        self.sync_directory_chain(&directory)?;
        // The changed target parent is part of the barrier. A failed
        // re-resolution or open must not leave the effect reported durable.
        let resolved = self.resolved(&step.spec.target)?;
        let target_directory = resolved.parent_dir()?;
        let target_path = resolved.public_path();
        effects::sync_bound_directory(
            &target_directory,
            target_path.parent().ok_or(RootError::TargetUnavailable)?,
        )?;
        Ok(())
    }
    fn prepare_inner(
        &mut self,
        op: OperationId,
        ordinal: u32,
        direction: StepDirection,
        intent: &StepSpec,
        settings_bytes: Option<&[u8]>,
        deploy: Option<&marduk_core::deployment::FileIntent>,
    ) -> Result<PreparedStep, DeployError> {
        let role = intent.target.target.root;
        self.roles.insert((op.get(), ordinal, direction), role);
        // A UserData winner is a linked library file only for the forward
        // publication of a package. Generated bytes and every reversal are
        // copy publications with a displaced original.
        let bytes = matches!(intent.output, StepOutput::Settings(_))
            || self.is_bytes(op.get(), ordinal, direction);
        if bytes {
            self.bytes
                .insert((op.get(), ordinal, direction == StepDirection::Undo));
        }
        let settings = role.is_settings() || bytes;
        let adjacent = role.is_settings() || (role == RootRole::UserData && bytes);
        let (directory_path, directory) = if adjacent {
            self.ensure_settings_operation_dir(role, op.get(), ordinal, direction)?
        } else {
            self.bind_operation_directory(op.get(), ordinal, direction)?
        };

        let observed = if settings {
            self.observe_bound(&intent.target)
        } else if self.hardlink() {
            match &intent.pre {
                PreState::Regular(fingerprint) => {
                    self.observe_expected(&intent.target, fingerprint)
                }
                PreState::Absent => self.observe_bound(&intent.target),
            }
        } else {
            let resolved = self.resolved(&intent.target).map_err(map_root)?;
            match marduk_platform::observe_target(&resolved) {
                Ok(observation) => match observation {
                    TargetObservation::Absent => Observation::Absent,
                    TargetObservation::Regular { fingerprint } => Observation::Regular(fingerprint),
                    TargetObservation::Unsupported { reason } => {
                        Observation::Unavailable(RootError::UnsupportedTarget(reason))
                    }
                },
                Err(error) => Observation::Unavailable(error),
            }
        };
        let pre = match observed {
            Observation::Absent => PreState::Absent,
            Observation::Regular(fingerprint) => PreState::Regular(fingerprint),
            Observation::Unavailable(error) => return Err(map_root(error)),
        };
        let pre_ok = pre == intent.pre
            || (!settings
                && self.hardlink()
                && match (&pre, &intent.pre) {
                    (PreState::Regular(actual), PreState::Regular(recorded)) => {
                        actual.identity == recorded.identity
                    }
                    _ => false,
                });
        if !pre_ok {
            return Err(DeployError::RecoveryConflict);
        }
        let target_path = self.effect_target(&intent.target).map_err(map_root)?.path;
        self.quarantine_unrecorded_slots(&directory_path, &directory, op, ordinal, direction)?;

        let mut spec = intent.clone();
        match (&intent.original.observation, intent.original.backup) {
            (PreState::Absent, None) => {}
            (PreState::Regular(expected), None) => {
                let at = BackupRef::from_record(op, ordinal, direction, BackupSlot::Original);
                self.ensure_copy(
                    &target_path,
                    &self.backup_path(at),
                    expected.len,
                    expected.sha256,
                    Some(&expected.metadata),
                )?;
                self.validate_backup_inner(at, expected)?;
                spec.original.backup = Some(at);
            }
            (PreState::Regular(expected), Some(at)) => {
                self.validate_backup_inner(at, expected)?;
            }
            _ => return Err(DeployError::RecoveryConflict),
        }

        let step_pre = match &pre {
            PreState::Absent => PreImage {
                observation: PreState::Absent,
                backup: None,
            },
            PreState::Regular(fingerprint) => {
                let actual = if !settings && self.hardlink() {
                    match self.observe_expected(&intent.target, fingerprint) {
                        Observation::Regular(actual) => actual,
                        Observation::Unavailable(error) => return Err(map_root(error)),
                        _ => return Err(DeployError::RecoveryConflict),
                    }
                } else {
                    fingerprint.clone()
                };
                let at = BackupRef::from_record(op, ordinal, direction, BackupSlot::Step);
                let backup = self.backup_path(at);
                if !settings && self.hardlink() && direction == StepDirection::Forward {
                    self.ensure_link(&target_path, &backup, &actual)?;
                } else {
                    self.ensure_copy(
                        &target_path,
                        &backup,
                        actual.len,
                        actual.sha256,
                        Some(&actual.metadata),
                    )?;
                }
                self.validate_backup_inner(at, &actual)?;
                PreImage {
                    observation: PreState::Regular(actual),
                    backup: Some(at),
                }
            }
        };

        let staged = match &intent.output {
            StepOutput::Absent => None,
            StepOutput::Settings(digest) => {
                use marduk_core::deployment::{IntentPayload, StageMetadata};
                let stage_path = self.stage_path(StageRef::from_record(op, ordinal, direction));
                let fingerprint = if let Some(IntentPayload::Timestamped {
                    source,
                    unix_seconds,
                }) = deploy.map(|intent| &intent.payload)
                {
                    let (source, metadata) = if let Some(source) = source {
                        (self.source_path(source.mod_id, &source.path)?, None)
                    } else {
                        let PreState::Regular(original) = &spec.original.observation else {
                            return Err(DeployError::StalePlan);
                        };
                        let backup = spec.original.backup.ok_or(DeployError::RecoveryConflict)?;
                        (self.backup_path(backup), Some(&original.metadata))
                    };
                    self.ensure_copy(&source, &stage_path, digest.len, digest.sha256, metadata)?;
                    let file = File::open(&stage_path).map_err(|_| DeployError::Io)?;
                    let mtime = std::time::UNIX_EPOCH
                        .checked_add(Duration::from_secs(*unix_seconds))
                        .ok_or(DeployError::UnsupportedTarget)?;
                    file.set_modified(mtime).map_err(|_| DeployError::Io)?;
                    file.sync_all().map_err(|_| DeployError::Io)?;
                    drop(file);
                    effects::fingerprint_path(&stage_path).map_err(map_root)?
                } else {
                    let bytes = settings_bytes.ok_or(DeployError::UnsupportedTarget)?;
                    let locked = deploy.and_then(|intent| intent.stage_metadata())
                        == Some(StageMetadata::ReadOnly);
                    self.write_settings_stage(&stage_path, bytes, digest, locked)?
                };
                Some(canonical_fingerprint(self.mode, fingerprint))
            }
            StepOutput::Source(source) => {
                if settings {
                    return Err(DeployError::UnsupportedTarget);
                }
                let source_path = self.source_path(source.mod_id, &source.path)?;
                if self.hardlink() {
                    let observed = effects::fingerprint_linked_path(&source_path)
                        .map_err(|_| DeployError::StalePlan)?;
                    if observed.len != source.len || observed.sha256 != source.sha256 {
                        return Err(DeployError::StalePlan);
                    }
                    self.sources
                        .insert((op.get(), ordinal, direction), source_path);
                    Some(canonical_fingerprint(self.mode, observed))
                } else {
                    let observed = effects::fingerprint_path(&source_path)
                        .map_err(|_| DeployError::StalePlan)?;
                    if observed.len != source.len || observed.sha256 != source.sha256 {
                        return Err(DeployError::StalePlan);
                    }
                    let stage_path = self.stage_path(StageRef::from_record(op, ordinal, direction));
                    let fingerprint = self.ensure_copy(
                        &source_path,
                        &stage_path,
                        source.len,
                        source.sha256,
                        None,
                    )?;
                    Some(fingerprint)
                }
            }
            StepOutput::Original(at) => {
                let PreState::Regular(expected) = &intent.original.observation else {
                    return Err(DeployError::RecoveryConflict);
                };
                self.validate_backup_inner(*at, expected)?;
                let stage_path = self.stage_path(StageRef::from_record(op, ordinal, direction));
                let fingerprint = self.ensure_copy(
                    &self.backup_path(*at),
                    &stage_path,
                    expected.len,
                    expected.sha256,
                    Some(&expected.metadata),
                )?;
                Some(fingerprint)
            }
        };

        let displaced = directory_path.join("displaced");
        if artifact(&displaced) != Artifact::Absent {
            return Err(DeployError::RecoveryConflict);
        }
        if staged.is_some() {
            let stage_directory = self
                .stage_path(StageRef::from_record(op, ordinal, direction))
                .parent()
                .ok_or(DeployError::Io)?
                .to_path_buf();
            let target_parent = self
                .effect_target(&intent.target)
                .map_err(map_root)?
                .parent_identity;
            let stage_parent = effects::directory_identity(&stage_directory).map_err(map_root)?;
            if !same_rename_domain(&stage_parent, &target_parent) {
                return Err(DeployError::UnsupportedTarget);
            }
        }

        let retain = BackupRef::from_record(op, ordinal, direction, BackupSlot::Displaced);
        let mode = if settings {
            DeploymentMode::Copy
        } else {
            self.mode
        };
        let prepared = PreparedStep {
            op,
            ordinal,
            direction,
            mode,
            spec,
            step_pre,
            staged: staged
                .map(|fingerprint| (StageRef::from_record(op, ordinal, direction), fingerprint)),
            retain,
        };
        if let Some((_, fingerprint)) = &prepared.staged {
            self.staged
                .insert((op.get(), ordinal, direction), fingerprint.clone());
        }
        // The stage and backups must be durable before the caller may publish.
        if adjacent {
            self.sync_settings_chain(&directory_path)?;
        } else {
            self.sync_directory_chain(&directory_path)
                .map_err(|error| match error {
                    RootError::UnsupportedTarget(_) => DeployError::UnsupportedTarget,
                    _ => DeployError::Io,
                })?;
        }
        if let Some(hook) = self.proof.after_prepare {
            hook(direction);
        }
        Ok(prepared)
    }
}

impl CopyEffects for NativeEffects {
    fn observe(&mut self, target: &BoundTarget) -> Observation {
        self.observe_bound(target)
    }

    fn observe_step(&mut self, step: &PreparedStep) -> Observation {
        self.observe_step_into(step)
    }

    fn reclaim_working_link(&mut self, step: &PreparedStep) {
        if step.mode != DeploymentMode::LinuxHardlink {
            return;
        }
        // A Source step's sealed object is the approved library file; never
        // unlink it. Only an undo stage copied from a vanilla original is ours
        // to reclaim after the operation is final.
        if matches!(step.spec.output, StepOutput::Source(_)) {
            return;
        }
        let Some((at, fingerprint)) = &step.staged else {
            return;
        };
        let stage_path = self.stage_path(*at);
        // Unlink only the step's own recorded working inode. A stage that no
        // longer names it is left in place for recovery to report.
        if !linked_alias(&stage_path, &fingerprint.identity) {
            return;
        }
        if fs::remove_file(&stage_path).is_ok() {
            if let Some(directory) = stage_path.parent() {
                let _ = effects::sync_directory(directory);
            }
        }
    }

    fn prepare(
        &mut self,
        op: OperationId,
        ordinal: u32,
        direction: StepDirection,
        intent: &StepSpec,
        settings_bytes: Option<&[u8]>,
    ) -> Result<PreparedStep, DeployError> {
        self.prepare_inner(op, ordinal, direction, intent, settings_bytes, None)
    }

    fn publish_new_absent(&mut self, target: &BoundTarget, staged: StageRef) -> EffectOutcome {
        self.publish_absent(target, staged)
    }

    fn replace_existing_retain_displaced(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        staged: StageRef,
        retain: BackupRef,
    ) -> EffectOutcome {
        self.exchange_target(target, expected, staged, retain)
    }

    #[cfg(windows)]
    fn resume_interrupted_exchange(
        &mut self,
        step: &PreparedStep,
        action: InterruptedExchange,
    ) -> EffectOutcome {
        let bound = (|| {
            let resolved = self.resolved(&step.spec.target)?;
            let target = Self::effect_path(&resolved, &step.spec.target);
            let private = self.op_dir(step.op.get(), step.ordinal, step.direction);
            if !same_rename_domain(
                &effects::directory_identity(&private)?,
                resolved.parent_identity(),
            ) {
                return Err(RootError::OutsideBoundary);
            }
            let directory = Self::effect_directory(
                resolved.parent_dir()?,
                &target,
                resolved.parent_identity(),
            )?;
            Ok((directory, effects::open_directory(&private)?, target))
        })();
        let (_directory, _private, target) = match bound {
            Ok(bound) => bound,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let evidence = self.evidence_for_step(step);
        if let Observation::Unavailable(error) = evidence.target {
            return EffectOutcome::Unavailable(error);
        }
        if !matches_interrupted_exchange(step, &evidence)
            || self.inspect_alternate_displacement(step) != Artifact::Absent
        {
            return EffectOutcome::Conflict(evidence);
        }
        let stage = self.stage_path(step.staged.as_ref().unwrap().0);
        let displaced = self.backup_path(step.retain);
        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = match action {
            InterruptedExchange::Complete => {
                effects::complete_interrupted_replace(&stage, &target, &displaced, &displaced)
            }
            InterruptedExchange::Revert => effects::revert_interrupted_replace(&displaced, &target),
        };
        let evidence = self.evidence_for_step(step);
        if let Observation::Unavailable(error) = evidence.target {
            return EffectOutcome::Unavailable(error);
        }
        let settled = match action {
            InterruptedExchange::Complete => matches_post(step, &evidence),
            InterruptedExchange::Revert => matches_pre(step, &evidence),
        };
        match result {
            Ok(()) if settled => EffectOutcome::Observed(evidence),
            Err(_) if settled => EffectOutcome::Ambiguous(evidence),
            _ => EffectOutcome::Conflict(evidence),
        }
    }

    #[cfg(target_os = "linux")]
    fn resume_interrupted_exchange(
        &mut self,
        step: &PreparedStep,
        action: InterruptedExchange,
    ) -> EffectOutcome {
        self.remember_source(step);
        if !self.hardlink() {
            // A Linux copy publication is one atomic exchange and never leaves
            // this shape; a recorded one is not ours to resume.
            return EffectOutcome::Conflict(self.inspect_step(step));
        }
        let stage_ref = match &step.staged {
            Some((at, _)) => *at,
            None => return EffectOutcome::Conflict(self.inspect_step(step)),
        };
        let stage_path = self.stage_path(stage_ref);
        let retain_path = self.backup_path(step.retain);
        let bound = (|| {
            let resolved = self.resolved(&step.spec.target)?;
            let target = Self::effect_path(&resolved, &step.spec.target);
            let directory = Self::effect_directory(
                resolved.parent_dir()?,
                &target,
                resolved.parent_identity(),
            )?;
            let stage_dir =
                effects::open_directory(stage_path.parent().ok_or(RootError::TargetUnavailable)?)?;
            let retain_dir =
                effects::open_directory(retain_path.parent().ok_or(RootError::TargetUnavailable)?)?;
            Ok((directory, stage_dir, retain_dir, target))
        })();
        let (directory, stage_dir, retain_dir, target_path) = match bound {
            Ok(bound) => bound,
            Err(error) => return EffectOutcome::Unavailable(error),
        };
        let evidence = self.evidence_for_step(step);
        if let Observation::Unavailable(error) = evidence.target {
            return EffectOutcome::Unavailable(error);
        }
        if !matches_interrupted_exchange(step, &evidence)
            || self.inspect_alternate_displacement(step) != Artifact::Absent
        {
            return EffectOutcome::Conflict(evidence);
        }
        let Some(stage_name) = stage_path.file_name().and_then(|name| name.to_str()) else {
            return EffectOutcome::Unavailable(RootError::UnsupportedTarget(
                UnsupportedReason::Metadata,
            ));
        };
        if let Some(hook) = self.proof.before_effect {
            hook();
        }
        self.trace(ProofEvent::PublicEffect);
        let result = match action {
            InterruptedExchange::Complete => effects::link_publish(
                &stage_dir,
                stage_name,
                &directory,
                &step.spec.target.leaf,
                &stage_path,
                &target_path,
            )
            .map_err(effects::link_root_error),
            InterruptedExchange::Revert => effects::move_noreplace_between(
                &retain_dir,
                "displaced",
                &directory,
                &step.spec.target.leaf,
            )
            .map_err(|_| RootError::Io),
        };
        let evidence = self.evidence_for_step(step);
        if let Observation::Unavailable(error) = evidence.target {
            return EffectOutcome::Unavailable(error);
        }
        let settled = match action {
            InterruptedExchange::Complete => matches_post(step, &evidence),
            InterruptedExchange::Revert => matches_pre(step, &evidence),
        };
        match result {
            Ok(()) if settled => EffectOutcome::Observed(evidence),
            Err(_) if settled => EffectOutcome::Ambiguous(evidence),
            _ => EffectOutcome::Conflict(evidence),
        }
    }

    fn detach_existing_retain(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        retain: BackupRef,
    ) -> EffectOutcome {
        self.detach(target, expected, retain)
    }

    fn inspect_step(&mut self, step: &PreparedStep) -> Evidence {
        self.remember_role(step);
        // Cache the sealed fingerprint on every inspection. Recovery calls this
        // immediately before execute/execute_undo, so a reopened adapter can
        // still classify an exchange without having prepared the step itself.
        match &step.staged {
            Some((at, fingerprint)) => {
                self.staged.insert(
                    (at.operation().get(), at.ordinal(), at.direction()),
                    fingerprint.clone(),
                );
            }
            None => {
                self.staged
                    .remove(&(step.op.get(), step.ordinal, step.direction));
            }
        }
        self.remember_source(step);
        self.evidence_for_step(step)
    }

    fn inspect_alternate_displacement(&mut self, step: &PreparedStep) -> Artifact {
        artifact(&self.backup_path(step.alternate_displacement()))
    }

    fn inspect_stage_displacement(
        &mut self,
        step: &PreparedStep,
        evidence: &Evidence,
    ) -> Option<Artifact> {
        let (at, sealed) = step.staged.as_ref()?;
        if step.mode == DeploymentMode::LinuxHardlink {
            // The stage is the recorded working source and stays in place. It
            // is only an obstruction when it holds another inode; an unreadable
            // slot proves nothing and an absent stage fails the post-state.
            let stage = linked_artifact(&self.stage_path(*at));
            return match stage {
                Artifact::Regular(actual) if actual.identity == sealed.identity => None,
                Artifact::Regular(_) | Artifact::Unsupported(_) => Some(stage),
                Artifact::Absent | Artifact::Unavailable => None,
            };
        }
        let unknown = |artifact: &Artifact| match artifact {
            Artifact::Regular(actual) => {
                actual != sealed
                    && !(cfg!(target_os = "linux")
                        && matches!(&step.spec.pre, PreState::Regular(pre) if pre == actual))
            }
            Artifact::Unsupported(_) => true,
            Artifact::Absent | Artifact::Unavailable => false,
        };
        if !unknown(&evidence.stage) {
            return None;
        }
        // Normalization can duplicate a canonical obstruction into the stage
        // field. Attribute it to the stage only if that slot actually holds it.
        let stage = if evidence.stage == evidence.retained {
            artifact(&self.stage_path(*at))
        } else {
            evidence.stage.clone()
        };
        unknown(&stage).then_some(stage)
    }

    fn durability_barrier(&mut self, step: &PreparedStep, observed: &Evidence) -> BarrierOutcome {
        let current = self.evidence_for_step(step);
        if current != *observed {
            return BarrierOutcome::Ambiguous(current);
        }
        // Windows flushes the staged file and the changed parent directory with
        // the standard calls and re-observes; it does not claim that a power cut
        // leaves the namespace recoverable (ADR 0004). A flush failure is
        // `Unavailable`; changed evidence is `Ambiguous`, never `Durable`.
        if let Err(error) = self.sync_effect(step) {
            return BarrierOutcome::Unavailable(error);
        }
        let after = self.evidence_for_step(step);
        if after == current {
            BarrierOutcome::Durable(after)
        } else {
            BarrierOutcome::Ambiguous(after)
        }
    }

    fn validate_backup(
        &mut self,
        at: BackupRef,
        expected: &Fingerprint,
    ) -> Result<(), DeployError> {
        self.validate_backup_inner(at, expected)
    }

    fn validate_backup_for(
        &mut self,
        target: &BoundTarget,
        at: BackupRef,
        expected: &Fingerprint,
    ) -> Result<(), DeployError> {
        self.roles.insert(
            (at.operation().get(), at.ordinal(), at.direction()),
            target.target.root,
        );
        self.validate_backup_inner(at, expected)
    }

    fn retained_location(&mut self, step: &PreparedStep, at: BackupRef) -> Option<PathBuf> {
        self.remember_role(step);
        let displaced = self.backup_path(at);
        if at.slot() == BackupSlot::Displaced {
            let stage = self.stage_path(StageRef::from_record(
                at.operation(),
                at.ordinal(),
                at.direction(),
            ));
            if fs::symlink_metadata(&displaced).is_ok() {
                return Some(displaced);
            }
            if fs::symlink_metadata(&stage).is_ok() {
                return Some(stage);
            }
            return None;
        }
        fs::symlink_metadata(&displaced).ok().map(|_| displaced)
    }
}

impl DeploymentInputs for NativeEffects {
    type RootGuard = WriterGuard;
    type LibraryGuard = WriterGuard;

    fn prepare_deploy(
        &mut self,
        op: OperationId,
        ordinal: u32,
        spec: &StepSpec,
        intent: &marduk_core::deployment::FileIntent,
    ) -> Result<PreparedStep, DeployError> {
        self.prepare_inner(
            op,
            ordinal,
            StepDirection::Forward,
            spec,
            intent.settings_bytes(),
            Some(intent),
        )
    }

    fn mark_generated(&mut self, op: OperationId, ordinal: u32, direction: StepDirection) {
        self.bytes
            .insert((op.get(), ordinal, direction == StepDirection::Undo));
    }

    fn use_mode(&mut self, mode: DeploymentMode) -> Result<(), DeployError> {
        if mode == DeploymentMode::LinuxHardlink && cfg!(not(target_os = "linux")) {
            return Err(DeployError::UnsupportedTarget);
        }
        if mode != self.mode {
            // A plan or operation recorded another publication method. Never
            // substitute one effect for another behind the recorded plan.
            return Err(DeployError::StalePlan);
        }
        Ok(())
    }

    fn try_root_gate(&mut self) -> Result<Self::RootGuard, DeployError> {
        self.root_gate.try_lock().map_err(gate_error)
    }

    fn try_library_gate(&mut self) -> Result<Self::LibraryGuard, DeployError> {
        self.library_gate.try_lock().map_err(gate_error)
    }

    fn verify_root(
        &mut self,
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<(), DeployError> {
        // Reopen the recorded locator rather than trusting the handles from
        // composition. A substituted, moved or mismatched pair is refused; the
        // adapter never adopts the replacement.
        let binding = match &self.admission_layout {
            Some(layout) => marduk_platform::reopen_installation(
                &self.locator,
                layout,
                installation,
                data,
            ),
            None => marduk_platform::reopen_recorded_installation(
                &self.locator,
                self.binding.data_directory(),
                installation,
                data,
            ),
        }
        .map_err(map_root)?;
        self.binding = Arc::new(binding);
        Ok(())
    }

    fn verify_recovery_root(
        &mut self,
        installation: &RootIdentity,
        data: &RootIdentity,
        locator: Option<&[u8]>,
    ) -> Result<(), DeployError> {
        let recorded = locator
            .and_then(crate::operation_journal::decode_locator)
            .ok_or(DeployError::TargetUnavailable)?;
        // The adapter must have been composed from the same recorded locator;
        // a different spelling is a typed refusal, never a silent re-bind.
        if recorded != self.locator {
            return Err(DeployError::TargetUnavailable);
        }
        self.verify_root(installation, data)
    }

    fn resolve_target(&mut self, target: &TargetFile) -> Result<BoundTarget, RootError> {
        if target.root.is_settings() {
            // Settings leaves bind to the verified settings root, not the Data
            // installation. The settings binding was proved by `verify_settings`.
            let binding = self.settings.as_ref().ok_or(RootError::UnsupportedTarget(
                UnsupportedReason::Configuration,
            ))?;
            let resolved = binding.resolve_leaf(target.root, &target.relative)?;
            return Ok(BoundTarget {
                target: target.clone(),
                parent: resolved.parent,
                leaf: resolved.leaf,
            });
        }
        self.binding.verify()?;
        if target.root == RootRole::UserData {
            let user = self
                .user_data
                .as_ref()
                .ok_or(RootError::TargetUnavailable)?;
            user.verify()?;
            #[cfg(target_os = "linux")]
            let resolved = if self.preview_parents.is_some() {
                marduk_platform::resolve_or_create_parent(user, &target.relative)?
            } else {
                self.resolve_physical_target(target)?
            };
            #[cfg(not(target_os = "linux"))]
            let resolved = self.resolve_physical_target(target)?;
            return Ok(BoundTarget {
                target: target.clone(),
                parent: resolved.parent_identity().clone(),
                leaf: resolved.leaf().to_owned(),
            });
        }
        if target.root == RootRole::GameRoot {
            #[cfg(target_os = "linux")]
            if let Some(created) = &mut self.game_preview_parents {
                let resolved = self
                    .binding
                    .resolve_game_preview_target(&target.relative, created)?;
                return Ok(BoundTarget {
                    target: target.clone(),
                    parent: resolved.parent_identity().clone(),
                    leaf: resolved.leaf().to_owned(),
                });
            }
            let resolved = self.resolve_physical_target(target)?;
            return Ok(BoundTarget {
                target: target.clone(),
                parent: resolved.parent_identity().clone(),
                leaf: resolved.leaf().to_owned(),
            });
        }
        #[cfg(target_os = "linux")]
        let resolved = match &mut self.preview_parents {
            Some(created) => self
                .binding
                .resolve_preview_target(&target.relative, created)?,
            None => marduk_platform::resolve_or_create_parent(&self.binding, &target.relative)?,
        };
        #[cfg(not(target_os = "linux"))]
        let resolved = marduk_platform::resolve_existing_parent(&self.binding, &target.relative)?;
        Ok(BoundTarget {
            target: target.clone(),
            parent: resolved.parent_identity().clone(),
            leaf: resolved.leaf().to_owned(),
        })
    }

    fn verify_settings(&mut self, roots: &SettingsRoots) -> Result<(), DeployError> {
        let paths = self
            .settings_paths
            .as_ref()
            .ok_or(DeployError::UnsupportedTarget)?;
        let binding = marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini)
            .map_err(map_root)?;
        if binding.identities().0 != &roots.plugins || binding.identities().1 != &roots.ini {
            return Err(DeployError::TargetUnavailable);
        }
        let paths = marduk_platform::steam::SettingsPaths {
            plugins: binding
                .path(RootRole::PluginSettings)
                .expect("settings role")
                .to_owned(),
            ini: binding
                .path(RootRole::GameIni)
                .expect("settings role")
                .to_owned(),
        };
        let connection = self.catalog_connection()?;
        // Standalone native effects also serve the adapter-level fixtures,
        // which prepare no catalog or journal.
        if crate::schema::user_version(&connection).map_err(|_| DeployError::Io)?
            == crate::schema::MIGRATION_VERSION
        {
            use crate::operation_journal::{encode_locator, encode_root};
            let values = [
                encode_root(&roots.plugins),
                encode_root(&roots.ini),
                encode_locator(&paths.plugins),
                encode_locator(&paths.ini),
            ];
            let recorded: bool = connection
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM settings_root_locators
                     WHERE plugins_root = ?1 AND ini_root = ?2
                       AND plugins_location = ?3 AND ini_location = ?4)",
                    rusqlite::params_from_iter(&values),
                    |row| row.get(0),
                )
                .map_err(|_| DeployError::Io)?;
            if !recorded {
                self.open_catalog(OpenFlags::SQLITE_OPEN_READ_WRITE)?
                    .execute(
                        "INSERT INTO settings_root_locators VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT (plugins_root, ini_root) DO UPDATE SET
                             plugins_location = excluded.plugins_location,
                             ini_location = excluded.ini_location",
                        rusqlite::params_from_iter(&values),
                    )
                    .map_err(|_| DeployError::Io)?;
            }
        }
        self.settings_paths = Some(paths);
        self.settings = Some(binding);
        Ok(())
    }

    fn read_settings(&mut self, role: RootRole, leaf: &str) -> Result<SettingsRead, DeployError> {
        let binding = self
            .settings
            .as_ref()
            .ok_or(DeployError::UnsupportedTarget)?;
        let relative = RelativePath::parse(leaf).map_err(|_| DeployError::InvalidPath)?;
        let resolved = binding.resolve_leaf(role, &relative).map_err(map_root)?;
        match fs::symlink_metadata(&resolved.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(SettingsRead::Absent),
            Err(_) => Err(DeployError::Io),
            Ok(metadata) if metadata.file_type().is_symlink() => {
                Err(DeployError::UnsupportedTarget)
            }
            Ok(_) => {
                let mut file =
                    marduk_platform::open_private_file(&resolved.path).map_err(map_root)?;
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut file, &mut bytes).map_err(|_| DeployError::Io)?;
                let fingerprint = effects::fingerprint_path(&resolved.path).map_err(map_root)?;
                if fingerprint.len != bytes.len() as u64 {
                    return Err(DeployError::Io);
                }
                Ok(SettingsRead::Regular { fingerprint, bytes })
            }
        }
    }

    fn write_profile_setting(
        &mut self,
        profile: ProfileId,
        role: RootRole,
        leaf: &str,
        bytes: Option<&[u8]>,
    ) -> Result<Option<String>, DeployError> {
        if !role.is_settings() {
            return Err(DeployError::UnsupportedTarget);
        }
        if self.proof.fail_capture {
            self.proof.fail_capture = false;
            return Err(DeployError::Io);
        }
        if leaf.is_empty() || leaf.contains('/') || leaf.contains('\\') {
            return Err(DeployError::InvalidPath);
        }
        let root = marduk_platform::open_private_directory(&self.library).map_err(map_root)?;
        let profiles = marduk_platform::open_private_child_directory_existing(&root, "profiles")
            .map_err(map_root)?;
        let directory = marduk_platform::open_private_child_directory_existing(
            &profiles,
            &profile.get().to_string(),
        )
        .map_err(map_root)?;
        let directory_path = self
            .library
            .join("profiles")
            .join(profile.get().to_string());
        let target = directory_path.join(leaf);
        let nonce = crate::profile_files::nonce();
        match bytes {
            Some(bytes) => {
                let temp = format!(".{leaf}.{nonce}.tmp");
                let retain = format!(".{leaf}.{nonce}.old");
                let temp_path = directory_path.join(&temp);
                crate::profile_files::write_checked_sibling(&temp_path, bytes)
                    .map_err(|_| DeployError::Io)?;
                let existing = fs::symlink_metadata(&target).is_ok();
                let retained = if existing {
                    let (published, retained) = effects::publish_document(
                        &directory,
                        &directory_path,
                        leaf,
                        &temp,
                        &retain,
                    )
                    .map_err(|_| DeployError::Io)?;
                    let confirmed = marduk_platform::open_private_file(&target)
                        .ok()
                        .and_then(|mut file| {
                            let mut read = Vec::new();
                            std::io::Read::read_to_end(&mut file, &mut read).ok()?;
                            Some(read == bytes)
                        })
                        .unwrap_or(false);
                    if published == effects::DocumentPublish::Uncertain || !confirmed {
                        return Err(DeployError::Io);
                    }
                    Some(directory_path.join(retained))
                } else {
                    effects::publish(&directory, &temp, &directory, leaf, &temp_path, &target)
                        .map_err(|_| DeployError::Io)?;
                    effects::sync_bound_directory(&directory, &directory_path).map_err(map_root)?;
                    None
                };
                Ok(retained.map(|path| path.display().to_string()))
            }
            None => match fs::symlink_metadata(&target) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(DeployError::Io),
                Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
                    Err(DeployError::Io)
                }
                Ok(_) => {
                    let retain = format!(".{leaf}.{nonce}.old");
                    effects::move_noreplace_in(&directory, &directory_path, leaf, &retain)
                        .map_err(|_| DeployError::Io)?;
                    effects::sync_bound_directory(&directory, &directory_path).map_err(map_root)?;
                    Ok(Some(directory_path.join(retain).display().to_string()))
                }
            },
        }
    }

    fn profile_revision(&mut self, profile: ProfileId) -> Result<ProfileRevision, DeployError> {
        let connection = self.catalog_connection()?;
        let (named, _) =
            crate::library::live_inputs(&self.library, &self.root_handle, &connection, profile)
                .map_err(|_| DeployError::StalePlan)?;
        Ok(named.snapshot.revision)
    }

    fn reviewed_inventory(&mut self, profile: ProfileId) -> Result<Option<[u8; 32]>, DeployError> {
        let connection = self.catalog_connection()?;
        let (_, inputs) =
            crate::library::live_inputs(&self.library, &self.root_handle, &connection, profile)
                .map_err(|_| DeployError::StalePlan)?;
        self.seal_transform_inputs(inputs.inventory)
    }

    fn source(&mut self, mod_id: ModId, path: &RelativePath) -> Result<SourceRef, DeployError> {
        // The registered mod folder is authoritative for both publication
        // modes: a mod edited in place is a legitimate next-deploy input, and
        // the plan records the bytes it reviewed, so a later change is stale.
        let source_path = self.source_path(mod_id, path)?;
        // A hardlink deployment leaves the approved library file with one link
        // per deployed target (and possibly a retained link). The generic
        // single-link fingerprint would refuse a valid library after the first
        // target; the linked variant still checks ownership, bytes and shape.
        let live = self.source_fingerprint(&source_path)?;
        Ok(SourceRef {
            mod_id,
            path: path.clone(),
            identity: marduk_core::root_identity::RootIdentity::from_adapter_evidence(
                live.identity,
            ),
            sha256: live.sha256,
            len: live.len,
        })
    }

    fn take_preview_parents(&mut self) -> Vec<(RelativePath, RootIdentity)> {
        #[cfg(target_os = "linux")]
        {
            self.preview_parents.take().unwrap_or_default()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    }
}

/// What one exchange slot holds relative to the expected displaced object.
///
/// A slot is only accounted for when it is absent or positively expected; an
/// unreadable slot is neither, and an object of the wrong kind or identity is
/// an unexpected occupant.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotClass<'a> {
    Absent,
    Expected(&'a Fingerprint),
    Unexpected,
    Unreadable,
}

#[cfg(target_os = "linux")]
impl<'a> SlotClass<'a> {
    fn of(artifact: &'a Artifact, expected: Option<&'a Fingerprint>) -> Self {
        match artifact {
            Artifact::Absent => Self::Absent,
            Artifact::Regular(actual) if expected == Some(actual) => Self::Expected(actual),
            Artifact::Regular(_) | Artifact::Unsupported(_) => Self::Unexpected,
            Artifact::Unavailable => Self::Unreadable,
        }
    }
}

/// Split an exchange's stage and canonical retain observations into the
/// `(stage, retained)` evidence pair.
///
/// A clean settle needs the exact displaced object and no unaccounted occupant,
/// so both slots are classified. Only a Linux exchange aliases the stage slot
/// as the retain slot, and only when it holds the expected displaced object
/// while the distinct `displaced` slot is empty. Every other pair is reported
/// as observed, so it cannot satisfy the clean post-state: a pair with an
/// absent stage is the only one that can, so an occupied distinct slot is
/// carried in the stage field instead of being hidden behind the alias.
fn exchange_slots(
    stage: Artifact,
    displaced: Artifact,
    staged: Option<&Fingerprint>,
    expected: Option<&Fingerprint>,
) -> (Artifact, Artifact) {
    #[cfg(target_os = "linux")]
    {
        // The sealed stage copy is still in place: the exchange did not run.
        if matches!(&stage, Artifact::Regular(actual) if staged == Some(actual)) {
            return (stage, displaced);
        }
        match (
            SlotClass::of(&stage, expected),
            SlotClass::of(&displaced, None),
        ) {
            (SlotClass::Expected(_), SlotClass::Absent) => (Artifact::Absent, stage),
            // An empty stage with an occupied distinct slot is the one pair
            // that would otherwise read as a clean post-state.
            (SlotClass::Absent, _) if displaced != Artifact::Absent => {
                (displaced.clone(), displaced)
            }
            _ => (stage, displaced),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (staged, expected);
        (stage, displaced)
    }
}

fn artifact(path: &Path) -> Artifact {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Artifact::Unsupported(UnsupportedReason::ObjectKind)
        }
        Ok(_) => match effects::fingerprint_path(path) {
            Ok(fingerprint) => Artifact::Regular(fingerprint),
            Err(RootError::UnsupportedTarget(reason)) => Artifact::Unsupported(reason),
            // The stat succeeded, so "absent" is no longer a possible answer:
            // an unreadable slot is unavailable evidence, never an empty one.
            Err(_) => Artifact::Unavailable,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Artifact::Absent,
        Err(_) => Artifact::Unavailable,
    }
}

/// Observe a hardlink-session target: a regular file with one or two links.
///
/// Only the Linux build implements linked publication, so another target reports
/// the session as unsupported metadata. Callers classify that as
/// `Observation::Unavailable`, never as an absent or copied target.
#[cfg(target_os = "linux")]
fn observe_linked(
    resolved: &marduk_platform::ResolvedTarget<'_>,
) -> Result<TargetObservation, RootError> {
    marduk_platform::observe_linked_target(resolved)
}

#[cfg(not(target_os = "linux"))]
fn observe_linked(
    _resolved: &marduk_platform::ResolvedTarget<'_>,
) -> Result<TargetObservation, RootError> {
    Err(RootError::UnsupportedTarget(UnsupportedReason::Metadata))
}

/// Whether `path` is the proven second name of the recorded working inode.
///
/// Only the Linux build proves a shared inode, so another target reports no
/// match; the callers turn that into an unsupported observation rather than
/// crediting a published link.
#[cfg(target_os = "linux")]
fn linked_alias(path: &Path, identity: &NativeIdentity) -> bool {
    effects::linked_alias_matches(path, identity)
}

#[cfg(not(target_os = "linux"))]
fn linked_alias(_path: &Path, _identity: &NativeIdentity) -> bool {
    false
}

/// Fingerprint one hardlink-session slot. The recorded working inode has two
/// names after publication and one before; a third alias is unexpected.
#[cfg(target_os = "linux")]
fn linked_artifact(path: &Path) -> Artifact {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Artifact::Unsupported(UnsupportedReason::ObjectKind)
        }
        Ok(_) => match effects::fingerprint_linked_path(path) {
            Ok(fingerprint) => Artifact::Regular(canonical_fingerprint(
                DeploymentMode::LinuxHardlink,
                fingerprint,
            )),
            Err(RootError::UnsupportedTarget(reason)) => Artifact::Unsupported(reason),
            Err(_) => Artifact::Unavailable,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Artifact::Absent,
        Err(_) => Artifact::Unavailable,
    }
}

/// A hardlink-session slot on a platform without linked publication. The slot is
/// never read for evidence; the session itself is unsupported metadata.
#[cfg(not(target_os = "linux"))]
fn linked_artifact(_path: &Path) -> Artifact {
    Artifact::Unsupported(UnsupportedReason::Metadata)
}

/// Canonicalize the link count of a hardlink-session fingerprint.
///
/// The sealed working fingerprint is taken before publication, when the stage
/// has one name. Publishing adds the public name, so the same inode is
/// observed with two links; the evidence compares the recorded object, not the
/// alias count. The exact count is proved separately by the linked observation
/// and the stage-alias check, which refuse one link on a published name and any
/// third alias.
fn canonical_fingerprint(mode: DeploymentMode, mut fingerprint: Fingerprint) -> Fingerprint {
    if mode == DeploymentMode::LinuxHardlink {
        if let FileMetadata::Linux { nlink, .. } = &mut fingerprint.metadata {
            *nlink = 1;
        }
    }
    fingerprint
}

fn link_count(metadata: &FileMetadata) -> u64 {
    match metadata {
        FileMetadata::Linux { nlink, .. } => *nlink,
        FileMetadata::Windows { links, .. } => u64::from(*links),
    }
}

fn same_rename_domain(left: &RootIdentity, right: &RootIdentity) -> bool {
    match (left.evidence(), right.evidence()) {
        (
            NativeIdentity::Linux {
                fs_magic: left_magic,
                fs_id: left_id,
                tree_id: left_tree,
                ..
            },
            NativeIdentity::Linux {
                fs_magic: right_magic,
                fs_id: right_id,
                tree_id: right_tree,
                ..
            },
        ) => left_magic == right_magic && left_id == right_id && left_tree == right_tree,
        (
            NativeIdentity::Windows {
                volume_serial: left_volume,
                ..
            },
            NativeIdentity::Windows {
                volume_serial: right_volume,
                ..
            },
        ) => left_volume == right_volume,
        _ => false,
    }
}

fn map_root(error: RootError) -> DeployError {
    match error {
        RootError::TargetUnavailable => DeployError::TargetUnavailable,
        RootError::MissingParent | RootError::AmbiguousName | RootError::OutsideBoundary => {
            DeployError::InvalidPath
        }
        RootError::UnsupportedTarget(_) => DeployError::UnsupportedTarget,
        RootError::Io => DeployError::Io,
    }
}

fn copy_error(error: marduk_platform::effects::CopyError) -> DeployError {
    use marduk_platform::effects::CopyError;
    match error {
        CopyError::DestinationExists => DeployError::RecoveryConflict,
        CopyError::Sharing => DeployError::Io,
        CopyError::Unsupported(_) => DeployError::UnsupportedTarget,
        CopyError::TargetUnavailable => DeployError::TargetUnavailable,
        CopyError::Io => DeployError::Io,
    }
}

fn gate_error(error: GateError) -> DeployError {
    match error {
        GateError::Busy => DeployError::Busy,
        _ => DeployError::TargetUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fingerprint(byte: u8) -> Fingerprint {
        Fingerprint {
            identity: NativeIdentity::Linux {
                fs_magic: 0x0102_1994,
                fs_id: [0; 16],
                tree_id: None,
                ino: u64::from(byte),
                birth: (0, 0),
            },
            len: 1,
            sha256: [byte; 32],
            metadata: FileMetadata::Linux {
                mode: 0o644,
                uid: 0,
                gid: 0,
                mtime: (0, 0),
                nlink: 1,
            },
        }
    }

    #[test]
    fn exchange_reports_a_stage_copy_separately_from_the_retain_slot() {
        let staged = fingerprint(1);
        let expected = fingerprint(2);
        let (stage, retained) = exchange_slots(
            Artifact::Regular(staged.clone()),
            Artifact::Absent,
            Some(&staged),
            Some(&expected),
        );
        assert_eq!(stage, Artifact::Regular(staged));
        assert_eq!(retained, Artifact::Absent);
    }

    #[test]
    fn linux_exchange_aliases_only_the_expected_displaced_object() {
        let staged = fingerprint(1);
        let expected = fingerprint(2);
        let (stage, retained) = exchange_slots(
            Artifact::Regular(expected.clone()),
            Artifact::Absent,
            Some(&staged),
            Some(&expected),
        );
        #[cfg(target_os = "linux")]
        {
            assert_eq!(stage, Artifact::Absent);
            assert_eq!(retained, Artifact::Regular(expected));
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(stage, Artifact::Regular(expected));
            assert_eq!(retained, Artifact::Absent);
        }
    }

    #[test]
    fn unexpected_stage_bytes_are_not_credited_as_the_retained_object() {
        let staged = fingerprint(1);
        let expected = fingerprint(2);
        let changed = fingerprint(3);
        let (stage, retained) = exchange_slots(
            Artifact::Regular(changed.clone()),
            Artifact::Absent,
            Some(&staged),
            Some(&expected),
        );
        #[cfg(target_os = "linux")]
        {
            assert_eq!(stage, Artifact::Regular(changed));
            assert_eq!(retained, Artifact::Absent);
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(stage, Artifact::Regular(changed));
            assert_eq!(retained, Artifact::Absent);
        }
    }

    #[test]
    fn an_occupied_distinct_slot_never_settles_with_an_absent_stage() {
        let staged = fingerprint(1);
        let expected = fingerprint(2);
        let (stage, retained) = exchange_slots(
            Artifact::Absent,
            Artifact::Regular(expected.clone()),
            Some(&staged),
            Some(&expected),
        );
        #[cfg(target_os = "linux")]
        {
            assert_ne!(stage, Artifact::Absent);
            assert_eq!(retained, Artifact::Regular(expected));
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(stage, Artifact::Absent);
            assert_eq!(retained, Artifact::Regular(expected));
        }
    }

    #[test]
    fn unreadable_stage_is_never_reported_as_absent() {
        let staged = fingerprint(1);
        let expected = fingerprint(2);
        let (stage, retained) = exchange_slots(
            Artifact::Unavailable,
            Artifact::Regular(expected.clone()),
            Some(&staged),
            Some(&expected),
        );
        #[cfg(target_os = "linux")]
        {
            assert_eq!(stage, Artifact::Unavailable);
            assert_eq!(retained, Artifact::Regular(expected));
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(stage, Artifact::Unavailable);
            assert_eq!(retained, Artifact::Regular(expected));
        }
    }

    #[cfg(unix)]
    #[test]
    fn source_component_resolves_the_stored_spelling() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("textures")).unwrap();
        fs::write(temp.path().join("textures/winner.dds"), b"staged\n").unwrap();

        let directory = effects::resolve_existing_spelling(temp.path(), "Textures").unwrap();
        assert_eq!(directory, temp.path().join("textures"));
        let source = effects::resolve_existing_spelling(&directory, "Winner.dds").unwrap();
        assert_eq!(source, temp.path().join("textures/winner.dds"));
        assert_eq!(fs::read(&source).unwrap(), b"staged\n");
    }

    #[cfg(unix)]
    #[test]
    fn source_component_refuses_an_exact_spelling_beside_an_alias() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("Textures")).unwrap();
        fs::create_dir(temp.path().join("textures")).unwrap();

        assert_eq!(
            effects::resolve_existing_spelling(temp.path(), "Textures").unwrap_err(),
            RootError::AmbiguousName
        );
    }

    #[cfg(unix)]
    #[test]
    fn source_component_refuses_ambiguous_case_aliases() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("Textures")).unwrap();
        fs::create_dir(temp.path().join("textures")).unwrap();

        assert_eq!(
            effects::resolve_existing_spelling(temp.path(), "TEXTURES").unwrap_err(),
            RootError::AmbiguousName
        );
    }

    #[cfg(unix)]
    #[test]
    fn source_component_refuses_a_missing_component() {
        let temp = tempfile::tempdir().unwrap();

        assert_eq!(
            effects::resolve_existing_spelling(temp.path(), "textures/winner.dds").unwrap_err(),
            RootError::MissingParent
        );
    }

    /// Compile-only assertion for the Windows build: the adapter names every
    /// hardlink helper, so this module fails to compile if a non-Linux target
    /// still references a Linux-only symbol. Each helper answers with a typed
    /// refusal instead of reading the slot.
    #[cfg(not(target_os = "linux"))]
    mod non_linux_hardlink {
        use super::*;

        #[test]
        fn linked_slots_report_unsupported_metadata() {
            let temp = tempfile::tempdir().unwrap();
            let slot = temp.path().join("slot");
            fs::write(&slot, b"bytes\n").unwrap();

            assert_eq!(
                linked_artifact(&slot),
                Artifact::Unsupported(UnsupportedReason::Metadata)
            );
            assert_eq!(
                linked_artifact(&temp.path().join("absent")),
                Artifact::Unsupported(UnsupportedReason::Metadata)
            );
        }

        #[test]
        fn linked_alias_is_never_proved() {
            let temp = tempfile::tempdir().unwrap();
            let slot = temp.path().join("slot");
            fs::write(&slot, b"bytes\n").unwrap();
            let fingerprint = effects::fingerprint_path(&slot).unwrap();

            assert!(!linked_alias(&slot, &fingerprint.identity));
        }
    }
}
