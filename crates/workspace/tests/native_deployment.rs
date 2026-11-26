//! End-to-end native deployment through the workspace's synthetic proof lane.
//!
//! The installation and library are disposable trees under `TMPDIR`. Run with
//! `--ignored` and a `TMPDIR` on a qualified volume (tmpfs or Btrfs on Linux,
//! NTFS on Windows).

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::collections::BTreeMap;
#[cfg(unix)]
use std::ffi::CString;
use std::fs;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use marduk_core::deployment::PlanId;
use marduk_core::ids::ProfileRevision;
use marduk_core::recovery::{Claim, Journal};
use marduk_storage::operation_journal::OperationJournal;
use marduk_workspace::{
    Code, Direction, Envelope, Kind, Operation, RestoreResult, Slot, Workspace, WorkspaceStatus,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

const BASE: &[u8] = b"base\n";
const POST: &[u8] = b"b\n";
const MIXED: &[u8] = b"mixed\n";
const ONLY: &[u8] = b"only-a\n";
const OUTSIDE: &[u8] = b"user\n";

// The admitted original and the staged payload deliberately differ in every
// scoped metadata field Restore must reproduce, so equal fingerprints on
// identical fixtures cannot stand in for preservation.
#[cfg(unix)]
const ORIGINAL_MODE: u32 = 0o640;
#[cfg(unix)]
const STAGED_MODE: u32 = 0o600;
const ORIGINAL_MTIME: (u64, u32) = (1_500_000_000, 123_456_789);
const STAGED_MTIME: (u64, u32) = (1_600_000_000, 987_654_321);

fn stamped((seconds, nanos): (u64, u32)) -> SystemTime {
    UNIX_EPOCH + Duration::new(seconds, nanos)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn set_mtime(path: &Path, time: SystemTime) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(time))
        .unwrap();
}

fn set_read_only(path: &Path) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).unwrap();
}

fn is_read_only(path: &Path) -> bool {
    fs::metadata(path).unwrap().permissions().readonly()
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

#[cfg(unix)]
fn mtime_of(path: &Path) -> (u64, u32) {
    let modified = fs::metadata(path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap();
    (modified.as_secs(), modified.subsec_nanos())
}

#[cfg(unix)]
fn owner_of(path: &Path) -> (u32, u32) {
    let metadata = fs::metadata(path).unwrap();
    (metadata.uid(), metadata.gid())
}

#[cfg(unix)]
fn set_xattr(path: &Path, name: &std::ffi::CStr, value: &[u8]) -> std::io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let result = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn expect_ok(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result, .. } => result,
        Envelope::Error { error, .. } => panic!("unexpected error: {error:?}"),
    }
}

fn expect_error(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result, .. } => panic!("unexpected success: {result}"),
        Envelope::Error { error, .. } => serde_json::to_value(error).unwrap(),
    }
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, relative: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(root.join(relative)).unwrap() {
            let entry = entry.unwrap();
            let path = relative.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                walk(root, &path, found);
            } else {
                found.insert(
                    path.to_string_lossy().replace('\\', "/"),
                    fs::read(root.join(&path)).unwrap(),
                );
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(root, Path::new(""), &mut found);
    found
}

/// Sorted child names, or none when the directory was never created.
fn entry_names(path: &Path) -> Vec<String> {
    let mut names = match fs::read_dir(path) {
        Ok(entries) => entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("{error}"),
    };
    names.sort();
    names
}

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
    initial: BTreeMap<String, Vec<u8>>,
    /// The archive member spelling of the winner. The case-mismatch witness
    /// spells it differently from the on-disk original so the bound leaf
    /// records the native spelling and the archive supplies the planned one.
    archive_winner: &'static str,
}

impl Fixture {
    fn new() -> Self {
        Self::with_archive_winner("textures/winner.dds")
    }

