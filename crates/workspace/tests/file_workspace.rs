mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{fs, path::PathBuf};

#[cfg(target_os = "linux")]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use marduk_core::{
    file_index::ArchiveInventory,
    ids::{MemberId, ModId, ProfileId, ProfileRevision},
    profiles::{ProfileMember, ProfileSnapshot},
    resolve::{ResolvedInputs, resolve_files},
    targets::{RelativePath, RootRole, TargetFile},
};
use marduk_storage::library::FILE_RULES_FILE;
use marduk_workspace::{
    Code, Envelope, FileBlacklistKind, FileBlacklistMatch, FileIndexRequest, FileIndexScope,
    FileIndexView, FileMap, FileMapExport, FileMapExportRequest, FileMutation, FileMutationApplied,
    FileMutationApplyRequest, FileMutationPreview, FileMutationPreviewRequest, FileOriginDto,
    ModFile, Request, Role, Snapshot, Target, file_index_view,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use support::{Fixture, expect_ok, ok, read, sha256_hex};
use zip_fixture::{ClassicZip, Record};

const A_PATH: &str = "textures/Winner.dds";
const B_PATH: &str = "textures/winner.dds";

#[track_caller]
fn result<T: DeserializeOwned>(envelope: Envelope<Value>) -> T {
    assert!(
        envelope.is_ok(),
        "expected an accepted operation, got {envelope:?}"
    );
    serde_json::from_value(expect_ok(envelope)).unwrap()
}

#[track_caller]
fn refusal(envelope: Envelope<Value>, code: Code) {
    assert!(
        matches!(&envelope, Envelope::Error { error } if error.code == code),
        "expected {code:?}, got {envelope:?}"
    );
}

struct Library {
    fixture: Fixture,
    installation: String,
    profile: String,
    a: ModFile,
    b: ModFile,
}

impl Library {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let setup = expect_ok(fixture.workspace.dispatch(Request::setup_from_path(
            fixture.game.to_str().unwrap(),
            None,
        )));
        let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
        let profile = setup["profile"]["id"].as_str().unwrap().to_owned();
        let a = Self::import(&mut fixture, &profile, "A", A_PATH, b"a\n");
        let b = Self::import(&mut fixture, &profile, "B", B_PATH, b"b\n");
        let view = ok(
            &mut fixture.workspace,
            "profile_view",
            json!({ "profileId": profile }),
        );
        expect_ok(fixture.workspace.dispatch(Request::edit_modlist(
            &profile,
            view["modlistAt"].as_str().unwrap(),
            json!({ "kind": "set_enabled", "memberIds": [a.member_id, b.member_id], "enabled": true }),
        )));
        Self {
            fixture,
            installation,
            profile,
            a,
            b,
        }
    }

    fn import(
        fixture: &mut Fixture,
        profile: &str,
        name: &str,
        path: &str,
        bytes: &[u8],
    ) -> ModFile {
        let archive = fixture.temp.path().join(format!("{name}.zip"));
        fs::write(
            &archive,
            ClassicZip::new(&[Record::file(path.as_bytes(), bytes)]).bytes,
        )
        .unwrap();
        let at = Self::revision(fixture);
        let preview = expect_ok(fixture.workspace.dispatch(Request::import_preview(
            None,
            archive.to_str(),
            profile,
            &at,
            json!({ "kind": "append", "name": name }),
        )));
        let snapshot: Snapshot = result(
            fixture
                .workspace
                .dispatch(Request::import_apply(preview["id"].as_str().unwrap())),
        );
        let row = snapshot.members.last().unwrap();
        ModFile {
            member_id: row.id.clone(),
            mod_id: row.mod_id.clone(),
            source: path.to_owned(),
        }
    }

    fn revision(fixture: &mut Fixture) -> String {
        expect_ok(fixture.workspace.dispatch(Request::status()))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn origin_bytes(&self, file: &ModFile) -> PathBuf {
        self.fixture
            .app
            .join("mods")
            .join(&file.mod_id)
            .join(&file.source)
    }

    fn set_enabled(&mut self, file: &ModFile, enabled: bool) {
        let view = ok(
            &mut self.fixture.workspace,
            "profile_view",
            json!({ "profileId": self.profile }),
        );
        expect_ok(self.fixture.workspace.dispatch(Request::edit_modlist(
            &self.profile,
            view["modlistAt"].as_str().unwrap(),
            json!({ "kind": "set_enabled", "memberIds": [file.member_id], "enabled": enabled }),
        )));
    }

    fn remove(&mut self, file: &ModFile) {
        let view = ok(
            &mut self.fixture.workspace,
            "profile_view",
            json!({ "profileId": self.profile }),
        );
        expect_ok(self.fixture.workspace.dispatch(Request::edit_modlist(
            &self.profile,
            view["modlistAt"].as_str().unwrap(),
            json!({ "kind": "remove", "memberIds": [file.member_id] }),
        )));
    }

    fn profile_bytes(&self) -> [Vec<u8>; 2] {
        let dir = self.fixture.app.join("profiles").join(&self.profile);
        [
            read(&dir.join("profile.toml")),
            read(&dir.join("modlist.toml")),
        ]
    }

    fn index(&mut self) -> FileIndexView {
        result(
            self.fixture
                .workspace
                .dispatch(Request::file_index(&FileIndexRequest {
                    installation_id: self.installation.clone(),
                    profile_id: self.profile.clone(),
                })),
        )
    }

    fn preview(&mut self, changes: Vec<FileMutation>) -> FileMutationPreview {
        let scope = self.index().scope;
        let request = FileMutationPreviewRequest { scope, changes };
        let preview: FileMutationPreview = result(
            self.fixture
                .workspace
                .dispatch(Request::file_mutation_preview(&request)),
        );
        assert_eq!(preview.scope, request.scope);
        assert_eq!(preview.changes, request.changes);
        assert!(!preview.plan_id.is_empty());
        preview
    }

    fn apply(&mut self, preview: FileMutationPreview) -> Envelope<Value> {
        self.fixture
            .workspace
            .dispatch(Request::file_mutation_apply(&FileMutationApplyRequest {
                installation_id: self.installation.clone(),
                plan_id: preview.plan_id,
            }))
    }
}

fn replace(origin: &ModFile, bytes: &[u8], replacement: &[u8]) -> FileMutation {
    FileMutation::Replace {
        origin: origin.clone(),
        expected_sha256: sha256_hex(bytes),
        replacement: replacement.to_vec(),
    }
}

fn file_export(library: &mut Library, scope: FileIndexScope, output: &Path) -> Envelope<Value> {
    library
        .fixture
        .workspace
        .dispatch(Request::file_map_export(&FileMapExportRequest {
            scope,
            output_dir: Some(output.display().to_string()),
        }))
}

fn exported_map(envelope: Envelope<Value>) -> (FileMap, PathBuf) {
    let export: FileMapExport = result(envelope);
    let path = PathBuf::from(export.path);
    let map: FileMap = serde_json::from_slice(&read(&path)).unwrap();
    (map, path)
}

/// Serialized operation lanes share process-wide state; one file case at a time
/// keeps the default harness from racing into `Busy`.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

#[test]
fn stale_batch_keeps_all_old_bytes() {
    let _serial = serial();
    let mut library = Library::new();
    let a = library.origin_bytes(&library.a);
    let b = library.origin_bytes(&library.b);
    let before = library.profile_bytes();
    let at = Library::revision(&mut library.fixture);
    let preview = library.preview(vec![
        replace(&library.a, b"a\n", b"new a\n"),
        replace(&library.b, b"b\n", b"new b\n"),
    ]);
    // Same length and spelling; a path- or length-only check misses the change.
    fs::write(&b, b"x\n").unwrap();
    assert_eq!(Library::revision(&mut library.fixture), at);
    refusal(library.apply(preview), Code::StalePlan);
    assert_eq!(
        read(&a),
        b"a\n",
        "first edit in the stale batch was not published"
    );
    assert_eq!(read(&b), b"x\n", "independent edit was retained");
    assert_eq!(library.profile_bytes(), before);
    assert_eq!(Library::revision(&mut library.fixture), at);

    let retry = library.preview(vec![
        replace(&library.a, b"a\n", b"new a\n"),
        replace(&library.b, b"x\n", b"new b\n"),
    ]);
    let _: FileMutationApplied = result(library.apply(retry));
    assert_eq!(read(&a), b"new a\n");
    assert_eq!(read(&b), b"new b\n");
}

#[test]
fn file_mutation_preview_writes_nothing() {
    let _serial = serial();
    let mut library = Library::new();
    let a = library.origin_bytes(&library.a);
    let b = library.origin_bytes(&library.b);
    let profile = library.profile_bytes();
    let at = Library::revision(&mut library.fixture);
    let review = library.preview(vec![replace(&library.a, b"a\n", b"discarded\n")]);
    assert_eq!(read(&a), b"a\n");
    assert_eq!(read(&b), b"b\n");
    assert_eq!(library.profile_bytes(), profile);
    assert_eq!(Library::revision(&mut library.fixture), at);

    // Cancel by leaving the review without issuing Apply.
    drop(review);
    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(read(&a), b"a\n");
    assert_eq!(read(&b), b"b\n");
    assert_eq!(library.profile_bytes(), profile);
    assert_eq!(Library::revision(&mut library.fixture), at);
}

fn assert_loose_winner(view: &FileIndexView, file: &ModFile) {
    assert_eq!(view.loose.len(), 1);
    assert_eq!(
        view.loose[0].target,
        Target {
            role: Role::Data,
            path: file.source.clone()
        }
    );
    assert_eq!(view.loose[0].winner, FileOriginDto::Mod(file.clone()));
}

#[test]
fn file_override_is_consumed_by_play_and_preview() {
    let _serial = serial();
    let mut library = Library::new();
    let initial = library.index();
    assert_loose_winner(&initial, &library.b);
    let review = library.preview(vec![FileMutation::SetOverride {
        target: initial.loose[0].target.clone(),
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    assert_eq!(read(&library.origin_bytes(&library.a)), b"a\n");
    assert_eq!(read(&library.origin_bytes(&library.b)), b"b\n");
    let overridden = library.index();
    assert_loose_winner(&overridden, &library.a);
    assert_eq!(overridden.loose[0].candidates, initial.loose[0].candidates);

    #[cfg(target_os = "linux")]
    {
        if marduk_platform::deploy_volume_qualified(&library.fixture.game) {
            let preview = deploy_preview(&mut library);
            assert_eq!(preview.files.len(), 1);
            assert_eq!(preview.files[0].winner, library.a.member_id);
            assert_eq!(preview.files[0].target, overridden.loose[0].target);
        }
        assert_play_reviews_a(&mut library);
    }
}

#[cfg(target_os = "linux")]
fn deploy_preview(library: &mut Library) -> marduk_workspace::Preview {
    let at = Library::revision(&mut library.fixture);
    result(library.fixture.workspace.dispatch(Request::deploy_preview(
        &at,
        marduk_workspace::LINUX_HARDLINK,
        "assets_only",
    )))
}

#[cfg(target_os = "linux")]
fn prepare_play(fixture: &mut Fixture) {
    use std::os::unix::fs::PermissionsExt;

    for (name, contents) in [
        ("SkyrimSE.exe", "#!/bin/sh\nexit 0\n"),
        (
            "wrapper",
            "#!/bin/sh\nif [ \"$1\" = --help ]; then printf '%s\\n' '--bind --dev-bind'; fi\n",
        ),
    ] {
        let path = fixture.game.join(name);
        fs::write(&path, contents).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let plugins = fixture.temp.path().join("PluginSettings");
    let ini = fixture.temp.path().join("GameIni");
    fs::create_dir(&plugins).unwrap();
    fs::create_dir(&ini).unwrap();
    fs::write(plugins.join("plugins.txt"), b"plugins\n").unwrap();
    fs::write(ini.join("Skyrim.ini"), b"ini\n").unwrap();
    fixture.workspace.proof().set_settings_roles(vec![
        ("PluginSettings".to_owned(), plugins),
        ("GameIni".to_owned(), ini),
    ]);
    fixture
        .workspace
        .proof()
        .set_view_wrapper(fixture.game.join("wrapper"));
    fixture
        .workspace
        .proof()
        .set_game_target(marduk_games::GameTarget::Native);
}

/// Materialize the Play view and return the effective Data tree it published.
#[cfg(target_os = "linux")]
fn play_data_directory(library: &mut Library) -> PathBuf {
    prepare_play(&mut library.fixture);
    let at = Library::revision(&mut library.fixture);
    let intent: marduk_workspace::LaunchIntent = result(library.fixture.workspace.dispatch(
        Request::launch_preview(&library.installation, &at, "game", None),
    ));
    let _: marduk_workspace::LaunchRecord = result(
        library
            .fixture
            .workspace
            .dispatch(Request::launch_apply(&intent.launch_id)),
    );
    library
        .fixture
        .app
        .join("views")
        .join(&intent.launch_id)
        .join("root/Data")
}

#[cfg(target_os = "linux")]
fn any_entry_name_contains(root: &Path, needle: &str) -> bool {
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap().to_string_lossy().contains(needle) {
            return true;
        }
        if path.is_dir() && any_entry_name_contains(&path, needle) {
            return true;
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn assert_play_reviews_a(library: &mut Library) {
    let data = play_data_directory(library);
    assert_eq!(read(&data.join(A_PATH)), b"a\n", "Play prepared A, not B");
    assert!(
        !data.join(B_PATH).exists(),
        "Play did not materialize B spelling"
    );
    assert!(
        !library.fixture.game.join("Data").join(A_PATH).exists(),
        "Play did not deploy"
    );
}

#[test]
fn file_index_reports_loose_and_packed_order_separately() {
    let relative = |path: &str| RelativePath::parse(path).unwrap();
    let file = |path| TargetFile {
        root: RootRole::Data,
        relative: relative(path),
    };
    let mod_id = ModId::new(41);
    let member = MemberId::new(11);
    let revision = ProfileRevision::from_u64(13);
    let resolved = resolve_files(
        &ProfileSnapshot {
            id: ProfileId::new(3),
            revision,
            members: vec![ProfileMember {
                id: member,
                mod_id,
                enabled: true,
            }],
        },
        &ResolvedInputs {
            manifests: [(mod_id, vec![file(A_PATH)])].into_iter().collect(),
            inventory: None,
        },
    )
    .unwrap();
    // This is B01's ordered inventory boundary, not client-supplied archive
    // claims and not a fixture for decoding either format.
    let archives = [
        ArchiveInventory {
            archive: file("z.bsa"),
            member,
            mod_id,
            entries: vec![file(B_PATH)],
        },
        ArchiveInventory {
            archive: file("a.ba2"),
            member,
            mod_id,
            entries: vec![file(A_PATH)],
        },
    ];
    let scope = FileIndexScope {
        installation_id: "2".to_owned(),
        profile_id: "3".to_owned(),
        revision: revision.to_hex(),
        index_id: "1".to_owned(),
    };
    let view = file_index_view(scope.clone(), &resolved, &archives, &[]).unwrap();
    assert_eq!(view.scope, scope);
    assert_eq!(view.packed.len(), 1, "packed aliases share one packed row");
    let a = ModFile {
        member_id: "11".to_owned(),
        mod_id: "41".to_owned(),
        source: A_PATH.to_owned(),
    };
    assert_loose_winner(&view, &a);
    assert_eq!(view.loose[0].candidates, [FileOriginDto::Mod(a)]);
    let packed = &view.packed[0];
    assert_eq!(
        packed.target,
        Target {
            role: Role::Data,
            path: A_PATH.to_owned()
        }
    );
    let origin = |archive: &str, entry: &str| FileOriginDto::Archive {
        member_id: "11".to_owned(),
        mod_id: "41".to_owned(),
        archive: Target {
            role: Role::Data,
            path: archive.to_owned(),
        },
        entry: entry.to_owned(),
    };
    assert_eq!(
        packed.candidates,
        [origin("z.bsa", B_PATH), origin("a.ba2", A_PATH)]
    );
    assert_eq!(packed.winner, origin("a.ba2", A_PATH));
}

// Native part of the core case. Display/export also run on unqualified volumes.
#[test]
fn display_export_deploy_share_winner() {
    let _serial = serial();
    let mut library = Library::new();
    #[cfg(target_os = "linux")]
    let native = marduk_platform::deploy_volume_qualified(&library.fixture.game);
    let data = library.fixture.game.join("Data");
    let output = library.fixture.temp.path().join("export");
    fs::create_dir(&output).unwrap();
    for (file, bytes) in [(library.b.clone(), b"b\n"), (library.a.clone(), b"a\n")] {
        #[cfg(target_os = "linux")]
        if native {
            let preview = deploy_preview(&mut library);
            assert_eq!(preview.files.len(), 1);
            assert_eq!(preview.files[0].winner, file.member_id);
            assert_eq!(preview.files[0].target.path, file.source);
            expect_ok(
                library
                    .fixture
                    .workspace
                    .dispatch(Request::deploy_apply(preview.id.as_deref().unwrap())),
            );
            assert_eq!(read(&data.join(&file.source)), bytes);
            expect_ok(
                library
                    .fixture
                    .workspace
                    .dispatch(Request::restore(&library.installation)),
            );
            assert!(!data.join(&file.source).exists());
        }

        let view = library.index();
        assert_loose_winner(&view, &file);
        let export: FileMapExport = result(library.fixture.workspace.dispatch(
            Request::file_map_export(&FileMapExportRequest {
                scope: view.scope.clone(),
                output_dir: Some(output.to_str().unwrap().to_owned()),
            }),
        ));
        let exported = PathBuf::from(export.path);
        assert_eq!(exported.parent(), Some(output.as_path()));
        let map: FileMap = serde_json::from_slice(&read(&exported)).unwrap();
        assert_eq!(map.revision, view.scope.revision);
        assert_eq!(map.files.len(), 1);
        assert_eq!(map.files[0].target, view.loose[0].target);
        assert_eq!(map.files[0].winner, FileOriginDto::Mod(file.clone()));
        let FileOriginDto::Mod(source) = &map.files[0].winner else {
            unreachable!()
        };
        assert_eq!(read(&library.origin_bytes(source)), bytes);
        assert!(!data.join(&file.source).exists(), "export did not deploy");
        assert_eq!(
            read(&library.origin_bytes(&file)),
            bytes,
            "export did not edit"
        );
        fs::remove_file(exported).unwrap();

        if file == library.b {
            let profile_view = ok(
                &mut library.fixture.workspace,
                "profile_view",
                json!({ "profileId": library.profile }),
            );
            expect_ok(library.fixture.workspace.dispatch(Request::edit_modlist(
                &library.profile,
                profile_view["modlistAt"].as_str().unwrap(),
                json!({ "kind": "set_enabled", "memberIds": [library.b.member_id], "enabled": false }),
            )));
            refusal(
                library.fixture.workspace.dispatch(Request::file_map_export(
                    &FileMapExportRequest {
                        scope: view.scope,
                        output_dir: Some(output.to_str().unwrap().to_owned()),
                    },
                )),
                Code::StalePlan,
            );
            assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
        }
    }
    #[cfg(target_os = "linux")]
    if native {
        let preview = deploy_preview(&mut library);
        fs::write(library.origin_bytes(&library.a), b"x\n").unwrap();
        refusal(
            library
                .fixture
                .workspace
                .dispatch(Request::deploy_apply(preview.id.as_deref().unwrap())),
            Code::StalePlan,
        );
        assert!(!data.join(A_PATH).exists(), "stale Deploy did not publish");
        assert_eq!(read(&library.origin_bytes(&library.a)), b"x\n");
    }
}

/// A reviewed Deploy plan is bound to the file rules that produced it. A rule
/// change after Preview must refuse at Apply and publish nothing.
#[cfg(target_os = "linux")]
#[test]
fn rule_change_invalidates_reviewed_deploy() {
    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let data = library.fixture.game.join("Data");
    let target = library.index().loose[0].target.clone();

    let reviewed = deploy_preview(&mut library);
    let change = library.preview(vec![FileMutation::SetOverride {
        target: target.clone(),
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(change));
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
        Code::StalePlan,
    );
    assert_eq!(
        fs::read_dir(&data).unwrap().count(),
        0,
        "a stale Deploy published a target"
    );

    let reviewed = deploy_preview(&mut library);
    let change = library.preview(vec![
        FileMutation::SetOverride {
            target: target.clone(),
            origin: None,
        },
        FileMutation::SetBlacklist {
            target: target.clone(),
            rule: FileBlacklistKind::Deployment,
            matches: FileBlacklistMatch::File,
            enabled: true,
        },
    ]);
    let _: FileMutationApplied = result(library.apply(change));
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
        Code::StalePlan,
    );
    assert_eq!(
        fs::read_dir(&data).unwrap().count(),
        0,
        "a blacklist change did not leave the reviewed plan publishable"
    );

    // Repairing rules through the fresh scope stays usable; only stale reviews
    // are refused. Clearing both rules restores the ordinary winner.
    let fresh = library.index();
    assert!(fresh.loose.is_empty());
    let clear = FileMutationPreviewRequest {
        scope: fresh.scope,
        changes: vec![
            FileMutation::SetOverride {
                target: target.clone(),
                origin: None,
            },
            FileMutation::SetBlacklist {
                target,
                rule: FileBlacklistKind::Deployment,
                matches: FileBlacklistMatch::File,
                enabled: false,
            },
        ],
    };
    let clear: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&clear)),
    );
    let _: FileMutationApplied = result(library.apply(clear));
    assert_loose_winner(&library.index(), &library.b);

    let reviewed = deploy_preview(&mut library);
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
    );
    assert_eq!(read(&data.join(B_PATH)), b"b\n");
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::restore(&library.installation)),
    );
}

/// An export scope is bound to the effective rules it reviewed. It keeps its
/// own winner after a rule change; only a fresh scope exports the new one.
#[test]
fn export_scope_binds_effective_rules() {
    let _serial = serial();
    let mut library = Library::new();
    let output = library.fixture.temp.path().join("export-rules");
    fs::create_dir(&output).unwrap();

    let reviewed = library.index();
    assert_loose_winner(&reviewed, &library.b);
    let (before, before_path) =
        exported_map(file_export(&mut library, reviewed.scope.clone(), &output));
    assert_eq!(before.files.len(), 1);
    assert_eq!(
        before.files[0].winner,
        FileOriginDto::Mod(library.b.clone())
    );
    fs::remove_file(before_path).unwrap();

    let target = reviewed.loose[0].target.clone();
    let change = library.preview(vec![FileMutation::SetOverride {
        target,
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(change));

    // The old scope reviewed B. Exporting it after the rule change must not
    // silently switch to the new winner A.
    let (old, old_path) = exported_map(file_export(&mut library, reviewed.scope.clone(), &output));
    assert_eq!(old.files.len(), 1);
    assert_eq!(
        old.files[0].winner,
        FileOriginDto::Mod(library.b.clone()),
        "the reviewed scope exported an unreviewed winner"
    );
    fs::remove_file(old_path).unwrap();

    let fresh = library.index();
    assert_loose_winner(&fresh, &library.a);
    assert_ne!(
        fresh.scope, reviewed.scope,
        "an effective rule change must produce a fresh scope"
    );
    let (after, after_path) = exported_map(file_export(&mut library, fresh.scope, &output));
    assert_eq!(after.files.len(), 1);
    assert_eq!(after.files[0].winner, FileOriginDto::Mod(library.a));
    fs::remove_file(after_path).unwrap();
}

/// A committed edit whose cleanup is pending owns its retained sibling. That
/// artifact is journal state, never an inventory file for index or clients.
#[cfg(target_os = "linux")]
#[test]
fn pending_cleanup_artifacts_are_not_inventory_payload() {
    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let b = library.origin_bytes(&library.b);
    let parent = b.parent().unwrap().to_path_buf();
    let preview = library.preview(vec![replace(&library.b, b"b\n", b"new b\n")]);
    let mut artifact = None;
    let envelope = library.fixture.workspace.dispatch_streaming(
        Request::file_mutation_apply(&FileMutationApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        }),
        |event| {
            if event.completed == Some(1) {
                artifact =
                    Some(parent.join(format!(".marduk-edit-{}-0.stage", event.operation_id)));
                // Making the parent unwritable leaves the committed batch's
                // retained pre-image for the next open to prune.
                let mut permissions = fs::metadata(&parent).unwrap().permissions();
                permissions.set_mode(0o555);
                fs::set_permissions(&parent, permissions).unwrap();
            }
        },
    );
    let _: FileMutationApplied = result(envelope);
    let mut permissions = fs::metadata(&parent).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&parent, permissions).unwrap();
    let artifact = artifact.expect("the cleanup cut ran");
    assert_eq!(read(&artifact), b"b\n", "the retained pre-image waits");
    assert_eq!(read(&b), b"new b\n");

    let view = library.index();
    assert_eq!(view.loose.len(), 1, "pending artifact listed as a mod file");
    assert!(
        view.loose
            .iter()
            .all(|row| !row.target.path.contains(".marduk-edit-")),
        "pending artifact listed as a mod file: {view:?}"
    );

    let output = library.fixture.temp.path().join("export-pending");
    fs::create_dir(&output).unwrap();
    let (map, path) = exported_map(file_export(&mut library, view.scope.clone(), &output));
    assert_eq!(
        map.files.len(),
        1,
        "pending artifact exported as a mod file"
    );
    assert_eq!(map.files[0].winner, FileOriginDto::Mod(library.b.clone()));
    fs::remove_file(path).unwrap();

    let reviewed = deploy_preview(&mut library);
    assert_eq!(reviewed.files.len(), 1, "pending artifact entered Deploy");
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
    );
    let data = library.fixture.game.join("Data");
    assert_eq!(read(&data.join(B_PATH)), b"new b\n");
    assert!(
        !any_entry_name_contains(&data, ".marduk-edit-"),
        "pending artifact was published by Deploy"
    );
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::restore(&library.installation)),
    );

    let played = play_data_directory(&mut library);
    assert_eq!(read(&played.join(B_PATH)), b"new b\n");
    assert!(
        !any_entry_name_contains(&played, ".marduk-edit-"),
        "pending artifact was materialized by Play"
    );

    library.fixture.workspace = library.fixture.reopen();
    assert!(!artifact.exists(), "the next open pruned the pre-image");
    assert_eq!(read(&b), b"new b\n");
    assert_eq!(library.index().loose.len(), 1);
}

