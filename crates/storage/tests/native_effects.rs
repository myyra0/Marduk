//! Native copy-adapter witnesses on a qualified synthetic volume.
//!
//! These tests create only disposable installation and library trees under
//! `TMPDIR`. They never touch a real game. Run them with `--ignored` and a
//! `TMPDIR` on tmpfs or Btrfs.

#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::deployment::{
    BoundTarget, DeployError, DeploymentInputs, OperationId, PreState, commit_deployment,
};
use marduk_core::ids::{InstalledRevisionId, MemberId, ModId, ProfileId, ProfileRevision};
use marduk_core::profiles::{ProfileMember, ProfileSnapshot};
use marduk_core::recovery::{
    Artifact, BackupSlot, BarrierOutcome, Claim, CopyEffects, EffectOutcome, Evidence, Journal,
    PreImage, PreparedStep, StepDirection, StepOutput, StepPhase, StepSpec,
};
use marduk_core::resolve::ResolvedInputs;
use marduk_core::root_identity::{Fingerprint, GameLayout, RootError, RootIdentity};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_storage::native_effects::{NativeEffects, ProofEvent};
use marduk_storage::operation_journal::OperationJournal;
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const LAYOUT: GameLayout = GameLayout {
    data: "Data",
    markers: &["SkyrimSE.exe"],
};
const BASE: &[u8] = b"base\n";
const POST: &[u8] = b"b\n";
const ONLY: &[u8] = b"only-a\n";
const EDIT: &[u8] = b"edit\n";
const WINNER: &str = "textures/winner.dds";
const ONLY_A: &str = "textures/a-only.dds";

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    installation: RootIdentity,
    data: RootIdentity,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        assert!(
            marduk_platform::effects::volume_qualified(temp.path()),
            "this witness needs a qualified volume; point TMPDIR at tmpfs or Btrfs"
        );
        let app = temp.path().join("app");
        fs::create_dir_all(&app).unwrap();
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data/textures")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
        fs::write(game.join("Data/textures/untouched.txt"), b"keep\n").unwrap();

        let binding = marduk_platform::bind_installation(&game, &LAYOUT).unwrap();
        let (installation, data) = binding.identities();
        let installation = installation.clone();
        let data = data.clone();
        drop(binding);

        let payload = app.join("mods/7/textures");
        fs::create_dir_all(&payload).unwrap();
        fs::write(payload.join("winner.dds"), POST).unwrap();
        fs::write(payload.join("a-only.dds"), ONLY).unwrap();

        Self {
            temp,
            app,
            game,
            installation,
            data,
        }
    }

    fn target(&self, relative: &str) -> PathBuf {
        self.game.join("Data").join(relative)
    }

    fn journal(&self) -> OperationJournal {
        let mut journal = OperationJournal::open(&self.app).unwrap();
        seed_revision_files(&self.app);
        journal
            .select_verified_installation(&self.game, &self.installation, &self.data)
            .unwrap();
        journal
    }

    fn adapter(&self) -> NativeEffects {
        NativeEffects::open(&self.app, &self.game, LAYOUT).unwrap()
    }

    fn effect_dir(&self, op: OperationId, ordinal: u32) -> PathBuf {
        self.app
            .join("effects/ops")
            .join(op.get().to_string())
            .join(ordinal.to_string())
            .join("forward")
    }

    fn temp_path(&self) -> &Path {
        self.temp.path()
    }
}

/// The exact modlist document the fixture writes, so the reviewed token and the
/// registered bytes agree.
fn fixture_modlist() -> Vec<u8> {
    format!(
        "[[rows]]\nkind = \"mod\"\nmember_id = 1\nmod_id = 7\nname = \"Fixture\"\n\
         enabled = true\nnotes = \"\"\nurl = \"\"\n"
    )
    .into_bytes()
}

fn fixture_token() -> ProfileRevision {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"marduk-profile-revision-v1");
    hasher.update([0u8]);
    hasher.update(1u64.to_le_bytes());
    hasher.update(Sha256::digest(fixture_modlist()));
    ProfileRevision::from_bytes(hasher.finalize().into())
}

fn profile() -> ProfileSnapshot {
    ProfileSnapshot {
        id: ProfileId::new(1),
        revision: fixture_token(),
        members: vec![ProfileMember {
            id: MemberId::new(1),
            mod_id: ModId::new(7),
            enabled: true,
        }],
    }
}

fn inputs() -> ResolvedInputs {
    let mut manifests = std::collections::BTreeMap::new();
    manifests.insert(
        ModId::new(7),
        vec![
            TargetFile {
                root: RootRole::Data,
                relative: RelativePath::parse(ONLY_A).unwrap(),
            },
            TargetFile {
                root: RootRole::Data,
                relative: RelativePath::parse(WINNER).unwrap(),
            },
        ],
    );
    ResolvedInputs {
        manifests,
        inventory: None,
    }
}

fn locator_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut bytes = vec![0u8];
    bytes.extend_from_slice(path.as_os_str().as_bytes());
    bytes
}