    fn with_archive_winner(archive_winner: &'static str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        assert!(
            marduk_platform::effects::volume_qualified(temp.path()),
            "this witness needs a qualified volume; point TMPDIR at tmpfs or Btrfs"
        );
        let app = temp.path().join("app");
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data/textures")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
        fs::write(game.join("Data/textures/untouched.txt"), b"keep\n").unwrap();
        fs::write(game.join("Data/outside-plan.txt"), OUTSIDE).unwrap();
        // The install target carries metadata the staged payload does not.
        let winner = game.join("Data/textures/winner.dds");
        #[cfg(unix)]
        set_mode(&winner, ORIGINAL_MODE);
        set_mtime(&winner, stamped(ORIGINAL_MTIME));
        let initial = tree(&game);
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            game,
            workspace,
            initial,
            archive_winner,
        }
    }

    fn token(&mut self) -> String {
        let status = expect_ok(self.send(json!({ "op": "status", "args": {} })));
        status["profile"]["revision"]
            .as_str()
            .expect("a readable Default profile")
            .to_owned()
    }

    fn profile_id(&mut self) -> String {
        let status = expect_ok(self.send(json!({ "op": "status", "args": {} })));
        status["profile"]["id"]
            .as_str()
            .expect("a readable Default profile")
            .to_owned()
    }

    fn send(&mut self, request: Value) -> Envelope<Value> {
        let mut request = request;
        if request["args"]["atRevision"] == json!("0") || request["args"]["at"] == json!("0") {
            let token = self.token();
            if request["args"].get("atRevision").is_some() {
                request["args"]["atRevision"] = json!(token);
            } else {
                request["args"]["at"] = json!(token);
            }
        }
        self.workspace
            .dispatch(serde_json::from_value(request).unwrap())
    }

    fn setup(&mut self) -> Value {
        expect_ok(self.send(json!({
            "op": "setup",
            "args": { "gameDir": self.game.to_str().unwrap() },
        })))
    }

    fn installation_id(&mut self) -> String {
        let status = expect_ok(self.send(json!({ "op": "status", "args": {} })));
        status["installation"]["id"]
            .as_str()
            .expect("a bound installation")
            .to_owned()
    }

    fn zip(&self) -> PathBuf {
        let directory = &self.archive_winner[..self.archive_winner.rfind('/').unwrap()];
        let only = format!("{directory}/a-only.dds");
        self.zip_records(
            "native.zip",
            &[
                Record::file(self.archive_winner.as_bytes(), POST),
                Record::file(only.as_bytes(), ONLY),
            ],
        )
    }

    fn zip_records(&self, name: &str, records: &[Record<'_>]) -> PathBuf {
        let path = self.temp.path().join(name);
        let bytes = ClassicZip::new(records).bytes;
        fs::write(&path, bytes).unwrap();
        path
    }

    /// Import one archive at the given profile revision.
    fn import(&mut self, zip: &Path, name: &str, at_revision: &str) -> Value {
        let profile = self.profile_id();
        let prepared = expect_ok(self.send(json!({
            "op": "import_preview",
            "args": {
                "archive": zip.to_str().unwrap(),
                "profileId": profile,
                "at": at_revision,
                "target": { "kind": "append", "name": name },
            },
        })));
        expect_ok(self.send(json!({
            "op": "import_apply",
            "args": { "importId": prepared["id"] },
        })))
    }

    /// Setup, import and deploy one pair, returning the reviewed plan and the
    /// committed operation.
    fn apply_one(&mut self) -> (PlanId, Operation) {
        self.setup();
        let (revision, _) = self.import_and_order();
        let preview = self
            .workspace
            .proof()
            .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
            .unwrap();
        let plan = PlanId::try_from_u64(preview.id.as_ref().unwrap().parse().unwrap()).unwrap();
        let operation = self.workspace.proof().apply_deployment(plan).unwrap();
        (plan, operation)
    }

    /// Import the native pair and order its member, returning the new revision
    /// and the imported snapshot.
    fn import_and_order(&mut self) -> (String, Value) {
        let zip = self.zip();
        let profile = self.profile_id();
        let prepared = expect_ok(self.send(json!({
            "op": "import_preview",
            "args": {
                "archive": zip.to_str().unwrap(),
                "profileId": profile,
                "at": "0",
                "target": { "kind": "append", "name": "Native pair" },
            },
        })));
        let imported = expect_ok(self.send(json!({
            "op": "import_apply",
            "args": { "importId": prepared["id"] },
        })));
        let ordered = expect_ok(self.send(json!({
            "op": "order",
            "args": {
                "atRevision": imported["revision"],
                "memberIds": [imported["members"][0]["id"].as_str().unwrap()],
            },
        })));
        let revision = ordered["revision"].as_str().unwrap().to_owned();
        (revision, imported)
    }

    /// The single registered mod folder's payload for `textures/winner.dds`.
    fn staged_winner(&self) -> PathBuf {
        let mods: Vec<PathBuf> = fs::read_dir(self.app.join("mods"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_dir())
            .collect();
        assert_eq!(mods.len(), 1, "one registered mod folder");
        mods[0].join("textures/winner.dds")
    }

    /// Replace the app-data root with a link the effect probe refuses. Open
    /// handles keep working; only a new port asks for the volume class.
    #[cfg(unix)]
    fn make_root_unqualified(&self) -> PathBuf {
        let real = self.temp.path().join("app-real");
        fs::rename(&self.app, &real).unwrap();
        std::os::unix::fs::symlink("/sys/kernel", &self.app).unwrap();
        real
    }
}

#[test]
#[ignore = "requires a qualified volume and separate cut and recovery processes"]
fn undo_prepare_process_cut() {
    use marduk_core::deployment::{Phase, commit_deployment_with_progress};
    use marduk_core::recovery::{StepDirection, recover_pending};
    use marduk_games::skyrim_se::LAYOUT;
    use marduk_storage::native_effects::NativeEffects;
    use std::process::{Command, exit};

    const ROOT: &str = "MARDUK_UNDO_WITNESS_ROOT";
    const MODE: &str = "MARDUK_UNDO_WITNESS_MODE";
    if let Some(root) = std::env::var_os(ROOT) {
        let app = PathBuf::from(root);
        let mut journal = OperationJournal::open(&app).unwrap();
        let selected = journal.selected_installation().unwrap().unwrap();
        let mut port = NativeEffects::open(&app, &selected.locator, LAYOUT).unwrap();
        match std::env::var(MODE).unwrap().as_str() {
            "deploy" => {
                let plan = PlanId::try_from_u64(1).unwrap();
                commit_deployment_with_progress(
                    &mut journal,
                    &mut port,
                    plan,
                    || false,
                    |event| {
                        if event.phase == Phase::Applying && event.completed == event.total {
                            exit(71);
                        }
                    },
                )
                .unwrap();
                panic!("deploy did not reach cut");
            }
            "undo" => {
                port.proof().after_prepare(|direction| {
                    if direction == StepDirection::Undo {
                        exit(72);
                    }
                });
                recover_pending(
                    &mut journal,
                    &mut port,
                    &selected.installation,
                    &selected.data,
                )
                .unwrap();
                panic!("undo did not reach cut");
            }
            "recover" => {
                let status = recover_pending(
                    &mut journal,
                    &mut port,
                    &selected.installation,
                    &selected.data,
                )
                .unwrap()
                .unwrap();
                assert_eq!(status.phase, Phase::RolledBack);
                assert!(
                    recover_pending(
                        &mut journal,
                        &mut port,
                        &selected.installation,
                        &selected.data
                    )
                    .unwrap()
                    .is_none()
                );
                return;
            }
            mode => panic!("unknown child mode {mode}"),
        }
    }

    let mut fixture = Fixture::new();
    fixture.setup();
    let (revision, _) = fixture.import_and_order();
    let reviewed = fixture
        .workspace
        .proof()
        .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
        .unwrap();
    assert_eq!(reviewed.id.as_deref(), Some("1"));
    let child = |mode| {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "undo_prepare_process_cut",
                "--nocapture",
            ])
            .env(ROOT, &fixture.app)
            .env(MODE, mode)
            .status()
            .unwrap()
    };
    assert_eq!(child("deploy").code(), Some(71));
    assert_eq!(child("undo").code(), Some(72));
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let selected = journal.selected_installation().unwrap().unwrap();
    let op = journal.root_state(&selected.data).unwrap().pending.unwrap();
    let row = journal
        .steps(op)
        .unwrap()
        .into_iter()
        .find(|row| row.prepared.spec.target.target.relative.as_str() == "textures/winner.dds")
        .unwrap();
    assert!(row.undo.is_none());
    let undo_dir = fixture.app.join(format!(
        "effects/ops/{}/{}/undo",
        op.get(),
        row.prepared.ordinal
    ));
    assert_eq!(fs::read(undo_dir.join("stage")).unwrap(), BASE);
    assert_eq!(fs::read(undo_dir.join("step")).unwrap(), POST);
    let winner = fixture.game.join("Data/textures/winner.dds");
    assert_eq!(fs::read(&winner).unwrap(), POST);
    drop(journal);
    assert!(child("recover").success());
    assert_eq!(fs::read(&winner).unwrap(), BASE);
    assert!(!fixture.game.join("Data/textures/a-only.dds").exists());
    assert_eq!(fs::read(undo_dir.join("stage.quarantine-0")).unwrap(), BASE);
    assert_eq!(fs::read(undo_dir.join("step.quarantine-0")).unwrap(), POST);
    println!(
        "undo cut: no undo row; recovery rolled back, original and both quarantined copies byte-exact"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires native NTFS; spawns separate cut and recovery processes"]
fn windows_exchange_process_cut() {
    use marduk_core::deployment::{OperationId, Phase};
    use marduk_core::recovery::{CopyEffects, EffectOutcome, PreImage, StepDirection, StepOutput};
    use marduk_core::recovery::{StepPhase, StepSpec};
    use marduk_games::skyrim_se::LAYOUT;
    use marduk_storage::native_effects::NativeEffects;
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::{Command, exit};

    const ROOT: &str = "MARDUK_EXCHANGE_WITNESS_ROOT";
    const MODE: &str = "MARDUK_EXCHANGE_WITNESS_MODE";
    const CUT: i32 = 73;
    let slots = |app: &Path, op: OperationId, ordinal: u32| {
        app.join(format!("effects/ops/{}/{ordinal}/forward", op.get()))
    };
    if let Some(root) = std::env::var_os(ROOT) {
        let app = PathBuf::from(root);
        let mut journal = OperationJournal::open(&app).unwrap();
        let selected = journal.selected_installation().unwrap().unwrap();
        let op = journal.root_state(&selected.data).unwrap().pending.unwrap();
        if std::env::var(MODE).unwrap() == "cut" {
            let step = journal
                .steps(op)
                .unwrap()
                .into_iter()
                .find(|row| row.phase == StepPhase::Attempting)
                .unwrap()
                .prepared;
            let marduk_core::deployment::PreState::Regular(expected) = &step.spec.pre else {
                panic!("expected a replace");
            };
            // Deny delete sharing on the stage: the real first rename succeeds,
            // the second refuses. Exit without unwinding or an acknowledgement.
            let _held = fs::OpenOptions::new()
                .read(true)
                .share_mode(3) // FILE_SHARE_READ | FILE_SHARE_WRITE
                .open(slots(&app, op, step.ordinal).join("stage"))
                .unwrap();
            let mut port = NativeEffects::open(&app, &selected.locator, LAYOUT).unwrap();
            port.inspect_step(&step);
            let outcome = port.replace_existing_retain_displaced(
                &step.spec.target,
                expected,
                step.staged.as_ref().unwrap().0,
                step.retain,
            );
            // The cut is the on-disk state, not the reported outcome: exit
            // without unwinding or acknowledging so the fresh process must
            // classify it. A case-mismatched leaf may make that classification
            // itself fail, which is what the recovery half of this witness
            // exposes; the after-cut shape is asserted by the parent.
            let planned_leaf = step
                .spec
                .target
                .target
                .relative
                .as_str()
                .rsplit('/')
                .next()
                .unwrap();
            if planned_leaf == step.spec.target.leaf {
                assert!(
                    matches!(outcome, EffectOutcome::Ambiguous(_)),
                    "{outcome:?}"
                );
            } else {
                println!("case-mismatched cut outcome: {outcome:?}");
            }
            exit(CUT);
        }
        let mut workspace = Workspace::open(&app).unwrap();
        let status = workspace.proof().recover_pending().unwrap().unwrap();
        assert_eq!(status.id, op.get().to_string());
        assert!(status.blocker.is_none(), "{status:?}");
        assert!(workspace.proof().recover_pending().unwrap().is_none());
        println!("NTFS recovery: {:?} {}", status.kind, status.phase);
        return;
    }

    for (mismatched_case, restoring) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let mut fixture = if mismatched_case {
            Fixture::with_archive_winner("Textures/Winner.dds")
        } else {
            Fixture::new()
        };
        let plan_id = if restoring {
            fixture.apply_one();
            None
        } else {
            fixture.setup();
            let (revision, _) = fixture.import_and_order();
            let preview = fixture
                .workspace
                .proof()
                .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
                .unwrap();
            Some(PlanId::try_from_u64(preview.id.unwrap().parse().unwrap()).unwrap())
        };
        let mut journal = OperationJournal::open(&fixture.app).unwrap();
        let selected = journal.selected_installation().unwrap().unwrap();
        let mut port = NativeEffects::open(&fixture.app, &selected.locator, LAYOUT).unwrap();
        let (op, phase, specs, pre_bytes, stage_bytes) = if restoring {
            let generation = journal.root_state(&selected.data).unwrap().active.unwrap();
            let record = journal.generation(generation).unwrap();
            let op = journal
                .claim(Claim::Restore {
                    installation: selected.installation,
                    data: selected.data,
                    generation,
                    settings: None,
                })
                .unwrap();
            let specs = record
                .steps
                .into_iter()
                .map(|row| {
                    let step = row.prepared;
                    let output = step
                        .spec
                        .original
                        .backup
                        .map_or(StepOutput::Absent, StepOutput::Original);
                    (
                        step.ordinal,
                        StepSpec {
                            target: step.spec.target,
                            original: step.spec.original,
                            pre: marduk_core::deployment::PreState::Regular(step.staged.unwrap().1),
                            output,
                        },
                    )
                })
                .collect::<Vec<_>>();
            (op, Phase::Restoring, specs, POST, BASE)
        } else {
            let plan = journal.plan(plan_id.unwrap()).unwrap().unwrap();
            let op = journal.claim(Claim::Deploy(plan.clone())).unwrap();
            let specs = plan
                .intents
                .into_iter()
                .enumerate()
                .map(|(ordinal, intent)| {
                    let source = intent.source().unwrap().clone();
                    (
                        ordinal as u32,
                        StepSpec {
                            target: intent.target,
                            original: PreImage {
                                observation: intent.original.clone(),
                                backup: None,
                            },
                            pre: intent.original,
                            output: StepOutput::Source(source),
                        },
                    )
                })
                .collect::<Vec<_>>();
            (op, Phase::Applying, specs, BASE, POST)
        };
        let steps: Vec<_> = specs
            .iter()
            .map(|(ordinal, spec)| {
                port.prepare(op, *ordinal, StepDirection::Forward, spec, None)
                    .unwrap()
            })
            .collect();
        let winner = steps
            .iter()
            .find(|step| {
                step.staged.is_some()
                    && step.spec.target.target.relative.as_str() == fixture.archive_winner
            })
            .unwrap();
        let recorded_leaf = winner.spec.target.leaf.clone();
        // The plan binds the native spelling of the existing original, which
        // the case-mismatch fixture keeps distinct from the archive's spelling.
        assert!(
            recorded_leaf.eq_ignore_ascii_case("winner.dds"),
            "bound leaf names the winner: {recorded_leaf}"
        );
        if mismatched_case {
            let archive_leaf = fixture.archive_winner.rsplit('/').next().unwrap();
            assert_ne!(
                recorded_leaf, archive_leaf,
                "the archive spelling and the bound leaf must differ"
            );
        }
        let ordinal = winner.ordinal;
        let directory = slots(&fixture.app, op, ordinal);
        journal.seal(op, steps).unwrap();
        journal.set_phase(op, Phase::Prepared, phase).unwrap();
        journal
            .record_step(op, ordinal, StepPhase::Ready, StepPhase::Attempting, None)
            .unwrap();
        drop(port);
        drop(journal);

        let child = |mode| {
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "windows_exchange_process_cut",
                    "--ignored",
                    "--nocapture",
                ])
                .env(ROOT, &fixture.app)
                .env(MODE, mode)
                .env("LOCALAPPDATA", fixture.temp.path())
                .status()
                .unwrap()
        };
        let target = fixture.game.join("Data/textures/winner.dds");
        let expected_pre = marduk_platform::effects::fingerprint_path(&target).unwrap();
        let expected_stage =
            marduk_platform::effects::fingerprint_path(&directory.join("stage")).unwrap();
        assert_eq!(child("cut").code(), Some(CUT));
        assert!(!target.exists());
        assert_eq!(fs::read(directory.join("stage")).unwrap(), stage_bytes);
        assert_eq!(fs::read(directory.join("displaced")).unwrap(), pre_bytes);
        assert!(!directory.join("alternate").exists());
        println!(
            "NTFS cut {phase:?} case-mismatch={mismatched_case}: target=absent stage={stage_bytes:?} displaced={pre_bytes:?} alternate=absent"
        );
        assert!(child("recover").success());
        let mut journal = OperationJournal::open(&fixture.app).unwrap();
        let final_status = journal.status(op).unwrap().unwrap();
        assert_eq!(
            final_status.phase,
            if restoring {
                Phase::Completed
            } else {
                Phase::RolledBack
            }
        );
        assert_eq!(fs::read(&target).unwrap(), BASE);
        assert!(!fixture.game.join("Data/textures/a-only.dds").exists());
        // Resume names the recorded native spelling, so the recovered tree has
        // exactly one winner entry and it is the detached object's name.
        let names = entry_names(&fixture.game.join("Data/textures"));
        assert_eq!(
            names
                .iter()
                .filter(|name| name.eq_ignore_ascii_case("winner.dds"))
                .count(),
            1,
            "{names:?}"
        );
        assert!(names.iter().any(|name| name == &recorded_leaf), "{names:?}");
        if restoring {
            assert_eq!(
                marduk_platform::effects::fingerprint_path(&target).unwrap(),
                expected_stage
            );
            assert_eq!(
                marduk_platform::effects::fingerprint_path(&directory.join("displaced")).unwrap(),
                expected_pre
            );
            assert!(!directory.join("stage").exists());
        } else {
            assert_eq!(
                marduk_platform::effects::fingerprint_path(&target).unwrap(),
                expected_pre
            );
            assert_eq!(
                marduk_platform::effects::fingerprint_path(&directory.join("stage")).unwrap(),
                expected_stage
            );
            assert!(!directory.join("displaced").exists());
        }
        assert!(!directory.join("alternate").exists());
    }
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn qualified_native_round_trip_retains_backups_and_restores_the_original_tree() {
    let mut fixture = Fixture::new();
    let status = fixture.setup();

    // The record proves the composition on this volume, so the client routes
    // are available; this witness still drives the proof lane directly. A
    // platform with no physical mode reports the explained absence instead.
    if status["modes"]["physical"].is_string() {
        assert_eq!(status["availability"]["deploy"]["available"], json!(true));
        assert_eq!(status["availability"]["restore"]["available"], json!(true));
        assert_eq!(status["availability"]["deploy"]["blocker"], Value::Null);
    } else {
        assert_eq!(status["availability"]["deploy"]["available"], json!(false));
        assert_eq!(
            status["availability"]["deploy"]["blocker"]["code"],
            json!("UnsupportedTarget")
        );
    }

    let (revision, imported) = fixture.import_and_order();
    assert_eq!(imported["members"].as_array().unwrap().len(), 1);

    // Give the staged payload metadata that differs from the install target:
    // the copy must carry the payload's mode and time, and Restore must bring
    // back the original's. Both values are asserted exactly below.
    let staged_winner = fixture.staged_winner();
    #[cfg(unix)]
    set_mode(&staged_winner, STAGED_MODE);
    set_mtime(&staged_winner, stamped(STAGED_MTIME));
    #[cfg(unix)]
    eprintln!(
        "metadata before apply: target mode {:04o} mtime {:?} uid/gid {:?}; \
         staged mode {:04o} mtime {:?}",
        mode_of(&fixture.game.join("Data/textures/winner.dds")),
        mtime_of(&fixture.game.join("Data/textures/winner.dds")),
        owner_of(&fixture.game.join("Data/textures/winner.dds")),
        mode_of(&staged_winner),
        mtime_of(&staged_winner),
    );
    #[cfg(unix)]
    assert_ne!(ORIGINAL_MODE, STAGED_MODE);
    assert_ne!(ORIGINAL_MTIME, STAGED_MTIME);

    let preview = fixture
        .workspace
        .proof()
        .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
        .unwrap();
    assert_eq!(preview.files.len(), 2);
    let plan = PlanId::try_from_u64(preview.id.as_ref().unwrap().parse().unwrap()).unwrap();
    let operation = fixture.workspace.proof().apply_deployment(plan).unwrap();
    assert_eq!(operation.phase, "completed");
    assert!(
        operation.blocker.is_none(),
        "apply blocker: {:?}",
        operation.blocker
    );
    let operation_id: u64 = operation.id.parse().unwrap();
    let generation = operation.generation_id.clone().expect("generation");

    let deployed_winner = fixture.game.join("Data/textures/winner.dds");
    let after = tree(&fixture.game);
    assert_eq!(after["Data/textures/winner.dds"], POST);
    assert_eq!(after["Data/textures/a-only.dds"], ONLY);
    assert_eq!(after["Data/textures/untouched.txt"], b"keep\n");
    assert_eq!(after["Data/outside-plan.txt"], OUTSIDE);

    // Bytes and scoped metadata together: a metadata-only comparison cannot
    // mask a byte failure, and vice versa. The target now carries the staged
    // payload's mode, uid/gid, mtime and bytes, not the displaced original's.
    assert_eq!(fs::read(&deployed_winner).unwrap(), POST);
    #[cfg(unix)]
    {
        assert_eq!(
            mode_of(&deployed_winner),
            STAGED_MODE,
            "apply publishes the staged payload's mode"
        );
        assert_eq!(
            mtime_of(&deployed_winner),
            STAGED_MTIME,
            "apply publishes the staged payload's mtime"
        );
        assert_eq!(owner_of(&deployed_winner), owner_of(&staged_winner));
        eprintln!(
            "metadata after apply: mode {:04o} mtime {:?} uid/gid {:?}",
            mode_of(&deployed_winner),
            mtime_of(&deployed_winner),
            owner_of(&deployed_winner),
        );
    }

    // The status ref for the replaced ordinal must name the actually displaced
    // object, not only the pre-image copy. The sealed retain location is the
    // canonical `displaced` slot, or the exchange alias in `stage` on Linux.
    let replaced = preview
        .files
        .iter()
        .position(|file| file.needs_backup)
        .expect("a replaced file");
    let displaced = operation
        .retained
        .iter()
        .find(|retained| {
            retained.ordinal == replaced as u32
                && matches!(retained.direction, Direction::Forward)
                && matches!(retained.slot, Slot::Displaced)
        })
        .expect("status names the actually displaced object");
    assert_eq!(displaced.operation_id, operation.id);
    let forward = fixture
        .app
        .join("effects/ops")
        .join(operation_id.to_string())
        .join(replaced.to_string())
        .join("forward");
    let sealed = if forward.join("displaced").exists() {
        forward.join("displaced")
    } else {
        forward.join("stage")
    };
    assert_eq!(
        fs::read(&sealed).unwrap(),
        BASE,
        "the actually displaced object is retained with its original bytes"
    );
    #[cfg(unix)]
    {
        assert_eq!(
            mode_of(&sealed),
            ORIGINAL_MODE,
            "the retained displaced original keeps its mode"
        );
        assert_eq!(
            mtime_of(&sealed),
            ORIGINAL_MTIME,
            "the retained displaced original keeps its mtime"
        );
        assert_eq!(
            owner_of(&sealed),
            owner_of(&fixture.game.join("Data/textures/winner.dds"))
        );
    }

    // Each intent's original backup is the exact pre-deploy artifact; a new
    // file has no original slot.
    for (ordinal, file) in preview.files.iter().enumerate() {
        let forward = fixture
            .app
            .join("effects/ops")
            .join(operation_id.to_string())
            .join(ordinal.to_string())
            .join("forward");
        let relative = format!("Data/{}", file.target.path);
        if file.needs_backup {
            assert_eq!(
                fs::read(forward.join("original")).unwrap(),
                fixture.initial[&relative],
                "original backup for {relative}"
            );
        } else {
            assert!(!forward.join("original").exists());
        }
    }

    // Restart: the committed generation is durable and no pending work re-runs.
    drop(fixture.workspace);
    fixture.workspace = Workspace::open(&fixture.app).unwrap();
    let status: WorkspaceStatus = serde_json::from_value(expect_ok(fixture.send(json!({
        "op": "status",
        "args": {},
    }))))
    .unwrap();
    assert!(status.pending.is_none());
    assert_eq!(status.active_generation_id, Some(generation.clone()));
    assert!(
        fixture
            .workspace
            .proof()
            .recover_pending()
            .unwrap()
            .is_none()
    );
    assert!(
        fixture
            .workspace
            .proof()
            .recover_pending()
            .unwrap()
            .is_none()
    );
    assert_eq!(tree(&fixture.game)["Data/textures/winner.dds"], POST);

    // A replay of the claimed plan reports the recorded terminal status and
    // never reopens the plan as a new operation.
    let replay = fixture.workspace.proof().apply_deployment(plan).unwrap();
    assert_eq!(replay.id, operation.id);
    assert_eq!(tree(&fixture.game)["Data/textures/winner.dds"], POST);

    let restore = fixture.workspace.proof().restore().unwrap();
    let RestoreResult::Operation { operation } = restore else {
        panic!("expected a tracked restore, got {restore:?}");
    };
    assert_eq!(operation.phase, "completed");
    assert!(
        operation.blocker.is_none(),
        "restore blocker: {:?}",
        operation.blocker
    );
    assert_eq!(operation.generation_id, None);

    assert_eq!(tree(&fixture.game), fixture.initial);

    // Restore publishes the original's bytes and scoped metadata, not the
    // deployed object's: the two differ on both axes.
    let restored_winner = fixture.game.join("Data/textures/winner.dds");
    assert_eq!(fs::read(&restored_winner).unwrap(), BASE);
    #[cfg(unix)]
    {
        assert_eq!(
            mode_of(&restored_winner),
            ORIGINAL_MODE,
            "restore brings back the original mode"
        );
        assert_eq!(
            mtime_of(&restored_winner),
            ORIGINAL_MTIME,
            "restore brings back the original mtime"
        );
        eprintln!(
            "metadata after restore: mode {:04o} mtime {:?} uid/gid {:?}",
            mode_of(&restored_winner),
            mtime_of(&restored_winner),
            owner_of(&restored_winner),
        );
    }

    // Restore consumes the object it displaced into its own sealed retain
    // location; its status ref must resolve to the deployed bytes.
    let restore_id: u64 = operation.id.parse().unwrap();
    let restored = operation
        .retained
        .iter()
        .find(|retained| {
            retained.ordinal == replaced as u32
                && matches!(retained.direction, Direction::Forward)
                && matches!(retained.slot, Slot::Displaced)
        })
        .expect("restore status names its displaced object");
    assert_eq!(restored.operation_id, operation.id);
    let restore_forward = fixture
        .app
        .join("effects/ops")
        .join(restore_id.to_string())
        .join(replaced.to_string())
        .join("forward");
    let restore_sealed = if restore_forward.join("displaced").exists() {
        restore_forward.join("displaced")
    } else {
        restore_forward.join("stage")
    };
    assert_eq!(
        fs::read(&restore_sealed).unwrap(),
        POST,
        "restore retains the deployed object it consumed"
    );

    // A second restore is a typed no-op and changes nothing.
    let second = fixture.workspace.proof().restore().unwrap();
    assert!(matches!(
        second,
        RestoreResult::NoActiveDeployment { code } if code == Code::NoActiveDeployment
    ));
    assert_eq!(tree(&fixture.game), fixture.initial);
}