/// Preview binds the source bytes a deployment would publish. If that source
/// becomes active between Preview and Apply, the edit is refused.
#[cfg(target_os = "linux")]
#[test]
fn deployment_between_edit_preview_and_apply_is_refused() {
    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let data = library.fixture.game.join("Data");
    let source = library.origin_bytes(&library.b);
    let reviewed = library.preview(vec![replace(&library.b, b"b\n", b"edited\n")]);

    let deploy = deploy_preview(&mut library);
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(deploy.id.as_deref().unwrap())),
    );
    assert_eq!(read(&data.join(B_PATH)), b"b\n");

    refusal(library.apply(reviewed), Code::ProfileInUse);
    assert_eq!(read(&source), b"b\n", "the active source was detached");
    assert_eq!(read(&data.join(B_PATH)), b"b\n");
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::restore(&library.installation)),
    );
}

#[test]
fn disabled_override_member_returns_a_fresh_scope() {
    let _serial = serial();
    let mut library = Library::new();
    let initial = library.index();
    let target = initial.loose[0].target.clone();
    let review = library.preview(vec![FileMutation::SetOverride {
        target: target.clone(),
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    assert_loose_winner(&library.index(), &library.a);
    let reviewed_scope = library.index().scope;

    let a = library.a.clone();
    library.set_enabled(&a, false);

    // The stale override names a now-ineligible member. file_index still owes
    // the client a fresh scope and the exact rule it must clear, not only a
    // refusal that leaves the override impossible to remove.
    let value = expect_ok(library.fixture.workspace.dispatch(Request::file_index(
        &FileIndexRequest {
            installation_id: library.installation.clone(),
            profile_id: library.profile.clone(),
        },
    )));
    let fresh: FileIndexScope = serde_json::from_value(value["scope"].clone()).unwrap();
    assert_ne!(
        fresh, reviewed_scope,
        "the disabled member produced a fresh index scope"
    );
    let invalid = value["invalidRules"]
        .as_array()
        .expect("file_index must identify the invalid override");
    assert_eq!(invalid.len(), 1);
    assert_eq!(invalid[0]["target"], serde_json::to_value(&target).unwrap());
    assert_eq!(
        invalid[0]["origin"],
        serde_json::to_value(&library.a).unwrap()
    );
    let view: FileIndexView = serde_json::from_value(value).unwrap();
    assert_loose_winner(&view, &library.b);

    // Clearing the invalid rule needs the fresh scope, but Deploy, Play and
    // export must not silently drop the rule and fall back to B.
    let deploy = library
        .fixture
        .workspace
        .proof()
        .preview_deployment(ProfileRevision::parse_hex(&fresh.revision).unwrap());
    assert!(
        matches!(&deploy, Err(error) if error.code == Code::StalePlan),
        "Deploy must stay strict on the invalid scope: {deploy:?}"
    );
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::file_map_export(&FileMapExportRequest {
                scope: fresh.clone(),
                output_dir: None,
            })),
        Code::StalePlan,
    );
    refusal(
        library.fixture.workspace.dispatch(Request::launch_preview(
            &library.installation,
            &fresh.revision,
            "game",
            None,
        )),
        Code::StalePlan,
    );

    let clear = FileMutationPreviewRequest {
        scope: fresh.clone(),
        changes: vec![FileMutation::SetOverride {
            target: target.clone(),
            origin: None,
        }],
    };
    let preview: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&clear)),
    );
    let _: FileMutationApplied = result(library.apply(preview));
    let cleared = library.index();
    assert_eq!(cleared.scope, fresh, "clearing keeps the reviewed scope");
    let cleared_value = serde_json::to_value(&cleared).unwrap();
    assert!(
        cleared_value["invalidRules"].as_array().unwrap().is_empty(),
        "the cleared override is no longer invalid: {cleared_value}"
    );
    assert_loose_winner(&cleared, &library.b);

    // The same review must survive the member disappearing entirely, not only
    // being disabled.
    library.set_enabled(&a, true);
    let review = library.preview(vec![FileMutation::SetOverride {
        target: target.clone(),
        origin: Some(a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    library.remove(&a);
    let value = expect_ok(library.fixture.workspace.dispatch(Request::file_index(
        &FileIndexRequest {
            installation_id: library.installation.clone(),
            profile_id: library.profile.clone(),
        },
    )));
    let removed_scope: FileIndexScope = serde_json::from_value(value["scope"].clone()).unwrap();
    let invalid = value["invalidRules"]
        .as_array()
        .expect("a removed override origin is still an invalid rule");
    assert_eq!(invalid.len(), 1);
    assert_eq!(invalid[0]["origin"], serde_json::to_value(&a).unwrap());
    let view: FileIndexView = serde_json::from_value(value).unwrap();
    assert_loose_winner(&view, &library.b);

    let clear = FileMutationPreviewRequest {
        scope: removed_scope.clone(),
        changes: vec![FileMutation::SetOverride {
            target,
            origin: None,
        }],
    };
    let preview: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&clear)),
    );
    let _: FileMutationApplied = result(library.apply(preview));
    let cleared = library.index();
    assert_eq!(cleared.scope, removed_scope);
    let cleared_value = serde_json::to_value(&cleared).unwrap();
    assert!(
        cleared_value["invalidRules"].as_array().unwrap().is_empty(),
        "the removed member's override was cleared: {cleared_value}"
    );
    assert_loose_winner(&cleared, &library.b);
}

