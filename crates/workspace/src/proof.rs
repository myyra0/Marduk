//! Test seams behind one view.
//!
//! Every field here is empty in production. A seam is only meaningful to a
//! witness that has already built the catalog and journal it inspects; an unset
//! field behaves exactly like the live route it replaces.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use marduk_core::deployment::PlanId;
use marduk_core::ids::ProfileRevision;
use marduk_core::targets::RootRole;

use crate::wire::{InstallationScan, Operation, Preview, RestoreResult, WireError};
use crate::{GameTarget, Workspace};

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigWritePoint {
    /// The pending record is committed and output staged; the destination is unchanged.
    BeforePublish,
    /// The checked exchange has published and retained the pre-image; the
    /// retained locator was recorded before publication.
    AfterExchange,
    /// The checked exchange has published and retained the pre-image; no ACK yet.
    BeforeAck,
    /// Restore exchanged the retained original back; the displaced output has
    /// not been acknowledged.
    AfterRestoreExchange,
}

/// Synthetic inputs the proof lane supplies instead of the live user profile.
pub(crate) struct ProofHooks {
    pub(crate) settings_roles: Option<Vec<(String, PathBuf)>>,
    pub(crate) settings: BTreeMap<u64, marduk_platform::steam::SettingsPaths>,
    /// Fail the next live save-back once.
    pub(crate) capture_failure: AtomicBool,
    /// Fail source cleanup for one one-based save-change entry once. The target
    /// is already complete, so the caller reports pending cleanup instead of
    /// rolling it back.
    pub(crate) save_source_removal_failure: Option<u32>,
    /// Run immediately before a public effect.
    pub(crate) before_effect: Option<fn()>,
    /// Run after a relocation copy is verified and before the recorded pointer
    /// is published.
    pub(crate) before_reconfigure_publish: Option<fn()>,
    /// Record resolved folder opens instead of launching a file manager.
    pub(crate) folder_opens: Option<Vec<PathBuf>>,
    /// Fail one one-based local-wizard publication before it writes, so the
    /// witness observes the rollback of the effects already published.
    pub(crate) wizard_effect_failure: Option<u32>,
    /// Fail one one-based local-wizard publication after its rename succeeds and
    /// before the directory sync and destination reread, so the witness observes
    /// that the just-created target is recorded and undone too.
    pub(crate) wizard_post_publish_failure: Option<u32>,
    /// Simulate a process cut after this one-based successful publication.
    pub(crate) wizard_crash_after: Option<u32>,
    /// Stop before the durable record's rename makes it visible, leaving at
    /// most the app-owned temporary file.
    pub(crate) wizard_crash_before_record: bool,
    /// Simulate a process cut after the staged bytes are verified in the
    /// anonymous destination file and before it is linked into place.
    pub(crate) wizard_crash_before_link: Option<u32>,
    /// Fail the next stage removal once, leaving the pending record.
    pub(crate) wizard_stage_removal_failure: bool,
    /// The launch target the proof lane selects instead of the game definition.
    pub(crate) game_target: Option<GameTarget>,
    /// Explicit Steam client roots and evidence for the proof lane.
    pub(crate) steam_clients: Option<Vec<PathBuf>>,
    pub(crate) steam_probe: Option<marduk_platform::steam::SteamProbe>,
    /// Documents roots platform discovery returns for one installation.
    /// `None` means the host route has no such root.
    pub(crate) save_document_roots: BTreeMap<u64, (Option<PathBuf>, Option<PathBuf>)>,
    /// Runs after the pending config write is committed and the output staged.
    pub(crate) config_before_publish: Option<fn() -> std::io::Result<()>>,
    /// Runs immediately after the checked exchange and before the retained
    /// pre-image's identity is recorded.
    pub(crate) config_after_exchange: Option<fn() -> std::io::Result<()>>,
    /// Runs after the checked exchange and before publication is acknowledged.
    pub(crate) config_before_ack: Option<fn() -> std::io::Result<()>>,
    /// Runs after Restore exchanged the retained original back and before ACK.
    pub(crate) config_after_restore_exchange: Option<fn() -> std::io::Result<()>>,
    /// Proof-lane overrides assigning a non-`Data` root role to staged files.
    pub(crate) target_root_overrides: BTreeMap<(u64, String), RootRole>,
    /// The me3 CLI the proof lane spawns instead of the host search.
    pub(crate) me3_program: Option<PathBuf>,
}

