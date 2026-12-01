//! Unity/BepInEx explicit plugin route. Synthetic Steam installs; no loader or game runs.

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use marduk_platform::DEPLOYMENT_MARKER;
use marduk_workspace::{Envelope, Workspace};
use serde_json::{Value, json};
use support::{err, expect_code, expect_ok, ok, read, send};
use zip_fixture::{ClassicZip, Record};

type Title = (&'static str, u32, &'static str);

const ROR2: Title = ("riskofrain2", 632360, "Risk of Rain 2.exe");
const LETHAL: Title = ("Lethal_Company", 1966720, "Lethal Company.exe");
const PEAK: Title = ("peak", 3527290, "PEAK.exe");
const DUNGEON: Title = ("dungeonsiege1", 39190, "DungeonSiege.exe");

const EXE_BYTES: &[u8] = b"MZ fixture";
const PLUGIN: &str = "plugins/Fixture/Example.DLL";
const ROUTED: &str = "BepInEx/plugins/Fixture/Example.DLL";
const COMPANION: &str = "plugins/Fixture/config/keep.txt";
const ROUTED_COMPANION: &str = "BepInEx/plugins/Fixture/config/keep.txt";
const README: &str = "README.md";
const PLUGIN_BYTES: &[u8] = b"plugin\n";
const COMPANION_BYTES: &[u8] = b"companion\n";
const README_BYTES: &[u8] = b"readme\n";
const FAMILY: &str = "family_layout";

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

fn pack() -> Vec<u8> {
    zip(&[
        (PLUGIN, PLUGIN_BYTES),
        (COMPANION, COMPANION_BYTES),
        (README, README_BYTES),
    ])
}

fn entries(path: &Path) -> Vec<OsString> {
    let mut names: Vec<_> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

struct Fixture {
    workspace: Workspace,
    temp: tempfile::TempDir,
    app: PathBuf,
    root: PathBuf,
    setup: Value,
}

impl Fixture {
    fn new((key, steam, exe): Title) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let root = client.join("steamapps/common").join(key);
        put(&root.join(exe), EXE_BYTES);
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
        assert_eq!(candidate.game_key, key);
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        assert_eq!(
            setup["availability"]["import"]["available"], true,
            "{key}: native stage needs qualified temp storage (TMPDIR=/dev/shm on Linux; NTFS on Windows): {}",
            setup["availability"]["import"]
        );
        assert!(setup["profile"]["id"].is_string(), "{setup}");
        assert!(setup["profile"]["revision"].is_string(), "{setup}");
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

    fn archive(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let archive = self.temp.path().join(name);
        put(&archive, bytes);
        archive
    }

    fn preview(&mut self, archive: &Path, profile: &Value, name: &str) -> Envelope<Value> {
        send(
            &mut self.workspace,
            "import_preview",
            json!({
                "archive": archive, "profileId": profile["id"], "at": profile["revision"],
                "target": { "kind": "append", "name": name },
            }),
        )
    }

    fn apply(&mut self, prepared: &Value) -> Value {
        ok(
            &mut self.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        )
    }

    fn payload(&self, member: &Value) -> PathBuf {
        self.app
            .join("mods")
            .join(member["modId"].as_str().unwrap())
    }

    fn assert_pristine_game(&self, exe: &str) {
        assert_eq!(entries(&self.root), [OsString::from(exe)]);
        assert_eq!(read(&self.root.join(exe)), EXE_BYTES);
        assert!(!self.root.join(DEPLOYMENT_MARKER).exists());
    }
}

fn prepared_layout(prepared: &Value) -> (String, Vec<String>) {
    assert!(prepared["id"].is_string(), "{prepared}");
    let mut files: Vec<_> = prepared["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            assert_eq!(file["role"], "data", "{file}");
            file["path"].as_str().unwrap().to_owned()
        })
        .collect();
    files.sort();
    (prepared["mapping"].as_str().unwrap().to_owned(), files)
}

fn layout(label: &str, files: &[&str]) -> (String, Vec<String>) {
    let mut paths: Vec<_> = files.iter().map(|path| (*path).to_owned()).collect();
    paths.sort();
    (label.to_owned(), paths)
}