/// A rule target is one case-equivalent canonical target, not one entry per
/// spelling a client happened to use. The second review must replace the first
/// rather than store two rules the resolver later refuses as aliases.
#[test]
fn case_equivalent_override_keys_replace() {
    let _serial = serial();
    let mut library = Library::new();
    let first_key = library.index().loose[0].target.clone();
    let review = library.preview(vec![FileMutation::SetOverride {
        target: first_key.clone(),
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    assert_loose_winner(&library.index(), &library.a);

    // The effective winner now spells the target A_PATH; the first key kept B's
    // spelling. Both name the same canonical Data target.
    let winner_key = Target {
        role: Role::Data,
        path: library.a.source.clone(),
    };
    assert_ne!(winner_key.path, first_key.path);
    let review = library.preview(vec![FileMutation::SetOverride {
        target: winner_key,
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));

    let view = library.index();
    assert_loose_winner(&view, &library.a);
    assert!(
        view.invalid_rules.is_empty(),
        "case-equivalent override keys became aliased rules: {view:?}"
    );
    let rules: Value = serde_json::from_slice(&read(
        &library
            .fixture
            .app
            .join("profiles")
            .join(&library.profile)
            .join(FILE_RULES_FILE),
    ))
    .unwrap();
    assert_eq!(
        rules["overrides"].as_array().unwrap().len(),
        1,
        "the same canonical target was stored twice: {rules}"
    );
    // The profile still opens after both reviews.
    let profile = ok(
        &mut library.fixture.workspace,
        "profile_view",
        json!({ "profileId": library.profile }),
    );
    assert!(
        !profile["rows"].as_array().unwrap().is_empty(),
        "the profile became unreadable: {profile}"
    );
}

/// Rules in one batch are reviewed together. A batch that would publish an
/// override contradicted by its own exclusion or deployment blacklist must
/// refuse before writing, while the inverse repair is still a single batch.
#[test]
fn conflicting_rules_in_one_batch_refuse() {
    let _serial = serial();
    let mut library = Library::new();
    let view = library.index();
    let target = view.loose[0].target.clone();
    assert_loose_winner(&view, &library.b);
    let rules_path = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join(FILE_RULES_FILE);

    // Override A while excluding the same origin: the written rules would name
    // an ineligible override, so the whole batch is refused unpublished.
    let batch = FileMutationPreviewRequest {
        scope: view.scope.clone(),
        changes: vec![
            FileMutation::SetOverride {
                target: target.clone(),
                origin: Some(library.a.clone()),
            },
            FileMutation::SetExclusion {
                origin: library.a.clone(),
                excluded: true,
            },
        ],
    };
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&batch)),
        Code::StalePlan,
    );
    assert!(
        fs::symlink_metadata(&rules_path).is_err(),
        "a refused batch wrote rules"
    );

    // The same contradiction through a deployment blacklist.
    let batch = FileMutationPreviewRequest {
        scope: view.scope.clone(),
        changes: vec![
            FileMutation::SetOverride {
                target: target.clone(),
                origin: Some(library.a.clone()),
            },
            FileMutation::SetBlacklist {
                target: target.clone(),
                rule: FileBlacklistKind::Deployment,
                matches: FileBlacklistMatch::File,
                enabled: true,
            },
        ],
    };
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&batch)),
        Code::StalePlan,
    );
    let unchanged = library.index();
    assert_loose_winner(&unchanged, &library.b);
    assert!(unchanged.invalid_rules.is_empty());
    assert!(
        fs::symlink_metadata(&rules_path).is_err(),
        "a refused batch wrote rules"
    );

    // Inverse: remove the exclusion and select the newly eligible origin in the
    // same batch. Ordering the removal first must let one review repair both.
    let review = library.preview(vec![FileMutation::SetExclusion {
        origin: library.a.clone(),
        excluded: true,
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    let excluded = library.index();
    assert_loose_winner(&excluded, &library.b);
    let inverse = FileMutationPreviewRequest {
        scope: excluded.scope.clone(),
        changes: vec![
            FileMutation::SetExclusion {
                origin: library.a.clone(),
                excluded: false,
            },
            FileMutation::SetOverride {
                target: target.clone(),
                origin: Some(library.a.clone()),
            },
        ],
    };
    let inverse: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&inverse)),
    );
    let _: FileMutationApplied = result(library.apply(inverse));
    assert_loose_winner(&library.index(), &library.a);

    // A pre-existing invalid override stays repairable: disabling its origin
    // invalidates the stored rule, and clearing it in one batch with a fresh
    // conflict-warning rule must still succeed.
    let a = library.a.clone();
    library.set_enabled(&a, false);
    let fresh = library.index();
    assert_eq!(fresh.invalid_rules.len(), 1);
    let repair = FileMutationPreviewRequest {
        scope: fresh.scope.clone(),
        changes: vec![
            FileMutation::SetOverride {
                target: target.clone(),
                origin: None,
            },
            FileMutation::SetBlacklist {
                target: target.clone(),
                rule: FileBlacklistKind::ConflictWarning,
                matches: FileBlacklistMatch::File,
                enabled: true,
            },
        ],
    };
    let repair: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&repair)),
    );
    let _: FileMutationApplied = result(library.apply(repair));
    let repaired = library.index();
    assert!(repaired.invalid_rules.is_empty(), "{repaired:?}");
    assert_loose_winner(&repaired, &library.b);
    assert!(repaired.loose[0].warning_suppressed);
}