#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn visible_xattr_on_an_original_is_refused_before_any_write() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let winner = fixture.game.join("Data/textures/winner.dds");

    match set_xattr(&winner, c"user.marduk", b"x") {
        Ok(()) => {}
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(libc::EOPNOTSUPP) | Some(libc::EPERM)
            ) =>
        {
            eprintln!("not run: this scratch filesystem refuses user xattrs: {error}");
            return;
        }
        Err(error) => panic!("setting a test xattr failed: {error}"),
    }

    let (revision, _) = fixture.import_and_order();
    let error = fixture
        .workspace
        .proof()
        .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
        .expect_err("a visible xattr on the original is outside the admitted metadata set");
    assert_eq!(error.code, Code::UnsupportedTarget);
    // The composed API does not carry the platform `Metadata` reason through
    // `DeployError`; the typed code is the refusal this layer promises.
    assert_eq!(error.detail, None);

    // No game stage, operation directory, byte or metadata change: eligibility
    // refused before any write.
    assert_eq!(tree(&fixture.game), fixture.initial);
    assert_eq!(mode_of(&winner), ORIGINAL_MODE);
    assert_eq!(mtime_of(&winner), ORIGINAL_MTIME);
    let ops = fixture.app.join("effects/ops");
    assert!(
        !ops.exists() || fs::read_dir(&ops).unwrap().next().is_none(),
        "a refused preview creates no operation-owned directory"
    );

    // `trusted.*` is excluded by the contract as unobserved, and only a
    // privileged process can attach it; an ordinary run cannot exercise what an
    // unprivileged probe would do. Record the refusal of the attempt, not a pass.
    match set_xattr(&winner, c"trusted.marduk", b"x") {
        Ok(()) => eprintln!(
            "not run: this environment can attach trusted.*; the unprivileged probe case \
             was not exercised"
        ),
        Err(error) if error.raw_os_error() == Some(libc::EPERM) => {
            eprintln!("not run: trusted.* requires CAP_SYS_ADMIN for an ordinary user: {error}")
        }
        Err(error) => panic!("unexpected trusted.* probe failure: {error}"),
    }
}

