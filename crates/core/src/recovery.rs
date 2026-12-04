//! Portable recovery vocabulary and restart reconciliation.
//!
//! This module decides what to do from persisted operation phases and durable
//! observations. Native effects arrive through [`CopyEffects`]; no OS error or
//! path is interpreted here.

use crate::deployment::{
    BoundTarget, DeployError, DeploymentPlan, FileIntent, GenerationId, OperationId, OperationKind,
    OperationStatus, Phase, PlanId, PreState, SettingsDigest, SettingsRecord, SettingsRoots,
};
use crate::ids::{ProfileId, ProfileRevision};
use crate::root_identity::{Fingerprint, RootError, RootIdentity, UnsupportedReason};
use crate::targets::RootRole;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StepDirection {
    Forward,
    Undo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BackupSlot {
    Original,
    Step,
    Displaced,
    AlternateDisplaced,
    StageDisplaced,
}

/// Opaque operation-owned backup reference. It never resolves a caller string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BackupRef {
    operation: OperationId,
    ordinal: u32,
    direction: StepDirection,
    slot: BackupSlot,
}

impl BackupRef {
    pub fn from_record(
        operation: OperationId,
        ordinal: u32,
        direction: StepDirection,
        slot: BackupSlot,
    ) -> Self {
        Self {
            operation,
            ordinal,
            direction,
            slot,
        }
    }

    pub fn operation(self) -> OperationId {
        self.operation
    }

    pub fn ordinal(self) -> u32 {
        self.ordinal
    }

    pub fn direction(self) -> StepDirection {
        self.direction
    }

    pub fn slot(self) -> BackupSlot {
        self.slot
    }
}

/// Opaque operation-owned staged-output reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StageRef {
    operation: OperationId,
    ordinal: u32,
    direction: StepDirection,
}

impl StageRef {
    pub fn from_record(operation: OperationId, ordinal: u32, direction: StepDirection) -> Self {
        Self {
            operation,
            ordinal,
            direction,
        }
    }

    pub fn operation(self) -> OperationId {
        self.operation
    }

    pub fn ordinal(self) -> u32 {
        self.ordinal
    }