/// A batch that would invalidate an already-stored override must refuse before
/// writing, not only when its own changes select a new origin. Excluding or
/// blacklisting the stored winner leaves A's rule valid; the inverse repairs
/// (clear an invalid rule, or re-enable an origin while removing its
/// exclusion) stay reachable in one batch.
#[test]
fn excluding_an_existing_override_in_one_batch_refuses() {
    let _serial = serial();
    let mut library = Library::new();
    let view = library.index();
    let target = view.loose[0].target.clone();
    assert_loose_winner(&view, &library.b);
    let rules_path = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join(FILE_RULES_FILE);

    let review = library.preview(vec![FileMutation::SetOverride {
        target: target.clone(),
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    let overridden = library.index();
    assert_loose_winner(&overridden, &library.a);
    let stored = read(&rules_path);

    // Excluding the stored winner would leave the override naming an ineligible
    // origin. The reviewed batch must refuse without touching the valid rule.
    let batch = FileMutationPreviewRequest {
        scope: overridden.scope.clone(),
        changes: vec![FileMutation::SetExclusion {
            origin: library.a.clone(),
            excluded: true,
        }],
    };
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&batch)),
        Code::StalePlan,
    );
    assert_eq!(read(&rules_path), stored, "a refused batch rewrote rules");
    let still = library.index();
    assert_loose_winner(&still, &library.a);
    assert!(still.invalid_rules.is_empty());

    // The same contradiction through a deployment blacklist on the target.
    let conflict_target = still.loose[0].target.clone();
    let batch = FileMutationPreviewRequest {
        scope: still.scope.clone(),
        changes: vec![FileMutation::SetBlacklist {
            target: conflict_target,
            rule: FileBlacklistKind::Deployment,
            matches: FileBlacklistMatch::File,
            enabled: true,
        }],
    };
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&batch)),
        Code::StalePlan,
    );
    assert_eq!(read(&rules_path), stored, "a refused batch rewrote rules");
    let still = library.index();
    assert_loose_winner(&still, &library.a);
    assert!(still.invalid_rules.is_empty());

    // A pre-existing invalid override is still clearable in one batch.
    let a = library.a.clone();
    library.set_enabled(&a, false);
    let fresh = library.index();
    assert_eq!(fresh.invalid_rules.len(), 1);
    let repair = FileMutationPreviewRequest {
        scope: fresh.scope.clone(),
        changes: vec![
            FileMutation::SetOverride {
                target: target.clone(),
                origin: None,
            },
            FileMutation::SetBlacklist {
                target: target.clone(),
                rule: FileBlacklistKind::ConflictWarning,
                matches: FileBlacklistMatch::File,
                enabled: true,
            },
        ],
    };
    let repair: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&repair)),
    );
    let _: FileMutationApplied = result(library.apply(repair));
    let repaired = library.index();
    assert!(repaired.invalid_rules.is_empty(), "{repaired:?}");
    assert_loose_winner(&repaired, &library.b);

    // Removing an exclusion and selecting the newly eligible origin in the same
    // batch remains one review.
    library.set_enabled(&a, true);
    let review = library.preview(vec![FileMutation::SetExclusion {
        origin: a.clone(),
        excluded: true,
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    assert_loose_winner(&library.index(), &library.b);
    let excluded = library.index();
    let inverse = FileMutationPreviewRequest {
        scope: excluded.scope.clone(),
        changes: vec![
            FileMutation::SetExclusion {
                origin: a.clone(),
                excluded: false,
            },
            FileMutation::SetOverride {
                target,
                origin: Some(a),
            },
        ],
    };
    let inverse: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&inverse)),
    );
    let _: FileMutationApplied = result(library.apply(inverse));
    assert_loose_winner(&library.index(), &library.a);
}