/// Register the fixture's shared mod folder and the SQL rows the journal and
/// import receipt need. The payload is the folder `mods/7`, not a private
/// revision.
fn seed_revision_files(app: &Path) {
    let connection = Connection::open(app.join("catalog.sqlite3")).unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON;")
        .unwrap();
    connection
        .execute(
            "INSERT OR IGNORE INTO installations
             (id, selected, location, installation, data, game_key)
             VALUES (1, 1, x'00', x'00', x'00', 'skyrim_se')",
            [],
        )
        .unwrap();
    let profile_dir = app.join("profiles/1");
    fs::create_dir_all(&profile_dir).unwrap();
    if app.join("profiles/1/profile.toml").exists() == false {
        fs::write(
            profile_dir.join("profile.toml"),
            b"name = \"Fixture\"\nhidden = false\nlocked = false\n",
        )
        .unwrap();
        fs::write(profile_dir.join("modlist.toml"), fixture_modlist()).unwrap();
        fs::write(profile_dir.join("loadorder.txt"), b"").unwrap();
    }
    let profile_identity = marduk_storage::operation_journal::encode_root(
        &marduk_platform::effects::directory_identity(&profile_dir).unwrap(),
    );
    connection
        .execute(
            "INSERT OR IGNORE INTO profiles
             (id, installation_id, directory_identity, is_default, removed)
             VALUES (1, 1, ?1, 1, 0)",
            params![profile_identity],
        )
        .unwrap();
    connection
        .execute(
            "INSERT OR IGNORE INTO imports
             (id, profile_id, expected_revision, target, display_name, state, publication,
              owner, archive_sha, mod_id, result_revision)
             VALUES (7, 1, zeroblob(32), 'append', 'fixture', 'committed', 'intended',
                     x'01', zeroblob(32), 7, zeroblob(32))",
            [],
        )
        .unwrap();
    let identity = marduk_storage::operation_journal::encode_root(
        &marduk_platform::effects::directory_identity(&app.join("mods/7")).unwrap(),
    );
    connection
        .execute(
            "INSERT OR IGNORE INTO mods (id, directory_identity) VALUES (7, ?1)",
            params![identity],
        )
        .unwrap();
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn recorded_locator_mismatch_is_a_typed_refusal() {
    let fixture = Fixture::new();
    let mut port = fixture.adapter();

    assert_eq!(
        port.verify_recovery_root(&fixture.installation, &fixture.data, None),
        Err(DeployError::TargetUnavailable)
    );

    let other = fixture.temp_path().join("Other Skyrim");
    assert_eq!(
        port.verify_recovery_root(
            &fixture.installation,
            &fixture.data,
            Some(&locator_bytes(&other))
        ),
        Err(DeployError::TargetUnavailable)
    );

    port.verify_recovery_root(
        &fixture.installation,
        &fixture.data,
        Some(&locator_bytes(&fixture.game)),
    )
    .unwrap();
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn unqualified_installation_root_is_refused_before_any_write() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir_all(&app).unwrap();

    let error = NativeEffects::open(&app, Path::new("/proc"), LAYOUT).unwrap_err();
    assert_eq!(error, DeployError::UnsupportedTarget);
    assert!(!app.join("effects").exists());
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn concurrent_edit_during_apply_conflicts_and_preserves_external_bytes() {
    let fixture = Fixture::new();
    drop(fixture.journal());
    let mut port = fixture.adapter();

    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(WINNER).unwrap(),
    };
    let bound: BoundTarget = port.resolve_target(&target).unwrap();
    let original = match port.observe(&bound) {
        marduk_core::recovery::Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected a regular original: {other:?}"),
    };
    let source = port
        .source(ModId::new(7), &RelativePath::parse(WINNER).unwrap())
        .unwrap();
    let op = OperationId::try_from_u64(1).unwrap();
    let step = port
        .prepare(
            op,
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(original.clone()),
                    backup: None,
                },
                pre: PreState::Regular(original.clone()),
                output: StepOutput::Source(source),
            },
            None,
        )
        .unwrap();

    fs::write(fixture.target(WINNER), EDIT).unwrap();
    let outcome = port.replace_existing_retain_displaced(
        &bound,
        &original,
        step.staged.as_ref().unwrap().0,
        step.retain,
    );

    assert!(matches!(outcome, EffectOutcome::Conflict(_)), "{outcome:?}");
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), EDIT);
    let forward = fixture.effect_dir(op, 0);
    assert_eq!(fs::read(forward.join("original")).unwrap(), BASE);
    assert_eq!(fs::read(forward.join("step")).unwrap(), BASE);
    assert_eq!(fs::read(forward.join("stage")).unwrap(), POST);
    assert!(!forward.join("displaced").exists());
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn payload_changed_after_import_is_refused_at_preview_and_apply() {
    let fixture = Fixture::new();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let payload = fixture.app.join("mods/7").join(WINNER);
    let ops = fixture.app.join("effects/ops");

    // The editable mod folder is authoritative: a hand edit is the next
    // reviewed input, and the preview binds the live bytes.
    fs::write(&payload, b"edited\n").unwrap();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(!ops.exists(), "preview created an operation directory");
    let winner = plan
        .intents
        .iter()
        .find(|intent| intent.target.target.relative.as_str() == WINNER)
        .unwrap();
    let mut hasher = Sha256::new();
    hasher.update(b"edited\n");
    assert_eq!(
        winner.source().unwrap().sha256,
        <[u8; 32]>::from(hasher.finalize())
    );

    // A second change before apply no longer matches the reviewed binding, so
    // apply refuses before claiming or staging anything.
    fs::write(&payload, b"changed-again\n").unwrap();
    assert_eq!(
        marduk_core::deployment::commit_deployment(&mut journal, &mut port, plan.id, || false,)
            .unwrap_err(),
        DeployError::StalePlan
    );
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(
        !ops.exists(),
        "a stale apply created an operation directory"
    );
}