/// A completed plan is a journal-only answer. Losing the installation root
/// must not turn a replay into `UnsupportedTarget` or touch the game tree.
#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn dispatch_replays_a_claimed_plan_after_the_installation_root_is_gone() {
    let mut fixture = Fixture::new();
    let (plan, applied) = fixture.apply_one();
    assert_eq!(applied.phase, "completed");
    let deployed = tree(&fixture.game);
    let ops = fixture.app.join("effects/ops");
    let ops_before = entry_names(&ops);

    // Claim a Restore without running it, so the missing root must also answer
    // the journal-only restore route.
    let binding =
        marduk_platform::bind_installation(&fixture.game, &marduk_games::skyrim_se::LAYOUT)
            .unwrap();
    let (installation, data) = binding.identities();
    let (installation, data) = (installation.clone(), data.clone());
    drop(binding);
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let generation = journal
        .root_state(&data)
        .unwrap()
        .active
        .expect("apply leaves an active generation");
    let pending = journal
        .claim(Claim::Restore {
            installation,
            data,
            generation,
            settings: None,
        })
        .unwrap();

    let moved = fixture.temp.path().join("game-gone");
    fs::rename(&fixture.game, &moved).unwrap();

    let replay = expect_ok(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": plan.get().to_string() },
    })));
    assert_eq!(replay["id"], json!(applied.id));
    assert_eq!(replay["phase"], json!("completed"));
    assert_eq!(replay["blocker"], Value::Null);
    assert_eq!(tree(&moved), deployed);
    assert_eq!(entry_names(&ops), ops_before);

    let installation_id = fixture.installation_id();

    let restore = expect_ok(
        fixture.send(json!({ "op": "restore", "args": { "installationId": installation_id } })),
    );
    assert_eq!(restore["outcome"], json!("operation"));
    assert_eq!(restore["operation"]["id"], json!(pending.get().to_string()));
    assert_eq!(restore["operation"]["kind"], json!("restore"));
    assert_eq!(tree(&moved), deployed);
    assert_eq!(entry_names(&ops), ops_before);
}

