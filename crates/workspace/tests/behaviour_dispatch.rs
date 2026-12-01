mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use marduk_core::targets::RelativePath;
use marduk_games::{
    behaviour::{
        BehaviourBlocker, BehaviourCapabilities, BehaviourDeployPlan, GameBehaviour, ImportOutcome,
        SocketMeta,
    },
    features::layout::LayoutError,
    titles::title,
};
use marduk_workspace::{Code, Workspace, optional_actions};
use serde_json::{Value, json};
use support::{err, expect_code, expect_ok, ok};
use zip_fixture::{ClassicZip, Record};

const DMC5_ID: &str = "devil_may_cry_5";
const DMC5_STEAM: u32 = 601150;
const DMC5_EXE: &str = "DevilMayCry5.exe";

const SKYRIM_SE_ID: &str = "skyrim_se";
const SKYRIM_SE_STEAM: u32 = 489830;
const SKYRIM_SE_EXE: &str = "SkyrimSE.exe";

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    ClassicZip::new(
        &files
            .iter()
            .map(|(path, bytes)| Record::file(path.as_bytes(), bytes))
            .collect::<Vec<_>>(),
    )
    .bytes
}

fn tree_snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        if !dir.exists() {
            return;
        }
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).unwrap().to_path_buf();
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

struct SteamFixture {
    workspace: Workspace,
    temp: tempfile::TempDir,
    app: PathBuf,
    root: PathBuf,
    setup: Value,
}

impl SteamFixture {
    fn new(key: &str, steam: u32, exe: &str, extra_dirs: &[&str]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let root = client.join("steamapps/common").join(key);
        put(&root.join(exe), b"MZ fixture");
        for dir in extra_dirs {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        put(
            &client.join(format!("steamapps/appmanifest_{steam}.acf")),
            format!(r#""AppState" {{ "appid" "{steam}" "installdir" "{key}" }}"#).as_bytes(),
        );
        let mut workspace = Workspace::open(&app).unwrap();
        let scan = workspace
            .proof()
            .scan_installations_for(key, &[client])
            .unwrap();
        assert!(scan.issues.is_empty(), "{key}: {:?}", scan.issues);
        let [candidate] = scan.candidates.as_slice() else {
            panic!("{key}: expected one Steam candidate, got {scan:?}");
        };
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        assert_eq!(setup["availability"]["import"]["available"], true);
        Self {
            workspace,
            temp,
            app,
            root,
            setup,
        }
    }

    fn profile(&mut self) -> Value {
        ok(&mut self.workspace, "status", json!({}))["profile"].clone()
    }

    fn archive(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let archive = self.temp.path().join(name);
        put(&archive, &zip(files));
        archive
    }
}

#[test]
fn post_strip_fomod_is_refused_through_behaviour_import() {
    let mut fixture = SteamFixture::new(SKYRIM_SE_ID, SKYRIM_SE_STEAM, SKYRIM_SE_EXE, &["Data"]);
    let before = fixture.setup["profile"].clone();
    let root_before = tree_snapshot(&fixture.root);
    let mods_before = tree_snapshot(&fixture.app.join("mods"));

    for (name, files) in [
        (
            "wrapped-fomod.zip",
            &[
                ("Wrapper/fomod/ModuleConfig.xml", b"<config/>".as_slice()),
                ("README.txt", b"readme".as_slice()),
            ][..],
        ),
        (
            "wrapped-data-fomod.zip",
            &[
                (
                    "Wrapper/Data/fomod/ModuleConfig.xml",
                    b"<config/>".as_slice(),
                ),
                ("Wrapper/Data/textures/a.dds", b"dds".as_slice()),
            ][..],
        ),
    ] {
        let archive = fixture.archive(name, files);
        let error = err(
            &mut fixture.workspace,
            "import_preview",
            json!({
                "archive": archive,
                "profileId": before["id"],
                "at": before["revision"],
                "target": { "kind": "append", "name": name },
            }),
        );
        expect_code(&error, "UnsupportedInstaller");
    }

    assert_eq!(fixture.profile(), before);
    assert_eq!(tree_snapshot(&fixture.root), root_before);
    assert_eq!(tree_snapshot(&fixture.app.join("mods")), mods_before);
}

#[test]
fn post_retarget_case_collision_is_refused() {
    assert_eq!(
        title(DMC5_ID).unwrap().behaviour().tag(),
        "re_engine_invalidation"
    );
    let mut fixture = SteamFixture::new(DMC5_ID, DMC5_STEAM, DMC5_EXE, &[]);
    let before = fixture.setup["profile"].clone();
    let root_before = tree_snapshot(&fixture.root);
    let mods_before = tree_snapshot(&fixture.app.join("mods"));

    let raw_collision = fixture.archive(
        "raw-case-collision.zip",
        &[("Start.lua", b"one"), ("start.LUA", b"two")],
    );
    let error = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": raw_collision,
            "profileId": before["id"],
            "at": before["revision"],
            "target": { "kind": "append", "name": "Raw collision" },
        }),
    );
    expect_code(&error, "ConflictingNames");

    let retarget_collision = fixture.archive(
        "retarget-case-collision.zip",
        &[
            ("Start.lua", b"one"),
            ("reframework/autorun/start.LUA", b"two"),
        ],
    );
    let error = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": retarget_collision,
            "profileId": before["id"],
            "at": before["revision"],
            "target": { "kind": "append", "name": "Retarget collision" },
        }),
    );
    expect_code(&error, "InvalidPath");

    assert_eq!(fixture.profile(), before);
    assert_eq!(tree_snapshot(&fixture.root), root_before);
    assert_eq!(tree_snapshot(&fixture.app.join("mods")), mods_before);
}

