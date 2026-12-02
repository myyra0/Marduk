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

const RISE: Title = ("monster_hunter_rise", 1446780, "MonsterHunterRise.exe");
const WILDS: Title = ("monster_hunter_wilds", 2246340, "MonsterHunterWilds.exe");
const PRAGMATA: Title = ("pragmata", 3357650, "PRAGMATA.exe");
const REQUIEM: Title = ("resident_evil_requiem", 3764200, "re9.exe");
const DUNGEON_SIEGE: Title = ("dungeonsiege1", 39190, "DungeonSiege.exe");

const EXE_BYTES: &[u8] = b"MZ fixture";
const START: &str = "start.LUA";
const AUTORUN: &str = "reframework/autorun/start.lua";
const README: &str = "README.txt";
const SCRIPT_BYTES: &[u8] = b"script\n";
const README_BYTES: &[u8] = b"readme\n";
const LUA_MAPPING: &str = "reframework_lua";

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

fn script_zip(script: &[u8]) -> Vec<u8> {
    zip(&[(START, script), (README, README_BYTES)])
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

    fn archive(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let archive = self.temp.path().join(name);
        put(&archive, &zip(files));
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

fn assert_script_payload(payload: &Path, target: &str, expect_readme: bool) {
    assert_eq!(read(&payload.join(target)), SCRIPT_BYTES);
    if expect_readme {
        assert_eq!(read(&payload.join(README)), README_BYTES);
    } else {
        assert!(!payload.join(README).exists(), "unexpected {README}");
    }
    let other = if target == START { AUTORUN } else { START };
    assert!(!payload.join(other).exists(), "unexpected {other}");
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn declared_lua_policy_changes_prepared_targets() {
    let shared = tempfile::tempdir().unwrap();
    let archive = shared.path().join("script.zip");
    put(&archive, &script_zip(SCRIPT_BYTES));

    let mut actual_layouts = Vec::new();
    let mut expected_layouts = Vec::new();
    for (title, mapping, target, expect_readme) in [
        (DUNGEON_SIEGE, "none", START, true),
        (RISE, LUA_MAPPING, AUTORUN, false),
        (WILDS, LUA_MAPPING, AUTORUN, false),
        (PRAGMATA, LUA_MAPPING, AUTORUN, false),
        (REQUIEM, LUA_MAPPING, AUTORUN, false),
        (
            ("devil_may_cry_5", 601150, "DevilMayCry5.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("dragons_dogma_2", 2054970, "DD2.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("resident_evil_2", 883710, "re2.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("resident_evil_3", 952060, "re3.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("resident_evil_4", 2050650, "re4.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("resident_evil_7", 418370, "re7.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("resident_evil_village", 1196590, "re8.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
        (
            ("street_fighter_6", 1364780, "StreetFighter6.exe"),
            LUA_MAPPING,
            AUTORUN,
            false,
        ),
    ] {
        let mut fixture = Fixture::new(title);
        let before = fixture.setup["profile"].clone();
        assert_eq!(before["members"], json!([]));
        let prepared = expect_ok(fixture.preview(&archive, &before, "Script"));
        assert_eq!(prepared["profileId"], before["id"]);
        assert_eq!(prepared["expectedRevision"], before["revision"]);
        assert_eq!(fixture.profile(), before);
        fixture.assert_pristine_game(title.2);

        let actual = prepared_layout(&prepared);
        let expected = if expect_readme {
            layout(mapping, &[target, README])
        } else {
            layout(mapping, &[target])
        };
        // Report all 13 layouts, but publish only a Prepared that matches review.
        if actual == expected {
            let applied = fixture.apply(&prepared);
            assert_eq!(applied["members"].as_array().unwrap().len(), 1);
            assert_script_payload(
                &fixture.payload(&applied["members"][0]),
                target,
                expect_readme,
            );
            fixture.assert_pristine_game(title.2);
        }
        actual_layouts.push((title.0, actual));
        expected_layouts.push((title.0, expected));
    }
    assert_eq!(actual_layouts, expected_layouts);
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn lua_routing_does_not_infer_a_package_root() {
    const DMC5: Title = ("devil_may_cry_5", 601150, "DevilMayCry5.exe");
    let mut inv_fixture = Fixture::new(DMC5);
    for (index, (source, target, bytes)) in [
        (
            "Download/start.lua",
            "Download/start.lua",
            &b"wrapped\n"[..],
        ),
        ("Data/start.lua", "Data/start.lua", &b"data\n"[..]),
        (
            "reframework/autorun/start.lua",
            "reframework/autorun/start.lua",
            &b"explicit\n"[..],
        ),
        (
            "Download/Start.LUA",
            "Download/Start.LUA",
            &b"wrapped mixed case\n"[..],
        ),
        (
            "Data/Start.LUA",
            "Data/Start.LUA",
            &b"data mixed case\n"[..],
        ),
        (
            "reframework/autorun/Start.LUA",
            "reframework/autorun/Start.LUA",
            &b"explicit mixed case\n"[..],
        ),
        ("natives/foo.dll", "natives/foo.dll", &b"native\n"[..]),
        ("Root.PAK", "Root.PAK", &b"pak\n"[..]),
        ("quest.json", "quest.json", &b"quest\n"[..]),
        ("dinput8.dll", "dinput8.dll", &b"proxy\n"[..]),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("Decoy {index}");
        let archive = inv_fixture.archive(&format!("{index}.zip"), &[(source, bytes)]);
        let before = inv_fixture.profile();
        let prepared = expect_ok(inv_fixture.preview(&archive, &before, &name));
        assert_eq!(
            prepared_layout(&prepared),
            layout("none", &[target]),
            "{source}"
        );
        let applied = inv_fixture.apply(&prepared);
        let payload = inv_fixture.payload(applied["members"].as_array().unwrap().last().unwrap());
        assert_eq!(read(&payload.join(target)), bytes, "{source}");
    }

    let mut loose_fixture = Fixture::new(RISE);
    for (index, (source, label, target, bytes)) in [
        (
            "Download/start.lua",
            "family_layout",
            AUTORUN,
            &b"wrapped\n"[..],
        ),
        ("Data/start.lua", "family_layout", AUTORUN, &b"data\n"[..]),
        (
            "reframework/autorun/start.lua",
            "none",
            "reframework/autorun/start.lua",
            &b"explicit\n"[..],
        ),
        (
            "Root.PAK",
            "family_layout",
            "pak_mods/Root.pak",
            &b"pak\n"[..],
        ),
        (
            "quest.json",
            "family_layout",
            "reframework/quests/quest.json",
            &b"quest\n"[..],
        ),
        (
            "natives/foo.dll",
            "none",
            "natives/foo.dll",
            &b"native\n"[..],
        ),
        ("dinput8.dll", "none", "dinput8.dll", &b"proxy\n"[..]),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("Loose {index}");
        let archive = loose_fixture.archive(&format!("loose-{index}.zip"), &[(source, bytes)]);
        let before = loose_fixture.profile();
        let prepared = expect_ok(loose_fixture.preview(&archive, &before, &name));
        assert_eq!(
            prepared_layout(&prepared),
            layout(label, &[target]),
            "{source}"
        );
    }

    let archive = loose_fixture.archive(
        "fomod.zip",
        &[
            ("start.lua", b"not an ordinary import\n"),
            ("fomod/ModuleConfig.xml", b"<config/>"),
        ],
    );
    let before = loose_fixture.profile();
    let result = loose_fixture.preview(&archive, &before, "Installer");
    expect_code(&support::expect_error(result), "UnsupportedInstaller");
    assert_eq!(loose_fixture.profile(), before);
    loose_fixture.assert_pristine_game(RISE.2);
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn archive_lua_case_aliases_refuse_before_mapping() {
    let shared = tempfile::tempdir().unwrap();
    let archive = shared.path().join("aliases.zip");
    put(
        &archive,
        &zip(&[(START, b"first\n"), ("start.lua", b"second\n")]),
    );

    for title in [RISE, DUNGEON_SIEGE] {
        let mut fixture = Fixture::new(title);
        let initial = fixture.setup["profile"].clone();
        let seed = fixture.archive("seed.zip", &[("seed.bin", b"seed\n")]);
        let prepared = expect_ok(fixture.preview(&seed, &initial, "Existing member"));
        let before = fixture.apply(&prepared);
        let payload = fixture.payload(&before["members"][0]);
        let mods = fixture.app.join("mods");
        let published = entries(&mods);

        let result = fixture.preview(&archive, &before, "Source aliases");
        let error = support::expect_error(result);
        expect_code(&error, "ConflictingNames");
        assert_eq!(error["detail"], json!({ "first": 0, "second": 1 }));
        assert_eq!(fixture.profile(), before);
        assert_eq!(entries(&mods), published);
        assert_eq!(entries(&payload), [OsString::from("seed.bin")]);
        assert_eq!(read(&payload.join("seed.bin")), b"seed\n");
        fixture.assert_pristine_game(title.2);
    }
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn lua_mapping_conflicts_refuse_before_publication() {
    let mut fixture = Fixture::new(RISE);
    let mut generic = Fixture::new(DUNGEON_SIEGE);
    let generic_profile = generic.setup["profile"].clone();
    let seed = fixture.archive("seed.zip", &[("keep.bin", b"already published\n")]);
    let initial = fixture.setup["profile"].clone();
    let seed = expect_ok(fixture.preview(&seed, &initial, "Existing member"));
    let before = fixture.apply(&seed);
    let payload = fixture.payload(&before["members"][0]);
    let mods = fixture.app.join("mods");
    let published = entries(&mods);
    let claims = [
        "reframework/autorun/START.lua",
        "reframework/autorun/START.lua/note",
        "reframework/autorun",
        "reframework",
        "REFramework/plugins/keep.dll",
        "reframework/autorun/start.LUA",
        AUTORUN,
    ];
    let mut refusals = Vec::new();
    for (index, path) in claims.into_iter().enumerate() {
        let archive = fixture.archive(
            &format!("collision-{index}.zip"),
            &[(START, SCRIPT_BYTES), (path, b"existing claim\n")],
        );
        // The same archive must reach native Prepared on a generic title.
        let control = expect_ok(generic.preview(&archive, &generic_profile, "Generic control"));
        assert_eq!(prepared_layout(&control), layout("none", &[START, path]));
        ok(
            &mut generic.workspace,
            "import_discard",
            json!({ "importId": control["id"] }),
        );

        let result = fixture.preview(&archive, &before, "Collision");
        assert_eq!(fixture.profile(), before, "{path}");
        assert_eq!(entries(&mods), published, "{path}");
        assert_eq!(entries(&payload), [OsString::from("keep.bin")], "{path}");
        assert_eq!(read(&payload.join("keep.bin")), b"already published\n");
        fixture.assert_pristine_game(RISE.2);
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

    let valid = fixture.archive(
        "valid.zip",
        &[(START, SCRIPT_BYTES), (README, README_BYTES)],
    );
    let prepared = expect_ok(fixture.preview(&valid, &before, "Valid Lua"));
    assert_eq!(prepared_layout(&prepared), layout(LUA_MAPPING, &[AUTORUN]));
    let applied = fixture.apply(&prepared);
    assert_eq!(applied["members"].as_array().unwrap().len(), 2);
    assert_eq!(applied["members"][0], before["members"][0]);
    assert_script_payload(&fixture.payload(&applied["members"][1]), AUTORUN, false);
}

#[test]
#[ignore = "requires native staging: TMPDIR=/dev/shm on Linux or a qualified NTFS temp volume on Windows"]
fn mapped_lua_reinstall_binds_exact_source() {
    let mut fixture = Fixture::new(RISE);
    let archive = fixture.temp.path().join("script.zip");
    let source = script_zip(SCRIPT_BYTES);
    put(&archive, &source);
    let initial = fixture.setup["profile"].clone();
    let first = expect_ok(fixture.preview(&archive, &initial, "Script"));
    let imported = fixture.apply(&first);
    let member_id = &imported["members"][0]["id"];

    let sibling = fixture.archive("sibling.zip", &[("sibling.bin", b"sibling\n")]);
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
    let altered = fixture.temp.path().join("changed").join("script.zip");
    let changed = script_zip(b"scripX\n");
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
    assert_eq!(prepared_layout(&again), layout(LUA_MAPPING, &[AUTORUN]));
    assert_script_payload(&fixture.payload(&before["members"][0]), AUTORUN, false);
    assert_script_payload(&fixture.payload(current), AUTORUN, false);
    fixture.assert_pristine_game(RISE.2);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires TMPDIR=/dev/shm for the Linux tmpfs physical deployment fixture"]
fn routed_lua_deploys_as_a_profile_winner_and_restores() {
    const EXTRA: &str = "reframework/autorun/extra.lua";
    const OFFICIAL: &str = "re_chunk_000.pak";
    const PAK_BYTES: &[u8] = b"official PAK\n";
    const VANILLA: &[u8] = b"vanilla\n";

    let mut fixture = Fixture::new(WILDS);
    put(&fixture.root.join(AUTORUN), VANILLA);
    put(&fixture.root.join(OFFICIAL), PAK_BYTES);
    let low = fixture.archive("low.zip", &[(AUTORUN, b"low\n")]);
    let high = fixture.archive("high.zip", &[(START, b"high\n"), ("extra.lua", b"added\n")]);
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
    assert_eq!(prepared_layout(&low), layout("none", &[AUTORUN]));
    let expected_files = vec![
        json!({
            "target": { "role": "data", "path": EXTRA }, "winner": high_member["id"],
            "candidates": [high_member["id"]], "needsBackup": false,
        }),
        json!({
            "target": { "role": "data", "path": AUTORUN }, "winner": high_member["id"],
            "candidates": [low_member["id"], high_member["id"]], "needsBackup": true,
        }),
    ];
    assert_eq!(
        (prepared_layout(&high), files),
        (layout(LUA_MAPPING, &[AUTORUN, EXTRA]), expected_files)
    );
    assert_eq!(read(&fixture.payload(low_member).join(AUTORUN)), b"low\n");
    assert_eq!(read(&fixture.payload(high_member).join(AUTORUN)), b"high\n");
    assert_eq!(read(&fixture.payload(high_member).join(EXTRA)), b"added\n");
    assert_eq!(read(&fixture.root.join(AUTORUN)), VANILLA);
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
    assert_eq!(read(&fixture.root.join(AUTORUN)), b"high\n");
    assert_eq!(read(&fixture.root.join(EXTRA)), b"added\n");
    for path in [START, "extra.lua"] {
        assert!(!fixture.root.join(path).exists(), "unexpected root {path}");
    }
    assert_eq!(read(&fixture.root.join(WILDS.2)), EXE_BYTES);
    assert_eq!(read(&fixture.root.join(OFFICIAL)), PAK_BYTES);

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
    assert_eq!(read(&root.join(AUTORUN)), VANILLA);
    for path in [EXTRA, START, "extra.lua"] {
        assert!(!root.join(path).exists(), "{path} survived Restore");
    }
    assert_eq!(read(&root.join(WILDS.2)), EXE_BYTES);
    assert_eq!(read(&root.join(OFFICIAL)), PAK_BYTES);
}