/// A batch that edits an unrelated rule rewrites the whole rules file. An
/// invalid override that was already stored is neither a refusal reason nor
/// silently dropped by that rewrite: `file_index` still reports it.
#[test]
fn unrelated_rule_batch_keeps_invalid_override_reported() {
    let _serial = serial();
    let mut library = Library::new();
    let initial = library.index();
    let target = initial.loose[0].target.clone();
    let review = library.preview(vec![FileMutation::SetOverride {
        target: target.clone(),
        origin: Some(library.a.clone()),
    }]);
    let _: FileMutationApplied = result(library.apply(review));
    assert_loose_winner(&library.index(), &library.a);

    // Disabling the override's origin leaves the stored rule invalid.
    let a = library.a.clone();
    library.set_enabled(&a, false);
    let stale = library.index();
    assert_eq!(stale.invalid_rules.len(), 1);

    // A third member brings a target the invalid override does not name.
    let c = Library::import(
        &mut library.fixture,
        &library.profile,
        "C",
        "textures/Other.dds",
        b"c\n",
    );
    library.set_enabled(&c, true);
    let unrelated = library.index();
    assert_eq!(
        unrelated.invalid_rules.len(),
        1,
        "the unrelated member hid the invalid override: {unrelated:?}"
    );

    let other = Target {
        role: Role::Data,
        path: "textures/Other.dds".to_owned(),
    };
    let batch = FileMutationPreviewRequest {
        scope: unrelated.scope.clone(),
        changes: vec![FileMutation::SetBlacklist {
            target: other.clone(),
            rule: FileBlacklistKind::ConflictWarning,
            matches: FileBlacklistMatch::File,
            enabled: true,
        }],
    };
    let preview: FileMutationPreview = result(
        library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&batch)),
    );
    let _: FileMutationApplied = result(library.apply(preview));

    let applied = library.index();
    assert_eq!(
        applied.invalid_rules.len(),
        1,
        "the unrelated batch dropped the invalid override: {applied:?}"
    );
    assert_eq!(applied.invalid_rules[0].target, target);
    assert_eq!(applied.invalid_rules[0].origin, a);
    let row = applied
        .loose
        .iter()
        .find(|row| row.target == other)
        .expect("the unrelated member's target is indexed");
    assert!(
        row.warning_suppressed,
        "the unrelated rule edit was not applied: {applied:?}"
    );

    // Both rules are on disk: the unrelated edit did not replace the override.
    let rules_path = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join(FILE_RULES_FILE);
    let rules: Value = serde_json::from_slice(&read(&rules_path)).unwrap();
    assert_eq!(rules["overrides"].as_array().unwrap().len(), 1, "{rules}");
    assert_eq!(rules["blacklist"].as_array().unwrap().len(), 1, "{rules}");
}