fn publish_winner_before_ack(fixture: &Fixture) -> PreparedStep {
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    let op = journal.claim(Claim::Deploy(plan.clone())).unwrap();

    let mut steps = Vec::new();
    for (ordinal, intent) in plan.intents.iter().enumerate() {
        steps.push(
            port.prepare(
                op,
                u32::try_from(ordinal).unwrap(),
                StepDirection::Forward,
                &StepSpec {
                    target: intent.target.clone(),
                    original: PreImage {
                        observation: intent.original.clone(),
                        backup: None,
                    },
                    pre: intent.original.clone(),
                    output: StepOutput::Source(intent.source().unwrap().clone()),
                },
                None,
            )
            .unwrap(),
        );
    }
    journal.seal(op, steps.clone()).unwrap();
    journal
        .set_phase(
            op,
            marduk_core::deployment::Phase::Prepared,
            marduk_core::deployment::Phase::Applying,
        )
        .unwrap();

    let index = plan
        .intents
        .iter()
        .position(|intent| intent.target.target.relative.as_str() == WINNER)
        .unwrap();
    let step = &steps[index];
    journal
        .record_step(
            op,
            step.ordinal,
            StepPhase::Ready,
            StepPhase::Attempting,
            None,
        )
        .unwrap();
    let expected: &Fingerprint = match &step.spec.pre {
        PreState::Regular(fingerprint) => fingerprint,
        PreState::Absent => panic!("winner must exist before the effect"),
    };
    let (stage, _) = step.staged.as_ref().unwrap();
    let outcome =
        port.replace_existing_retain_displaced(&step.spec.target, expected, *stage, step.retain);
    let EffectOutcome::Observed(evidence) = outcome else {
        panic!("expected a durable native effect: {outcome:?}");
    };
    assert!(matches!(
        port.durability_barrier(step, &evidence),
        BarrierOutcome::Durable(_)
    ));
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);

    step.clone()
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn restart_after_apply_before_ack_rolls_back_and_never_reapplies() {
    let fixture = Fixture::new();
    let op = publish_winner_before_ack(&fixture).op;
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let mut port = fixture.adapter();
    let status = marduk_core::recovery::recover_pending(
        &mut journal,
        &mut port,
        &fixture.installation,
        &fixture.data,
    )
    .unwrap()
    .unwrap();
    assert_eq!(status.phase, marduk_core::deployment::Phase::RolledBack);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
    assert_eq!(journal.status(op).unwrap().unwrap().generation, None);

    // A second recovery in the resolved state is a no-op, not a replay.
    assert!(
        marduk_core::recovery::recover_pending(
            &mut journal,
            &mut port,
            &fixture.installation,
            &fixture.data,
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn foreign_stage_displacement_is_reported_and_stays_latched_after_reopen() {
    let fixture = Fixture::new();
    let step = publish_winner_before_ack(&fixture);
    let directory = fixture.effect_dir(step.op, step.ordinal);
    let stage = directory.join("stage");
    let displaced = directory.join("displaced");
    fs::rename(&stage, &displaced).unwrap();
    fs::write(&stage, EDIT).unwrap();
    let foreign = marduk_platform::effects::fingerprint_path(&stage).unwrap();
    let recover = |journal: &mut OperationJournal| {
        let mut port = fixture.adapter();
        marduk_core::recovery::recover_pending(
            journal,
            &mut port,
            &fixture.installation,
            &fixture.data,
        )
        .unwrap()
        .unwrap()
    };

    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let status = recover(&mut journal);
    assert_eq!(status.blocker, Some(DeployError::RecoveryConflict));
    assert!(journal.has_unresolved_displacement(step.op).unwrap());
    let reports = journal.unexpected_displacements(step.op).unwrap();
    let [(at, evidence)] = reports.as_slice() else {
        panic!("expected exactly one stage report: {reports:?}");
    };
    assert_eq!(at.slot(), BackupSlot::StageDisplaced);
    assert_eq!(evidence.retained, Artifact::Regular(foreign));
    assert!(status.retained.contains(at));
    assert_eq!(fs::read(&stage).unwrap(), EDIT);
    assert_eq!(fs::read(&displaced).unwrap(), BASE);
    drop(journal);

    // Restore a clean exchange shape without discarding either object. A
    // readable scan cannot clear the operator-review latch.
    let held = directory.join("operator-copy");
    fs::rename(&stage, &held).unwrap();
    fs::rename(&displaced, &stage).unwrap();
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    assert!(journal.has_unresolved_displacement(step.op).unwrap());
    let status = recover(&mut journal);
    assert_eq!(status.blocker, Some(DeployError::RecoveryConflict));
    assert!(status.retained.contains(at));
    assert_eq!(journal.unexpected_displacements(step.op).unwrap(), reports);
    assert_eq!(fs::read(&held).unwrap(), EDIT);
    assert_eq!(fs::read(&stage).unwrap(), BASE);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);
    println!(
        "stage displacement: RecoveryConflict, slot=stage, latch survives reopen, all bytes preserved"
    );
}

fn inputs_three() -> ResolvedInputs {
    let mut inputs = inputs();
    inputs.manifests.get_mut(&ModId::new(7)).unwrap().insert(
        0,
        TargetFile {
            root: RootRole::Data,
            relative: RelativePath::parse("textures/second.dds").unwrap(),
        },
    );
    inputs
}

fn restore_spec(forward: &marduk_core::recovery::PreparedStep) -> StepSpec {
    let original = forward.spec.original.clone();
    let output = match &original.observation {
        PreState::Absent => StepOutput::Absent,
        PreState::Regular(_) => {
            StepOutput::Original(original.backup.expect("original backup recorded"))
        }
    };
    StepSpec {
        target: forward.spec.target.clone(),
        original,
        pre: match &forward.staged {
            Some((_, fingerprint)) => PreState::Regular(fingerprint.clone()),
            None => PreState::Absent,
        },
        output,
    }
}

fn undo_spec(forward: &marduk_core::recovery::PreparedStep) -> StepSpec {
    let output = match &forward.spec.pre {
        PreState::Absent => StepOutput::Absent,
        PreState::Regular(_) => {
            StepOutput::Original(forward.step_pre.backup.expect("step backup recorded"))
        }
    };
    StepSpec {
        target: forward.spec.target.clone(),
        original: forward.spec.original.clone(),
        pre: match &forward.staged {
            Some((_, fingerprint)) => PreState::Regular(fingerprint.clone()),
            None => PreState::Absent,
        },
        output,
    }
}

fn execute_forward(port: &mut NativeEffects, step: &marduk_core::recovery::PreparedStep) {
    let outcome = match (&step.spec.pre, &step.spec.output, step.staged.as_ref()) {
        (PreState::Regular(expected), _, Some((stage, _))) => {
            port.replace_existing_retain_displaced(&step.spec.target, expected, *stage, step.retain)
        }
        (PreState::Regular(expected), StepOutput::Absent, _) => {
            port.detach_existing_retain(&step.spec.target, expected, step.retain)
        }
        other => panic!("unexpected forward restore shape: {other:?}"),
    };
    assert!(matches!(outcome, EffectOutcome::Observed(_)), "{outcome:?}");
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn restart_after_record_undo_uses_the_sealed_stage_fingerprint() {
    let fixture = Fixture::new();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    let op = journal.claim(Claim::Deploy(plan.clone())).unwrap();

    let mut steps = Vec::new();
    for (ordinal, intent) in plan.intents.iter().enumerate() {
        steps.push(
            port.prepare(
                op,
                u32::try_from(ordinal).unwrap(),
                StepDirection::Forward,
                &StepSpec {
                    target: intent.target.clone(),
                    original: PreImage {
                        observation: intent.original.clone(),
                        backup: None,
                    },
                    pre: intent.original.clone(),
                    output: StepOutput::Source(intent.source().unwrap().clone()),
                },
                None,
            )
            .unwrap(),
        );
    }
    journal.seal(op, steps.clone()).unwrap();
    journal
        .set_phase(
            op,
            marduk_core::deployment::Phase::Prepared,
            marduk_core::deployment::Phase::Applying,
        )
        .unwrap();

    let index = plan
        .intents
        .iter()
        .position(|intent| intent.target.target.relative.as_str() == WINNER)
        .unwrap();
    let forward = &steps[index];
    journal
        .record_step(
            op,
            forward.ordinal,
            StepPhase::Ready,
            StepPhase::Attempting,
            None,
        )
        .unwrap();
    execute_forward(&mut port, forward);
    journal
        .set_phase(
            op,
            marduk_core::deployment::Phase::Applying,
            marduk_core::deployment::Phase::RollingBack,
        )
        .unwrap();

    // Core prepares the rollback step and records it before the cut.
    let undo = port
        .prepare(
            op,
            forward.ordinal,
            StepDirection::Undo,
            &undo_spec(forward),
            None,
        )
        .unwrap();
    journal
        .record_undo(op, forward.ordinal, undo.clone())
        .unwrap();
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);

    drop(port);
    drop(journal);

    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let mut port = fixture.adapter();
    let status = marduk_core::recovery::recover_pending(
        &mut journal,
        &mut port,
        &fixture.installation,
        &fixture.data,
    )
    .unwrap()
    .unwrap();
    assert_eq!(status.phase, marduk_core::deployment::Phase::RolledBack);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
    let rows = journal.steps(op).unwrap();
    assert_eq!(rows[index].undo.as_ref(), Some(&undo));
    assert_eq!(journal.root_state(&fixture.data).unwrap().pending, None);
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn restart_mid_restore_continues_in_reverse_order() {
    let fixture = Fixture::new();
    fs::write(fixture.target("second.dds"), b"second\n").unwrap();
    fs::create_dir_all(fixture.app.join("mods/7/textures")).unwrap();
    fs::write(fixture.app.join("mods/7/textures/second.dds"), b"second\n").unwrap();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs_three(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    let status =
        marduk_core::deployment::commit_deployment(&mut journal, &mut port, plan.id, || false)
            .unwrap();
    assert_eq!(status.phase, marduk_core::deployment::Phase::Completed);
    let generation = status.generation.expect("committed generation");
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);
    assert_eq!(fs::read(fixture.target("second.dds")).unwrap(), b"second\n");

    // Start Restore and record every reverse step, then apply the first one
    // (highest ordinal) without acknowledging it before the cut.
    let record = journal.generation(generation).unwrap();
    let restore = journal
        .claim(Claim::Restore {
            installation: fixture.installation.clone(),
            data: fixture.data.clone(),
            generation,
            settings: None,
        })
        .unwrap();
    let mut steps = Vec::new();
    for row in record.steps.iter().rev() {
        steps.push(
            port.prepare(
                restore,
                row.prepared.ordinal,
                StepDirection::Forward,
                &restore_spec(&row.prepared),
                None,
            )
            .unwrap(),
        );
    }
    journal.seal(restore, steps.clone()).unwrap();
    journal
        .set_phase(
            restore,
            marduk_core::deployment::Phase::Prepared,
            marduk_core::deployment::Phase::Restoring,
        )
        .unwrap();
    let first = &steps[0];
    assert!(
        matches!(first.spec.pre, PreState::Regular(_)),
        "the first restore step must exercise an exchange"
    );
    journal
        .record_step(
            restore,
            first.ordinal,
            StepPhase::Ready,
            StepPhase::Attempting,
            None,
        )
        .unwrap();
    execute_forward(&mut port, first);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);

    drop(port);
    drop(journal);

    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let mut port = fixture.adapter();
    let status = marduk_core::recovery::recover_pending(
        &mut journal,
        &mut port,
        &fixture.installation,
        &fixture.data,
    )
    .unwrap()
    .unwrap();
    assert_eq!(status.phase, marduk_core::deployment::Phase::Completed);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert_eq!(fs::read(fixture.target("second.dds")).unwrap(), b"second\n");
    assert!(!fixture.target(ONLY_A).exists());
    assert_eq!(
        fs::read(fixture.target("textures/untouched.txt")).unwrap(),
        b"keep\n"
    );
    assert_eq!(journal.root_state(&fixture.data).unwrap().pending, None);
    assert_eq!(journal.root_state(&fixture.data).unwrap().active, None);
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn unreadable_private_slot_is_unavailable_not_absent() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    drop(fixture.journal());
    let mut port = fixture.adapter();
    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(ONLY_A).unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    assert_eq!(
        port.observe(&bound),
        marduk_core::recovery::Observation::Absent
    );
    let source = port
        .source(ModId::new(7), &RelativePath::parse(ONLY_A).unwrap())
        .unwrap();
    let op = OperationId::try_from_u64(1).unwrap();
    let step = port
        .prepare(
            op,
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: PreImage {
                    observation: PreState::Absent,
                    backup: None,
                },
                pre: PreState::Absent,
                output: StepOutput::Source(source),
            },
            None,
        )
        .unwrap();

    let stage = fixture.effect_dir(op, 0).join("stage");
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o000)).unwrap();
    let evidence = port.inspect_step(&step);
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        evidence.stage,
        marduk_core::recovery::Artifact::Unavailable,
        "an unreadable stage is unavailable evidence, not an empty slot"
    );
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn prepared_private_artifacts_are_durable_and_unpublished() {
    let fixture = Fixture::new();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    let op = journal.claim(Claim::Deploy(plan.clone())).unwrap();
    let mut steps = Vec::new();
    for (ordinal, intent) in plan.intents.iter().enumerate() {
        steps.push(
            port.prepare(
                op,
                u32::try_from(ordinal).unwrap(),
                StepDirection::Forward,
                &StepSpec {
                    target: intent.target.clone(),
                    original: PreImage {
                        observation: intent.original.clone(),
                        backup: None,
                    },
                    pre: intent.original.clone(),
                    output: StepOutput::Source(intent.source().unwrap().clone()),
                },
                None,
            )
            .unwrap(),
        );
    }
    journal.seal(op, steps.clone()).unwrap();

    // Prepare must return with the private evidence readable by a fresh port
    // and no public effect; the cut here is before any rename.
    drop(port);
    let mut port = fixture.adapter();
    for step in &steps {
        let evidence = port.inspect_step(step);
        assert_eq!(
            evidence.target,
            match &step.spec.pre {
                PreState::Absent => marduk_core::recovery::Observation::Absent,
                PreState::Regular(fingerprint) =>
                    marduk_core::recovery::Observation::Regular(fingerprint.clone()),
            }
        );
        assert_eq!(
            evidence.stage,
            marduk_core::recovery::Artifact::Regular(step.staged.as_ref().unwrap().1.clone())
        );
    }
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
    let status = marduk_core::recovery::recover_pending(
        &mut journal,
        &mut port,
        &fixture.installation,
        &fixture.data,
    )
    .unwrap()
    .unwrap();
    assert_eq!(status.phase, marduk_core::deployment::Phase::Cancelled);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn private_chain_is_synced_before_the_first_public_effect() {
    let fixture = Fixture::new();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    port.proof_record_events();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    let status = commit_deployment(&mut journal, &mut port, plan.id, || false).unwrap();
    assert_eq!(status.phase, marduk_core::deployment::Phase::Completed);

    let events = port.proof_events().expect("recording was enabled");
    let first_effect = events
        .iter()
        .position(|event| matches!(event, ProofEvent::PublicEffect))
        .expect("the commit publishes at least one file");
    let before = &events[..first_effect];
    let app = fs::canonicalize(&fixture.app).unwrap();
    for ordinal in 0..plan.intents.len() {
        let directory = fixture.effect_dir(status.id, u32::try_from(ordinal).unwrap());
        let mut current = Some(directory.as_path());
        while let Some(path) = current {
            let resolved = fs::canonicalize(path).unwrap();
            assert!(
                before.iter().any(
                    |event| matches!(event, ProofEvent::Synced(synced) if *synced == resolved)
                ),
                "{} was not synced before the first public effect",
                path.display()
            );
            if resolved == app {
                break;
            }
            current = path.parent();
        }
    }
    // The chain never crosses the app-owned root.
    for event in events {
        if let ProofEvent::Synced(path) = event {
            assert!(
                path.starts_with(&app),
                "synced outside the app root: {}",
                path.display()
            );
        }
    }
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn sync_chain_stops_at_the_resolved_root_for_a_symlinked_library_spelling() {
    let fixture = Fixture::new();
    let mut port = fixture.adapter();
    let alias = fixture.temp_path().join("app-alias");
    std::os::unix::fs::symlink(&fixture.app, &alias).unwrap();
    let op = OperationId::try_from_u64(1).unwrap();
    let directory = fixture.effect_dir(op, 0);
    fs::create_dir_all(&directory).unwrap();

    port.proof_record_events();
    port.proof_sync_chain_with_library_spelling(&directory, &alias)
        .unwrap();

    let app = fs::canonicalize(&fixture.app).unwrap();
    let above = app.parent().unwrap();
    let synced: Vec<&Path> = port
        .proof_events()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            ProofEvent::Synced(path) => Some(path.as_path()),
            ProofEvent::PublicEffect => None,
        })
        .collect();
    assert_eq!(synced.last().copied(), Some(app.as_path()));
    assert!(
        !synced.iter().any(|path| *path == above),
        "the chain continued above the app root into {}",
        above.display()
    );
    assert!(!synced.iter().any(|path| *path == Path::new("/")));
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn sync_chain_refuses_a_directory_outside_the_resolved_root() {
    let fixture = Fixture::new();
    let mut port = fixture.adapter();
    let outside = fixture.temp_path().join("outside-root");
    fs::create_dir_all(&outside).unwrap();

    port.proof_record_events();
    assert_eq!(
        port.proof_sync_chain_with_library_spelling(&outside, &fixture.app),
        Err(RootError::OutsideBoundary)
    );
    assert!(
        port.proof_events().unwrap().is_empty(),
        "a directory outside the app root was synced"
    );
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn profile_revision_refuses_a_catalog_replaced_by_a_link() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    drop(journal);
    let mut port = fixture.adapter();
    let catalog = fixture.app.join("catalog.sqlite3");
    fs::rename(&catalog, fixture.app.join("catalog.original")).unwrap();
    std::os::unix::fs::symlink("/dev/null", &catalog).unwrap();

    assert_eq!(
        port.profile_revision(ProfileId::new(1)),
        Err(DeployError::Io)
    );
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn restore_time_external_edit_conflicts_and_preserves_external_bytes() {
    let fixture = Fixture::new();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();
    let status =
        marduk_core::deployment::commit_deployment(&mut journal, &mut port, plan.id, || false)
            .unwrap();
    let deploy = status.id;
    let generation = status.generation.unwrap();
    let record = journal.generation(generation).unwrap();
    let winner_row = record
        .steps
        .iter()
        .find(|row| row.prepared.spec.target.target.relative.as_str() == WINNER)
        .expect("winner deploy row");
    let restore = journal
        .claim(Claim::Restore {
            installation: fixture.installation.clone(),
            data: fixture.data.clone(),
            generation,
            settings: None,
        })
        .unwrap();
    let mut steps = Vec::new();
    for row in record.steps.iter().rev() {
        steps.push(
            port.prepare(
                restore,
                row.prepared.ordinal,
                StepDirection::Forward,
                &restore_spec(&row.prepared),
                None,
            )
            .unwrap(),
        );
    }
    journal.seal(restore, steps.clone()).unwrap();
    journal
        .set_phase(
            restore,
            marduk_core::deployment::Phase::Prepared,
            marduk_core::deployment::Phase::Restoring,
        )
        .unwrap();
    let step = steps
        .iter()
        .find(|step| step.spec.target.target.relative.as_str() == WINNER)
        .expect("winner restore step");
    journal
        .record_step(
            restore,
            step.ordinal,
            StepPhase::Ready,
            StepPhase::Attempting,
            None,
        )
        .unwrap();

    fs::write(fixture.target(WINNER), EDIT).unwrap();
    let expected = match &step.spec.pre {
        PreState::Regular(fingerprint) => fingerprint,
        PreState::Absent => panic!("restore pre must be regular"),
    };
    let (stage, _) = step.staged.as_ref().unwrap();
    let outcome =
        port.replace_existing_retain_displaced(&step.spec.target, expected, *stage, step.retain);
    assert!(matches!(outcome, EffectOutcome::Conflict(_)), "{outcome:?}");
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), EDIT);
    let original = fixture.effect_dir(deploy, winner_row.prepared.ordinal);
    assert_eq!(fs::read(original.join("original")).unwrap(), BASE);
    let forward = fixture.effect_dir(restore, step.ordinal);
    assert_eq!(fs::read(forward.join("step")).unwrap(), POST);
    assert!(!forward.join("displaced").exists());
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn preexisting_ops_redirect_is_refused_before_any_write_outside_the_app_root() {
    let fixture = Fixture::new();
    let mut journal = fixture.journal();
    let mut port = fixture.adapter();
    let plan = marduk_core::deployment::preview_deployment(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
    )
    .unwrap();

    let outside = fixture.temp_path().join("outside");
    fs::create_dir(&outside).unwrap();
    let ops = fixture.app.join("effects/ops");
    std::os::unix::fs::symlink(&outside, &ops).unwrap();

    let error =
        marduk_core::deployment::commit_deployment(&mut journal, &mut port, plan.id, || false)
            .unwrap_err();
    assert_eq!(error, DeployError::TargetUnavailable);
    assert!(
        fs::read_dir(&outside).unwrap().next().is_none(),
        "no operation artifact may be written through the redirect"
    );
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert_eq!(fs::read_link(&ops).unwrap(), outside);
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn unqualified_app_root_is_refused_before_any_write() {
    let fixture = Fixture::new();
    let unqualified = Path::new("/sys/kernel");
    assert!(!marduk_platform::effects::volume_qualified(unqualified));
    let error = NativeEffects::open(unqualified, &fixture.game, LAYOUT).unwrap_err();
    assert_eq!(error, DeployError::UnsupportedTarget);
    assert!(!fixture.app.join("effects").exists());
}

/// Prepare one checked exchange of `winner.dds` and run it, returning the port,
/// the sealed step, the expected pre-image and the clean evidence it reported.
fn run_exchange(fixture: &Fixture) -> (NativeEffects, PreparedStep, Fingerprint, Evidence) {
    drop(fixture.journal());
    let mut port = fixture.adapter();
    let relative = RelativePath::parse(WINNER).unwrap();
    let bound = port
        .resolve_target(&TargetFile {
            root: RootRole::Data,
            relative: relative.clone(),
        })
        .unwrap();
    let expected = marduk_platform::effects::fingerprint_path(&fixture.target(WINNER)).unwrap();
    let source = port.source(ModId::new(7), &relative).unwrap();
    let step = port
        .prepare(
            OperationId::try_from_u64(1).unwrap(),
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound,
                original: PreImage {
                    observation: PreState::Regular(expected.clone()),
                    backup: None,
                },
                pre: PreState::Regular(expected.clone()),
                output: StepOutput::Source(source),
            },
            None,
        )
        .unwrap();
    let staged = step.staged.as_ref().expect("exchange stages new bytes").0;
    let outcome =
        port.replace_existing_retain_displaced(&step.spec.target, &expected, staged, step.retain);
    let EffectOutcome::Observed(evidence) = outcome else {
        panic!("the normal exchange must report a clean outcome, got {outcome:?}");
    };
    assert_eq!(evidence.stage, Artifact::Absent);
    assert_eq!(evidence.retained, Artifact::Regular(expected.clone()));
    (port, step, expected, evidence)
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn an_occupied_distinct_slot_never_settles_with_an_unaccounted_stage() {
    let fixture = Fixture::new();
    let (mut port, step, expected, clean) = run_exchange(&fixture);
    let directory = fixture.effect_dir(step.op, step.ordinal);
    let stage = directory.join("stage");
    let displaced = directory.join("displaced");
    // Both exchange slots now hold an object: the stage holds something the
    // exchange never produced, and the distinct slot holds the expected bytes.
    // A rename keeps the retained inode's exact fingerprint.
    fs::rename(&stage, &displaced).unwrap();
    fs::write(&stage, b"unexpected\n").unwrap();

    let observed = port.inspect_step(&step);
    assert_ne!(
        observed, clean,
        "an unaccounted stage must change the evidence"
    );
    assert_eq!(observed.retained, Artifact::Regular(expected));
    let barrier = port.durability_barrier(&step, &clean);
    assert!(
        matches!(barrier, BarrierOutcome::Ambiguous(_)),
        "a matching distinct fingerprint must not settle while the stage is unaccounted: {barrier:?}"
    );
    assert_eq!(fs::read(&stage).unwrap(), b"unexpected\n");
    assert_eq!(fs::read(&displaced).unwrap(), BASE);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn an_unreadable_stage_never_settles_with_an_expected_distinct_slot() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    let (mut port, step, expected, clean) = run_exchange(&fixture);
    let directory = fixture.effect_dir(step.op, step.ordinal);
    let stage = directory.join("stage");
    let displaced = directory.join("displaced");
    fs::rename(&stage, &displaced).unwrap();
    fs::write(&stage, b"unreadable\n").unwrap();
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o000)).unwrap();

    let observed = port.inspect_step(&step);
    assert_eq!(observed.retained, Artifact::Regular(expected));
    assert!(
        !matches!(observed.stage, Artifact::Absent),
        "an unreadable stage must not be reported as absent"
    );
    let barrier = port.durability_barrier(&step, &clean);
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        matches!(barrier, BarrierOutcome::Ambiguous(_)),
        "an unreadable stage must not settle behind a matching distinct slot: {barrier:?}"
    );
    assert_eq!(fs::read(&displaced).unwrap(), BASE);
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn a_normal_exchange_still_settles_cleanly() {
    let fixture = Fixture::new();
    let (mut port, step, expected, clean) = run_exchange(&fixture);
    let evidence = port.inspect_step(&step);
    assert_eq!(evidence, clean);
    assert_eq!(
        evidence.stage,
        Artifact::Absent,
        "the stage alias is consumed by a clean exchange"
    );
    assert_eq!(evidence.retained, Artifact::Regular(expected));
    let barrier = port.durability_barrier(&step, &evidence);
    assert!(
        matches!(barrier, BarrierOutcome::Durable(_)),
        "the normal exchange must keep settling cleanly: {barrier:?}"
    );
    let directory = fixture.effect_dir(step.op, step.ordinal);
    assert_eq!(fs::read(directory.join("stage")).unwrap(), BASE);
    assert!(!directory.join("displaced").exists());
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);
}