#[test]
fn deploy_preview_surfaces_behaviour_warnings_without_mutating_disk() {
    let mut fixture = SteamFixture::new(DMC5_ID, DMC5_STEAM, DMC5_EXE, &[]);
    let initial = fixture.setup["profile"].clone();
    let archive = fixture.archive(
        "script.zip",
        &[("Start.lua", b"script\n"), ("README.txt", b"readme\n")],
    );
    let prepared = expect_ok(
        fixture.workspace.dispatch(
            serde_json::from_value(json!({
                "op": "import_preview",
                "args": {
                    "archive": archive,
                    "profileId": initial["id"],
                    "at": initial["revision"],
                    "target": { "kind": "append", "name": "Script" },
                }
            }))
            .unwrap(),
        ),
    );
    let imported = ok(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    );
    let root_before = tree_snapshot(&fixture.root);
    let mods_before = tree_snapshot(&fixture.app.join("mods"));

    let preview = if let Ok(mode) = marduk_workspace::physical_mode() {
        ok(
            &mut fixture.workspace,
            "deploy_preview",
            json!({
                "atRevision": imported["revision"],
                "mode": mode,
                "settings": "assets_only",
            }),
        )
    } else {
        let rev =
            marduk_core::ids::ProfileRevision::parse_hex(imported["revision"].as_str().unwrap())
                .unwrap();
        serde_json::to_value(fixture.workspace.proof().preview_deployment(rev).unwrap()).unwrap()
    };
    assert_eq!(preview["blockers"], json!([]));
    assert_eq!(tree_snapshot(&fixture.root), root_before);
    assert_eq!(tree_snapshot(&fixture.app.join("mods")), mods_before);

    struct WarningAndBlockerPlug {
        outcome: Result<Vec<&'static str>, BehaviourBlocker>,
    }

    impl GameBehaviour for WarningAndBlockerPlug {
        fn tag(&self) -> &'static str {
            "test_plug"
        }

        fn capabilities(
            &self,
            socket: &SocketMeta<'_>,
            interner: &mut dyn FnMut(&str) -> &'static str,
        ) -> BehaviourCapabilities {
            title(DMC5_ID)
                .unwrap()
                .behaviour()
                .capabilities(socket, interner)
        }

        fn plan_import(
            &self,
            socket: &SocketMeta<'_>,
            entries: &[RelativePath],
            data_root_override: Option<&str>,
        ) -> Result<ImportOutcome, LayoutError> {
            title(DMC5_ID)
                .unwrap()
                .behaviour()
                .plan_import(socket, entries, data_root_override)
        }

        fn plan_deploy(
            &self,
            _socket: &SocketMeta<'_>,
        ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
            match &self.outcome {
                Ok(warnings) => Ok(BehaviourDeployPlan {
                    warnings: warnings.iter().map(|w| (*w).to_owned()).collect(),
                    ..BehaviourDeployPlan::default()
                }),
                Err(blocker) => Err(blocker.clone()),
            }
        }
    }

    let socket = title(DMC5_ID).unwrap().socket_meta();
    let warn_plug = WarningAndBlockerPlug {
        outcome: Ok(vec!["rt_remap pending"]),
    };
    let plan = optional_actions::plan_deploy(&warn_plug, &socket).unwrap();
    assert_eq!(plan.warnings, vec!["rt_remap pending"]);

    for (blocker, expected_code, expected_msg) in [
        (
            BehaviourBlocker::MissingTool("needs tool".into()),
            Code::MissingPrerequisite,
            "needs tool",
        ),
        (
            BehaviourBlocker::UnsupportedVariant("bad variant".into()),
            Code::UnsupportedTarget,
            "bad variant",
        ),
        (
            BehaviourBlocker::IncompleteCompanion("missing dll".into()),
            Code::MissingPrerequisite,
            "missing dll",
        ),
        (
            BehaviourBlocker::UnrecoverableDrift("hash mismatch".into()),
            Code::RecoveryConflict,
            "hash mismatch",
        ),
    ] {
        let blocked_plug = WarningAndBlockerPlug {
            outcome: Err(blocker),
        };
        let error = optional_actions::plan_deploy(&blocked_plug, &socket).unwrap_err();
        assert_eq!(error.code, expected_code);
        assert_eq!(error.message.as_deref(), Some(expected_msg));
    }
}