/// A reviewed export names the profile revision it read. Reordering members
/// changes that revision without changing any inventory spelling, so the old
/// scope must refresh instead of publishing its earlier winner.
#[test]
fn export_cache_requires_live_revision() {
    let _serial = serial();
    let mut library = Library::new();
    let output = library.fixture.temp.path().join("export-revision");
    fs::create_dir(&output).unwrap();
    let reviewed = library.index();
    assert_loose_winner(&reviewed, &library.b);

    let profile = ok(
        &mut library.fixture.workspace,
        "profile_view",
        json!({ "profileId": library.profile }),
    );
    expect_ok(library.fixture.workspace.dispatch(Request::edit_modlist(
        &library.profile,
        profile["modlistAt"].as_str().unwrap(),
        json!({
            "kind": "reorder",
            "memberIds": [library.b.member_id, library.a.member_id],
        }),
    )));
    let reordered = library.index();
    assert_ne!(reordered.scope.revision, reviewed.scope.revision);
    assert_loose_winner(&reordered, &library.a);

    refusal(
        file_export(&mut library, reviewed.scope.clone(), &output),
        Code::StalePlan,
    );
    assert_eq!(
        fs::read_dir(&output).unwrap().count(),
        0,
        "the pre-reorder scope published an export"
    );

    let (fresh, fresh_path) = exported_map(file_export(&mut library, reordered.scope, &output));
    assert_eq!(fresh.files.len(), 1);
    assert_eq!(fresh.files[0].winner, FileOriginDto::Mod(library.a.clone()));
    fs::remove_file(fresh_path).unwrap();
}

/// An exclusion identity is a tuple of three length-free decimal spellings.
/// Member 34/mod 12 and member 341/mod 2 for one source are distinct rules and
/// must not share a scope or a reviewed export.
#[test]
fn scope_digest_is_unambiguous() {
    let _serial = serial();
    let mut library = Library::new();
    let output = library.fixture.temp.path().join("export-digest");
    fs::create_dir(&output).unwrap();
    let rules_path = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join(FILE_RULES_FILE);
    let write_rules = |exclusions: Vec<Value>| {
        let bytes = serde_json::to_vec(&json!({
            "overrides": [],
            "exclusions": exclusions,
            "blacklist": [],
        }))
        .unwrap();
        fs::write(&rules_path, bytes).unwrap();
    };

    write_rules(vec![
        json!({ "memberId": "34", "modId": "12", "source": B_PATH }),
    ]);
    let first = library.index();
    let (reviewed, reviewed_path) =
        exported_map(file_export(&mut library, first.scope.clone(), &output));
    assert_eq!(reviewed.files.len(), 1);
    assert_eq!(
        reviewed.files[0].winner,
        FileOriginDto::Mod(library.b.clone())
    );
    fs::remove_file(reviewed_path).unwrap();

    write_rules(vec![
        json!({ "memberId": "341", "modId": "2", "source": B_PATH }),
    ]);
    let second = library.index();
    assert_ne!(
        first.scope.index_id, second.scope.index_id,
        "different exclusion identities produced one scope digest"
    );
    let (current, current_path) =
        exported_map(file_export(&mut library, second.scope.clone(), &output));
    assert_eq!(current.files.len(), 1);
    assert_eq!(
        current.files[0].winner,
        FileOriginDto::Mod(library.b.clone())
    );
    fs::remove_file(current_path).unwrap();

    // Each reviewed scope keeps its own export entry: restoring the first rules
    // must serve the first scope, not the second one's cached result.
    write_rules(vec![
        json!({ "memberId": "34", "modId": "12", "source": B_PATH }),
    ]);
    let (restored, restored_path) = exported_map(file_export(&mut library, first.scope, &output));
    assert_eq!(restored.files.len(), 1);
    assert_eq!(
        restored.files[0].winner,
        FileOriginDto::Mod(library.b.clone())
    );
    fs::remove_file(restored_path).unwrap();
}

