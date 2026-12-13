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
use std::path::{Path, PathBuf};

mod archive_view;
mod base64;
mod binary_patch;
mod config_deploy;
mod config_scope;
mod content_edits;
mod deploy;
mod diagnostics;
mod errors;
mod external_launch;
mod file_index;
mod folders;
mod installations;
mod installers;
#[cfg(any(target_os = "linux", windows))]
mod larian_deploy;
mod launch;
#[doc(hidden)]
pub mod optional_actions;
mod outputs;
mod overwrite;
mod previews;
mod profiles;
mod proof;
mod re_engine;
mod requests;
mod saves;
mod selected_definitions;
mod selection;
mod settings;
mod tools;
mod wire;
mod wizards;

pub use config_deploy::{
    ConfigApplied, ConfigBindPreview, ConfigBindRequest, ConfigError, ConfigPreview,
    ConfigPreviewRequest, ConfigProjectPreview, ConfigProjectRequest, ConfigToken,
};
pub use config_scope::GameConfigScope;
pub use content_edits::{
    ContentEdit, ContentEditApplied, ContentEditApplyRequest, ContentEditDisposition,
    ContentEditItem, ContentEditPreview, ContentEditPreviewRequest, ContentEditSkip,
    ContentEditTarget, GroundcoverEditRequest, GroundcoverPanel, GroundcoverView,
    LightFlagReviewRequest,
};
pub use diagnostics::{
    SUPPORT_EXPORT_HISTORY_KEPT, SUPPORT_LOG_HISTORY_KEPT, SUPPORT_LOG_TAIL_BYTES,
    SUPPORT_SNAPSHOT_BYTES, SUPPORT_SNAPSHOTS_KEPT,
};
use errors::*;
pub use external_launch::{
    ExternalLaunchPreview, ExternalLaunchRequest, ExternalLaunchStarted, ExternalPlayError,
    ExternalProgram, external_program_identity,
};
pub use file_index::{
    ArchiveDiagnostic, ArchiveDiagnosticReason, ArchiveInventoryView, ArchiveSource, PackedEntry,
    file_index_view, game_archive_inventory,
};
use installations::reconciliation;
#[cfg(test)]
pub(crate) use installations::retained;
pub use launch::{
    LaunchCleanup, LaunchDiscard, LaunchExecutable, LaunchExecutableArg, LaunchIdArgs,
    LaunchIntent, LaunchPreviewArgs, LaunchProcess, LaunchRecord, LaunchSetting,
};
pub use marduk_games::ConfigCounts;
pub use marduk_storage::profile_groups::{GroupAdoption, GroupAdoptionSource, GroupSettingsStatus};
pub use outputs::{
    OutputConflictChoice, OutputEntry, OutputPromoteTarget, OutputPromoted, OutputPromotionFile,
    OutputPromotionPreview, OutputView,
};
use outputs::{OutputListArgs, OutputPromoteApplyArgs, OutputPromotePreviewArgs};
pub use overwrite::{
    OverwriteAction, OverwriteApplied, OverwriteApplyRequest, OverwriteEntryOutcome,
    OverwriteListRequest, OverwritePreview, OverwritePreviewRequest, OverwriteView,
};
pub use previews::{
    ARCHIVE_PREVIEW_ARCHIVE_BYTES, ARCHIVE_PREVIEW_DIRECTORY_BYTES, ARCHIVE_PREVIEW_ENTRIES,
    ARCHIVE_PREVIEW_MEMBER_BYTES, ARCHIVE_PREVIEW_TOTAL_BYTES, IMAGE_PREVIEW_ENCODED_BYTES,
    IMAGE_PREVIEW_MAX_DIMENSION, IMAGE_PREVIEW_MAX_PIXELS, IMAGE_PREVIEW_SOURCE_BYTES,
    TEXT_PREVIEW_BYTES,
};
#[doc(hidden)]
pub use proof::ConfigWritePoint;
pub use selected_definitions::{
    DefinitionChangeReview, DefinitionInput, DefinitionPin, DefinitionStatus,
};
pub use selection::{Purpose, Selection, SelectionId};
use selection::{SelectionStore, Source, from_arguments};
pub use settings::{
    GroupAdoptionDecision, GroupIniEdit, GroupSettingsChange, GroupSettingsPreview, SortDiagnostic,
    SortProposal, SortRow, SortRule,
};
#[cfg(test)]
pub(crate) use settings::{MAX_PLUGIN_RECORD_BYTES, read_plugin_header};
pub use tools::{AddLaunchTool, LaunchTool};
pub use tools::{ToolApplied, ToolCollision, ToolEnvironment, ToolPlan};
use tools::{ToolApplyArgs, ToolPreviewArgs};
pub use wire::*;
pub use wizards::{
    LocalWizardApplied, LocalWizardArtifactEntry, LocalWizardFile, LocalWizardPlan,
    LocalWizardState,
};
use wizards::{LocalWizardApplyArgs, LocalWizardPreviewArgs};

use marduk_core::deployment::{DeploymentMode, OperationId, Phase, PlanId, StepEvent};
use marduk_core::ids::{MemberId, ProfileId, ProfileRevision};
use marduk_core::import::{ImportId, ImportTarget};
use marduk_core::targets::RelativePath;
use marduk_games::titles;
use marduk_games::{DEFAULT_GAME_KEY, DeployCapability, GameTarget, LaunchCapability, Title};
use marduk_storage::Catalog;
use marduk_storage::operation_journal::OperationJournal;
use marduk_storage::private_views::PrivateViewStore;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(test)]
use marduk_core::recovery::{BackupRef, BackupSlot, StepDirection};
#[cfg(test)]
use marduk_games::skyrim_se;
#[cfg(test)]
use marduk_storage::library::{QuarantineReason, ReconcileReport};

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

