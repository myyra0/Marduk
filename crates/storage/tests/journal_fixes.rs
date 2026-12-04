//! Review-fix coverage for the real operation journal: restore original-ref
//! binding, undo slots, zero-step finalization, shared schema and decode guards.

use std::path::Path;

use marduk_core::deployment::*;
use marduk_core::ids::{InstalledRevisionId, ModId, ProfileId, ProfileRevision};
use marduk_core::recovery::*;
use marduk_core::root_identity::{FileMetadata, Fingerprint, NativeIdentity, RootIdentity};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_storage::operation_journal::OperationJournal;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const DB: &str = "catalog.sqlite3";
const FILE: &str = "textures/a-only.dds";

fn native(id: u8) -> NativeIdentity {
    NativeIdentity::Windows {
        volume_serial: 71,
        file_id: [id; 16],
        creation_100ns: 201,
    }
}

fn root(id: u8) -> RootIdentity {
    RootIdentity::from_adapter_evidence(native(id))
}

fn target() -> TargetFile {
    TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(FILE).unwrap(),
    }
}

fn bound() -> BoundTarget {
    BoundTarget {
        target: target(),
        parent: root(3),
        leaf: "a-only.dds".into(),
    }
}

fn source_hash() -> [u8; 32] {
    Sha256::digest(b"only-a\n").into()
}

fn fingerprint(ino: u8, len: u64) -> Fingerprint {
    Fingerprint {
        identity: native(ino),
        len,
        sha256: source_hash(),
        metadata: FileMetadata::Windows {
            attributes: 0x20,
            last_write_100ns: 301 + i64::from(ino),
            links: 1,
            security_sha256: [71; 32],
        },
    }
}

fn original_fp() -> Fingerprint {
    fingerprint(4, 7)
}

fn post_fp() -> Fingerprint {
    fingerprint(9, 7)
}

fn source() -> SourceRef {
    SourceRef {
        mod_id: ModId::new(1),
        identity: marduk_core::deployment::synthetic_source_identity(),
        path: RelativePath::parse(FILE).unwrap(),
        sha256: source_hash(),
        len: 7,
    }
}

fn fixture_v1() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut catalog = marduk_storage::Catalog::open(dir.path()).unwrap();
        catalog.proof_seed_installation();
        catalog.create_profile(1, "Fixture", &[]).unwrap();
    }
    let db = Connection::open(dir.path().join("catalog.sqlite3")).unwrap();
    db.execute(
        "INSERT INTO mods (id, directory_identity) VALUES (1, x'01')",
        [],
    )
    .unwrap();
    dir
}

fn open_fixture(dir: &TempDir) -> OperationJournal {
    let mut journal = OperationJournal::open(dir.path()).unwrap();
    journal
        .select_verified_installation(Path::new("synthetic-installation"), &root(1), &root(2))
        .unwrap();
    journal
}

fn intent() -> FileIntent {
    FileIntent {
        target: bound(),
        payload: marduk_core::deployment::IntentPayload::Library(source()),
        original: PreState::Regular(original_fp()),
    }
}

fn plan(journal: &mut OperationJournal) -> DeploymentPlan {
    journal
        .save_plan(
            ProfileId::new(1),
            ProfileRevision::from_u64(7),
            None,
            root(1),
            root(2),
            marduk_core::deployment::DeploymentMode::Copy,
            marduk_core::deployment::DeploymentSettings::AssetsOnly,
            vec![intent()],
        )
        .unwrap()
}

fn empty_plan(journal: &mut OperationJournal) -> DeploymentPlan {
    journal
        .save_plan(
            ProfileId::new(1),
            ProfileRevision::from_u64(7),
            None,
            root(1),
            root(2),
            marduk_core::deployment::DeploymentMode::Copy,
            marduk_core::deployment::DeploymentSettings::AssetsOnly,
            Vec::new(),
        )
        .unwrap()
}

fn original_ref(op: OperationId) -> BackupRef {
    BackupRef::from_record(op, 0, StepDirection::Forward, BackupSlot::Original)
}