/// The volume is still qualified, but the recorded pair no longer reopens:
/// availability must withdraw and the preview must refuse with a typed blocker
/// instead of returning a plan the write would fail to apply.
#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn qualified_volume_with_a_replaced_root_advertises_no_effects() {
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    let revision = status["profile"]["revision"].clone();

    // Same volume and the same supported layout spelling, different identity.
    let moved = fixture.temp.path().join("game-moved");
    fs::rename(&fixture.game, &moved).unwrap();
    fs::create_dir_all(fixture.game.join("Data/textures")).unwrap();
    fs::write(fixture.game.join("SkyrimSE.exe"), b"").unwrap();

    let status = expect_ok(fixture.send(json!({"op": "status", "args": {}})));
    assert_eq!(status["availability"]["deploy"]["available"], json!(false));
    assert_eq!(status["availability"]["restore"]["available"], json!(false));
    assert_eq!(
        status["availability"]["deploy"]["blocker"]["code"],
        json!("TargetUnavailable")
    );
    assert_eq!(
        status["availability"]["restore"]["blocker"]["code"],
        json!("TargetUnavailable")
    );

    let error = expect_error(fixture.send(json!({
        "op": "deploy_preview",
        "args": { "atRevision": revision, "mode": "linux_hardlink", "settings": "assets_only" },
    })));
    assert_eq!(error["code"], json!("TargetUnavailable"));
    let ops = fixture.app.join("effects/ops");
    assert!(
        !ops.exists() || fs::read_dir(&ops).unwrap().next().is_none(),
        "an unavailable root returns no preview and creates no operation-owned directory"
    );
}