/// The built-in catalogue in registration order. It opens no storage, resolves
/// no installation and grants no write authority.
pub fn game_catalog() -> Vec<GameCapabilities> {
    titles::registered_titles()
        .iter()
        .map(GameCapabilities::from)
        .collect()
}

/// Read the catalogue without opening storage. User file refusals are reported
/// on stderr, not sent as installation failures.
pub fn game_catalog_at(app_data: &Path) -> Vec<GameCapabilities> {
    use std::io::Write;

    let catalogue = titles::load_user_catalogue(app_data);
    if !catalogue.issues().is_empty() {
        let mut stderr = std::io::stderr().lock();
        for issue in catalogue.issues() {
            let _ = writeln!(stderr, "games catalogue: {issue}");
        }
    }
    let mut games = game_catalog();
    games.extend(
        catalogue
            .titles()
            .iter()
            .copied()
            .map(GameCapabilities::from),
    );
    games
}

/// Split one `load_user_catalogue` refusal into its file name and reason.
fn catalogue_issue(message: &str) -> CatalogueIssue {
    match message.split_once(": ") {
        Some((file, reason)) => CatalogueIssue {
            file: file.to_owned(),
            reason: reason.to_owned(),
        },
        None => CatalogueIssue {
            file: "games".to_owned(),
            reason: message.to_owned(),
        },
    }
}

/// The modes this platform supports, one per kind of work.
///
/// The status matrix narrows this by the selected title's independent
/// capabilities: a title without file deployment advertises no physical mode,
/// and a title without an in-root executable advertises no managed mode.
///
/// `physical` is the mode `deploy_preview` accepts for Deploy/Restore;
/// `managed` is the route managed Play/tool uses. A missing entry is an
/// explained absence, never a substitute: Copy is not a mode on any platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "modes"))]
pub struct ModeMatrix {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "oneOf:PHYSICAL_MODES"), extend("x-marduk-always" = true))]
    pub physical: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "oneOf:MANAGED_MODES"), extend("x-marduk-always" = true))]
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

/// Which primary launch lane a title declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrimaryLaunch {
    /// An in-root executable run under the managed view.
    Managed,
    /// An external engine program launched against the projected config.
    External,
}

/// The modes one title offers on one host, derived from independent
/// capabilities rather than from the title key or another capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EngineModes {
    pub(crate) physical: Option<String>,
    pub(crate) managed: Option<String>,
    pub(crate) primary_launch: Option<PrimaryLaunch>,
}

impl EngineModes {
    pub(crate) fn matrix(&self) -> ModeMatrix {
        ModeMatrix {
            physical: self.physical.clone(),
            managed: self.managed.clone(),
        }
    }
}

/// Derive file deployment, managed Play and primary launch independently.
///
/// `physical` needs [`DeployCapability::Files`] and a physical route on this
/// host. `managed` needs [`LaunchCapability::InRoot`] and a managed route on
/// this host. A config projection or an external program borrows neither mode,
/// and `primary_launch` names the declared lane so an external program is still
/// a primary route without being a managed one.
pub(crate) fn engine_modes(
    deploy: DeployCapability,
    launch: LaunchCapability,
    platform: Platform,
) -> EngineModes {
    let host = ModeMatrix::for_platform(platform);
    let physical = match deploy {
        DeployCapability::Files => host.physical,
        DeployCapability::Config(_) | DeployCapability::None => None,
    };
    let managed = match launch {
        LaunchCapability::InRoot(_) => host.managed,
        LaunchCapability::ExternalProgram(_) | LaunchCapability::None => None,
    };
    let primary_launch = match launch {
        LaunchCapability::InRoot(_) => Some(PrimaryLaunch::Managed),
        LaunchCapability::ExternalProgram(_) => Some(PrimaryLaunch::External),
        LaunchCapability::None => None,
    };
    EngineModes {
        physical,
        managed,
        primary_launch,
    }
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

impl Workspace {
    /// Resolve a recorded game key against compiled titles, pinned definitions
    /// and user `<app-data>/games/*.json` titles. A non-builtin key never
    /// resolves through a built-in title with a similar name.
    pub(crate) fn game(&self, key: &str) -> Result<&'static Title, WireError> {
        if let Ok(title) = titles::title(key) {
            return Ok(title);
        }
        self.definitions
            .get(key)
            .copied()
            .or_else(|| self.user_catalogue.get(key).copied())
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// Resolve a title eligible for ordinary setup/selection: compiled built-ins
    /// and valid `<app-data>/games/*.json` user catalogue titles, excluding
    /// out-of-band pinned definitions that must go through `setup_with_definition`.
    pub(crate) fn selectable_game(&self, key: &str) -> Result<&'static Title, WireError> {
        if let Ok(title) = titles::title(key) {
            return Ok(title);
        }
        self.user_catalogue_game(key)
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    pub(crate) fn user_catalogue_game(&self, key: &str) -> Option<&'static Title> {
        self.user_catalogue.get(key).copied()
    }
}

/// The registered Steam pair: the library that admitted this installation and
/// the app id its manifest carried. An existing registration never substitutes
/// the title's first declared id.
pub(crate) fn selected_steam(
    selected: &marduk_storage::operation_journal::SelectedInstallation,
) -> Option<(&Path, u32)> {
    selected.steamapps.as_deref().zip(selected.steam_app_id)
}