fn deploy_step(op: OperationId) -> PreparedStep {
    PreparedStep {
        mode: marduk_core::deployment::DeploymentMode::Copy,
        op,
        ordinal: 0,
        direction: StepDirection::Forward,
        spec: StepSpec {
            target: bound(),
            original: PreImage {
                observation: PreState::Regular(original_fp()),
                backup: Some(original_ref(op)),
            },
            pre: PreState::Regular(original_fp()),
            output: StepOutput::Source(source()),
        },
        step_pre: PreImage {
            observation: PreState::Regular(original_fp()),
            backup: Some(BackupRef::from_record(
                op,
                0,
                StepDirection::Forward,
                BackupSlot::Step,
            )),
        },
        staged: Some((
            StageRef::from_record(op, 0, StepDirection::Forward),
            post_fp(),
        )),
        retain: BackupRef::from_record(op, 0, StepDirection::Forward, BackupSlot::Displaced),
    }
}

fn restore_step(op: OperationId, original: BackupRef) -> PreparedStep {
    PreparedStep {
        mode: marduk_core::deployment::DeploymentMode::Copy,
        op,
        ordinal: 0,
        direction: StepDirection::Forward,
        spec: StepSpec {
            target: bound(),
            original: PreImage {
                observation: PreState::Regular(original_fp()),
                backup: Some(original),
            },
            pre: PreState::Regular(post_fp()),
            output: StepOutput::Original(original),
        },
        step_pre: PreImage {
            observation: PreState::Regular(post_fp()),
            backup: Some(BackupRef::from_record(
                op,
                0,
                StepDirection::Forward,
                BackupSlot::Step,
            )),
        },
        staged: Some((
            StageRef::from_record(op, 0, StepDirection::Forward),
            original_fp(),
        )),
        retain: BackupRef::from_record(op, 0, StepDirection::Forward, BackupSlot::Displaced),
    }
}

fn applied() -> Evidence {
    Evidence {
        target: Observation::Regular(post_fp()),
        stage: Artifact::Absent,
        retained: Artifact::Regular(original_fp()),
    }
}

fn restore_applied() -> Evidence {
    Evidence {
        target: Observation::Regular(original_fp()),
        stage: Artifact::Absent,
        retained: Artifact::Regular(post_fp()),
    }
}

fn applying_deploy(journal: &mut OperationJournal) -> (OperationId, PreparedStep) {
    let plan = plan(journal);
    let op = journal.claim(Claim::Deploy(plan)).unwrap();
    let step = deploy_step(op);
    journal.seal(op, vec![step.clone()]).unwrap();
    journal
        .set_phase(op, Phase::Prepared, Phase::Applying)
        .unwrap();
    journal
        .record_step(op, 0, StepPhase::Ready, StepPhase::Attempting, None)
        .unwrap();
    journal
        .record_step(
            op,
            0,
            StepPhase::Attempting,
            StepPhase::Applied,
            Some(applied()),
        )
        .unwrap();
    (op, step)
}

fn completed_deploy(journal: &mut OperationJournal) -> (OperationId, GenerationId, BackupRef) {
    let (op, _) = applying_deploy(journal);
    let generation = journal
        .finish(op, Finalize::DeployCommitted)
        .unwrap()
        .generation
        .unwrap();
    (op, generation, original_ref(op))
}