#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn unqualified_root_answers_a_claimed_plan_and_pending_restore() {
    let mut fixture = Fixture::new();
    let (plan, applied) = fixture.apply_one();
    assert_eq!(applied.phase, "completed");

    // Leave a claimed Restore in the journal without running it, then make any
    // new native port refuse the app root.
    let binding =
        marduk_platform::bind_installation(&fixture.game, &marduk_games::skyrim_se::LAYOUT)
            .unwrap();
    let (installation, data) = binding.identities();
    let (installation, data) = (installation.clone(), data.clone());
    drop(binding);
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let generation = journal
        .root_state(&data)
        .unwrap()
        .active
        .expect("apply leaves an active generation");
    let pending = journal
        .claim(Claim::Restore {
            installation,
            data,
            generation,
            settings: None,
        })
        .unwrap();
    let _real = fixture.make_root_unqualified();

    // The recorded plan and its terminal status come from the journal, not a
    // reopened volume.
    let replay = fixture.workspace.proof().apply_deployment(plan).unwrap();
    assert_eq!(replay.id, applied.id);
    assert_eq!(replay.phase, "completed");

    // The pending Restore is reported by id instead of `UnsupportedTarget`.
    let restore = fixture.workspace.proof().restore().unwrap();
    let RestoreResult::Operation { operation } = restore else {
        panic!("expected the recorded pending restore, got {restore:?}");
    };
    assert_eq!(operation.id, pending.get().to_string());
    assert!(matches!(operation.kind, Kind::Restore));
}