/// The reviewed INI names of the file-settings route, empty for any other
/// settings capability.
pub(crate) fn ini_files(title: &Title) -> &'static [&'static str] {
    marduk_games::features::ini::files(title.settings()).unwrap_or_default()
}

/// Whether this title's INIs live under the Documents/My Games root. An
/// install-relative INI has names but no resolved Steam settings pair yet.
pub(crate) fn documents_ini(title: &Title) -> bool {
    matches!(title.settings(), marduk_games::SettingsCapability::Ini(_))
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
        self.emit_with_counts(event, false);
    }

    fn emit_with_counts(&mut self, event: StepEvent, counts: bool) {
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
            completed: counts.then_some(event.completed),
            total: counts.then_some(event.total),
        });
    }
}

/// One shared client service over the authoritative catalog and journal.
pub struct Workspace {
    /// Absolute catalog root. Also the owner recorded in the installation's
    /// deployment marker.
    app_data: PathBuf,
    game_catalog: std::sync::OnceLock<Vec<GameCapabilities>>,
    /// User catalogue refusals this workspace read at open, shown as a warning.
    catalogue_issues: Vec<CatalogueIssue>,
    catalog: Catalog,
    journal: OperationJournal,
    views: PrivateViewStore,
    /// The wrapper the Linux bound private route is probed and spawned with.
    view_wrapper: PathBuf,
    /// The bundled USVFS artifact directory the Windows route loads. Only
    /// composition can set it; no client request carries a path.
    usvfs_artifacts: Option<PathBuf>,
    /// Test seams. Empty in production.
    proof: proof::ProofHooks,
    selections: SelectionStore,
    reconciliation: Reconciliation,
    installer_sessions: installers::InstallerSessions,
    /// In-memory preview plans; a preview never writes one.
    plans: profiles::ProfilePlans,
    /// The one current captured-output promotion review, if any.
    output_plan: Option<outputs::OutputPlan>,
    overwrite_plan: Option<overwrite::OverwritePlan>,
    /// Reviewed local tool runs, keyed by plan. A preview writes none.
    tool_plans: std::collections::BTreeMap<u64, tools::ToolRunPlan>,
    /// Reviewed local wizard installs, keyed by plan. A preview writes none.
    wizard_plans: std::collections::BTreeMap<u64, wizards::LocalWizardRunPlan>,
    wizard_recovery_error: Option<WireError>,
    /// The one current installation reconfiguration review, if any.
    reconfigure_plan: Option<installations::ReconfigurePlan>,
    /// Pinned installation definitions this catalog holds, keyed by game key.
    definitions: BTreeMap<String, &'static Title>,
    /// Valid user socket titles loaded from `<app-data>/games/*.json` at open.
    user_catalogue: BTreeMap<String, &'static Title>,
    /// The one current selected-definition review, if any.
    definition_plan: Option<selected_definitions::DefinitionReviewPlan>,
    /// Monotonic review id for selected-definition changes.
    definition_review_seq: u64,
    /// Monotonic selection generation. A definition review is bound to it so a
    /// selection change, even A to B and back, cannot replay a stale review.
    selection_generation: u64,
    file_plan: Option<file_index::FileEditPlan>,
    /// The one current reviewed content-flag batch, if any.
    content_plan: Option<content_edits::ContentPlan>,
    file_edit_error: Option<WireError>,
    /// Last answered preview generation per reviewed inventory.
    preview_generations: previews::PreviewGenerations,
    /// The one current local save-change review, if any.
    save_plan: Option<saves::SavePlan>,
    save_recovery_error: Option<WireError>,
    /// Reviewed support snapshots and the one current export review.
    support: diagnostics::SupportState,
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
        // Refused user files stay non-blocking metadata: valid rows load and the
        // refusal is reported through status instead of a console.
        let loaded_user_catalogue = titles::load_user_catalogue(&app_data);
        let catalogue_issues = loaded_user_catalogue
            .issues()
            .iter()
            .map(|issue| catalogue_issue(issue))
            .collect();
        let definitions = BTreeMap::new();
        let mut user_catalogue = BTreeMap::new();
        for &title in loaded_user_catalogue.titles() {
            if titles::title(title.key()).is_err() {
                user_catalogue.insert(title.key().to_owned(), title);
            }
        }
        let mut catalog = Catalog::open(&app_data).map_err(import_error)?;
        // Reclaim catalog-office leftovers exactly once per open, before any
        // command is served. A failure is the open's failure: a client must
        // never get a workspace whose abandoned imports are unaccounted for,
        // and this path never deletes anything the catalog refused to reclaim.
        let reconciliation = reconciliation(catalog.reconcile().map_err(import_error)?);
        let journal = OperationJournal::open(&app_data).map_err(deploy_error)?;
        let views = PrivateViewStore::open(&app_data).map_err(deploy_error)?;
        let mut workspace = Self {
            app_data,
            game_catalog: std::sync::OnceLock::new(),
            catalogue_issues,
            catalog,
            journal,
            views,
            view_wrapper: PathBuf::from(default_view_wrapper()),
            usvfs_artifacts: None,
            proof: proof::ProofHooks::default(),
            selections: SelectionStore::new(),
            reconciliation,
            installer_sessions: installers::InstallerSessions::default(),
            plans: profiles::ProfilePlans::new(),
            output_plan: None,
            overwrite_plan: None,
            tool_plans: std::collections::BTreeMap::new(),
            wizard_plans: std::collections::BTreeMap::new(),
            wizard_recovery_error: None,
            reconfigure_plan: None,
            definitions,
            user_catalogue,
            definition_plan: None,
            definition_review_seq: 0,
            selection_generation: 0,
            file_plan: None,
            content_plan: None,
            file_edit_error: None,
            preview_generations: previews::PreviewGenerations::default(),
            save_plan: None,
            save_recovery_error: None,
            support: diagnostics::SupportState::default(),
        };
        // Rebuild the admitted view of every recorded pinned definition
        // before any command is served. The stored document is the last
        // known-good route; the source is revalidated separately.
        workspace.load_definitions()?;
        // An interrupted file-edit batch is restored from its recorded
        // pre-images before any command is served.
        let guard = workspace.catalog.lock().map_err(import_error)?;
        workspace.file_edit_error = workspace
            .journal
            .recover_file_edits(&mut workspace.catalog, &guard)
            .err()
            .map(import_error);
        drop(guard);
        // An interrupted save change is revalidated from the journal: a
        // verified target is kept, only a matching source is cleaned, and a
        // changed source stays with its pending cleanup.
        workspace.save_recovery_error = workspace
            .journal
            .recover_save_changes()
            .err()
            .map(saves::save_error);
        workspace.wizard_recovery_error = workspace.recover_local_wizards().err();
        // A cut config publication is settled from its recorded identities
        // before any command is served. An unprovable one stays pending and
        // keeps gating its installation.
        workspace.reconcile_config_writes();
        // Retention is best-effort and never blocks startup.
        diagnostics::prune_session_history(&workspace.app_data);
        Ok(workspace)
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
        self.remember_selection_for(purpose, None, path)
    }

    /// Record a picker result against the title the client selected. Omitting
    /// the key keeps the historical Skyrim default for an ordinary
    /// installation pick; a config picker falls back to the first title that
    /// declares a config deploy route.
    pub fn remember_selection_for(
        &mut self,
        purpose: Purpose,
        game_key: Option<&str>,
        path: PathBuf,
    ) -> Result<SelectionId, WireError> {
        match purpose {
            Purpose::Archive => self.selections.insert_archive(path),
            Purpose::Relocate => Ok(self.selections.insert_relocate(path)),
            Purpose::Installation => {
                self.remember_installation(game_key.unwrap_or(DEFAULT_GAME_KEY), purpose, path)
            }
            Purpose::ConfigInstallation => {
                let key = game_key
                    .or_else(|| {
                        titles::registered_titles()
                            .iter()
                            .find(|title| matches!(title.deploy(), DeployCapability::Config(_)))
                            .map(Title::key)
                    })
                    .ok_or_else(|| WireError::new(Code::UnsupportedTarget))?;
                self.remember_installation(key, purpose, path)
            }
            Purpose::GameConfig | Purpose::ExternalProgram => {
                self.selections.insert_picked_file(purpose, path)
            }
        }
    }

    /// Bind one picked installation against an exact game layout now, so
    /// consumption re-proves the same identity pair. The locator is made
    /// absolute but never resolved: the native binder must see and refuse a
    /// redirected picker root.
    fn remember_installation(
        &mut self,
        game_key: &str,
        purpose: Purpose,
        path: PathBuf,
    ) -> Result<SelectionId, WireError> {
        let resolved = std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let title = self.selectable_game(game_key)?;
        if !title.admits_manual_selection() {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let layout = *title.layout();
        let binding = marduk_platform::bind_installation(&resolved, &layout).map_err(root_error)?;
        let (installation, data) = binding.identities();
        self.selections.insert_installation_as(
            purpose,
            game_key,
            resolved,
            installation.clone(),
            data.clone(),
            None,
        )
    }

    /// Dispatch one request. One result per invocation.
    pub fn dispatch(&mut self, request: Request) -> Envelope<Value> {
        let op = request.op;
        let result = if request.args.is_object() {
            self.handle(request)
        } else {
            Err(WireError::new(Code::InvalidRequest))
        };
        match result {
            Ok(result) => {
                self.record_session_entry(op, "ok");
                Envelope::ok(result)
            }
            Err(error) => {
                self.record_session_entry(op, error.code.as_str());
                Envelope::error(error)
            }
        }
    }

    /// Dispatch one write request with an ordered progress sink.
    ///
    /// Deployment, restore and file-edit writes stream ordered hints.
    pub fn dispatch_streaming(
        &mut self,
        request: Request,
        progress: impl FnMut(Progress),
    ) -> Envelope<Value> {
        let op = request.op;
        let result = if request.args.is_object() {
            match request.op {
                Op::DeployApply => decode::<DeployApplyArgs>(request.args).and_then(|args| {
                    let plan = PlanId::try_from_u64(parse_id(&args.plan_id)?)
                        .map_err(|_| WireError::new(Code::InvalidRequest))?;
                    json(self.deploy_apply_with_progress(plan, progress)?)
                }),
                Op::Restore => decode::<InstallationArgs>(request.args).and_then(|args| {
                    let installation = parse_id(&args.installation_id)?;
                    json(self.restore_with_progress(installation, progress)?)
                }),
                Op::FileMutationApply => {
                    decode::<FileMutationApplyRequest>(request.args).and_then(|args| {
                        let mut feed = ProgressFeed::new(progress);
                        json(self.file_mutation_apply(args, |event| {
                            feed.emit_with_counts(event, true)
                        })?)
                    })
                }
                _ => Err(WireError::new(Code::InvalidRequest)),
            }
        } else {
            Err(WireError::new(Code::InvalidRequest))
        };
        match result {
            Ok(result) => {
                self.record_session_entry(op, "ok");
                Envelope::ok(result)
            }
            Err(error) => {
                self.record_session_entry(op, error.code.as_str());
                Envelope::error(error)
            }
        }
    }

    /// Append the request's wire name and its outcome. Arguments never reach
    /// the log. A clear is not logged because its postcondition is that the
    /// active writer stays byte-identical, a successful inventory read is not
    /// logged because a preview flow treats that read as non-writing, an
    /// export preview writes nothing and must leave the reviewed log unchanged,
    /// and the export-history read touches no filesystem at all.
    fn record_session_entry(&self, op: Op, outcome: &str) {
        if op == Op::SupportClear
            || op == Op::SupportExportPreview
            || op == Op::SupportExports
            || (op == Op::FileIndex && outcome == "ok")
        {
            return;
        }
        if let Ok(Value::String(name)) = serde_json::to_value(op) {
            diagnostics::record_session_log(&self.app_data, &name, outcome);
        }
    }

    fn handle(&mut self, request: Request) -> Result<Value, WireError> {
        match request.op {
            Op::Setup => {
                let args: SetupArgs = decode(request.args)?;
                let (selection, steam_library, game_key) = args.selection()?;
                let selected =
                    self.setup(selection, steam_library.as_deref(), game_key.as_deref())?;
                json(self.status_from(Some(selected))?)
            }
            Op::Status => {
                let _: NoArgs = decode(request.args)?;
                json(self.status()?)
            }
            Op::Games => {
                let _: NoArgs = decode(request.args)?;
                json(
                    self.game_catalog
                        .get_or_init(|| game_catalog_at(&self.app_data)),
                )
            }
            Op::ScanInstallations => {
                let args: ScanInstallationsArgs = decode(request.args)?;
                let game_key = args.game_key.as_deref().unwrap_or(DEFAULT_GAME_KEY);
                let roots = marduk_platform::steam::client_roots();
                Ok(json(self.scan_installations_for(game_key, &roots)?)?)
            }
            Op::ListInstallations => {
                let _: NoArgs = decode(request.args)?;
                Ok(json(self.list_installations()?)?)
            }
            Op::SelectInstallation => {
                let args: SelectInstallationArgs = decode(request.args)?;
                let id = parse_id(&args.installation_id)?;
                let selected = self.select_installation(id)?;
                json(self.status_from(Some(selected))?)
            }
            Op::GameReconfigurePreview => {
                let args: installations::ReconfigurePreviewArgs = decode(request.args)?;
                Ok(json(self.reconfigure_preview(args)?)?)
            }
            Op::GameReconfigureApply => {
                let args: installations::ReconfigureApplyArgs = decode(request.args)?;
                Ok(json(self.reconfigure_apply(args)?)?)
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
                let view = self.profile_result(profile)?;
                self.profile_view_value(view)
            }
            Op::SelectProfile => {
                let args: SelectProfileArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                let profile = parse_id(&args.profile_id)?;
                let view = self.select_profile(installation, profile)?;
                self.profile_view_value(view)
            }
            Op::CreateProfile => {
                let args: CreateProfileArgs = decode(request.args)?;
                let installation = parse_id(&args.installation_id)?;
                let view = self.create_profile(installation, &args.name)?;
                self.profile_view_value(view)
            }
            Op::CopyProfile => {
                let args: CopyProfileArgs = decode(request.args)?;
                let profile = parse_id(&args.profile_id)?;
                let view = self.copy_profile(profile, &args.name)?;
                self.profile_view_value(view)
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
                let view = self.edit_modlist(profile, &args.at, args.edit)?;
                self.profile_view_value(view)
            }
            Op::GroupPreview => json(self.group_preview(decode(request.args)?)?),
            Op::GroupApply => json(self.group_apply(decode(request.args)?)?),
            Op::ProfileTransferPreview => {
                json(self.profile_transfer_preview(decode(request.args)?)?)
            }
            Op::ProfileTransferApply => json(self.profile_transfer_apply(decode(request.args)?)?),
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
                self.ensure_selected_profile_not_group()?;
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
            Op::LaunchList => {
                let args: launch::LaunchListArgs = decode(request.args)?;
                Ok(json(self.launch_list(args)?)?)
            }
            Op::LaunchCleanup => {
                let args: LaunchIdArgs = decode(request.args)?;
                Ok(json(self.launch_cleanup(args)?)?)
            }
            Op::LaunchDiscard => {
                let args: LaunchIdArgs = decode(request.args)?;
                Ok(json(self.launch_discard(args)?)?)
            }
            Op::LaunchTools => {
                let args: InstallationArgs = decode(request.args)?;
                Ok(json(self.launch_tools(parse_id(&args.installation_id)?)?)?)
            }
            Op::LaunchToolAdd => Ok(json(self.add_launch_tool(decode(request.args)?)?)?),
            Op::OutputList => {
                let args: OutputListArgs = decode(request.args)?;
                Ok(json(self.output_list(args)?)?)
            }
            Op::OutputPromotePreview => {
                let args: OutputPromotePreviewArgs = decode(request.args)?;
                Ok(json(self.output_promote_preview(args)?)?)
            }
            Op::OutputPromoteApply => {
                let args: OutputPromoteApplyArgs = decode(request.args)?;
                Ok(json(self.output_promote_apply(args)?)?)
            }
            Op::OverwriteList => Ok(json(self.overwrite_list(decode(request.args)?)?)?),
            Op::OverwriteChangePreview => {
                Ok(json(self.overwrite_change_preview(decode(request.args)?)?)?)
            }
            Op::OverwriteChangeApply => {
                Ok(json(self.overwrite_change_apply(decode(request.args)?)?)?)
            }
            Op::ToolPreview => {
                self.ensure_selected_profile_not_group()?;
                let args: ToolPreviewArgs = decode(request.args)?;
                Ok(json(self.tool_preview(args)?)?)
            }
            Op::ToolApply => {
                let args: ToolApplyArgs = decode(request.args)?;
                Ok(json(self.tool_apply(args)?)?)
            }
            Op::LocalWizardPreview => {
                self.ensure_selected_profile_not_group()?;
                let args: LocalWizardPreviewArgs = decode(request.args)?;
                Ok(json(self.local_wizard_preview(args)?)?)
            }
            Op::LocalWizardApply => {
                let args: LocalWizardApplyArgs = decode(request.args)?;
                Ok(json(self.local_wizard_apply(args)?)?)
            }
            Op::InstallerOpen => installers::open(self, request.args),
            Op::InstallerGet => installers::get(self, request.args),
            Op::InstallerUpdate => installers::update(self, request.args),
            Op::InstallerResume => installers::resume(self, request.args),
            Op::InstallerPreview => installers::preview(self, request.args),
            Op::InstallerApply => installers::apply(self, request.args),
            Op::InstallerClose => installers::close(self, request.args),
            Op::ArchiveView => json(self.archive_view(decode(request.args)?)?),
            Op::LightFlagsPreview => json(self.preview_light_flags(decode(request.args)?)?),
            Op::LightFlagsApply => json(self.content_edit_apply(decode(request.args)?)?),
            Op::GroundcoverView => {
                let args: FileIndexRequest = decode(request.args)?;
                json(self.groundcover_panel(
                    parse_id(&args.installation_id)?,
                    parse_id(&args.profile_id)?,
                )?)
            }
            Op::GroundcoverEdit => {
                let args: content_edits::ScopedGroundcoverEdit = decode(request.args)?;
                self.require_groundcover_scope(
                    parse_id(&args.installation_id)?,
                    parse_id(&args.request.profile_id)?,
                )?;
                json(self.groundcover_edit(args.request)?)
            }
            Op::FileIndex => json(self.file_index(decode(request.args)?)?),
            Op::FileMapExport => json(self.file_map_export(decode(request.args)?)?),
            Op::FileMutationPreview => json(self.file_mutation_preview(decode(request.args)?)?),
            Op::FileMutationApply => json(self.file_mutation_apply(decode(request.args)?, |_| {})?),
            Op::FilePreview => json(self.file_preview(decode(request.args)?)?),
            Op::SaveLocations => json(self.save_locations(decode(request.args)?)?),
            Op::SaveEntries => json(self.save_entries(decode(request.args)?)?),
            Op::SaveChangePreview => json(self.save_change_preview(decode(request.args)?)?),
            Op::SaveChangeApply => json(self.save_change_apply(decode(request.args)?)?),
            Op::OpenFolder => {
                let args: OpenFolderArgs = decode(request.args)?;
                Ok(json(self.open_folder(args)?)?)
            }
            Op::SupportSnapshot => {
                let _: NoArgs = decode(request.args)?;
                Ok(json(self.support_snapshot()?)?)
            }
            Op::SupportExportPreview => {
                let args: SupportExportPreviewRequest = decode(request.args)?;
                Ok(json(self.support_export_preview(args)?)?)
            }
            Op::SupportExportApply => {
                let args: SupportExportApplyRequest = decode(request.args)?;
                Ok(json(self.support_export_apply(args)?)?)
            }
            Op::SupportExports => {
                let _: NoArgs = decode(request.args)?;
                Ok(json(self.support_exports()?)?)
            }
            Op::SupportClear => {
                let _: NoArgs = decode(request.args)?;
                Ok(json(self.support_clear()?)?)
            }
        }
    }

    /// Borrow the proof seams. Only tests call this.
    #[doc(hidden)]
    pub fn proof(&mut self) -> proof::Proof<'_> {
        proof::Proof::new(self)
    }

    /// Bind the bundled USVFS artifact directory for Windows private launches.
    ///
    /// Composition calls this with `resource_dir()/resources/usvfs`; the proof
    /// lane calls it with the same packaged directory. No request field can set
    /// it, so a client cannot redirect the loaded runtime.
    pub fn set_usvfs_artifacts(&mut self, directory: PathBuf) {
        self.usvfs_artifacts = Some(directory);
    }

    /// Serialize a profile view. `profile.revision` mirrors the profile token a
    /// publication receipt carries, so a client can compare both without a
    /// second read; the header's own document token stays in `profile.at`.
    fn profile_view_value(&mut self, view: ProfileView) -> Result<Value, WireError> {
        let profile = parse_id(&view.profile.id)?;
        let revision = Value::String(
            self.catalog
                .profile_token(ProfileId::new(profile))
                .map_err(import_error)?
                .to_hex(),
        );
        let mut value = json(view)?;
        if let Some(header) = value.get_mut("profile").and_then(Value::as_object_mut) {
            header.insert("revision".to_owned(), revision);
        }
        Ok(value)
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
    #[serde(default)]
    game_key: Option<String>,
}