// ---------------------------------------------------------------------------
// Linux physical hardlink session.
// ---------------------------------------------------------------------------

use std::os::unix::fs::MetadataExt;

use marduk_core::deployment::{DeploymentMode, preview_deployment_mode};

fn linked_identity(path: &Path) -> (u64, u64, u64) {
    let metadata = fs::metadata(path).unwrap();
    (metadata.dev(), metadata.ino(), metadata.nlink())
}

impl Fixture {
    fn hardlink_adapter(&self) -> NativeEffects {
        NativeEffects::open_with_mode(&self.app, &self.game, LAYOUT, DeploymentMode::LinuxHardlink)
            .unwrap()
    }

    fn staged_winner(&self) -> PathBuf {
        self.library(WINNER)
    }

    fn library(&self, relative: &str) -> PathBuf {
        self.app.join("mods/7").join(relative)
    }
}

/// Create a nested Btrfs subvolume; the guard deletes it before its parent
/// temporary directory is removed.
struct Subvolume {
    path: PathBuf,
}

impl Subvolume {
    fn create(path: &Path) -> Option<Self> {
        std::process::Command::new("btrfs")
            .arg("subvolume")
            .arg("create")
            .arg(path)
            .status()
            .ok()?
            .success()
            .then(|| Self {
                path: path.to_path_buf(),
            })
    }
}