#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn clean_unqualified_root_answers_before_opening_a_native_port() {
    let mut fixture = Fixture::new();
    fixture.apply_one();
    let restored = fixture.workspace.proof().restore().unwrap();
    assert!(matches!(
        restored,
        RestoreResult::Operation { operation } if operation.phase == "completed"
    ));
    let _real = fixture.make_root_unqualified();

    let restore = fixture.workspace.proof().restore().unwrap();
    assert!(matches!(
        restore,
        RestoreResult::NoActiveDeployment { code } if code == Code::NoActiveDeployment
    ));
    // The marker is readable without opening the native effects port.
    assert!(
        fixture
            .workspace
            .proof()
            .recover_pending()
            .unwrap()
            .is_none()
    );
}

#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn dispatch_deploy_and_restore_through_the_whole_composition() {
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    assert_eq!(status["availability"]["deploy"]["available"], json!(true));
    assert_eq!(status["availability"]["restore"]["available"], json!(true));
    assert_eq!(status["availability"]["deploy"]["blocker"], Value::Null);

    let (revision, _) = fixture.import_and_order();
    let staged_winner = fixture.staged_winner();
    set_mode(&staged_winner, STAGED_MODE);
    set_mtime(&staged_winner, stamped(STAGED_MTIME));

    let preview = expect_ok(fixture.send(json!({
        "op": "deploy_preview",
        "args": { "atRevision": revision.to_string(), "mode": "linux_hardlink", "settings": "assets_only" },
    })));
    assert_eq!(preview["blockers"], json!([]));
    assert_eq!(preview["settings"], json!("assets_only"));
    let plan_id = preview["id"].as_str().expect("preview plan id").to_owned();
    let replaced = preview["files"]
        .as_array()
        .expect("preview files")
        .iter()
        .position(|file| file["needsBackup"] == json!(true))
        .expect("a replaced file");

    let operation = expect_ok(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": plan_id },
    })));
    assert_eq!(operation["kind"], json!("deploy"));
    assert_eq!(operation["phase"], json!("completed"));
    assert_eq!(operation["blocker"], Value::Null);
    let generation = operation["generationId"]
        .as_str()
        .expect("committed generation")
        .to_owned();
    let operation_id = operation["id"].as_str().expect("operation id").to_owned();

    // Bytes and scoped metadata: apply publishes the staged payload, not the
    // displaced original.
    let deployed_winner = fixture.game.join("Data/textures/winner.dds");
    assert_eq!(fs::read(&deployed_winner).unwrap(), POST);
    assert_eq!(
        fs::read(fixture.game.join("Data/textures/a-only.dds")).unwrap(),
        ONLY
    );
    assert_eq!(mode_of(&deployed_winner), STAGED_MODE);
    assert_eq!(mtime_of(&deployed_winner), STAGED_MTIME);

    // Retention: the status names the actually displaced original and the
    // sealed slot still holds its bytes and metadata.
    let displaced = operation["retained"]
        .as_array()
        .expect("retained refs")
        .iter()
        .find(|retained| {
            retained["ordinal"] == json!(replaced as u32)
                && retained["direction"] == json!("forward")
                && retained["slot"] == json!("displaced")
        })
        .expect("status names the displaced object");
    assert_eq!(displaced["operationId"], json!(operation_id));
    let forward = fixture
        .app
        .join("effects/ops")
        .join(&operation_id)
        .join(replaced.to_string())
        .join("forward");
    let sealed = if forward.join("displaced").exists() {
        forward.join("displaced")
    } else {
        forward.join("stage")
    };
    assert_eq!(fs::read(&sealed).unwrap(), BASE);
    assert_eq!(mode_of(&sealed), ORIGINAL_MODE);
    assert_eq!(mtime_of(&sealed), ORIGINAL_MTIME);

    // The committed generation survives a restart and is what a client reads
    // before enabling Restore.
    drop(fixture.workspace);
    fixture.workspace = Workspace::open(&fixture.app).unwrap();
    let status: WorkspaceStatus = serde_json::from_value(expect_ok(fixture.send(json!({
        "op": "status",
        "args": {},
    }))))
    .unwrap();
    assert!(status.pending.is_none());
    assert_eq!(status.active_generation_id, Some(generation));

    let installation_id = fixture.installation_id();

    let restored = expect_ok(
        fixture.send(json!({ "op": "restore", "args": { "installationId": installation_id } })),
    );
    assert_eq!(restored["outcome"], json!("operation"));
    assert_eq!(restored["operation"]["kind"], json!("restore"));
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(restored["operation"]["blocker"], Value::Null);
    assert_eq!(restored["operation"]["generationId"], Value::Null);
    assert_eq!(tree(&fixture.game), fixture.initial);
    assert_eq!(fs::read(&deployed_winner).unwrap(), BASE);
    assert_eq!(mode_of(&deployed_winner), ORIGINAL_MODE);
    assert_eq!(mtime_of(&deployed_winner), ORIGINAL_MTIME);

    let installation_id = fixture.installation_id();

    let second = expect_ok(
        fixture.send(json!({ "op": "restore", "args": { "installationId": installation_id } })),
    );
    assert_eq!(second["outcome"], json!("noActiveDeployment"));
    assert_eq!(second["code"], json!("NoActiveDeployment"));
    assert_eq!(tree(&fixture.game), fixture.initial);
}

#[cfg(unix)]
#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn unqualified_installation_root_keeps_client_deploy_and_restore_refused() {
    let mut fixture = Fixture::new();
    fixture.setup();

    // Rename the recorded root without a replacement. Identity re-verification
    // fails first, so the refusal is a lost target rather than a volume verdict.
    let real = fixture.temp.path().join("game-real");
    fs::rename(&fixture.game, &real).unwrap();

    let status = expect_ok(fixture.send(json!({"op": "status", "args": {}})));
    assert_eq!(status["availability"]["target"]["available"], json!(false));
    assert_eq!(
        status["availability"]["target"]["blocker"]["code"],
        json!("TargetUnavailable")
    );
    assert_eq!(status["availability"]["deploy"]["available"], json!(false));
    assert_eq!(
        status["availability"]["deploy"]["blocker"]["code"],
        json!("TargetUnavailable")
    );

    for request in [
        json!({"op": "deploy_preview", "args": {"atRevision": "0", "mode": "linux_hardlink", "settings": "assets_only" }}),
        json!({"op": "deploy_apply", "args": {"planId": "1"}}),
    ] {
        let error = expect_error(fixture.send(request));
        assert_eq!(error["code"], json!("TargetUnavailable"));
    }

    // A clean root has no recorded work, so Restore answers from the journal
    // before the gate; the refusal applies to new writes only.
    let installation_id = fixture.installation_id();
    let restore = expect_ok(
        fixture.send(json!({ "op": "restore", "args": { "installationId": installation_id } })),
    );
    assert_eq!(restore["outcome"], json!("noActiveDeployment"));
    assert_eq!(restore["code"], json!("NoActiveDeployment"));

    assert_eq!(tree(&real), fixture.initial);
    let ops = fixture.app.join("effects/ops");
    assert!(
        !ops.exists() || fs::read_dir(&ops).unwrap().next().is_none(),
        "a refused route creates no operation-owned directory"
    );
}