#[test]
fn restore_seals_and_reads_the_generation_deploy_original() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (_deploy, generation, original) = completed_deploy(&mut journal);

    let restore = journal
        .claim(Claim::Restore {
            installation: root(1),
            data: root(2),
            generation,
            settings: None,
        })
        .unwrap();
    let step = restore_step(restore, original);
    journal.seal(restore, vec![step.clone()]).unwrap();

    let read = journal.steps(restore).unwrap();
    let [row] = read.as_slice() else {
        panic!("one restore step required");
    };
    assert_eq!(row.prepared.spec.original.backup, Some(original));
    assert_eq!(row.prepared.spec.output, StepOutput::Original(original));

    journal
        .set_phase(restore, Phase::Prepared, Phase::Restoring)
        .unwrap();
    journal
        .record_step(restore, 0, StepPhase::Ready, StepPhase::Attempting, None)
        .unwrap();
    journal
        .record_step(
            restore,
            0,
            StepPhase::Attempting,
            StepPhase::Applied,
            Some(restore_applied()),
        )
        .unwrap();
    let status = journal.finish(restore, Finalize::RestoreCompleted).unwrap();
    assert_eq!((status.phase, status.generation), (Phase::Completed, None));
    let state = journal.root_state(&root(2)).unwrap();
    assert_eq!((state.pending, state.active), (None, None));
}

#[test]
fn restore_seal_rejects_a_ref_owned_by_the_restore_operation() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (_deploy, generation, _original) = completed_deploy(&mut journal);
    let restore = journal
        .claim(Claim::Restore {
            installation: root(1),
            data: root(2),
            generation,
            settings: None,
        })
        .unwrap();
    let wrong = BackupRef::from_record(restore, 0, StepDirection::Forward, BackupSlot::Original);
    assert!(journal
        .seal(restore, vec![restore_step(restore, wrong)])
        .is_err());
}

#[test]
fn undo_accepts_only_undo_slots_and_reads_back() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (op, forward) = applying_deploy(&mut journal);
    journal
        .set_phase(op, Phase::Applying, Phase::RollingBack)
        .unwrap();
    let step_ref = forward.step_pre.backup.unwrap();

    let undo = PreparedStep {
        mode: marduk_core::deployment::DeploymentMode::Copy,
        op,
        ordinal: 0,
        direction: StepDirection::Undo,
        spec: StepSpec {
            target: bound(),
            original: forward.spec.original.clone(),
            pre: PreState::Regular(post_fp()),
            output: StepOutput::Original(step_ref),
        },
        step_pre: PreImage {
            observation: PreState::Regular(post_fp()),
            backup: Some(BackupRef::from_record(
                op,
                0,
                StepDirection::Undo,
                BackupSlot::Step,
            )),
        },
        staged: Some((
            StageRef::from_record(op, 0, StepDirection::Undo),
            original_fp(),
        )),
        retain: BackupRef::from_record(op, 0, StepDirection::Undo, BackupSlot::Displaced),
    };

    // The forward displaced slot is not a valid undo retain.
    let mut wrong = undo.clone();
    wrong.retain = BackupRef::from_record(op, 0, StepDirection::Forward, BackupSlot::Displaced);
    assert!(journal.record_undo(op, 0, wrong).is_err());

    journal.record_undo(op, 0, undo.clone()).unwrap();
    assert!(journal.record_undo(op, 0, undo.clone()).is_err());
    journal
        .record_step(op, 0, StepPhase::Applied, StepPhase::UndoAttempting, None)
        .unwrap();

    let rows = journal.steps(op).unwrap();
    let [row] = rows.as_slice() else {
        panic!("one undo step required");
    };
    assert_eq!(row.undo.as_ref(), Some(&undo));

    journal
        .record_step(
            op,
            0,
            StepPhase::UndoAttempting,
            StepPhase::Undone,
            Some(Evidence {
                target: Observation::Regular(original_fp()),
                stage: Artifact::Absent,
                retained: Artifact::Regular(post_fp()),
            }),
        )
        .unwrap();
    let status = journal.finish(op, Finalize::RolledBack).unwrap();
    assert_eq!(status.phase, Phase::RolledBack);
    let state = journal.root_state(&root(2)).unwrap();
    assert_eq!((state.pending, state.active), (None, None));
}