/// A stale Deploy may reclaim only the empty destination directories its own
/// Preview created. A directory a user replaced, an unrelated empty directory
/// and every parent a live Preview still references stay; Data stays.
#[cfg(target_os = "linux")]
#[test]
fn stale_cleanup_only_removes_reviewed_created_dirs() {
    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let data = library.fixture.game.join("Data");

    // Replaced directory: Preview creates stale/keep and stale/drop; the user
    // replaces drop before Apply, so only keep and stale may be reclaimed.
    let keep = Library::import(
        &mut library.fixture,
        &library.profile,
        "Keep",
        "stale/keep/one.txt",
        b"one\n",
    );
    let drop = Library::import(
        &mut library.fixture,
        &library.profile,
        "Drop",
        "stale/drop/two.txt",
        b"two\n",
    );
    library.set_enabled(&keep, true);
    library.set_enabled(&drop, true);
    let reviewed = deploy_preview(&mut library);
    let keep_dir = data.join("stale/keep");
    let drop_dir = data.join("stale/drop");
    assert!(keep_dir.is_dir() && drop_dir.is_dir());
    assert_eq!(fs::read_dir(&keep_dir).unwrap().count(), 0);
    fs::remove_dir(&drop_dir).unwrap();
    fs::create_dir(&drop_dir).unwrap();
    let marker = drop_dir.join("user-kept.txt");
    fs::write(&marker, b"user\n").unwrap();
    let unrelated = data.join("unrelated-empty");
    fs::create_dir(&unrelated).unwrap();
    // A revision change is a stale review regardless of any target identity.
    let a = library.a.clone();
    library.set_enabled(&a, false);
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
        Code::StalePlan,
    );
    assert_eq!(read(&marker), b"user\n", "cleanup removed user content");
    assert!(
        !keep_dir.exists(),
        "cleanup kept an empty directory its Preview created"
    );
    assert!(unrelated.is_dir(), "cleanup removed an unrelated directory");
    assert!(data.is_dir(), "cleanup removed the native Data root");

    // Live Preview: a second review recreates live/y after it was removed and
    // still references live, live/x and live/y. Reclaiming the stale review
    // must skip every parent the live review still needs.
    let x = Library::import(
        &mut library.fixture,
        &library.profile,
        "LiveX",
        "live/x/three.txt",
        b"three\n",
    );
    let y = Library::import(
        &mut library.fixture,
        &library.profile,
        "LiveY",
        "live/y/four.txt",
        b"four\n",
    );
    library.set_enabled(&x, true);
    library.set_enabled(&y, true);
    let stale = deploy_preview(&mut library);
    let live_x = data.join("live/x");
    let live_y = data.join("live/y");
    assert!(live_x.is_dir() && live_y.is_dir());
    fs::remove_dir(&live_y).unwrap();
    fs::write(library.origin_bytes(&x), b"changed x\n").unwrap();
    let b = library.b.clone();
    library.set_enabled(&b, false);
    let live = deploy_preview(&mut library);
    assert!(live_y.is_dir(), "the live Preview recreated its parent");

    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(stale.id.as_deref().unwrap())),
        Code::StalePlan,
    );
    assert!(
        live_x.is_dir() && live_y.is_dir() && data.join("live").is_dir(),
        "cleanup removed a parent a live review references"
    );

    // The live review survives the stale cleanup and still deploys.
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(live.id.as_deref().unwrap())),
    );
    assert_eq!(read(&data.join("live/x/three.txt")), b"changed x\n");
    assert_eq!(read(&data.join("live/y/four.txt")), b"four\n");
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::restore(&library.installation)),
    );

    // A non-stale refusal is not cleanup: the reviewed parents stay so the same
    // plan can apply once the conflicting target is gone.
    let one = Library::import(
        &mut library.fixture,
        &library.profile,
        "RetryOne",
        "retry/one/five.txt",
        b"five\n",
    );
    let two = Library::import(
        &mut library.fixture,
        &library.profile,
        "RetryTwo",
        "retry/two/six.txt",
        b"six\n",
    );
    library.set_enabled(&one, true);
    library.set_enabled(&two, true);
    let retry = deploy_preview(&mut library);
    let retry_one = data.join("retry/one");
    let retry_two = data.join("retry/two");
    assert!(retry_one.is_dir() && retry_two.is_dir());
    let conflict = retry_one.join("five.txt");
    fs::write(&conflict, b"occupied\n").unwrap();
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(retry.id.as_deref().unwrap())),
        Code::RecoveryConflict,
    );
    assert!(
        retry_one.is_dir() && retry_two.is_dir(),
        "a non-stale refusal reclaimed its reviewed parents"
    );
    fs::remove_file(&conflict).unwrap();
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(retry.id.as_deref().unwrap())),
    );
    assert_eq!(read(&retry_one.join("five.txt")), b"five\n");
    assert_eq!(read(&retry_two.join("six.txt")), b"six\n");
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::restore(&library.installation)),
    );
}

/// A stale cleanup may reclaim only the exact directories whose identity its
/// own Preview recorded. A directory the user replaced after Preview is empty
/// and byte-identical to what cleanup expects, but it is a different object;
/// the replacement stays and gains no ownership marker.
#[cfg(target_os = "linux")]
#[test]
fn stale_cleanup_preserves_an_empty_replacement_directory() {
    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let data = library.fixture.game.join("Data");
    let keep = Library::import(
        &mut library.fixture,
        &library.profile,
        "ReclaimKeep",
        "reclaimed/keep/one.txt",
        b"one\n",
    );
    let swap = Library::import(
        &mut library.fixture,
        &library.profile,
        "ReclaimSwap",
        "reclaimed/swap/two.txt",
        b"two\n",
    );
    library.set_enabled(&keep, true);
    library.set_enabled(&swap, true);
    let reviewed = deploy_preview(&mut library);
    let keep_dir = data.join("reclaimed/keep");
    let swap_dir = data.join("reclaimed/swap");
    assert!(keep_dir.is_dir() && swap_dir.is_dir());

    // The user moves the reviewed directory aside and leaves an empty
    // replacement at the same name between Preview and Apply.
    let original = data.join("reclaimed/swap.preview");
    fs::rename(&swap_dir, &original).unwrap();
    fs::create_dir(&swap_dir).unwrap();
    assert_eq!(fs::read_dir(&swap_dir).unwrap().count(), 0);

    let a = library.a.clone();
    library.set_enabled(&a, false);
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
        Code::StalePlan,
    );
    assert!(
        !keep_dir.exists(),
        "cleanup kept a directory whose identity it recorded"
    );
    assert!(
        swap_dir.is_dir(),
        "cleanup removed an empty replacement directory"
    );
    assert_eq!(
        fs::read_dir(&swap_dir).unwrap().count(),
        0,
        "cleanup left a marker in the replacement"
    );
    assert!(
        original.is_dir(),
        "cleanup removed the directory the user moved aside"
    );
    assert!(data.join("reclaimed").is_dir());
}

/// A directory the Preview's own `mkdirat` never created is not its to remove.
/// A game update may recreate the reviewed parent as an empty directory while
/// Preview is still recording what it created; the replacement's identity is
/// not that recorded creation and must survive stale cleanup.
#[cfg(target_os = "linux")]
#[test]
fn cleanup_preserves_a_parent_created_by_a_game_update() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let data = library.fixture.game.join("Data");
    let first = Library::import(
        &mut library.fixture,
        &library.profile,
        "GameUpdate",
        "aaa/target/one.txt",
        b"one\n",
    );
    // Resolved entries are reviewed in canonical target order, so `zzz` is
    // created after `aaa/target` was resolved and observed.
    let sentinel = Library::import(
        &mut library.fixture,
        &library.profile,
        "GameUpdateSentinel",
        "zzz/sentinel.txt",
        b"sentinel\n",
    );
    library.set_enabled(&first, true);
    library.set_enabled(&sentinel, true);

    // Hold the journal's writer lock so Preview cannot finish recording its
    // created directories until the game action below has replaced them.
    let db = rusqlite::Connection::open(library.fixture.app.join("catalog.sqlite3")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let outer = data.join("aaa");
    let reviewed_parent = outer.join("target");
    let watched = data.join("zzz");
    let moved_outer = outer.clone();
    let moved_parent = reviewed_parent.clone();
    let replaced = std::sync::Arc::new(AtomicBool::new(false));
    let flag = replaced.clone();
    let watcher = std::thread::spawn(move || {
        let started = Instant::now();
        while !watched.is_dir() && started.elapsed() < Duration::from_secs(2) {
            std::thread::yield_now();
        }
        let ran = watched.is_dir();
        if ran {
            std::fs::remove_dir_all(&moved_outer).unwrap();
            std::fs::create_dir(&moved_outer).unwrap();
            std::fs::create_dir(&moved_parent).unwrap();
            flag.store(true, Ordering::SeqCst);
        }
        db.execute_batch("COMMIT").unwrap();
        ran
    });
    let reviewed = deploy_preview(&mut library);
    assert!(
        watcher.join().unwrap() && replaced.load(Ordering::SeqCst),
        "the game update did not recreate the reviewed parent"
    );
    assert!(reviewed_parent.is_dir() && outer.is_dir());

    let a = library.a.clone();
    library.set_enabled(&a, false);
    refusal(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
        Code::StalePlan,
    );
    assert!(
        outer.is_dir() && reviewed_parent.is_dir(),
        "cleanup removed a directory the game update created"
    );
    assert_eq!(
        fs::read_dir(&reviewed_parent).unwrap().count(),
        0,
        "cleanup wrote into the game-created parent"
    );
}