fn assert_pack_payload(payload: &Path, plugin: &str, companion: &str) {
    assert_eq!(read(&payload.join(plugin)), PLUGIN_BYTES);
    assert_eq!(read(&payload.join(companion)), COMPANION_BYTES);
    assert_eq!(read(&payload.join(README)), README_BYTES);
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn declared_plugin_route_changes_targets_and_preserves_bytes() {
    let shared = tempfile::tempdir().unwrap();
    let archive = shared.path().join("plugin.zip");
    put(&archive, &pack());

    for title in [ROR2, LETHAL] {
        let mut fixture = Fixture::new(title);
        let before = fixture.setup["profile"].clone();
        assert_eq!(before["members"], json!([]));
        let prepared = expect_ok(fixture.preview(&archive, &before, "Plugin"));
        assert_eq!(prepared["profileId"], before["id"]);
        assert_eq!(prepared["expectedRevision"], before["revision"]);
        assert_eq!(fixture.profile(), before);
        assert_eq!(
            prepared_layout(&prepared),
            layout(FAMILY, &[ROUTED, ROUTED_COMPANION, README]),
            "{}",
            title.0
        );
        let applied = fixture.apply(&prepared);
        assert_eq!(applied["members"].as_array().unwrap().len(), 1);
        assert_pack_payload(
            &fixture.payload(&applied["members"][0]),
            ROUTED,
            ROUTED_COMPANION,
        );
        fixture.assert_pristine_game(title.2);
    }

    for title in [PEAK, DUNGEON] {
        let mut fixture = Fixture::new(title);
        let before = fixture.setup["profile"].clone();
        let prepared = expect_ok(fixture.preview(&archive, &before, "Control"));
        assert_eq!(
            prepared_layout(&prepared),
            layout("none", &[PLUGIN, COMPANION, README]),
            "{}",
            title.0
        );
        assert_eq!(fixture.profile(), before);
        ok(
            &mut fixture.workspace,
            "import_discard",
            json!({ "importId": prepared["id"] }),
        );
        fixture.assert_pristine_game(title.2);
    }
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn plugin_route_does_not_reinterpret_other_packages() {
    let mut fixture = Fixture::new(ROR2);
    let before = fixture.setup["profile"].clone();

    for (index, (files, label, targets)) in [
        (
            &[
                ("BepInEx/core/BepInEx.dll", b"core\n".as_slice()),
                ("BepInEx/plugins/Fixture.dll", b"plugin\n".as_slice()),
            ][..],
            "none",
            &["BepInEx/core/BepInEx.dll", "BepInEx/plugins/Fixture.dll"][..],
        ),
        (
            &[("BepInExPack/plugins/Fixture.dll", b"wrapped\n".as_slice())][..],
            "none",
            &["BepInExPack/plugins/Fixture.dll"][..],
        ),
        (
            &[("Fixture.dll", b"bare\n".as_slice())][..],
            "none",
            &["Fixture.dll"][..],
        ),
        (
            &[
                ("winhttp.dll", b"bootstrap\n".as_slice()),
                (PLUGIN, PLUGIN_BYTES),
            ][..],
            "none",
            &["winhttp.dll", PLUGIN][..],
        ),
        (
            &[
                ("config/fixture.cfg", b"config\n".as_slice()),
                (PLUGIN, PLUGIN_BYTES),
            ][..],
            "none",
            &["config/fixture.cfg", PLUGIN][..],
        ),
        (
            &[("Data/plugins/Fixture.dll", b"data\n".as_slice())][..],
            "data",
            &["plugins/Fixture.dll"][..],
        ),
        (
            &[("Download/plugins/Fixture.dll", b"nested\n".as_slice())][..],
            "none",
            &["Download/plugins/Fixture.dll"][..],
        ),
        (
            &[(PLUGIN, PLUGIN_BYTES), ("notes.txt", b"notes\n".as_slice())][..],
            "none",
            &[PLUGIN, "notes.txt"][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let archive = fixture.archive(&format!("decoy-{index}.zip"), &zip(files));
        let prepared = expect_ok(fixture.preview(&archive, &before, &format!("Decoy {index}")));
        assert_eq!(
            prepared_layout(&prepared),
            layout(label, targets),
            "{index}: {files:?}"
        );
        assert_eq!(fixture.profile(), before, "{index}");
        ok(
            &mut fixture.workspace,
            "import_discard",
            json!({ "importId": prepared["id"] }),
        );
        fixture.assert_pristine_game(ROR2.2);
    }

    let fomod = fixture.archive(
        "fomod.zip",
        &zip(&[
            (PLUGIN, PLUGIN_BYTES),
            ("fomod/ModuleConfig.xml", b"<config/>"),
        ]),
    );
    let bain = fixture.archive(
        "bain.zip",
        &zip(&[
            ("00 Base/textures/base.dds", b"base\n"),
            ("01 Optional/textures/bonus.dds", b"bonus\n"),
        ]),
    );
    let mixed = fixture.archive(
        "mixed.zip",
        &zip(&[
            ("Data/plugins/Fixture.dll", b"data\n"),
            (PLUGIN, PLUGIN_BYTES),
        ]),
    );
    for (archive, code) in [
        (fomod, "UnsupportedInstaller"),
        (bain, "UnsupportedInstaller"),
        (mixed, "InvalidPath"),
    ] {
        let result = fixture.preview(&archive, &before, "Refused");
        expect_code(&support::expect_error(result), code);
        assert_eq!(fixture.profile(), before);
        fixture.assert_pristine_game(ROR2.2);
    }
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn mapped_plugin_claims_refuse_before_publication() {
    let mut fixture = Fixture::new(ROR2);
    let mut generic = Fixture::new(PEAK);
    let generic_profile = generic.setup["profile"].clone();
    let seed = fixture.archive("seed.zip", &zip(&[("keep.txt", b"already published\n")]));
    let initial = fixture.setup["profile"].clone();
    let seed = expect_ok(fixture.preview(&seed, &initial, "Existing member"));
    let before = fixture.apply(&seed);
    let payload = fixture.payload(&before["members"][0]);
    let mods = fixture.app.join("mods");
    let published = entries(&mods);

    let claims = [
        "BepInEx/plugins/Fixture/EXAMPLE.dll",
        "BepInEx/plugins/Fixture/EXAMPLE.dll/note.txt",
        "BepInEx/plugins/fixture/Other.dll",
        "bepinex/plugins/Fixture/Other.dll",
        "BepInEx/plugins/Fixture",
    ];
    let mut refusals = Vec::new();
    for (index, path) in claims.into_iter().enumerate() {
        let archive = fixture.archive(
            &format!("collision-{index}.zip"),
            &zip(&[(PLUGIN, PLUGIN_BYTES), (path, b"existing claim\n")]),
        );
        let control = expect_ok(generic.preview(&archive, &generic_profile, "Generic control"));
        assert_eq!(
            prepared_layout(&control),
            layout("none", &[PLUGIN, path]),
            "{path}"
        );
        ok(
            &mut generic.workspace,
            "import_discard",
            json!({ "importId": control["id"] }),
        );

        let result = fixture.preview(&archive, &before, "Collision");
        assert_eq!(fixture.profile(), before, "{path}");
        assert_eq!(entries(&mods), published, "{path}");
        assert_eq!(entries(&payload), [OsString::from("keep.txt")], "{path}");
        assert_eq!(read(&payload.join("keep.txt")), b"already published\n");
        fixture.assert_pristine_game(ROR2.2);
        let outcome = match result {
            Envelope::Error { error } => json!(error.code),
            Envelope::Ok { result } => {
                let (mapping, files) = prepared_layout(&result);
                json!({ "Prepared": { "mapping": mapping, "files": files } })
            }
        };
        refusals.push((path, outcome));
    }
    assert_eq!(refusals, claims.map(|path| (path, json!("InvalidPath"))));

    let valid = fixture.archive("valid.zip", &pack());
    let prepared = expect_ok(fixture.preview(&valid, &before, "Valid plugin"));
    assert_eq!(
        prepared_layout(&prepared),
        layout(FAMILY, &[ROUTED, ROUTED_COMPANION, README])
    );
    let applied = fixture.apply(&prepared);
    assert_eq!(applied["members"].as_array().unwrap().len(), 2);
    assert_eq!(applied["members"][0], before["members"][0]);
    assert_pack_payload(
        &fixture.payload(&applied["members"][1]),
        ROUTED,
        ROUTED_COMPANION,
    );
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn routed_plugin_reinstall_keeps_exact_source_binding() {
    let mut fixture = Fixture::new(ROR2);
    let archive = fixture.temp.path().join("plugin.zip");
    let source = pack();
    put(&archive, &source);
    let initial = fixture.setup["profile"].clone();
    let first = expect_ok(fixture.preview(&archive, &initial, "Plugin"));
    let imported = fixture.apply(&first);
    let member_id = &imported["members"][0]["id"];

    let sibling = fixture.archive("sibling.zip", &zip(&[("sibling.txt", b"sibling\n")]));
    let sibling = expect_ok(fixture.preview(&sibling, &imported, "Sibling"));
    fixture.apply(&sibling);
    let profile = &initial["id"];
    let view = ok(
        &mut fixture.workspace,
        "profile_view",
        json!({ "profileId": profile }),
    );
    ok(
        &mut fixture.workspace,
        "edit_modlist",
        json!({
            "profileId": profile, "at": view["modlistAt"],
            "edit": { "kind": "set_enabled", "memberIds": [member_id], "enabled": false },
        }),
    );
    let before = fixture.profile();
    assert_eq!(before["members"].as_array().unwrap().len(), 2);
    assert_eq!(before["members"][0]["id"], *member_id);
    assert_eq!(before["members"][0]["enabled"], false);

    let reinstall = |archive: &Path, at: &Value| json!({ "archive": archive, "profileId": profile, "at": at, "memberId": member_id });
    let again = ok(
        &mut fixture.workspace,
        "reinstall_preview",
        reinstall(&archive, &before["revision"]),
    );
    assert_eq!(again["archiveSha256"], first["archiveSha256"]);
    assert_eq!(fixture.profile(), before);
    let applied = fixture.apply(&again);
    let current = &applied["members"][0];
    assert_ne!(applied["revision"], before["revision"]);
    assert_ne!(current["modId"], before["members"][0]["modId"]);
    let mut expected_members = before["members"].clone();
    expected_members[0]["modId"] = current["modId"].clone();
    assert_eq!(applied["members"], expected_members);

    let mods = fixture.app.join("mods");
    let published = entries(&mods);
    let altered = fixture.temp.path().join("changed").join("plugin.zip");
    let changed = zip(&[
        (PLUGIN, b"plugiX\n"),
        (COMPANION, COMPANION_BYTES),
        (README, README_BYTES),
    ]);
    assert_eq!(changed.len(), source.len());
    put(&altered, &changed);
    expect_code(
        &err(
            &mut fixture.workspace,
            "reinstall_preview",
            reinstall(&altered, &applied["revision"]),
        ),
        "StageChanged",
    );
    assert_eq!(fixture.profile(), applied);
    assert_eq!(entries(&mods), published);
    assert_eq!(read(&archive), source);
    assert_eq!(read(&altered), changed);

    assert_eq!(prepared_layout(&first), prepared_layout(&again));
    assert_eq!(
        prepared_layout(&again),
        layout(FAMILY, &[ROUTED, ROUTED_COMPANION, README])
    );
    assert_pack_payload(
        &fixture.payload(&before["members"][0]),
        ROUTED,
        ROUTED_COMPANION,
    );
    assert_pack_payload(&fixture.payload(current), ROUTED, ROUTED_COMPANION);
    fixture.assert_pristine_game(ROR2.2);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires TMPDIR=/dev/shm for the Linux tmpfs physical deployment fixture"]
fn routed_plugin_deploys_and_restores() {
    const EXTRA: &str = "BepInEx/plugins/Fixture/Extra.dll";
    const CORE: &str = "BepInEx/core/BepInEx.dll";
    const CORE_BYTES: &[u8] = b"core\n";
    const VANILLA: &[u8] = b"stock\n";

    let mut fixture = Fixture::new(ROR2);
    put(&fixture.root.join(ROUTED), VANILLA);
    put(&fixture.root.join(CORE), CORE_BYTES);
    let low = fixture.archive("low.zip", &zip(&[(ROUTED, b"low\n")]));
    let high = fixture.archive(
        "high.zip",
        &zip(&[
            (PLUGIN, b"winner\n"),
            ("plugins/Fixture/Extra.dll", b"extra\n"),
        ]),
    );
    let initial = fixture.setup["profile"].clone();
    let low = expect_ok(fixture.preview(&low, &initial, "Low priority"));
    let low_imported = fixture.apply(&low);
    let high = expect_ok(fixture.preview(&high, &low_imported, "High priority"));
    let imported = fixture.apply(&high);
    let low_member = &imported["members"][0];
    let high_member = &imported["members"][1];
    let ordered = ok(
        &mut fixture.workspace,
        "order",
        json!({
            "atRevision": imported["revision"],
            "memberIds": [low_member["id"], high_member["id"]],
        }),
    );
    let preview = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": ordered["revision"], "mode": "linux_hardlink", "settings": "assets_only",
        }),
    );
    assert_eq!(preview["blockers"], json!([]));
    assert!(preview["plugins"].is_null(), "{preview}");
    assert!(preview["ini"].is_null(), "{preview}");
    let mut files = preview["files"].as_array().unwrap().clone();
    files.sort_by_key(|file| file["target"]["path"].as_str().unwrap().to_owned());
    assert_eq!(prepared_layout(&low), layout("none", &[ROUTED]));
    let expected_files = vec![
        json!({
            "target": { "role": "data", "path": ROUTED }, "winner": high_member["id"],
            "candidates": [low_member["id"], high_member["id"]], "needsBackup": true,
        }),
        json!({
            "target": { "role": "data", "path": EXTRA }, "winner": high_member["id"],
            "candidates": [high_member["id"]], "needsBackup": false,
        }),
    ];
    assert_eq!(
        (prepared_layout(&high), files),
        (layout(FAMILY, &[ROUTED, EXTRA]), expected_files)
    );
    assert_eq!(read(&fixture.payload(low_member).join(ROUTED)), b"low\n");
    assert_eq!(
        read(&fixture.payload(high_member).join(ROUTED)),
        b"winner\n"
    );
    assert_eq!(read(&fixture.payload(high_member).join(EXTRA)), b"extra\n");
    assert_eq!(read(&fixture.root.join(ROUTED)), VANILLA);
    assert!(!fixture.root.join(EXTRA).exists());

    let applied = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["kind"], "deploy");
    assert_eq!(applied["phase"], "completed");
    assert!(applied["generationId"].is_string());
    assert!(fixture.root.join(DEPLOYMENT_MARKER).is_file());
    assert_eq!(read(&fixture.root.join(ROUTED)), b"winner\n");
    assert_eq!(read(&fixture.root.join(EXTRA)), b"extra\n");
    assert!(!fixture.root.join(PLUGIN).exists());
    assert_eq!(read(&fixture.root.join(CORE)), CORE_BYTES);
    assert_eq!(read(&fixture.root.join(ROR2.2)), EXE_BYTES);

    let installation_id = &fixture.setup["installation"]["id"];
    let root = fixture.root;
    drop(fixture.workspace);
    let mut workspace = Workspace::open(&fixture.app).unwrap();
    let reopened = ok(&mut workspace, "status", json!({}));
    assert_eq!(reopened["activeGenerationId"], applied["generationId"]);
    let restored = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": installation_id }),
    );
    assert_eq!(restored["operation"]["kind"], "restore");
    assert_eq!(restored["operation"]["phase"], "completed");
    assert!(ok(&mut workspace, "status", json!({}))["activeGenerationId"].is_null());
    assert!(!root.join(DEPLOYMENT_MARKER).exists());
    assert_eq!(read(&root.join(ROUTED)), VANILLA);
    assert!(!root.join(EXTRA).exists());
    assert!(!root.join(PLUGIN).exists());
    assert_eq!(read(&root.join(CORE)), CORE_BYTES);
    assert_eq!(read(&root.join(ROR2.2)), EXE_BYTES);
}