impl Default for ProofHooks {
    fn default() -> Self {
        Self {
            settings_roles: None,
            settings: BTreeMap::new(),
            capture_failure: AtomicBool::new(false),
            save_source_removal_failure: None,
            before_effect: None,
            before_reconfigure_publish: None,
            folder_opens: None,
            wizard_effect_failure: None,
            wizard_post_publish_failure: None,
            wizard_crash_after: None,
            wizard_crash_before_record: false,
            wizard_crash_before_link: None,
            wizard_stage_removal_failure: false,
            game_target: None,
            steam_clients: None,
            steam_probe: None,
            save_document_roots: BTreeMap::new(),
            config_before_publish: None,
            config_after_exchange: None,
            config_before_ack: None,
            config_after_restore_exchange: None,
            target_root_overrides: BTreeMap::new(),
            me3_program: None,
        }
    }
}

/// Borrowed view over the proof seams of one [`Workspace`].
pub struct Proof<'a> {
    workspace: &'a mut Workspace,
}

impl<'a> Proof<'a> {
    pub(crate) fn new(workspace: &'a mut Workspace) -> Self {
        Self { workspace }
    }
}

impl Proof<'_> {
    pub fn set_config_write_hook(
        &mut self,
        point: ConfigWritePoint,
        hook: fn() -> std::io::Result<()>,
    ) {
        match point {
            ConfigWritePoint::BeforePublish => {
                self.workspace.proof.config_before_publish = Some(hook);
            }
            ConfigWritePoint::AfterExchange => {
                self.workspace.proof.config_after_exchange = Some(hook);
            }
            ConfigWritePoint::BeforeAck => {
                self.workspace.proof.config_before_ack = Some(hook);
            }
            ConfigWritePoint::AfterRestoreExchange => {
                self.workspace.proof.config_after_restore_exchange = Some(hook);
            }
        }
    }

    /// Synthetic scan with explicit client roots.
    pub fn scan_installations(
        &mut self,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        self.workspace.scan_installations_at(client_roots)
    }

    /// Synthetic scan for one selected title.
    pub fn scan_installations_for(
        &mut self,
        game_key: &str,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        self.workspace
            .scan_installations_for(game_key, client_roots)
    }

    /// Proof-lane preview that bypasses the client availability gate.
    ///
    /// Client deploy and restore are available where the record proves the
    /// composition, but witnesses also need the same catalog, journal and
    /// adapter composition on an unqualified root to check its typed refusals
    /// and recorded answers. The adapter itself refuses an unqualified volume
    /// with a typed error, so this lane cannot simulate a write.
    pub fn preview_deployment(&mut self, revision: ProfileRevision) -> Result<Preview, WireError> {
        // The proof lane keeps the internal Copy primitive for synthetic
        // witnesses. It is not a client route: `deploy_preview` rejects Copy.
        let selected = self.workspace.selected_pair()?;
        let binding = self.workspace.reopen(&selected)?;
        self.workspace.marker_owner(&binding)?;
        self.workspace.preview_plan(
            selected,
            &binding,
            revision,
            marduk_core::deployment::DeploymentMode::Copy,
            crate::ASSETS_ONLY,
        )
    }

    /// Synthetic Apply, see [`Self::preview_deployment`].
    pub fn apply_deployment(&mut self, plan: PlanId) -> Result<Operation, WireError> {
        self.workspace.deploy_apply(plan)
    }

    /// Synthetic Restore, see [`Self::preview_deployment`].
    pub fn restore(&mut self) -> Result<RestoreResult, WireError> {
        self.workspace.restore_generation()
    }

    /// Synthetic restart reconciliation, see [`Self::preview_deployment`].
    pub fn recover_pending(&mut self) -> Result<Option<Operation>, WireError> {
        let selected = self.workspace.selected_pair()?;
        self.workspace.recover_pending(selected.id)
    }

    /// Name the wrapper used by the bound private route. Only the frozen
    /// refusal witnesses call this; a client never supplies a path.
    pub fn set_view_wrapper(&mut self, program: PathBuf) {
        self.workspace.view_wrapper = program;
    }

    /// Supply the settings roles for a synthetic installation. Only the proof
    /// lane calls this; a real client resolves them from its registration.
    pub fn set_settings_roles(&mut self, roles: Vec<(String, PathBuf)>) {
        self.workspace.proof.settings_roles = Some(roles);
    }

    /// Supply the me3 CLI for a synthetic launch. Only the proof lane calls
    /// this; a real client searches `~/.local/bin` and `PATH`.
    pub fn set_me3_program(&mut self, program: PathBuf) {
        self.workspace.proof.me3_program = Some(program);
    }

    /// Supply verified settings directories for one synthetic registration.
    pub fn set_settings_paths(&mut self, installation_id: u64, plugins: PathBuf, ini: PathBuf) {
        self.workspace.proof.settings.insert(
            installation_id,
            marduk_platform::steam::SettingsPaths { plugins, ini },
        );
    }

    /// Fail the next live save-back once.
    pub fn fail_next_capture(&mut self) {
        self.workspace
            .proof
            .capture_failure
            .store(true, Ordering::SeqCst);
    }

    /// Run a hook immediately before a public effect.
    pub fn set_before_effect(&mut self, hook: fn()) {
        self.workspace.proof.before_effect = Some(hook);
    }

    /// Fail source cleanup for one one-based reviewed save-change entry once.
    ///
    /// The verified target is already published, so the witness observes
    /// `cleanup_pending` rather than a rollback of the only complete copy.
    pub fn fail_next_save_source_removal(&mut self, entry: u32) {
        self.workspace.proof.save_source_removal_failure = Some(entry);
    }

    /// Run a hook after the verified relocation copy and before the record is
    /// published. Only the cut witnesses call this.
    pub fn set_before_reconfigure_publish(&mut self, hook: fn()) {
        self.workspace.proof.before_reconfigure_publish = Some(hook);
    }

    /// Record resolved folder opens instead of launching a file manager.
    pub fn record_folder_opens(&mut self) {
        self.workspace.proof.folder_opens = Some(Vec::new());
    }

    /// The paths the proof lane would have opened, in request order.
    pub fn opened_folders(&self) -> Option<&[PathBuf]> {
        self.workspace.proof.folder_opens.as_deref()
    }

    /// Fail one one-based local-wizard publication before it writes. The
    /// executor must still roll back every effect it already published; a
    /// no-op or a skipped file is not a publication.
    pub fn fail_wizard_effect(&mut self, ordinal: u32) {
        self.workspace.proof.wizard_effect_failure = Some(ordinal);
    }

    /// Fail one one-based local-wizard publication after its rename succeeds and
    /// before the directory sync and destination reread. The created target is
    /// already in the rollback journal, so the witness observes it removed with
    /// every earlier effect.
    pub fn fail_wizard_post_publish(&mut self, ordinal: u32) {
        self.workspace.proof.wizard_post_publish_failure = Some(ordinal);
    }

    /// Return an I/O error after this one-based successful publication without undo or cleanup.
    pub fn crash_wizard_after(&mut self, ordinal: u32) {
        self.workspace.proof.wizard_crash_after = Some(ordinal);
    }

    /// Stop before the record rename is visible, leaving only the owned
    /// temporary file and no stage.
    pub fn crash_wizard_before_record(&mut self) {
        self.workspace.proof.wizard_crash_before_record = true;
    }

    /// Stop after the one-based publication's anonymous copy is verified and
    /// before it is linked into the destination, leaving no destination entry.
    pub fn crash_wizard_before_link(&mut self, ordinal: u32) {
        self.workspace.proof.wizard_crash_before_link = Some(ordinal);
    }

    /// Fail the next stage removal once, so the pending record stays and the
    /// session gate is armed.
    pub fn fail_wizard_stage_removal(&mut self) {
        self.workspace.proof.wizard_stage_removal_failure = true;
    }

    /// Select the launch target for a synthetic fixture. Production always uses
    /// the game definition; the proof lane keeps the native route covered with
    /// an inert executable.
    pub fn set_game_target(&mut self, target: GameTarget) {
        self.workspace.proof.game_target = Some(target);
    }

    /// Supply disposable Steam client roots and client evidence for a synthetic
    /// Steam/Proton route. No client request can reach this.
    pub fn set_steam_route_inputs(
        &mut self,
        client_roots: Vec<PathBuf>,
        probe: marduk_platform::steam::SteamProbe,
    ) {
        self.workspace.proof.steam_clients = Some(client_roots);
        self.workspace.proof.steam_probe = Some(probe);
    }

    /// Supply the Documents roots platform discovery resolves for one
    /// installation. Only the proof lane calls this; no client request carries
    /// a root, so the derived location rows stay hermetic.
    pub fn set_save_document_roots(
        &mut self,
        installation_id: u64,
        native_documents: Option<PathBuf>,
        prefix_documents: Option<PathBuf>,
    ) {
        self.workspace
            .proof
            .save_document_roots
            .insert(installation_id, (native_documents, prefix_documents));
    }

    /// Assign a synthetic `RootRole` to one staged `(mod_id, relative)` file
    /// in proof-lane file resolution.
    pub fn set_target_root(&mut self, mod_id: u64, relative: &str, root: RootRole) {
        self.workspace
            .proof
            .target_root_overrides
            .insert((mod_id, relative.to_owned()), root);
    }
}