#[test]
fn zero_step_deploy_and_restore_release_the_lease() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);

    let empty = empty_plan(&mut journal);
    let deploy = journal.claim(Claim::Deploy(empty)).unwrap();
    journal.seal(deploy, Vec::new()).unwrap();
    journal
        .set_phase(deploy, Phase::Prepared, Phase::Applying)
        .unwrap();
    let status = journal.finish(deploy, Finalize::DeployCommitted).unwrap();
    let generation = status.generation.unwrap();
    let record = journal.generation(generation).unwrap();
    assert!(record.steps.is_empty());
    let state = journal.root_state(&root(2)).unwrap();
    assert_eq!((state.pending, state.active), (None, Some(generation)));

    // A later deploy is refused for the active generation, not a wedged Busy lease.
    let later = plan(&mut journal);
    assert!(matches!(
        journal.claim(Claim::Deploy(later)),
        Err(DeployError::ActiveDeployment)
    ));

    let restore = journal
        .claim(Claim::Restore {
            installation: root(1),
            data: root(2),
            generation,
            settings: None,
        })
        .unwrap();
    journal.seal(restore, Vec::new()).unwrap();
    journal
        .set_phase(restore, Phase::Prepared, Phase::Restoring)
        .unwrap();
    journal.finish(restore, Finalize::RestoreCompleted).unwrap();
    let state = journal.root_state(&root(2)).unwrap();
    assert_eq!((state.pending, state.active), (None, None));

    let later = plan(&mut journal);
    assert!(journal.claim(Claim::Deploy(later)).is_ok());
}

#[test]
fn seal_guards_pre_state_and_restore_bindings() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);

    let plan = plan(&mut journal);
    let op = journal.claim(Claim::Deploy(plan)).unwrap();
    let mut step = deploy_step(op);
    step.step_pre.observation = PreState::Absent;
    step.step_pre.backup = None;
    assert!(journal.seal(op, vec![step]).is_err());
    journal.finish(op, Finalize::Cancelled).unwrap();

    let (_deploy, generation, original) = completed_deploy(&mut journal);
    let restore = journal
        .claim(Claim::Restore {
            installation: root(1),
            data: root(2),
            generation,
            settings: None,
        })
        .unwrap();
    let mut wrong_ordinal = restore_step(restore, original);
    wrong_ordinal.ordinal = 1;
    wrong_ordinal.spec.original.backup = Some(original);
    assert!(journal.seal(restore, vec![wrong_ordinal]).is_err());
}

#[test]
fn decode_rejects_applied_without_evidence_and_block_on_terminal() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (op, generation, _) = completed_deploy(&mut journal);

    let witness = Connection::open(dir.path().join(DB)).unwrap();
    witness
        .execute(
            "UPDATE operation_steps SET observed = NULL WHERE operation_id = ?1 AND ordinal = 0",
            [i64::try_from(op.get()).unwrap()],
        )
        .unwrap();
    assert!(journal.steps(op).is_err());

    assert!(matches!(
        journal.block(op, Some(DeployError::Io)),
        Err(DeployError::UnknownOperation)
    ));
    let state = journal.root_state(&root(2)).unwrap();
    assert_eq!(state.active, Some(generation));
}

fn unreadable_retain() -> Evidence {
    Evidence {
        target: Observation::Regular(post_fp()),
        stage: Artifact::Absent,
        retained: Artifact::Unavailable,
    }
}

fn readable_retain() -> Evidence {
    Evidence {
        target: Observation::Regular(post_fp()),
        stage: Artifact::Absent,
        retained: Artifact::Absent,
    }
}

fn assert_latched_across_reopen(dir: &TempDir, op: OperationId) {
    let mut journal = OperationJournal::open(dir.path()).unwrap();
    assert!(journal.has_unresolved_displacement(op).unwrap());
    assert_eq!(
        journal.status(op).unwrap().unwrap().blocker,
        Some(DeployError::RecoveryConflict)
    );
    assert_eq!(
        journal.finish(op, Finalize::RolledBack),
        Err(DeployError::RecoveryConflict)
    );
}