/// Escape-proof retained pre-images are hidden by their exact journal-owned
/// spelling. A user file that merely looks like `.marduk-edit-<...>` beside one
/// is ordinary mod payload and must stay indexed and published.
#[cfg(target_os = "linux")]
#[test]
fn journal_artifact_lookalike_is_still_a_mod_file() {
    let _serial = serial();
    let mut library = Library::new();
    if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
        return;
    }
    let b = library.origin_bytes(&library.b);
    let parent = b.parent().unwrap().to_path_buf();
    let preview = library.preview(vec![replace(&library.b, b"b\n", b"new b\n")]);
    let mut artifact = None;
    let envelope = library.fixture.workspace.dispatch_streaming(
        Request::file_mutation_apply(&FileMutationApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        }),
        |event| {
            if event.completed == Some(1) {
                artifact =
                    Some(parent.join(format!(".marduk-edit-{}-0.stage", event.operation_id)));
                let mut permissions = fs::metadata(&parent).unwrap().permissions();
                permissions.set_mode(0o555);
                fs::set_permissions(&parent, permissions).unwrap();
            }
        },
    );
    let _: FileMutationApplied = result(envelope);
    let mut permissions = fs::metadata(&parent).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&parent, permissions).unwrap();
    let artifact = artifact.expect("the cleanup cut ran");
    assert_eq!(read(&artifact), b"b\n");
    let artifact_name = artifact.file_name().unwrap().to_string_lossy().to_string();

    // A real user file beside the retained artifact. It is not the artifact's
    // exact spelling (batch/ordinal/suffix all differ), only its shape.
    let lookalike_name = artifact_name.replace("-0.stage", "-0-user.stage");
    assert_ne!(lookalike_name, artifact_name);
    fs::write(parent.join(&lookalike_name), b"user\n").unwrap();

    let view = library.index();
    assert_eq!(view.loose.len(), 2, "lookalike not indexed: {view:?}");
    assert!(
        view.loose
            .iter()
            .any(|row| row.target.path.ends_with(&lookalike_name)),
        "lookalike missing from the index: {view:?}"
    );
    assert!(
        view.loose
            .iter()
            .all(|row| !row.target.path.ends_with(&artifact_name)),
        "the exact retained artifact was indexed: {view:?}"
    );

    let output = library.fixture.temp.path().join("export-lookalike");
    fs::create_dir(&output).unwrap();
    let (map, path) = exported_map(file_export(&mut library, view.scope.clone(), &output));
    assert_eq!(map.files.len(), 2, "lookalike not exported: {map:?}");
    assert!(
        map.files
            .iter()
            .any(|row| row.target.path.ends_with(&lookalike_name)),
        "lookalike missing from the export: {map:?}"
    );
    assert!(
        map.files
            .iter()
            .all(|row| !row.target.path.ends_with(&artifact_name)),
        "the exact retained artifact was exported: {map:?}"
    );
    fs::remove_file(path).unwrap();

    let reviewed = deploy_preview(&mut library);
    assert_eq!(
        reviewed.files.len(),
        2,
        "lookalike not reviewed: {reviewed:?}"
    );
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(reviewed.id.as_deref().unwrap())),
    );
    let data_textures = library.fixture.game.join("Data").join("textures");
    assert_eq!(read(&data_textures.join(&lookalike_name)), b"user\n");
    assert!(
        !data_textures.join(&artifact_name).exists(),
        "the exact retained artifact was published"
    );
    expect_ok(
        library
            .fixture
            .workspace
            .dispatch(Request::restore(&library.installation)),
    );

    // The next open prunes the journal-owned artifact and keeps the user file.
    library.fixture.workspace = library.fixture.reopen();
    assert!(!artifact.exists(), "the next open pruned the pre-image");
    assert!(parent.join(&lookalike_name).is_file());
    assert_eq!(library.index().loose.len(), 2);
}

#[cfg(target_os = "linux")]
fn find_inode(root: &Path, device: u64, inode: u64) -> Option<PathBuf> {
    let metadata = fs::symlink_metadata(root).ok()?;
    if metadata.is_dir() {
        for entry in fs::read_dir(root).ok()? {
            let entry = entry.ok()?;
            if let Some(found) = find_inode(&entry.path(), device, inode) {
                return Some(found);
            }
        }
        return None;
    }
    (metadata.dev() == device && metadata.ino() == inode).then(|| root.to_path_buf())
}

#[test]
fn deployed_restored_file_can_be_replaced() {
    let _serial = serial();
    #[cfg(target_os = "linux")]
    {
        let mut library = Library::new();
        if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
            return;
        }
        let winner = library.b.clone();
        let source = library.origin_bytes(&winner);
        let data = library.fixture.game.join("Data").join(&winner.source);
        let preview = deploy_preview(&mut library);
        expect_ok(
            library
                .fixture
                .workspace
                .dispatch(Request::deploy_apply(preview.id.as_deref().unwrap())),
        );
        assert_eq!(read(&data), b"b\n");

        // A live deployment still needs the source inode. Replacing its name
        // now would leave the published target on an inode the mod no longer
        // names, so the review is refused before any write.
        let scope = library.index().scope;
        let active = library
            .fixture
            .workspace
            .dispatch(Request::file_mutation_preview(
                &FileMutationPreviewRequest {
                    scope,
                    changes: vec![replace(&winner, b"b\n", b"active\n")],
                },
            ));
        assert!(
            matches!(active, Envelope::Error { .. }),
            "an active deployment's source must not be detached: {active:?}"
        );
        assert_eq!(read(&data), b"b\n");
        assert_eq!(read(&source), b"b\n");

        expect_ok(
            library
                .fixture
                .workspace
                .dispatch(Request::restore(&library.installation)),
        );
        assert!(!data.exists());

        let metadata = fs::metadata(&source).unwrap();
        let retained = find_inode(
            &library.fixture.app.join("effects"),
            metadata.dev(),
            metadata.ino(),
        )
        .expect("the restored deployment retains the library inode as a pre-image");
        assert_eq!(read(&retained), b"b\n");

        // After Restore the library inode still carries the operation's
        // retained link, so the origin review must fingerprint the linked
        // object rather than refuse it as a multi-link file.
        let preview = library.preview(vec![replace(&winner, b"b\n", b"replaced\n")]);
        let _: FileMutationApplied = result(library.apply(preview));
        assert_eq!(read(&source), b"replaced\n");
        assert_eq!(
            read(&retained),
            b"b\n",
            "the retained pre-image still holds the old bytes"
        );
    }
}

#[test]
fn deploy_restore_replace_uses_the_overridden_winner() {
    let _serial = serial();
    #[cfg(target_os = "linux")]
    {
        let mut library = Library::new();
        if !marduk_platform::deploy_volume_qualified(&library.fixture.game) {
            return;
        }
        let initial = library.index();
        let target = initial.loose[0].target.clone();
        let review = library.preview(vec![FileMutation::SetOverride {
            target,
            origin: Some(library.a.clone()),
        }]);
        let _: FileMutationApplied = result(library.apply(review));
        assert_loose_winner(&library.index(), &library.a);

        let preview = deploy_preview(&mut library);
        assert_eq!(preview.files.len(), 1);
        assert_eq!(preview.files[0].winner, library.a.member_id);
        let data = library
            .fixture
            .game
            .join("Data")
            .join(&preview.files[0].target.path);
        expect_ok(
            library
                .fixture
                .workspace
                .dispatch(Request::deploy_apply(preview.id.as_deref().unwrap())),
        );
        assert_eq!(read(&data), b"a\n", "Deploy consumed the overridden winner");

        expect_ok(
            library
                .fixture
                .workspace
                .dispatch(Request::restore(&library.installation)),
        );
        assert!(!data.exists(), "Restore removed the published target");

        let source = library.origin_bytes(&library.a);
        let preview = library.preview(vec![replace(&library.a, b"a\n", b"edited\n")]);
        let _: FileMutationApplied = result(library.apply(preview));
        assert_eq!(read(&source), b"edited\n");
    }
}