impl Drop for Subvolume {
    fn drop(&mut self) {
        let _ = std::process::Command::new("btrfs")
            .arg("subvolume")
            .arg("delete")
            .arg(&self.path)
            .status();
    }
}

fn prepare_forward(
    port: &mut NativeEffects,
    target: &BoundTarget,
    ordinal: u32,
    relative: &str,
    pre: PreState,
) -> PreparedStep {
    let source = port
        .source(ModId::new(7), &RelativePath::parse(relative).unwrap())
        .unwrap();
    port.prepare(
        OperationId::try_from_u64(1).unwrap(),
        ordinal,
        StepDirection::Forward,
        &StepSpec {
            target: target.clone(),
            original: PreImage {
                observation: pre.clone(),
                backup: None,
            },
            pre,
            output: StepOutput::Source(source),
        },
        None,
    )
    .unwrap()
}

fn ino_of(fingerprint: &Fingerprint) -> u64 {
    match fingerprint.identity {
        marduk_core::root_identity::NativeIdentity::Linux { ino, .. } => ino,
        _ => panic!("these witnesses run on Linux"),
    }
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_publication_links_the_library_file() {
    let fixture = Fixture::new();
    drop(fixture.journal());
    let mut port = fixture.hardlink_adapter();
    let library_path = fixture.staged_winner();
    let only_library = fixture.library(ONLY_A);
    let only_before = linked_identity(&only_library);
    let library_before = linked_identity(&library_path);

    // A new file: the public name is the approved library inode and no
    // operation-owned mod copy exists.
    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(ONLY_A).unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    let step = prepare_forward(&mut port, &bound, 0, ONLY_A, PreState::Absent);
    let (stage_ref, sealed) = step.staged.as_ref().unwrap();
    assert!(
        !fixture
            .effect_dir(step.op, step.ordinal)
            .join("stage")
            .exists(),
        "prepare writes no mod stage copy"
    );
    let outcome = port.publish_new_absent(&bound, *stage_ref);
    let EffectOutcome::Observed(evidence) = outcome else {
        panic!("expected a linked publication: {outcome:?}");
    };
    let created = fixture.target(ONLY_A);
    let (created_dev, created_ino, created_links) = linked_identity(&created);
    assert_eq!(
        (created_dev, created_ino),
        (only_before.0, only_before.1),
        "the public name is the approved library inode"
    );
    assert_eq!(
        created_links, 2,
        "the library file and the public name share one inode"
    );
    assert_eq!(
        ino_of(sealed),
        only_before.1,
        "the sealed object is the library file"
    );
    assert_ne!(
        only_before.1, library_before.1,
        "the two library files are distinct inodes"
    );
    assert_eq!(fs::read(&created).unwrap(), ONLY);
    assert_eq!(
        evidence.stage,
        Artifact::Regular(sealed.clone()),
        "the sealed library object is what the step reports"
    );

    // An existing file: the original moves to the recorded displaced slot and
    // the public name becomes another link to the same library inode.
    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(WINNER).unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    let original = marduk_platform::effects::fingerprint_path(&fixture.target(WINNER)).unwrap();
    let step = prepare_forward(
        &mut port,
        &bound,
        1,
        WINNER,
        PreState::Regular(original.clone()),
    );
    let (stage_ref, _) = step.staged.as_ref().unwrap();
    let outcome =
        port.replace_existing_retain_displaced(&bound, &original, *stage_ref, step.retain);
    let EffectOutcome::Observed(_) = outcome else {
        panic!("expected a linked exchange: {outcome:?}");
    };
    let winner = fixture.target(WINNER);
    let (winner_dev, winner_ino, winner_links) = linked_identity(&winner);
    let (library_dev, library_ino, library_links) = linked_identity(&library_path);
    assert_eq!(
        (winner_dev, winner_ino),
        (library_dev, library_ino),
        "the replaced name is the approved library inode"
    );
    assert_eq!(
        (winner_links, library_links),
        (2, 2),
        "the replaced target and its library file share one inode"
    );
    println!(
        "hardlink direct-link witness: library=(dev {library_dev}, ino {library_ino}, \
         nlink {library_links}) winner=(dev {winner_dev}, ino {winner_ino}, nlink {winner_links})"
    );
    assert_eq!(fs::read(&winner).unwrap(), POST);
    assert_eq!(
        fs::read(fixture.effect_dir(step.op, step.ordinal).join("displaced")).unwrap(),
        BASE
    );
    assert!(
        !fixture
            .effect_dir(step.op, step.ordinal)
            .join("stage")
            .exists(),
        "no mod stage copy exists for the replaced target"
    );
}

/// A library file that already carries links from a previous target or a
/// retained slot is a valid input; the link count is not a fixed shape.
#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_multi_link_library_is_accepted() {
    let fixture = Fixture::new();
    drop(fixture.journal());
    let mut port = fixture.hardlink_adapter();
    let library_path = fixture.staged_winner();
    let second_target = fixture.target("textures/second-target.dds");
    fs::hard_link(&library_path, &second_target).unwrap();
    let retained = fixture.temp_path().join("retained-winner.dds");
    fs::hard_link(&library_path, &retained).unwrap();
    assert_eq!(linked_identity(&library_path).2, 3);

    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(WINNER).unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    let original = marduk_platform::effects::fingerprint_path(&fixture.target(WINNER)).unwrap();
    let step = prepare_forward(
        &mut port,
        &bound,
        1,
        WINNER,
        PreState::Regular(original.clone()),
    );
    let (stage_ref, sealed) = step.staged.as_ref().unwrap();
    assert_eq!(
        ino_of(sealed),
        linked_identity(&library_path).1,
        "a three-link library is accepted as the publication object"
    );
    let outcome =
        port.replace_existing_retain_displaced(&bound, &original, *stage_ref, step.retain);
    assert!(matches!(outcome, EffectOutcome::Observed(_)));
    assert_eq!(linked_identity(&fixture.target(WINNER)).1, ino_of(sealed));
    assert_eq!(linked_identity(&library_path).2, 4);

    // A second target of the same library file is not a conflict: the step's
    // own publication is still credited by identity.
    let evidence = port.inspect_step(&step);
    assert_eq!(
        evidence.target,
        marduk_core::recovery::Observation::Regular(sealed.clone())
    );
    assert_eq!(fs::read(&second_target).unwrap(), POST);
    assert_eq!(fs::read(&retained).unwrap(), POST);
    assert_eq!(linked_identity(&library_path).2, 4);
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_interrupted_exchange_resumes_by_link() {
    let fixture = Fixture::new();
    drop(fixture.journal());
    let mut port = fixture.hardlink_adapter();
    let library_path = fixture.staged_winner();
    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(WINNER).unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    let original = marduk_platform::effects::fingerprint_path(&fixture.target(WINNER)).unwrap();
    let step = prepare_forward(
        &mut port,
        &bound,
        1,
        WINNER,
        PreState::Regular(original.clone()),
    );
    let directory = fixture.effect_dir(step.op, step.ordinal);
    // The cut shape: the target name moved to the retain slot, so neither the
    // retain nor the library link exists at the public name yet.
    fs::rename(fixture.target(WINNER), directory.join("displaced")).unwrap();
    assert!(!fixture.target(WINNER).exists());

    let outcome = port
        .resume_interrupted_exchange(&step, marduk_core::recovery::InterruptedExchange::Complete);
    let EffectOutcome::Observed(_) = outcome else {
        panic!("completing the cut exchange must link, not conflict: {outcome:?}");
    };
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), POST);
    assert_eq!(fs::read(directory.join("displaced")).unwrap(), BASE);
    assert_eq!(
        (
            linked_identity(&fixture.target(WINNER)).0,
            linked_identity(&fixture.target(WINNER)).1
        ),
        (
            linked_identity(&library_path).0,
            linked_identity(&library_path).1
        ),
        "the resumed publication is a link to the library inode, not a rename"
    );
    assert_eq!(linked_identity(&fixture.target(WINNER)).2, 2);
    assert!(
        !directory.join("stage").exists(),
        "resuming writes no mod stage copy"
    );
}