    pub fn direction(self) -> StepDirection {
        self.direction
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreImage {
    pub observation: PreState,
    pub backup: Option<BackupRef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepOutput {
    Source(crate::deployment::SourceRef),
    Original(BackupRef),
    Absent,
    /// A reviewed settings payload. The operation-owned stage holds the exact
    /// bytes; this only records their content identity.
    Settings(SettingsDigest),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepSpec {
    pub target: BoundTarget,
    pub original: PreImage,
    pub pre: PreState,
    pub output: StepOutput,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedStep {
    pub op: OperationId,
    pub ordinal: u32,
    pub direction: StepDirection,
    /// The publication method this step was prepared under. It is sealed with
    /// the step so a restart classifies evidence exactly as the live session
    /// did, including the retained second link of a hardlink publication.
    pub mode: crate::deployment::DeploymentMode,
    pub spec: StepSpec,
    pub step_pre: PreImage,
    pub staged: Option<(StageRef, Fingerprint)>,
    pub retain: BackupRef,
}

impl PreparedStep {
    /// The deterministic alternate detection slot. It is never a publication
    /// destination; recovery only inspects it so evidence found there can be
    /// reported. Its identity is derived from the sealed step.
    pub fn alternate_displacement(&self) -> BackupRef {
        BackupRef::from_record(
            self.op,
            self.ordinal,
            self.direction,
            BackupSlot::AlternateDisplaced,
        )
    }

    pub fn stage_displacement(&self) -> Option<BackupRef> {
        let (stage, _) = self.staged.as_ref()?;
        matches!(self.spec.pre, PreState::Regular(_)).then(|| {
            BackupRef::from_record(
                stage.operation(),
                stage.ordinal(),
                stage.direction(),
                BackupSlot::StageDisplaced,
            )
        })
    }

    /// Whether the recorded pre-image is a previous publication rather than
    /// this step's unmanaged original.
    ///
    /// An undo or restore step starts from the managed public name, which the
    /// game may edit in place without changing its inode; its pre-state is
    /// compared by identity. A forward deploy step starts from the unmanaged
    /// original, which is sealed exactly and compared exactly.
    pub fn pre_is_publication(&self) -> bool {
        self.direction == StepDirection::Undo || self.spec.pre != self.spec.original.observation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepPhase {
    Ready,
    Attempting,
    Applied,
    UndoAttempting,
    Undone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    Absent,
    Regular(Fingerprint),
    Unavailable(RootError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Artifact {
    Absent,
    Regular(Fingerprint),
    Unsupported(UnsupportedReason),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub target: Observation,
    pub stage: Artifact,
    pub retained: Artifact,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectOutcome {
    Observed(Evidence),
    Displaced { evidence: Evidence, at: BackupRef },
    Conflict(Evidence),
    Unavailable(RootError),
    Ambiguous(Evidence),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarrierOutcome {
    Durable(Evidence),
    Unavailable(RootError),
    Ambiguous(Evidence),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterruptedExchange {
    Complete,
    Revert,
}

/// Checked native effect seam. Handles stay in the adapter's lease-scoped
/// session; core supplies only prepared intents and owns no native path.
pub trait CopyEffects {
    fn observe(&mut self, target: &BoundTarget) -> Observation;
    /// Observe a sealed step's target with the alias set that step published.
    /// The default is the generic observation for ports without linked names.
    fn observe_step(&mut self, step: &PreparedStep) -> Observation {
        self.observe(&step.spec.target)
    }
    /// Release the operation-owned working link that a completed step left on
    /// its published inode, when the adapter keeps one. Best effort after the
    /// operation is final: a failure is a residual, never a rollback.
    fn reclaim_working_link(&mut self, _step: &PreparedStep) {}
    fn prepare(
        &mut self,
        op: OperationId,
        ordinal: u32,
        direction: StepDirection,
        intent: &StepSpec,
        settings: Option<&[u8]>,
    ) -> Result<PreparedStep, DeployError>;
    fn publish_new_absent(&mut self, target: &BoundTarget, staged: StageRef) -> EffectOutcome;
    fn replace_existing_retain_displaced(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        staged: StageRef,
        retain: BackupRef,
    ) -> EffectOutcome;
    fn resume_interrupted_exchange(
        &mut self,
        step: &PreparedStep,
        _action: InterruptedExchange,
    ) -> EffectOutcome {
        EffectOutcome::Conflict(self.inspect_step(step))
    }
    fn detach_existing_retain(
        &mut self,
        target: &BoundTarget,
        expected: &Fingerprint,
        retain: BackupRef,
    ) -> EffectOutcome;
    fn inspect_step(&mut self, step: &PreparedStep) -> Evidence;
    /// Inspect the second reserved slot. The default is only for ports that
    /// never write to an alternate slot.
    fn inspect_alternate_displacement(&mut self, _step: &PreparedStep) -> Artifact {
        Artifact::Absent
    }
    /// Inspect a physical exchange stage separately from normalized evidence,
    /// which may carry a valid retention alias or a canonical-slot obstruction.
    fn inspect_stage_displacement(
        &mut self,
        _step: &PreparedStep,
        _evidence: &Evidence,
    ) -> Option<Artifact> {
        None
    }
    fn durability_barrier(&mut self, step: &PreparedStep, observed: &Evidence) -> BarrierOutcome;
    /// Verify a durable pre-image without creating a stage or touching a target.
    fn validate_backup(&mut self, at: BackupRef, expected: &Fingerprint)
        -> Result<(), DeployError>;
    /// Verify a pre-image with the target context that selects a settings slot
    /// instead of an installation-owned one. Ports without settings roles keep
    /// the generic check.
    fn validate_backup_for(
        &mut self,
        _target: &BoundTarget,
        at: BackupRef,
        expected: &Fingerprint,
    ) -> Result<(), DeployError> {
        self.validate_backup(at, expected)
    }
    /// The operation-owned location of one retained artifact, when the adapter
    /// can name it. Status exposes it with the target role and spelling so an
    /// operator can recover the exact bytes. It is evidence, never a
    /// publication destination.
    fn retained_location(
        &mut self,
        _step: &PreparedStep,
        _at: BackupRef,
    ) -> Option<std::path::PathBuf> {
        None
    }
}

#[derive(Clone, Debug)]
pub struct StepRecord {
    pub prepared: PreparedStep,
    pub phase: StepPhase,
    pub evidence: Option<Evidence>,
    pub undo: Option<PreparedStep>,
}

#[derive(Clone, Debug)]
pub struct GenerationRecord {
    pub id: GenerationId,
    pub deploy: OperationId,
    pub mode: crate::deployment::DeploymentMode,
    /// The profile the generation was deployed from.
    pub profile: ProfileId,
    /// Verified settings roots recorded with the generation, if any.
    pub settings: Option<SettingsRecord>,
    pub steps: Vec<StepRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootState {
    pub pending: Option<OperationId>,
    pub active: Option<GenerationId>,
}

#[derive(Clone, Debug)]
pub enum Claim {
    Deploy(DeploymentPlan),
    Restore {
        installation: RootIdentity,
        data: RootIdentity,
        generation: GenerationId,
        settings: Option<SettingsRecord>,
    },
}

/// One durably recorded save-back attempt for a settings leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePhase {
    Attempting,
    Done,
    Absent,
    Failed,
}

impl CapturePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Attempting => "attempting",
            Self::Done => "done",
            Self::Absent => "absent",
            Self::Failed => "failed",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "attempting" => Some(Self::Attempting),
            "done" => Some(Self::Done),
            "absent" => Some(Self::Absent),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// The native identity and digest of one captured live leaf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureSource {
    pub identity: RootIdentity,
    pub sha256: [u8; 32],
    pub len: u64,
}

/// The live state one capture saved into the deployed profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureRecord {
    pub role: RootRole,
    pub leaf: String,
    pub phase: CapturePhase,
    pub source: Option<CaptureSource>,
    /// The retained previous profile copy, when a write replaced one.
    pub retained: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finalize {
    DeployCommitted,
    RestoreCompleted,
    RolledBack,
    Cancelled,
}

/// Durable operation ledger. Implementations own SQLite or synthetic storage;
/// core only sees typed rows and compare-and-set outcomes.
pub trait Journal {
    fn reopen(&mut self) -> Result<(), DeployError>;

    /// Save an assets-only plan. This is the compatibility form for callers
    /// that predate the settings roles; it records no settings roots.
    #[allow(clippy::too_many_arguments)]
    fn save_plan(
        &mut self,
        profile: ProfileId,
        revision: ProfileRevision,
        inventory: Option<[u8; 32]>,
        installation: RootIdentity,
        data: RootIdentity,
        mode: crate::deployment::DeploymentMode,
        settings: crate::deployment::DeploymentSettings,
        intents: Vec<FileIntent>,
    ) -> Result<DeploymentPlan, DeployError> {
        self.save_plan_full(
            profile,
            revision,
            inventory,
            installation,
            data,
            None,
            None,
            mode,
            settings,
            intents,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn save_plan_full(
        &mut self,
        profile: ProfileId,
        revision: ProfileRevision,
        inventory: Option<[u8; 32]>,
        installation: RootIdentity,
        data: RootIdentity,
        settings_roots: Option<SettingsRoots>,
        settings_seal: Option<[u8; 32]>,
        mode: crate::deployment::DeploymentMode,
        settings: crate::deployment::DeploymentSettings,
        intents: Vec<FileIntent>,
    ) -> Result<DeploymentPlan, DeployError>;

    /// Same as [`Journal::save_plan_full`], also recording the empty Data
    /// parents a native preview created, in the plan's own commit. A journal
    /// that cannot record them keeps the plan without cleanup records.
    #[allow(clippy::too_many_arguments)]
    fn save_plan_full_with_preview_parents(
        &mut self,
        profile: ProfileId,
        revision: ProfileRevision,
        inventory: Option<[u8; 32]>,
        installation: RootIdentity,
        data: RootIdentity,
        settings_roots: Option<SettingsRoots>,
        settings_seal: Option<[u8; 32]>,
        mode: crate::deployment::DeploymentMode,
        settings: crate::deployment::DeploymentSettings,
        intents: Vec<FileIntent>,
        _preview_parents: Vec<(crate::targets::RelativePath, RootIdentity)>,
    ) -> Result<DeploymentPlan, DeployError> {
        self.save_plan_full(
            profile,
            revision,
            inventory,
            installation,
            data,
            settings_roots,
            settings_seal,
            mode,
            settings,
            intents,
        )
    }

    fn plan(&mut self, id: PlanId) -> Result<Option<DeploymentPlan>, DeployError>;

    /// The settings roots and deployed profile recorded for one operation.
    fn operation_settings(
        &mut self,
        _op: OperationId,
    ) -> Result<Option<SettingsRecord>, DeployError> {
        Ok(None)
    }

    /// Whether one operation was recorded with verified settings roles.
    fn has_settings(&mut self, op: OperationId) -> Result<bool, DeployError> {
        Ok(self.operation_settings(op)?.is_some())
    }

    /// Record or replace one save-back attempt. The primary key is
    /// `(operation, role, leaf)`, so a retry updates exactly one row.
    fn record_capture(
        &mut self,
        _op: OperationId,
        _capture: CaptureRecord,
    ) -> Result<(), DeployError> {
        Ok(())
    }

    /// Every recorded save-back attempt for one operation.
    fn captures(&mut self, _op: OperationId) -> Result<Vec<CaptureRecord>, DeployError> {
        Ok(Vec::new())
    }

    /// The publication mode recorded for one operation. Recovery reopens this
    /// instead of inferring the mode from live files.
    fn operation_mode(
        &mut self,
        _op: OperationId,
    ) -> Result<crate::deployment::DeploymentMode, DeployError> {
        Ok(crate::deployment::DeploymentMode::Copy)
    }

    fn claimed(&mut self, id: PlanId) -> Result<Option<OperationStatus>, DeployError>;

    fn root_state(&mut self, data: &RootIdentity) -> Result<RootState, DeployError>;

    /// Check that the pending operation owns the exact requested root pair.
    /// Durable journals must check their recorded locator binding too.
    fn verify_pending_pair(
        &mut self,
        _op: OperationId,
        _installation: &RootIdentity,
        _data: &RootIdentity,
    ) -> Result<Option<Vec<u8>>, DeployError> {
        Ok(None)
    }

    fn claim(&mut self, claim: Claim) -> Result<OperationId, DeployError>;

    fn seal(&mut self, op: OperationId, steps: Vec<PreparedStep>) -> Result<(), DeployError>;

    fn set_phase(&mut self, op: OperationId, from: Phase, to: Phase) -> Result<(), DeployError>;

    fn record_step(
        &mut self,
        op: OperationId,
        ordinal: u32,
        from: StepPhase,
        to: StepPhase,
        evidence: Option<Evidence>,
    ) -> Result<(), DeployError>;

    fn block(&mut self, op: OperationId, error: Option<DeployError>) -> Result<(), DeployError>;

    /// Keep a known unexpected displacement available for operator recovery.
    /// Durable journals must retain the reported reference and evidence.
    fn block_displacement(
        &mut self,
        op: OperationId,
        _step: &PreparedStep,
        _at: BackupRef,
        _evidence: &Evidence,
    ) -> Result<(), DeployError> {
        self.block(op, Some(DeployError::RecoveryConflict))
    }

    /// Keep an unreadable canonical-slot observation that is not a positive
    /// displacement report. It is evidence, not a blocker by itself.
    fn record_unreadable_retain(
        &mut self,
        _op: OperationId,
        _step: &PreparedStep,
        _at: BackupRef,
        _evidence: &Evidence,
    ) -> Result<(), DeployError> {
        Ok(())
    }

    /// Keep a readable inspection of one private slot that shows no unexpected
    /// artifact. A durable journal uses it to supersede earlier unreadable
    /// evidence for the same exact slot; fakes keep no slot history.
    fn record_readable_slot(
        &mut self,
        _op: OperationId,
        _step: &PreparedStep,
        _at: BackupRef,
        _evidence: &Evidence,
    ) -> Result<(), DeployError> {
        Ok(())
    }

    /// An unexpected displacement requires operator review, not auto-retry.
    fn has_unresolved_displacement(&mut self, _op: OperationId) -> Result<bool, DeployError> {
        Ok(false)
    }

    fn finish(&mut self, op: OperationId, how: Finalize) -> Result<OperationStatus, DeployError>;

    fn status(&mut self, op: OperationId) -> Result<Option<OperationStatus>, DeployError>;

    fn steps(&mut self, op: OperationId) -> Result<Vec<StepRecord>, DeployError>;

    fn generation(&mut self, id: GenerationId) -> Result<GenerationRecord, DeployError>;

    fn record_undo(
        &mut self,
        op: OperationId,
        ordinal: u32,
        undo: PreparedStep,
    ) -> Result<(), DeployError>;
}

/// Resume or roll back the one pending operation for an exact root pair.
///
/// A root that cannot be reopened records `TargetUnavailable` and leaves all
/// evidence in place. A second call after a durable resolution is a no-op.
pub fn recover_pending<J: Journal, P: crate::deployment::DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    installation: &RootIdentity,
    data: &RootIdentity,
) -> Result<Option<OperationStatus>, DeployError> {
    recover_pending_with_archive(journal, port, installation, data, |_, _| Ok(()))
}

/// [`recover_pending`] with one adapter hook that runs after the pending
/// operation enters its rollback/restore phase and before any reverse file
/// placement.
///
/// The hook receives the pending operation id. A hook error blocks the pending
/// operation with its originals retained; no finalization occurs.
pub fn recover_pending_with_archive<J: Journal, P: crate::deployment::DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    installation: &RootIdentity,
    data: &RootIdentity,
    mut hook: impl FnMut(&mut J, OperationId) -> Result<(), DeployError>,
) -> Result<Option<OperationStatus>, DeployError> {
    let _root = port.try_root_gate()?;

    let state = journal.root_state(data)?;
    let Some(op) = state.pending else {
        return Ok(None);
    };

    if let Err(error) = journal
        .verify_pending_pair(op, installation, data)
        .and_then(|locator| port.verify_recovery_root(installation, data, locator.as_deref()))
    {
        journal.block(op, Some(error))?;
        return journal.status(op);
    }

    let status = journal.status(op)?.ok_or(DeployError::UnknownOperation)?;
    if let Some(settings) = journal.operation_settings(op)? {
        if let Err(error) = port.verify_settings(&settings.roots) {
            journal.block(op, Some(error))?;
            return journal.status(op);
        }
    }
    port.use_mode(journal.operation_mode(op)?)?;
    // Classify every sealed row before any effect. A failed target read still
    // requires both private slots to be inspected, so hidden evidence cannot
    // be skipped and a later readable row cannot run first.
    let mut found = false;
    let mut unavailable = false;
    let mut scans = Vec::new();
    for row in journal.steps(op)? {
        let forward = port.inspect_step(&row.prepared);
        match preserve_displacements(journal, port, &row.prepared, &forward) {
            Ok(SlotScan::Displaced) => found = true,
            Ok(SlotScan::TargetUnreadable) => {}
            Ok(SlotScan::Clean) => {}
            Err(DeployError::TargetUnavailable) => unavailable = true,
            Err(error) => return blocked(journal, op, error),
        }
        let undo = match &row.undo {
            Some(undo) => {
                let evidence = port.inspect_step(undo);
                match preserve_displacements(journal, port, undo, &evidence) {
                    Ok(SlotScan::Displaced) => found = true,
                    Ok(SlotScan::TargetUnreadable) => {}
                    Ok(SlotScan::Clean) => {}
                    Err(DeployError::TargetUnavailable) => unavailable = true,
                    Err(error) => return blocked(journal, op, error),
                }
                Some(evidence)
            }
            None => None,
        };
        scans.push(ScannedRow { row, forward, undo });
    }
    if found || journal.has_unresolved_displacement(op)? {
        return journal.status(op);
    }
    if unavailable {
        return blocked(journal, op, DeployError::TargetUnavailable);
    }
    match status.kind {
        OperationKind::Deploy => recover_deploy(journal, port, op, status, scans, &mut hook),
        OperationKind::Restore => recover_restore(journal, port, op, status, scans, &mut hook),
    }
}

/// One sealed row plus the evidence the displacement scan already read.
///
/// Recovery classifies every row from this snapshot before it runs any effect,
/// so a conflict cannot be discovered only after an earlier row mutated.
struct ScannedRow {
    row: StepRecord,
    forward: Evidence,
    undo: Option<Evidence>,
}

/// What the two private slots say about a sealed row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotScan {
    Clean,
    /// A positive artifact was persisted as an operator-visible blocker.
    Displaced,
    /// The public target could not be read and no slot supplied evidence.
    TargetUnreadable,
}

fn preserve_displacements<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<SlotScan, DeployError> {
    // Private slots are independent of the public target, so a failed
    // target read must never suppress their inspection.
    let mut found = preserve_canonical_displacement(journal, step, evidence)?;
    found |= preserve_stage_displacement(journal, port, step, evidence)?;
    match port.inspect_alternate_displacement(step) {
        Artifact::Absent => {
            let mut readable = evidence.clone();
            readable.retained = Artifact::Absent;
            journal.record_readable_slot(
                step.op,
                step,
                step.alternate_displacement(),
                &readable,
            )?;
        }
        Artifact::Unavailable => {
            // An unreadable detection slot proves nothing, but a later
            // observation must not leave an earlier positive report standing
            // as if it were still current.
            let mut unreadable = evidence.clone();
            unreadable.retained = Artifact::Unavailable;
            journal.record_unreadable_retain(
                step.op,
                step,
                step.alternate_displacement(),
                &unreadable,
            )?;
            if !found {
                return Err(DeployError::TargetUnavailable);
            }
        }
        retained => {
            let mut evidence = evidence.clone();
            evidence.retained = retained;
            journal.block_displacement(step.op, step, step.alternate_displacement(), &evidence)?;
            found = true;
        }
    }
    Ok(if found {
        SlotScan::Displaced
    } else if matches!(evidence.target, Observation::Unavailable(_)) {
        SlotScan::TargetUnreadable
    } else {
        SlotScan::Clean
    })
}

pub(crate) fn preserve_stage_displacement<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<bool, DeployError> {
    let Some(at) = step.stage_displacement() else {
        return Ok(false);
    };
    let Some(retained) = port.inspect_stage_displacement(step, evidence) else {
        return Ok(false);
    };
    let mut evidence = evidence.clone();
    evidence.retained = retained;
    journal.block_displacement(step.op, step, at, &evidence)?;
    Ok(true)
}

pub(crate) fn preserve_canonical_displacement<J: Journal>(
    journal: &mut J,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<bool, DeployError> {
    // An unreadable canonical slot proves nothing about its contents. Without
    // a readable target it is not a displacement report, but the observation
    // is still kept so repeated recovery cannot silently lose it.
    if evidence.retained == Artifact::Unavailable {
        if matches!(evidence.target, Observation::Unavailable(_)) {
            journal.record_unreadable_retain(step.op, step, step.retain, evidence)?;
            return Ok(false);
        }
        journal.block_displacement(step.op, step, step.retain, evidence)?;
        return Ok(true);
    }
    // A positively observed unexpected artifact is always a displacement,
    // even when the public target itself could not be read.
    if matches!(
        evidence.retained,
        Artifact::Regular(_) | Artifact::Unsupported(_)
    ) {
        let unexpected = match &step.spec.pre {
            PreState::Regular(expected) => {
                slot_is_unexpected(step.mode, &evidence.retained, expected)
            }
            PreState::Absent => evidence.retained != Artifact::Absent,
        };
        if unexpected {
            journal.block_displacement(step.op, step, step.retain, evidence)?;
            return Ok(true);
        }
    }
    // A readable slot that shows the expected state supersedes any earlier
    // unreadable observation for the same exact slot.
    journal.record_readable_slot(step.op, step, step.retain, evidence)?;
    Ok(false)
}

pub(crate) fn check_displacements<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    match preserve_displacements(journal, port, step, evidence) {
        Ok(SlotScan::Displaced) => Err(DeployError::RecoveryConflict),
        Ok(SlotScan::Clean | SlotScan::TargetUnreadable) => Ok(()),
        Err(DeployError::TargetUnavailable) => {
            journal.block(step.op, Some(DeployError::TargetUnavailable))?;
            Err(DeployError::TargetUnavailable)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn inspect_checked<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    step: &PreparedStep,
) -> Result<Evidence, DeployError> {
    let evidence = port.inspect_step(step);
    check_displacements(journal, port, step, &evidence)?;
    Ok(evidence)
}

fn recover_deploy<J: Journal, P: crate::deployment::DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    status: OperationStatus,
    scans: Vec<ScannedRow>,
    hook: &mut impl FnMut(&mut J, OperationId) -> Result<(), DeployError>,
) -> Result<Option<OperationStatus>, DeployError> {
    let rows = journal.steps(op)?;
    match status.phase {
        Phase::Preparing | Phase::Prepared => {
            for row in &rows {
                let evidence = port.inspect_step(&row.prepared);
                if let Err(error) = check_pre(port, &row.prepared, &evidence) {
                    return blocked(journal, op, error);
                }
            }
            return crate::deployment::finish(journal, op, Finalize::Cancelled).map(Some);
        }
        Phase::Applying => journal.set_phase(op, Phase::Applying, Phase::RollingBack)?,
        Phase::RollingBack => {}
        _ => return Ok(Some(status)),
    }
    if let Err(error) = hook(journal, op) {
        return blocked(journal, op, error);
    }
    // Every row's complete rollback state is classified before the first
    // effect, so a later conflict cannot follow an earlier mutation.
    if let Err(error) = classify_deploy(port, &scans) {
        return blocked(journal, op, error);
    }

    for scan in scans.iter().rev() {
        let row = &scan.row;
        let forward = &row.prepared;
        let result = if let Some(undo) = &row.undo {
            resume_undo(journal, port, row, undo)
        } else {
            let evidence = match inspect_checked(journal, port, forward) {
                Ok(evidence) => evidence,
                Err(error) => return blocked(journal, op, error),
            };
            let interrupted = row.phase == StepPhase::Attempting
                && matches_interrupted_exchange(forward, &evidence);
            if interrupted || evidence.target == as_observation(&forward.spec.pre) {
                (|| {
                    let evidence = if interrupted {
                        check_recoverable_pre(port, forward, &evidence, true)?;
                        let outcome =
                            port.resume_interrupted_exchange(forward, InterruptedExchange::Revert);
                        let evidence = inspect_checked(journal, port, forward)?;
                        match outcome {
                            EffectOutcome::Observed(receipt) if receipt == evidence => evidence,
                            EffectOutcome::Unavailable(error) => {
                                return Err(crate::deployment::map_root_error(error));
                            }
                            _ => return Err(observation_error(&evidence.target)),
                        }
                    } else {
                        evidence
                    };
                    check_pre(port, forward, &evidence)?;
                    if row.phase == StepPhase::Undone {
                        return Ok(());
                    }
                    if !matches!(row.phase, StepPhase::Ready | StepPhase::Attempting) {
                        return Err(DeployError::RecoveryConflict);
                    }
                    let durable = barrier(journal, port, forward, &evidence)?;
                    check_pre(port, forward, &durable)?;
                    journal.record_step(
                        op,
                        forward.ordinal,
                        row.phase,
                        StepPhase::Undone,
                        Some(durable),
                    )
                })()
            } else {
                (|| {
                    if !matches!(row.phase, StepPhase::Attempting | StepPhase::Applied) {
                        return Err(observation_error(&evidence.target));
                    }
                    check_post(port, forward, &evidence)?;
                    if matches!(forward.spec.output, StepOutput::Settings(_)) {
                        port.mark_generated(forward.op, forward.ordinal, StepDirection::Undo);
                    }
                    let undo = prepare_undo(
                        port,
                        forward,
                        &crate::deployment::expected_post_state(forward),
                    )?;
                    journal.record_undo(op, forward.ordinal, undo.clone())?;
                    resume_undo(journal, port, row, &undo)
                })()
            }
        };
        if let Err(error) = result {
            return blocked(journal, op, error);
        }
    }

    // Recheck earlier resolutions after later effects, before releasing the lease.
    let resolved = journal.steps(op)?;
    for row in &resolved {
        let result = match &row.undo {
            Some(undo) => check_forward_slots(journal, port, &row.prepared).and_then(|()| {
                let evidence = inspect_checked(journal, port, undo)?;
                check_post(port, undo, &evidence)
            }),
            None => inspect_checked(journal, port, &row.prepared)
                .and_then(|evidence| check_pre(port, &row.prepared, &evidence)),
        };
        if let Err(error) = result {
            return blocked(journal, op, error);
        }
    }
    if status.blocker.is_some() {
        journal.block(op, None)?;
    }
    let rolled_back = crate::deployment::finish(journal, op, Finalize::RolledBack)?;
    if rolled_back.phase == Phase::RolledBack {
        crate::deployment::reclaim_finalized_links(
            port,
            resolved.iter().filter_map(|row| row.undo.as_ref()),
        );
    }
    Ok(Some(rolled_back))
}

fn resume_undo<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    row: &StepRecord,
    undo: &PreparedStep,
) -> Result<(), DeployError> {
    let forward = &row.prepared;
    check_forward_slots(journal, port, forward)?;
    let evidence = inspect_checked(journal, port, undo)?;
    if matches!(row.phase, StepPhase::UndoAttempting | StepPhase::Undone)
        && evidence.target == crate::deployment::expected_post(undo)
    {
        check_post(port, undo, &evidence)?;
        if row.phase == StepPhase::Undone {
            return Ok(());
        }
        let durable = barrier(journal, port, undo, &evidence)?;
        check_post(port, undo, &durable)?;
        return journal.record_step(
            undo.op,
            undo.ordinal,
            StepPhase::UndoAttempting,
            StepPhase::Undone,
            Some(durable),
        );
    }
    if !matches!(
        row.phase,
        StepPhase::Attempting | StepPhase::Applied | StepPhase::UndoAttempting
    ) {
        return Err(observation_error(&evidence.target));
    }
    let interrupted =
        row.phase == StepPhase::UndoAttempting && matches_interrupted_exchange(undo, &evidence);
    check_recoverable_pre(port, undo, &evidence, interrupted)?;
    if row.phase != StepPhase::UndoAttempting {
        journal.record_step(
            undo.op,
            undo.ordinal,
            row.phase,
            StepPhase::UndoAttempting,
            None,
        )?;
    }
    // For an undo already in flight, completing its exchange restores the
    // forward step's pre-image; reverting it would restore the deployed file.
    let outcome = if interrupted {
        port.resume_interrupted_exchange(undo, InterruptedExchange::Complete)
    } else {
        crate::deployment::execute_undo(port, undo)?
    };
    let evidence = crate::deployment::effect_evidence(journal, port, undo.op, undo, outcome)?;
    check_post(port, undo, &evidence)?;
    let durable = barrier(journal, port, undo, &evidence)?;
    check_post(port, undo, &durable)?;
    journal.record_step(
        undo.op,
        undo.ordinal,
        StepPhase::UndoAttempting,
        StepPhase::Undone,
        Some(durable),
    )
}

/// Save back every touched live INI into the deployed profile before the first
/// live restore write.
///
/// The live state wins: a present live file is written whole, a deleted live
/// file records absence, and the previous profile copy is retained by the
/// checked sibling replacement. A recorded `done`/`absent` capture is never
/// repeated.
pub(crate) fn capture_settings<J: Journal, P: crate::deployment::DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    settings: &SettingsRecord,
    steps: &[PreparedStep],
) -> Result<(), DeployError> {
    let existing = journal.captures(op)?;
    for step in steps {
        if step.spec.target.target.root != RootRole::GameIni {
            continue;
        }
        let leaf = step.spec.target.target.relative.as_str();
        if existing.iter().any(|capture| {
            capture.role == RootRole::GameIni
                && capture.leaf == leaf
                && matches!(capture.phase, CapturePhase::Done | CapturePhase::Absent)
        }) {
            continue;
        }
        let read = match port.read_settings(RootRole::GameIni, leaf) {
            Ok(read) => read,
            Err(_) => {
                journal.record_capture(
                    op,
                    CaptureRecord {
                        role: RootRole::GameIni,
                        leaf: leaf.to_owned(),
                        phase: CapturePhase::Failed,
                        source: None,
                        retained: None,
                    },
                )?;
                return Err(DeployError::Io);
            }
        };
        journal.record_capture(
            op,
            CaptureRecord {
                role: RootRole::GameIni,
                leaf: leaf.to_owned(),
                phase: CapturePhase::Attempting,
                source: None,
                retained: None,
            },
        )?;
        let (phase, source, bytes) = match &read {
            crate::deployment::SettingsRead::Absent => (CapturePhase::Absent, None, None),
            crate::deployment::SettingsRead::Regular { fingerprint, bytes } => (
                CapturePhase::Done,
                Some(CaptureSource {
                    identity: RootIdentity::from_adapter_evidence(fingerprint.identity.clone()),
                    sha256: fingerprint.sha256,
                    len: fingerprint.len,
                }),
                Some(bytes.clone()),
            ),
        };
        match port.write_profile_setting(
            settings.profile,
            RootRole::GameIni,
            leaf,
            bytes.as_deref(),
        ) {
            Ok(retained_copy) => {
                journal.record_capture(
                    op,
                    CaptureRecord {
                        role: RootRole::GameIni,
                        leaf: leaf.to_owned(),
                        phase,
                        source,
                        retained: retained_copy,
                    },
                )?;
            }
            Err(_) => {
                journal.record_capture(
                    op,
                    CaptureRecord {
                        role: RootRole::GameIni,
                        leaf: leaf.to_owned(),
                        phase: CapturePhase::Failed,
                        source: None,
                        retained: None,
                    },
                )?;
                return Err(DeployError::Io);
            }
        }
    }
    Ok(())
}

fn recover_restore<J: Journal, P: crate::deployment::DeploymentInputs>(
    journal: &mut J,
    port: &mut P,
    op: OperationId,
    status: OperationStatus,
    scans: Vec<ScannedRow>,
    hook: &mut impl FnMut(&mut J, OperationId) -> Result<(), DeployError>,
) -> Result<Option<OperationStatus>, DeployError> {
    let rows = journal.steps(op)?;
    match status.phase {
        Phase::Preparing | Phase::Prepared => {
            for row in &rows {
                let evidence = port.inspect_step(&row.prepared);
                if let Err(error) = check_pre(port, &row.prepared, &evidence) {
                    return blocked(journal, op, error);
                }
            }
            return crate::deployment::finish(journal, op, Finalize::Cancelled).map(Some);
        }
        Phase::Restoring => {}
        _ => return Ok(Some(status)),
    }
    // Every touched live INI is saved into the deployed profile before any live
    // restore write. A retry reuses a recorded `done`/`absent` capture and never
    // repeats it from a restored original.
    if let Some(settings) = journal.operation_settings(op)? {
        port.verify_settings(&settings.roots)?;
        let prepared: Vec<_> = rows.iter().map(|row| row.prepared.clone()).collect();
        if let Err(error) =
            crate::recovery::capture_settings(journal, port, op, &settings, &prepared)
        {
            return blocked(journal, op, error);
        }
    }
    if let Err(error) = hook(journal, op) {
        return blocked(journal, op, error);
    }
    // A row that cannot continue is typed before the first reverse effect, so
    // a readable earlier row cannot mutate ahead of a later conflict.
    if let Err(error) = classify_restore(port, &scans) {
        return blocked(journal, op, error);
    }

    // Recovery resumes in the same order the forward Restore uses: settings
    // roles first, then Data, and reverse publication order within a role.
    let mut ordered: Vec<&ScannedRow> = scans.iter().rev().collect();
    ordered.sort_by_key(|scan| {
        crate::deployment::restore_role_rank(scan.row.prepared.spec.target.target.root)
    });
    for scan in ordered {
        let step = &scan.row.prepared;
        let row = &scan.row;
        let result = (|| {
            let evidence = inspect_checked(journal, port, step)?;
            let from = row.phase;
            if !matches!(
                from,
                StepPhase::Ready | StepPhase::Attempting | StepPhase::Applied
            ) {
                return Err(DeployError::RecoveryConflict);
            }
            if evidence.target == crate::deployment::expected_post(step) {
                if from == StepPhase::Ready {
                    return Err(DeployError::RecoveryConflict);
                }
                check_post(port, step, &evidence)?;
                let durable = barrier(journal, port, step, &evidence)?;
                check_post(port, step, &durable)?;
                if from == StepPhase::Attempting {
                    journal.record_step(
                        op,
                        step.ordinal,
                        from,
                        StepPhase::Applied,
                        Some(durable),
                    )?;
                }
            } else {
                let interrupted =
                    from == StepPhase::Attempting && matches_interrupted_exchange(step, &evidence);
                check_recoverable_pre(port, step, &evidence, interrupted)?;
                if from != StepPhase::Attempting {
                    journal.record_step(
                        op,
                        step.ordinal,
                        from,
                        StepPhase::Attempting,
                        (from == StepPhase::Applied).then_some(evidence),
                    )?;
                }
                let outcome = if interrupted {
                    port.resume_interrupted_exchange(step, InterruptedExchange::Complete)
                } else {
                    crate::deployment::execute(port, step)?
                };
                crate::deployment::settle_forward(journal, port, op, step, outcome)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            return blocked(journal, op, error);
        }
    }

    for row in &rows {
        if let Err(error) = inspect_checked(journal, port, &row.prepared)
            .and_then(|evidence| check_post(port, &row.prepared, &evidence))
        {
            return blocked(journal, op, error);
        }
    }
    if status.blocker.is_some() {
        journal.block(op, None)?;
    }
    let completed = crate::deployment::finish(journal, op, Finalize::RestoreCompleted)?;
    if completed.phase == Phase::Completed {
        crate::deployment::reclaim_finalized_links(port, rows.iter().map(|row| &row.prepared));
    }
    Ok(Some(completed))
}

/// Read-only, phase-aware rollback check for every sealed row.
///
/// It mirrors the effect loop's state machine but only observes: target pre,
/// post or unknown, canonical retain, stage evidence and the required original
/// and step pre-image backups. Any row that could not continue is a typed
/// blocker, so no effect runs after a conflict was already discoverable.
fn classify_deploy<P: CopyEffects>(port: &mut P, scans: &[ScannedRow]) -> Result<(), DeployError> {
    for scan in scans {
        let row = &scan.row;
        let forward = &row.prepared;
        let evidence = &scan.forward;
        if matches!(evidence.target, Observation::Unavailable(_)) {
            return Err(observation_error(&evidence.target));
        }
        if let Some(undo) = &row.undo {
            let evidence = scan.undo.as_ref().ok_or(DeployError::RecoveryConflict)?;
            classify_forward_state(port, forward, &scan.forward)?;
            classify_undo(port, row.phase, undo, evidence)?;
            continue;
        }
        if row.phase == StepPhase::Attempting && matches_interrupted_exchange(forward, evidence) {
            check_recoverable_pre(port, forward, evidence, true)?;
        } else if evidence.target == as_observation(&forward.spec.pre) {
            if !matches!(
                row.phase,
                StepPhase::Ready | StepPhase::Attempting | StepPhase::Undone
            ) {
                return Err(DeployError::RecoveryConflict);
            }
            check_pre(port, forward, evidence)?;
        } else {
            if !matches!(row.phase, StepPhase::Attempting | StepPhase::Applied) {
                return Err(observation_error(&evidence.target));
            }
            check_post(port, forward, evidence)?;
            // A rollback of a published forward step needs a preparable undo.
            if !matches!(
                crate::deployment::expected_post_state(forward),
                PreState::Regular(_)
            ) {
                return Err(DeployError::RecoveryConflict);
            }
            if matches!(forward.spec.pre, PreState::Regular(_))
                && (!matches!(forward.step_pre.observation, PreState::Regular(_))
                    || forward.step_pre.backup.is_none())
            {
                return Err(DeployError::RecoveryConflict);
            }
        }
    }
    Ok(())
}

/// The undo half of the same read-only classification.
fn classify_undo<P: CopyEffects>(
    port: &mut P,
    phase: StepPhase,
    undo: &PreparedStep,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    if matches!(evidence.target, Observation::Unavailable(_)) {
        return Err(observation_error(&evidence.target));
    }
    let settled = matches!(phase, StepPhase::UndoAttempting | StepPhase::Undone)
        && evidence.target == crate::deployment::expected_post(undo);
    if settled {
        return check_post(port, undo, evidence);
    }
    if !matches!(
        phase,
        StepPhase::Attempting | StepPhase::Applied | StepPhase::UndoAttempting
    ) {
        return Err(observation_error(&evidence.target));
    }
    check_recoverable_pre(port, undo, evidence, phase == StepPhase::UndoAttempting)
}

/// Read-only, phase-aware continuation check for every Restore row.
fn classify_restore<P: CopyEffects>(port: &mut P, scans: &[ScannedRow]) -> Result<(), DeployError> {
    for scan in scans {
        let row = &scan.row;
        let step = &row.prepared;
        let evidence = &scan.forward;
        if matches!(evidence.target, Observation::Unavailable(_)) {
            return Err(observation_error(&evidence.target));
        }
        if !matches!(
            row.phase,
            StepPhase::Ready | StepPhase::Attempting | StepPhase::Applied
        ) {
            return Err(DeployError::RecoveryConflict);
        }
        if evidence.target == crate::deployment::expected_post(step) {
            if row.phase == StepPhase::Ready {
                return Err(DeployError::RecoveryConflict);
            }
            check_post(port, step, evidence)?;
        } else {
            check_recoverable_pre(port, step, evidence, row.phase == StepPhase::Attempting)?;
        }
    }
    Ok(())
}

fn blocked<J: Journal>(
    journal: &mut J,
    op: OperationId,
    error: DeployError,
) -> Result<Option<OperationStatus>, DeployError> {
    journal.block(op, Some(error))?;
    if error == DeployError::Io {
        return Err(error);
    }
    journal.status(op)
}

fn observation_error(observation: &Observation) -> DeployError {
    match observation {
        Observation::Unavailable(error) => crate::deployment::map_root_error(error.clone()),
        _ => DeployError::RecoveryConflict,
    }
}

/// The typed blocker for a target that could not be read, if any.
///
/// A failed target read proves nothing about the namespace, so an effect must
/// not run on it. Callers that are about to execute persist this before
/// returning it.
pub(crate) fn target_error(evidence: &Evidence) -> Option<DeployError> {
    match &evidence.target {
        Observation::Unavailable(error) => Some(crate::deployment::map_root_error(error.clone())),
        _ => None,
    }
}

fn check_backup<P: CopyEffects>(
    port: &mut P,
    target: &BoundTarget,
    image: &PreImage,
) -> Result<(), DeployError> {
    match (&image.observation, image.backup) {
        (PreState::Absent, None) => Ok(()),
        (PreState::Regular(expected), Some(at)) => port.validate_backup_for(target, at, expected),
        _ => Err(DeployError::RecoveryConflict),
    }
}

pub(crate) fn check_pre<P: CopyEffects>(
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    check_recoverable_pre(port, step, evidence, false)
}

fn check_recoverable_pre<P: CopyEffects>(
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
    allow_interrupted: bool,
) -> Result<(), DeployError> {
    if !(matches_pre(step, evidence)
        || allow_interrupted && matches_interrupted_exchange(step, evidence))
    {
        return Err(observation_error(&evidence.target));
    }
    check_backup(port, &step.spec.target, &step.spec.original)?;
    check_backup(port, &step.spec.target, &step.step_pre)
}

pub fn matches_interrupted_exchange(step: &PreparedStep, evidence: &Evidence) -> bool {
    matches!((&step.spec.pre, &step.staged), (PreState::Regular(pre), Some((_, staged)))
        if evidence.target == Observation::Absent
            && artifact_matches(step.mode, &evidence.stage, staged)
            && artifact_matches(step.mode, &evidence.retained, pre))
}

/// Whether an observed private slot holds the recorded object.
///
/// A hardlink publication leaves the working inode reachable from two names, so
/// the object in a recorded slot may have been edited in place by the game on
/// the public name. The slot is still the recorded object when its inode
/// identity matches; the journal separately holds the byte-exact pre-image. A
/// copy publication is exact: it is a different inode with a sealed
/// fingerprint.
fn artifact_matches(
    mode: crate::deployment::DeploymentMode,
    artifact: &Artifact,
    expected: &Fingerprint,
) -> bool {
    match artifact {
        Artifact::Regular(actual) => {
            actual == expected
                || (mode == crate::deployment::DeploymentMode::LinuxHardlink
                    && actual.identity == expected.identity)
        }
        _ => false,
    }
}

/// Whether an observed slot holds anything the recorded step did not promise.
pub(crate) fn slot_is_unexpected(
    mode: crate::deployment::DeploymentMode,
    artifact: &Artifact,
    expected: &Fingerprint,
) -> bool {
    match artifact {
        Artifact::Absent => false,
        Artifact::Regular(_) => !artifact_matches(mode, artifact, expected),
        Artifact::Unsupported(_) | Artifact::Unavailable => true,
    }
}

/// Compare recorded evidence against the complete pre-effect namespace.
pub fn matches_pre(step: &PreparedStep, evidence: &Evidence) -> bool {
    matches_step_state(
        &step.spec.pre,
        step.staged.as_ref().map(|(_, fp)| fp),
        false,
        step.mode,
        step.pre_is_publication(),
        evidence,
    )
}

/// Compare recorded evidence against the complete post-effect namespace.
pub fn matches_post(step: &PreparedStep, evidence: &Evidence) -> bool {
    matches_step_state(
        &step.spec.pre,
        step.staged.as_ref().map(|(_, fp)| fp),
        true,
        step.mode,
        false,
        evidence,
    )
}

/// Check phase evidence against the recorded pre-image and staged token.
///
/// A hardlink publication keeps the stage name as the second link to the public
/// inode, so its post-state has `stage == Regular(staged)` rather than an absent
/// stage. A pre-state that starts from a previous publication
/// (`allow_identity_pre`) accepts a recorded object whose inode identity still
/// matches after an in-place edit, because the bytes are retained in the
/// displaced slot and the byte-exact pre-image is separately durable. A
/// forward deploy pre-image is the unmanaged original and is exact.
pub fn matches_step_state(
    pre: &PreState,
    staged: Option<&Fingerprint>,
    post: bool,
    mode: crate::deployment::DeploymentMode,
    allow_identity_pre: bool,
    evidence: &Evidence,
) -> bool {
    let hardlink = mode == crate::deployment::DeploymentMode::LinuxHardlink;
    let stage_matches = |expected: &Fingerprint| artifact_matches(mode, &evidence.stage, expected);
    if post {
        let target_ok = evidence.target
            == staged.map_or(Observation::Absent, |fp| Observation::Regular(fp.clone()));
        let stage_ok = match staged {
            None => evidence.stage == Artifact::Absent,
            Some(fp) if hardlink => stage_matches(fp),
            Some(_) => evidence.stage == Artifact::Absent,
        };
        let retained_ok = match pre {
            PreState::Absent => evidence.retained == Artifact::Absent,
            PreState::Regular(fp) => artifact_matches(mode, &evidence.retained, fp),
        };
        target_ok && stage_ok && retained_ok
    } else {
        let target_ok = match (&evidence.target, pre) {
            (Observation::Regular(actual), PreState::Regular(expected)) => {
                actual == expected
                    || (hardlink && allow_identity_pre && actual.identity == expected.identity)
            }
            _ => evidence.target == as_observation(pre),
        };
        let stage_ok = match staged {
            None => evidence.stage == Artifact::Absent,
            Some(fp) => artifact_matches(mode, &evidence.stage, fp),
        };
        target_ok && stage_ok && evidence.retained == Artifact::Absent
    }
}

pub(crate) fn check_post<P: CopyEffects>(
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    if !matches_post(step, evidence) {
        return Err(observation_error(&evidence.target));
    }
    check_backup(port, &step.spec.target, &step.spec.original)?;
    check_backup(port, &step.spec.target, &step.step_pre)
}

fn check_forward_slots<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    forward: &PreparedStep,
) -> Result<(), DeployError> {
    let evidence = inspect_checked(journal, port, forward)?;
    classify_forward_state(port, forward, &evidence)
}

fn classify_forward_state<P: CopyEffects>(
    port: &mut P,
    forward: &PreparedStep,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    let hardlink = forward.mode == crate::deployment::DeploymentMode::LinuxHardlink;
    let stage_ok = match &forward.staged {
        None => evidence.stage == Artifact::Absent,
        Some((_, staged)) if hardlink => artifact_matches(forward.mode, &evidence.stage, staged),
        Some(_) => evidence.stage == Artifact::Absent,
    };
    let retained_ok = match &forward.spec.pre {
        PreState::Absent => evidence.retained == Artifact::Absent,
        PreState::Regular(expected) => {
            !slot_is_unexpected(forward.mode, &evidence.retained, expected)
        }
    };
    if matches!(evidence.target, Observation::Unavailable(_)) || !stage_ok || !retained_ok {
        return Err(observation_error(&evidence.target));
    }
    check_backup(port, &forward.spec.target, &forward.spec.original)?;
    check_backup(port, &forward.spec.target, &forward.step_pre)
}

fn barrier<J: Journal, P: CopyEffects>(
    journal: &mut J,
    port: &mut P,
    step: &PreparedStep,
    evidence: &Evidence,
) -> Result<Evidence, DeployError> {
    match port.durability_barrier(step, evidence) {
        BarrierOutcome::Durable(evidence) => {
            check_displacements(journal, port, step, &evidence)?;
            Ok(evidence)
        }
        BarrierOutcome::Unavailable(error) => Err(crate::deployment::map_root_error(error)),
        BarrierOutcome::Ambiguous(evidence) => {
            check_displacements(journal, port, step, &evidence)?;
            Err(DeployError::Io)
        }
    }
}

fn as_observation(state: &PreState) -> Observation {
    match state {
        PreState::Absent => Observation::Absent,
        PreState::Regular(fingerprint) => Observation::Regular(fingerprint.clone()),
    }
}

fn prepare_undo<P: CopyEffects>(
    port: &mut P,
    forward: &PreparedStep,
    observed: &PreState,
) -> Result<PreparedStep, DeployError> {
    let PreState::Regular(_) = observed else {
        return Err(DeployError::RecoveryConflict);
    };
    let output = match &forward.spec.pre {
        PreState::Absent => StepOutput::Absent,
        PreState::Regular(_) => {
            let at = forward
                .step_pre
                .backup
                .ok_or(DeployError::RecoveryConflict)?;
            let PreState::Regular(expected) = &forward.step_pre.observation else {
                return Err(DeployError::RecoveryConflict);
            };
            port.validate_backup_for(&forward.spec.target, at, expected)?;
            StepOutput::Original(at)
        }
    };
    port.prepare(
        forward.op,
        forward.ordinal,
        StepDirection::Undo,
        &StepSpec {
            target: forward.spec.target.clone(),
            original: forward.spec.original.clone(),
            pre: observed.clone(),
            output,
        },
        None,
    )
}