#[test]
fn displaced_canonical_slot_stays_unresolved_after_unknown_then_readable() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (op, step) = applying_deploy(&mut journal);

    journal
        .block_displacement(op, &step, step.retain, &applied())
        .unwrap();
    journal
        .record_unreadable_retain(op, &step, step.retain, &unreadable_retain())
        .unwrap();
    journal
        .record_readable_slot(op, &step, step.retain, &readable_retain())
        .unwrap();

    assert!(journal.has_unresolved_displacement(op).unwrap());
    drop(journal);
    assert_latched_across_reopen(&dir, op);
}

#[test]
fn displaced_alternate_slot_stays_unresolved_after_unknown_then_readable() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (op, step) = applying_deploy(&mut journal);
    let alternate = step.alternate_displacement();

    journal
        .block_displacement(op, &step, alternate, &applied())
        .unwrap();
    journal
        .record_unreadable_retain(op, &step, alternate, &unreadable_retain())
        .unwrap();
    journal
        .record_readable_slot(op, &step, alternate, &readable_retain())
        .unwrap();

    assert!(journal.has_unresolved_displacement(op).unwrap());
    drop(journal);
    assert_latched_across_reopen(&dir, op);
}

#[test]
fn clean_slot_never_latches() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let (op, step) = applying_deploy(&mut journal);

    journal
        .record_readable_slot(op, &step, step.retain, &readable_retain())
        .unwrap();
    journal
        .record_readable_slot(op, &step, step.alternate_displacement(), &readable_retain())
        .unwrap();
    assert!(!journal.has_unresolved_displacement(op).unwrap());

    // An unreadable slot is unresolved while it is the latest observation, but
    // it never becomes a positive displacement latch once it reads cleanly.
    journal
        .record_unreadable_retain(op, &step, step.retain, &unreadable_retain())
        .unwrap();
    assert!(journal.has_unresolved_displacement(op).unwrap());
    journal
        .record_readable_slot(op, &step, step.retain, &readable_retain())
        .unwrap();
    assert!(!journal.has_unresolved_displacement(op).unwrap());

    drop(journal);
    let mut journal = OperationJournal::open(dir.path()).unwrap();
    assert!(!journal.has_unresolved_displacement(op).unwrap());
}

#[test]
fn outstanding_archive_scope_tracks_a_pending_deploy_and_settles_with_it() {
    use marduk_storage::operation_journal::{ArchiveScope, BinaryPatchRecord, BinaryPatchScope};

    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let selected = journal.selected_installation().unwrap().unwrap();
    let plan = plan(&mut journal);
    let op = journal.claim(Claim::Deploy(plan)).unwrap();
    let record = BinaryPatchRecord {
        pak_rel: "re_chunk_000.pak".into(),
        expected_sha256: [7; 32],
        offset: 16,
        original: vec![1, 2, 3, 4, 5, 6, 7, 8],
        replacement: vec![0; 8],
        reviewed_len: Some(64),
        file_identity: Some(root(9)),
    };
    journal
        .record_binary_patches(BinaryPatchScope::Deploy, op.get(), &[record])
        .unwrap();

    assert_eq!(
        journal.outstanding_archive_scope(selected.id).unwrap(),
        Some(ArchiveScope {
            kind: BinaryPatchScope::Deploy,
            id: op.get(),
        })
    );

    journal.finish(op, Finalize::Cancelled).unwrap();
    assert_eq!(
        journal.outstanding_archive_scope(selected.id).unwrap(),
        None
    );
    journal
        .clear_binary_patches(BinaryPatchScope::Deploy, op.get())
        .unwrap();
}

#[test]
fn archive_review_seal_round_trips_and_is_replaced_for_the_same_plan() {
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let plan = plan(&mut journal);

    assert_eq!(journal.archive_review(plan.id).unwrap(), None);
    journal.record_archive_review(plan.id, [3; 32]).unwrap();
    assert_eq!(journal.archive_review(plan.id).unwrap(), Some([3; 32]));
    journal.record_archive_review(plan.id, [4; 32]).unwrap();
    assert_eq!(journal.archive_review(plan.id).unwrap(), Some([4; 32]));
}