#[test]
#[ignore = "requires TMPDIR on Btrfs and a non-root user"]
fn hardlink_transfer_error_fails_without_success_commit() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    // A root or capability-holding test process can write through the mode
    // bits. Probe the ordinary denial instead of assuming the user identity.
    let parent = fixture.target("textures");
    let mut journal = fixture.journal();
    let mut port = fixture.hardlink_adapter();
    let plan = preview_deployment_mode(
        &mut journal,
        &mut port,
        &profile(),
        &inputs(),
        &fixture.installation,
        &fixture.data,
        DeploymentMode::LinuxHardlink,
        marduk_core::deployment::DeploymentSettings::AssetsOnly,
    )
    .unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();
    let denied = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.join("access-probe"))
        .is_err();
    let result = if denied {
        commit_deployment(&mut journal, &mut port, plan.id, || false)
    } else {
        fs::remove_file(parent.join("access-probe")).ok();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: access denial does not apply to this test process");
        return;
    };
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();

    let error = result.unwrap_err();
    assert!(
        matches!(
            error,
            DeployError::Io | DeployError::RecoveryConflict | DeployError::TargetUnavailable
        ),
        "the native failure is fatal: {error:?}"
    );
    assert_eq!(fs::read(fixture.target(WINNER)).unwrap(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
    assert_eq!(journal.root_state(&fixture.data).unwrap().active, None);
    assert_eq!(
        journal.claimed(plan.id).unwrap().unwrap().generation,
        None,
        "a failed hardlink deploy creates no generation"
    );
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_cross_domain_refuses_before_publication() {
    let temp = tempfile::tempdir().unwrap();
    assert!(
        marduk_platform::effects::volume_qualified(temp.path()),
        "this witness needs a qualified volume; point TMPDIR at Btrfs"
    );
    let app = temp.path().join("app-subvolume");
    let _subvolume = Subvolume::create(&app).unwrap_or_else(|| {
        panic!("this witness needs a Btrfs scratch so a nested subvolume can be created")
    });
    let game = temp.path().join("Skyrim Special Edition");
    fs::create_dir_all(game.join("Data/textures")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
    fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
    fs::create_dir_all(app.join("mods/7/textures")).unwrap();
    fs::write(app.join("mods/7/textures/winner.dds"), POST).unwrap();
    fs::write(app.join("mods/7/textures/a-only.dds"), ONLY).unwrap();

    let binding = marduk_platform::bind_installation(&game, &LAYOUT).unwrap();
    let (installation, data) = binding.identities();
    let (installation, data) = (installation.clone(), data.clone());
    drop(binding);
    let mut journal = OperationJournal::open(&app).unwrap();
    seed_revision_files(&app);
    journal
        .select_verified_installation(&game, &installation, &data)
        .unwrap();
    let mut port =
        NativeEffects::open_with_mode(&app, &game, LAYOUT, DeploymentMode::LinuxHardlink).unwrap();
    let target = TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(WINNER).unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    let original =
        marduk_platform::effects::fingerprint_path(&game.join("Data/textures/winner.dds")).unwrap();
    let source = port
        .source(ModId::new(7), &RelativePath::parse(WINNER).unwrap())
        .unwrap();
    let error = port
        .prepare(
            OperationId::try_from_u64(1).unwrap(),
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(original.clone()),
                    backup: None,
                },
                pre: PreState::Regular(original),
                output: StepOutput::Source(source),
            },
            None,
        )
        .unwrap_err();
    assert_eq!(
        error,
        DeployError::UnsupportedTarget,
        "a separate link domain is refused before any public write"
    );
    assert_eq!(
        fs::read(&game.join("Data/textures/winner.dds")).unwrap(),
        BASE
    );
    assert!(!game.join("Data/textures/a-only.dds").exists());
    drop(journal);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn settings_same_volume_btrfs_roundtrip() {
    use marduk_core::deployment::{SettingsDigest, SettingsRoots};
    use marduk_core::ids::ProfileId;
    use marduk_core::targets::RootRole;
    use sha2::{Digest, Sha256};

    fn digest(bytes: &[u8]) -> SettingsDigest {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        SettingsDigest {
            sha256: hasher.finalize().into(),
            len: bytes.len() as u64,
        }
    }

    let temp = tempfile::tempdir().unwrap();
    assert!(
        marduk_platform::effects::volume_qualified(temp.path()),
        "this witness needs a qualified volume"
    );
    let app = temp.path().join("app");
    let game = temp.path().join("Skyrim Special Edition");
    let plugins = temp.path().join("settings/PluginSettings");
    let ini = temp.path().join("settings/GameIni");
    fs::create_dir_all(game.join("Data")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
    fs::create_dir_all(&plugins).unwrap();
    fs::create_dir_all(&ini).unwrap();
    fs::create_dir_all(app.join("profiles/1")).unwrap();
    fs::write(app.join("profiles/1/profile.toml"), b"name = \"Fixture\"\n").unwrap();
    fs::write(plugins.join("plugins.txt"), b"original\n").unwrap();
    fs::write(ini.join("Skyrim.ini"), b"original-ini\n").unwrap();

    let paths = marduk_platform::steam::SettingsPaths {
        plugins: plugins.clone(),
        ini: ini.clone(),
    };
    let binding = marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini).unwrap();
    let roots = SettingsRoots {
        plugins: binding.identities().0.clone(),
        ini: binding.identities().1.clone(),
    };
    let mut port = NativeEffects::open_with_mode_and_settings(
        &app,
        &game,
        LAYOUT,
        DeploymentMode::LinuxHardlink,
        Some(paths),
    )
    .unwrap();
    port.verify_settings(&roots).unwrap();

    let op = OperationId::try_from_u64(1).unwrap();
    let plugin_target = TargetFile {
        root: RootRole::PluginSettings,
        relative: RelativePath::parse("plugins.txt").unwrap(),
    };
    let plugin_bound = port.resolve_target(&plugin_target).unwrap();
    let plugin_pre = match port.observe(&plugin_bound) {
        marduk_core::recovery::Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected a live plugins.txt: {other:?}"),
    };
    let plugin_payload = b"*A.esp\nB.esp\n";
    let plugin_step = port
        .prepare(
            op,
            0,
            StepDirection::Forward,
            &StepSpec {
                target: plugin_bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(plugin_pre.clone()),
                    backup: None,
                },
                pre: PreState::Regular(plugin_pre.clone()),
                output: StepOutput::Settings(digest(plugin_payload)),
            },
            Some(plugin_payload),
        )
        .unwrap();
    let plugin_outcome = port.replace_existing_retain_displaced(
        &plugin_bound,
        &plugin_pre,
        plugin_step.staged.as_ref().unwrap().0,
        plugin_step.retain,
    );
    assert!(
        matches!(plugin_outcome, EffectOutcome::Observed(_)),
        "{plugin_outcome:?}"
    );
    assert_eq!(
        fs::read(plugins.join("plugins.txt")).unwrap(),
        plugin_payload
    );

    let ini_target = TargetFile {
        root: RootRole::GameIni,
        relative: RelativePath::parse("Skyrim.ini").unwrap(),
    };
    let ini_bound = port.resolve_target(&ini_target).unwrap();
    let ini_pre = match port.observe(&ini_bound) {
        marduk_core::recovery::Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected a live Skyrim.ini: {other:?}"),
    };
    let ini_payload = b"profile-ini\n";
    let ini_step = port
        .prepare(
            op,
            1,
            StepDirection::Forward,
            &StepSpec {
                target: ini_bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(ini_pre.clone()),
                    backup: None,
                },
                pre: PreState::Regular(ini_pre.clone()),
                output: StepOutput::Settings(digest(ini_payload)),
            },
            Some(ini_payload),
        )
        .unwrap();
    let ini_outcome = port.replace_existing_retain_displaced(
        &ini_bound,
        &ini_pre,
        ini_step.staged.as_ref().unwrap().0,
        ini_step.retain,
    );
    assert!(
        matches!(ini_outcome, EffectOutcome::Observed(_)),
        "{ini_outcome:?}"
    );
    assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), ini_payload);

    // The live state wins: save the edited game INI into the deployed profile.
    fs::write(ini.join("Skyrim.ini"), b"game-ini\n").unwrap();
    let captured = match port.read_settings(RootRole::GameIni, "Skyrim.ini").unwrap() {
        marduk_core::deployment::SettingsRead::Regular { bytes, .. } => bytes,
        other => panic!("expected a live INI: {other:?}"),
    };
    assert_eq!(captured, b"game-ini\n");
    port.write_profile_setting(
        ProfileId::new(1),
        RootRole::GameIni,
        "Skyrim.ini",
        Some(&captured),
    )
    .unwrap();
    assert_eq!(
        fs::read(app.join("profiles/1/Skyrim.ini")).unwrap(),
        b"game-ini\n"
    );

    // Restore the original INI bytes and retain the edited live file.
    let restore_op = OperationId::try_from_u64(2).unwrap();
    let observed = match port.observe(&ini_bound) {
        marduk_core::recovery::Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the edited live INI: {other:?}"),
    };
    let original = ini_step.spec.original.clone();
    let restore_step = port
        .prepare(
            restore_op,
            1,
            StepDirection::Forward,
            &StepSpec {
                target: ini_bound.clone(),
                original,
                pre: PreState::Regular(observed.clone()),
                output: StepOutput::Original(ini_step.spec.original.backup.unwrap()),
            },
            None,
        )
        .unwrap();
    let restored = port.replace_existing_retain_displaced(
        &ini_bound,
        &observed,
        restore_step.staged.as_ref().unwrap().0,
        restore_step.retain,
    );
    assert!(
        matches!(restored, EffectOutcome::Observed(_)),
        "{restored:?}"
    );
    assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), b"original-ini\n");
    let retained = fs::read(
        port.retained_location(&restore_step, restore_step.retain)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(retained, b"game-ini\n");

    // The edited plugin file is retained whole and the profile copy is absent.
    fs::write(plugins.join("plugins.txt"), b"edited-plugins\n").unwrap();
    let plugin_observed = match port.observe(&plugin_bound) {
        marduk_core::recovery::Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the edited live plugins.txt: {other:?}"),
    };
    let plugin_restore = port
        .prepare(
            restore_op,
            0,
            StepDirection::Forward,
            &StepSpec {
                target: plugin_bound.clone(),
                original: plugin_step.spec.original.clone(),
                pre: PreState::Regular(plugin_observed.clone()),
                output: StepOutput::Original(plugin_step.spec.original.backup.unwrap()),
            },
            None,
        )
        .unwrap();
    let plugin_restored = port.replace_existing_retain_displaced(
        &plugin_bound,
        &plugin_observed,
        plugin_restore.staged.as_ref().unwrap().0,
        plugin_restore.retain,
    );
    assert!(
        matches!(plugin_restored, EffectOutcome::Observed(_)),
        "{plugin_restored:?}"
    );
    assert_eq!(
        fs::read(plugins.join("plugins.txt")).unwrap(),
        b"original\n"
    );
    let retained_plugins = fs::read(
        port.retained_location(&plugin_restore, plugin_restore.retain)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(retained_plugins, b"edited-plugins\n");
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows host with settings on C: and the game on D:"]
fn settings_windows_two_volumes() {
    use marduk_core::deployment::{SettingsDigest, SettingsRoots};
    use marduk_core::targets::RootRole;
    use sha2::{Digest, Sha256};

    let plugins = PathBuf::from(r"C:\Users\admin\AppData\Local\Skyrim Special Edition");
    let ini = PathBuf::from(r"C:\Users\admin\Documents\My Games\Skyrim Special Edition");
    let game = PathBuf::from(r"D:\SteamLibrary\steamapps\common\Skyrim Special Edition");
    if !plugins.is_dir() || !ini.is_dir() || !game.is_dir() {
        panic!("this witness needs the two-volume fixture");
    }
    let app = tempfile::tempdir().unwrap();
    fs::create_dir_all(app.path().join("profiles/1")).unwrap();
    let paths = marduk_platform::steam::SettingsPaths {
        plugins: plugins.clone(),
        ini: ini.clone(),
    };
    let binding = marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini).unwrap();
    let roots = SettingsRoots {
        plugins: binding.identities().0.clone(),
        ini: binding.identities().1.clone(),
    };
    let mut port = NativeEffects::open_with_mode_and_settings(
        app.path(),
        &game,
        LAYOUT,
        DeploymentMode::LinuxHardlink,
        Some(paths),
    )
    .unwrap();
    port.verify_settings(&roots).unwrap();
    fs::write(plugins.join("plugins.txt"), b"original\n").unwrap();
    let target = TargetFile {
        root: RootRole::PluginSettings,
        relative: RelativePath::parse("plugins.txt").unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    let pre = match port.observe(&bound) {
        marduk_core::recovery::Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected a live plugins.txt: {other:?}"),
    };
    let payload = b"*A.esp\n";
    let mut hasher = Sha256::new();
    hasher.update(payload);
    let step = port
        .prepare(
            OperationId::try_from_u64(1).unwrap(),
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(pre.clone()),
                    backup: None,
                },
                pre: PreState::Regular(pre.clone()),
                output: StepOutput::Settings(SettingsDigest {
                    sha256: hasher.finalize().into(),
                    len: payload.len() as u64,
                }),
            },
            Some(payload),
        )
        .unwrap();
    let outcome = port.replace_existing_retain_displaced(
        &bound,
        &pre,
        step.staged.as_ref().unwrap().0,
        step.retain,
    );
    assert!(matches!(outcome, EffectOutcome::Observed(_)), "{outcome:?}");
    assert_eq!(fs::read(plugins.join("plugins.txt")).unwrap(), payload);
    assert_eq!(
        std::env::var("SystemDrive").ok().as_deref(),
        Some("C:"),
        "the fixture names C: settings and D: game explicitly"
    );
}