impl SetupArgs {
    fn selection(&self) -> Result<(Selection, Option<PathBuf>, Option<String>), WireError> {
        let steam_library = match &self.steam_library {
            Some(path) if path.is_empty() => return Err(WireError::new(Code::InvalidRequest)),
            Some(path) => Some(PathBuf::from(path)),
            None => None,
        };
        let selection = from_arguments(self.game_dir.as_deref(), self.selection_id.as_deref())?;
        // The desktop route carries its reviewed game key on the one-use handle
        // and refuses a library. An explicit key is accepted only to check the
        // caller's selected title against that handle; setup refuses a mismatch.
        if matches!(selection, Selection::Desktop(_)) && steam_library.is_some() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        Ok((selection, steam_library, self.game_key.clone()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScanInstallationsArgs {
    #[serde(default)]
    game_key: Option<String>,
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
        from_arguments(self.archive.as_deref(), self.selection_id.as_deref())
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ImportTargetArgs {
    Append {
        name: String,
        before_member_id: Option<String>,
    },
    Replace {
        member_id: String,
    },
}

impl ImportTargetArgs {
    fn into_target(self) -> Result<ImportTarget, WireError> {
        match self {
            Self::Append {
                name,
                before_member_id: None,
            } => Ok(ImportTarget::Append { display_name: name }),
            Self::Append {
                name,
                before_member_id: Some(anchor),
            } => Ok(ImportTarget::InsertBefore {
                display_name: name,
                anchor: MemberId::new(parse_id(&anchor)?),
            }),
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
        from_arguments(self.archive.as_deref(), self.selection_id.as_deref())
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

pub(crate) fn decode<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, WireError> {
    serde_json::from_value(args).map_err(|_| WireError::new(Code::InvalidRequest))
}

fn json<T: Serialize>(value: T) -> Result<Value, WireError> {
    serde_json::to_value(value).map_err(|_| WireError::new(Code::Storage))
}

fn decimal(value: u64) -> String {
    value.to_string()
}

/// Join a reviewed relative path below a resolved root. The relative path is
/// parsed again so no caller can smuggle an absolute or parent component.
pub(crate) fn join_relative(base: &Path, relative: &str) -> Result<PathBuf, WireError> {
    let relative = RelativePath::parse(relative).map_err(|_| WireError::new(Code::InvalidPath))?;
    let mut path = base.to_path_buf();
    for component in relative.as_str().split('/') {
        path.push(component);
    }
    Ok(path)
}

/// One path as its exact wire spelling. A non-UTF-8 path is a typed refusal.
pub(crate) fn text(path: &Path) -> Result<String, WireError> {
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| WireError::new(Code::InvalidPath))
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

    fn linux(deploy: DeployCapability, launch: LaunchCapability) -> EngineModes {
        engine_modes(deploy, launch, Platform::Linux)
    }

    fn tokens(modes: &EngineModes) -> (Option<&str>, Option<&str>, Option<PrimaryLaunch>) {
        (
            modes.physical.as_deref(),
            modes.managed.as_deref(),
            modes.primary_launch,
        )
    }

    #[test]
    fn setup_arguments_keep_their_library_rules() {
        let setup =
            |game_dir: Option<&str>, selection_id: Option<&str>, steam_library: Option<&str>| {
                SetupArgs {
                    game_dir: game_dir.map(str::to_owned),
                    selection_id: selection_id.map(str::to_owned),
                    steam_library: steam_library.map(str::to_owned),
                    game_key: Some("morrowind".to_owned()),
                }
                .selection()
            };

        let (selection, library, game_key) =
            setup(Some("/games/morrowind"), None, Some("/steam")).unwrap();
        assert_eq!(
            selection,
            Selection::CliPath(PathBuf::from("/games/morrowind"))
        );
        assert_eq!(library, Some(PathBuf::from("/steam")));
        assert_eq!(game_key.as_deref(), Some("morrowind"));

        let (selection, library, game_key) = setup(Some("/games/morrowind"), None, None).unwrap();
        assert_eq!(
            selection,
            Selection::CliPath(PathBuf::from("/games/morrowind"))
        );
        assert_eq!(library, None);
        assert_eq!(game_key.as_deref(), Some("morrowind"));

        let (selection, library, game_key) = setup(None, Some("5"), None).unwrap();
        assert_eq!(
            selection,
            Selection::Desktop(SelectionId::parse("5").unwrap())
        );
        assert_eq!(library, None);
        assert_eq!(game_key.as_deref(), Some("morrowind"));

        for (game_dir, selection_id, steam_library) in [
            (None, Some("5"), Some("/steam")),
            (Some(""), None, Some("/steam")),
            (Some("/games/morrowind"), Some("5"), None),
            (Some("/games/morrowind"), None, Some("")),
            (None, None, None),
        ] {
            assert_eq!(
                setup(game_dir, selection_id, steam_library).unwrap_err(),
                WireError::new(Code::InvalidRequest),
                "{game_dir:?} {selection_id:?} {steam_library:?}"
            );
        }
    }

    #[test]
    fn engine_modes_derive_each_lane_from_its_own_capability() {
        let files = DeployCapability::Files;
        let in_root = LaunchCapability::InRoot("game");
        let openmw = titles::title("morrowind_openmw").unwrap();
        let config = openmw.deploy();
        let external = openmw.launch();

        assert_eq!(
            tokens(&linux(files, LaunchCapability::None)),
            (Some(LINUX_HARDLINK), None, None),
            "file deployment without an in-root executable has no managed mode"
        );
        assert_eq!(
            tokens(&linux(config, in_root)),
            (None, Some(LINUX_PRIVATE_VIEW), Some(PrimaryLaunch::Managed)),
            "a managed launch does not require file deployment"
        );
        assert_eq!(
            tokens(&linux(DeployCapability::None, in_root)),
            (None, Some(LINUX_PRIVATE_VIEW), Some(PrimaryLaunch::Managed)),
            "a managed launch does not require any deployment capability"
        );
        assert_eq!(
            tokens(&linux(files, in_root)),
            (
                Some(LINUX_HARDLINK),
                Some(LINUX_PRIVATE_VIEW),
                Some(PrimaryLaunch::Managed)
            ),
            "both independent lanes are advertised"
        );
        assert_eq!(
            tokens(&linux(config, external)),
            (None, None, Some(PrimaryLaunch::External)),
            "an external program is a primary launch, not a managed one"
        );
        assert_eq!(
            tokens(&linux(DeployCapability::None, LaunchCapability::None)),
            (None, None, None),
            "neither capability advertises a mode"
        );

        assert_eq!(
            tokens(&engine_modes(files, in_root, Platform::Windows)),
            (None, Some(WINDOWS_USVFS), Some(PrimaryLaunch::Managed)),
            "Windows keeps only its managed USVFS route"
        );
    }

    #[test]
    fn builtin_titles_keep_their_frozen_mode_outcomes() {
        let skyrim = titles::title("skyrim_se").unwrap();
        let skyrim_modes = engine_modes(skyrim.deploy(), skyrim.launch(), Platform::Linux);
        assert_eq!(
            tokens(&skyrim_modes),
            (
                Some(LINUX_HARDLINK),
                Some(LINUX_PRIVATE_VIEW),
                Some(PrimaryLaunch::Managed)
            )
        );

        let openmw = titles::title("morrowind_openmw").unwrap();
        let openmw_modes = engine_modes(openmw.deploy(), openmw.launch(), Platform::Linux);
        assert_eq!(
            tokens(&openmw_modes),
            (None, None, Some(PrimaryLaunch::External)),
            "the config/external route advertises neither deploy nor managed Play"
        );
        assert_eq!(
            openmw_modes.matrix(),
            ModeMatrix {
                physical: None,
                managed: None,
            }
        );
    }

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
            Code::ToolFailed,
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
            ("games.json", ok(game_catalog())),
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
            ("preview-mixed-root.json", ok(mixed_root_preview_fixture())),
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
            unresolved_launches: Vec::new(),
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
            // Empty so the shared fixture never shows a transfer section or a
            // catalogue warning to UI tests that did not ask for one.
            catalogue_issues: Vec::new(),
            pending_transfers: Vec::new(),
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
                revision: "00".repeat(32),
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
                revision: "11".repeat(32),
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
            kind: None,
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
            kind: None,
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
            completed: None,
            total: None,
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
            overwrite_files: Vec::new(),
            plugins: None,
            ini: Vec::new(),
            user_data: Vec::new(),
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

    fn mixed_root_preview_fixture() -> Preview {
        let mut preview = preview_fixture();
        preview.blockers.clear();
        preview.files.push(PreviewFile {
            target: Target {
                role: Role::GameRoot,
                path: "extras/loader.toml".to_owned(),
            },
            winner: LARGE_C.to_owned(),
            candidates: vec![LARGE_C.to_owned()],
            needs_backup: false,
        });
        preview
    }

    #[test]
    fn mixed_root_preview_has_exact_review_reasons() {
        use marduk_core::{
            ids::ModId,
            profiles::{ProfileMember, ProfileSnapshot},
            resolve::{ResolvedInputs, RouteReason, resolve_files},
            targets::{RelativePath, RootRole, TargetFile},
        };

        let mod_id = ModId::new(1);
        let profile = ProfileSnapshot {
            id: ProfileId::new(1),
            revision: ProfileRevision::parse_hex(REVISION).unwrap(),
            members: vec![ProfileMember {
                id: MemberId::new(1),
                mod_id,
                enabled: true,
            }],
        };
        let claims = [
            (RootRole::Data, "textures/winner.dds"),
            (RootRole::GameRoot, "extras/loader.toml"),
        ]
        .map(|(root, path)| TargetFile {
            root,
            relative: RelativePath::parse(path).unwrap(),
        });
        let resolved = resolve_files(
            &profile,
            &ResolvedInputs {
                manifests: [(mod_id, claims.to_vec())].into(),
                inventory: None,
            },
        )
        .unwrap();
        let (_, routes) = crate::deploy::library_routes(&resolved);
        let reasons: Vec<_> = routes
            .iter()
            .map(|route| {
                (
                    route.target.root,
                    route.target.relative.as_str(),
                    route.reason,
                )
            })
            .collect();
        assert_eq!(
            reasons,
            [
                (RootRole::Data, "textures/winner.dds", RouteReason::ModFile),
                (
                    RootRole::GameRoot,
                    "extras/loader.toml",
                    RouteReason::ReviewedGameRootFile,
                ),
            ]
        );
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

    #[test]
    fn status_serializes_receipts_and_catalogue_issues_from_the_struct() {
        let mut seeded = status_fixture();
        seeded.catalogue_issues = vec![CatalogueIssue {
            file: "broken.json".to_owned(),
            reason: "expected value at line 1 column 3".to_owned(),
        }];
        seeded.pending_transfers = vec![PendingProfileTransfer {
            source_profile_id: LARGE_B.to_owned(),
            source_member_id: LARGE_C.to_owned(),
            source_revision: REVISION.to_owned(),
            target_profile_id: LARGE_E.to_owned(),
            target_member_id: LARGE_F.to_owned(),
            target_mod_id: LARGE_G.to_owned(),
        }];
        let value = serde_json::to_value(&seeded).unwrap();
        assert_eq!(
            value["pendingTransfers"],
            serde_json::to_value(&seeded.pending_transfers).unwrap()
        );
        assert_eq!(
            value["catalogueIssues"],
            serde_json::to_value(&seeded.catalogue_issues).unwrap()
        );
        let decoded: WorkspaceStatus = serde_json::from_value(value).unwrap();
        assert_eq!(decoded.pending_transfers.len(), 1);
        assert_eq!(decoded.catalogue_issues.len(), 1);
        assert_eq!(decoded.pending_transfers, seeded.pending_transfers);
        assert_eq!(decoded.catalogue_issues, seeded.catalogue_issues);
    }
}