#[test]
fn archive_scope_presence_sees_another_deploy_scope() {
    use marduk_storage::operation_journal::{BinaryPatchRecord, BinaryPatchScope};

    let record = || BinaryPatchRecord {
        pak_rel: "re_chunk_000.pak".into(),
        expected_sha256: [7; 32],
        offset: 16,
        original: vec![1, 2, 3, 4, 5, 6, 7, 8],
        replacement: vec![0; 8],
        reviewed_len: Some(64),
        file_identity: Some(root(9)),
    };
    let dir = fixture_v1();
    let mut journal = open_fixture(&dir);
    let selected = journal.selected_installation().unwrap().unwrap();
    let first = plan(&mut journal);
    let first_op = journal.claim(Claim::Deploy(first)).unwrap();
    journal
        .record_binary_patches(BinaryPatchScope::Deploy, first_op.get(), &[record()])
        .unwrap();
    assert!(!journal
        .archive_scope_present_for_installation(
            selected.id,
            BinaryPatchScope::Deploy,
            first_op.get(),
        )
        .unwrap());
    journal.finish(first_op, Finalize::Cancelled).unwrap();

    let second = plan(&mut journal);
    let second_op = journal.claim(Claim::Deploy(second)).unwrap();
    journal
        .record_binary_patches(BinaryPatchScope::Deploy, second_op.get(), &[record()])
        .unwrap();
    assert!(journal
        .archive_scope_present_for_installation(
            selected.id,
            BinaryPatchScope::Deploy,
            second_op.get(),
        )
        .unwrap());
    journal.finish(second_op, Finalize::Cancelled).unwrap();
    journal
        .clear_binary_patches(BinaryPatchScope::Deploy, first_op.get())
        .unwrap();
    journal
        .clear_binary_patches(BinaryPatchScope::Deploy, second_op.get())
        .unwrap();
}

#[test]
fn binary_patch_recording_keeps_evidence_and_refuses_a_second_intent() {
    use marduk_storage::operation_journal::{BinaryPatchRecord, BinaryPatchScope};

    let dir = TempDir::new().unwrap();
    let mut journal = OperationJournal::open(dir.path()).unwrap();
    let first = BinaryPatchRecord {
        pak_rel: "re_chunk_000.pak".into(),
        expected_sha256: [7; 32],
        offset: 16,
        original: vec![1, 2, 3, 4, 5, 6, 7, 8],
        replacement: vec![0; 8],
        reviewed_len: Some(64),
        file_identity: Some(root(9)),
    };
    journal
        .record_binary_patches(BinaryPatchScope::Deploy, 7, &[first.clone()])
        .unwrap();
    // Repeating the same intent is an idempotent retry.
    journal
        .record_binary_patches(BinaryPatchScope::Deploy, 7, std::slice::from_ref(&first))
        .unwrap();
    let rows = journal
        .binary_patches_for(BinaryPatchScope::Deploy, 7)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reviewed_len, Some(64));
    assert_eq!(rows[0].file_identity, Some(root(9)));

    let mut changed_original = first.clone();
    changed_original.original = vec![9; 8];
    let mut changed_replacement = first.clone();
    changed_replacement.replacement = vec![1; 8];
    let mut changed_len = first.clone();
    changed_len.reviewed_len = Some(65);
    let mut changed_identity = first.clone();
    changed_identity.file_identity = Some(root(10));
    for changed in [
        changed_original,
        changed_replacement,
        changed_len,
        changed_identity,
    ] {
        assert_eq!(
            journal.record_binary_patches(BinaryPatchScope::Deploy, 7, &[changed]),
            Err(DeployError::RecoveryConflict)
        );
    }
    let rows = journal
        .binary_patches_for(BinaryPatchScope::Deploy, 7)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].original, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(rows[0].replacement, vec![0; 8]);
    assert_eq!(rows[0].reviewed_len, Some(64));
    assert_eq!(rows[0].file_identity, Some(root(9)));
}