#[test]
#[ignore = "requires TMPDIR on tmpfs or Btrfs"]
fn mixed_case_archive_target_merges_with_the_existing_spelling() {
    let mut fixture = Fixture::new();
    fixture.setup();

    let lower = fixture.zip_records(
        "lower.zip",
        &[
            Record::file(b"textures/winner.dds", POST),
            Record::file(b"textures/a-only.dds", ONLY),
        ],
    );
    let mixed = fixture.zip_records("mixed.zip", &[Record::file(b"Textures/Winner.dds", MIXED)]);
    let first = fixture.import(&lower, "lower", "0");
    let at_revision = first["revision"].as_str().unwrap().to_owned();
    let second = fixture.import(&mixed, "mixed", &at_revision);

    // The profile now holds both spellings; the higher-priority archive's
    // spelling is the plan target. It must still name the one existing file,
    // not a second case-different path.
    let member_ids: Vec<Value> = second["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["id"].clone())
        .collect();
    assert_eq!(member_ids.len(), 2);
    let ordered = expect_ok(fixture.send(json!({
        "op": "order",
        "args": {
            "atRevision": second["revision"],
            "memberIds": member_ids,
        },
    })));
    let revision = ordered["revision"].as_str().unwrap().to_owned();
    let preview = fixture
        .workspace
        .proof()
        .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
        .unwrap();
    assert_eq!(preview.files.len(), 2, "case aliases are one target");
    let winner = preview
        .files
        .iter()
        .find(|file| file.target.path.eq_ignore_ascii_case("textures/winner.dds"))
        .expect("the winner is one resolved target");
    assert_eq!(winner.target.path, "Textures/Winner.dds");
    assert!(winner.needs_backup, "the existing file is backed up");

    let plan = PlanId::try_from_u64(preview.id.as_ref().unwrap().parse().unwrap()).unwrap();
    let operation = fixture.workspace.proof().apply_deployment(plan).unwrap();
    assert_eq!(operation.phase, "completed");
    assert!(
        operation.blocker.is_none(),
        "apply blocker: {:?}",
        operation.blocker
    );

    let after = tree(&fixture.game);
    assert_eq!(after["Data/textures/winner.dds"], MIXED);
    assert_eq!(after["Data/textures/a-only.dds"], ONLY);
    assert!(
        !after.keys().any(|path| path == "Data/Textures/Winner.dds"),
        "the archive spelling must not create a second path"
    );

    let RestoreResult::Operation { operation } = fixture.workspace.proof().restore().unwrap()
    else {
        panic!("expected a tracked restore");
    };
    assert_eq!(operation.phase, "completed");
    assert_eq!(tree(&fixture.game), fixture.initial);
    assert_eq!(
        fs::read(fixture.game.join("Data/textures/winner.dds")).unwrap(),
        BASE,
        "restore brings back the pre-deploy bytes"
    );
    // On a case-insensitive filesystem `Data/Textures` and `Data/textures` are
    // the same directory, so this can only assert anything on a case-sensitive
    // one. The duplicate-path assertion above already runs everywhere.
    #[cfg(unix)]
    assert!(
        !fixture.game.join("Data/Textures").exists(),
        "restore must not leave the archive spelling on disk"
    );
}

#[test]
#[ignore = "requires a qualified volume: tmpfs or Btrfs on Linux, NTFS on Windows"]
fn read_only_original_deploys_and_restores() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let winner = fixture.game.join("Data/textures/winner.dds");
    set_read_only(&winner);
    assert!(is_read_only(&winner));

    let (revision, _) = fixture.import_and_order();
    let preview = fixture
        .workspace
        .proof()
        .preview_deployment(ProfileRevision::parse_hex(&revision).expect("status token"))
        .unwrap();
    assert_eq!(preview.files.len(), 2);
    let plan = PlanId::try_from_u64(preview.id.as_ref().unwrap().parse().unwrap()).unwrap();
    let operation = fixture.workspace.proof().apply_deployment(plan).unwrap();
    assert_eq!(operation.phase, "completed");
    assert!(
        operation.blocker.is_none(),
        "apply blocker: {:?}",
        operation.blocker
    );
    assert_eq!(tree(&fixture.game)["Data/textures/winner.dds"], POST);

    // The retained copy is the actually displaced read-only original. Its
    // bytes must be readable after the moves, not just present at a slot.
    let replaced = preview
        .files
        .iter()
        .position(|file| file.needs_backup)
        .expect("a replaced file");
    let displaced = operation
        .retained
        .iter()
        .find(|retained| {
            retained.ordinal == replaced as u32
                && matches!(retained.direction, Direction::Forward)
                && matches!(retained.slot, Slot::Displaced)
        })
        .expect("status names the actually displaced object");
    assert_eq!(displaced.operation_id, operation.id);
    let forward = fixture
        .app
        .join("effects/ops")
        .join(operation.id.to_string())
        .join(replaced.to_string())
        .join("forward");
    let sealed = if forward.join("displaced").exists() {
        forward.join("displaced")
    } else {
        forward.join("stage")
    };
    assert_eq!(
        fs::read(&sealed).unwrap(),
        BASE,
        "the retained read-only original is readable"
    );
    assert!(is_read_only(&sealed));

    let restore = fixture.workspace.proof().restore().unwrap();
    let RestoreResult::Operation { operation } = restore else {
        panic!("expected a tracked restore, got {restore:?}");
    };
    assert_eq!(operation.phase, "completed");
    assert!(
        operation.blocker.is_none(),
        "restore blocker: {:?}",
        operation.blocker
    );
    assert_eq!(fs::read(&winner).unwrap(), BASE);
    assert!(
        is_read_only(&winner),
        "restore keeps the read-only original"
    );
    assert_eq!(tree(&fixture.game), fixture.initial);

    #[cfg(windows)]
    {
        // Let the temporary directory remove the restored original.
        let mut permissions = fs::metadata(&winner).unwrap().permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&winner, permissions).unwrap();
    }
}
