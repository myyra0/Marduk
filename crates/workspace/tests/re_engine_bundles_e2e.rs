mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use marduk_games::{ToolKind, titles::title};
use marduk_workspace::Workspace;
use serde_json::{Value, json};
use support::{err, expect_code, ok};
use zip_fixture::{ClassicZip, Record};

struct TitleCase {
    key: &'static str,
    steam: u32,
    exe: &'static str,
    behaviour: &'static str,
    tools: &'static [ToolKind],
}

const RE_TITLES: &[TitleCase] = &[
    TitleCase {
        key: "devil_may_cry_5",
        steam: 601150,
        exe: "DevilMayCry5.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "dragons_dogma_2",
        steam: 2054970,
        exe: "DD2.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "resident_evil_2",
        steam: 883710,
        exe: "re2.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "resident_evil_3",
        steam: 952060,
        exe: "re3.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "resident_evil_4",
        steam: 2050650,
        exe: "re4.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "resident_evil_7",
        steam: 418370,
        exe: "re7.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "resident_evil_village",
        steam: 1196590,
        exe: "re8.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "street_fighter_6",
        steam: 1364780,
        exe: "StreetFighter6.exe",
        behaviour: "re_engine_invalidation",
        tools: &[ToolKind::RePakRestore],
    },
    TitleCase {
        key: "monster_hunter_rise",
        steam: 1446780,
        exe: "MonsterHunterRise.exe",
        behaviour: "re_engine_loose",
        tools: &[],
    },
    TitleCase {
        key: "monster_hunter_wilds",
        steam: 2246340,
        exe: "MonsterHunterWilds.exe",
        behaviour: "re_engine_loose",
        tools: &[],
    },
    TitleCase {
        key: "pragmata",
        steam: 3357650,
        exe: "PRAGMATA.exe",
        behaviour: "re_engine_loose",
        tools: &[],
    },
    TitleCase {
        key: "resident_evil_requiem",
        steam: 3764200,
        exe: "re9.exe",
        behaviour: "re_engine_loose",
        tools: &[],
    },
];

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

struct Fixture {
    workspace: Workspace,
    temp: tempfile::TempDir,
    app: PathBuf,
    setup: Value,
}

impl Fixture {
    fn new(key: &str, steam: u32, exe: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let root = client.join("steamapps/common").join(key);
        put(&root.join(exe), b"MZ fixture");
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
            setup,
        }
    }

    fn archive(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let archive = self.temp.path().join(name);
        put(&archive, &zip(files));
        archive
    }
}

#[test]
fn all_twelve_re_engine_titles_resolve_behaviours_and_bundle_support() {
    let invalidation_count = RE_TITLES
        .iter()
        .filter(|t| t.behaviour == "re_engine_invalidation")
        .count();
    let loose_count = RE_TITLES
        .iter()
        .filter(|t| t.behaviour == "re_engine_loose")
        .count();
    assert_eq!(invalidation_count, 8);
    assert_eq!(loose_count, 4);

    let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;
    for case in RE_TITLES {
        let game = title(case.key).unwrap_or_else(|e| panic!("missing {}: {e:?}", case.key));
        assert_eq!(game.steam_app_id(), Some(case.steam), "{}", case.key);
        assert_eq!(game.behaviour().tag(), case.behaviour, "{}", case.key);
        assert_eq!(game.tools(), case.tools, "{}", case.key);

        let caps = game
            .behaviour()
            .capabilities(&game.socket_meta(), &mut intern);
        assert_eq!(
            caps.wine_dll_overrides,
            &[("dinput8", "native,builtin")],
            "{}",
            case.key
        );

        let mut fixture = Fixture::new(case.key, case.steam, case.exe);
        let listed = ok(&mut fixture.workspace, "list_installations", json!({}));
        assert_eq!(listed[0]["gameKey"], case.key);
        assert!(game.behaviour().supports_bundles(), "{}", case.key);
    }
}

#[test]
fn nameasbundle_import_stages_default_option_routes_lua_and_skips_dummy_and_bookkeeping() {
    let mut fixture = Fixture::new("resident_evil_village", 1196590, "re8.exe");
    let before = fixture.setup["profile"].clone();

    let archive = fixture.archive(
        "village-menu-bundle.zip",
        &[
            (
                "Menu_Night/modinfo.ini",
                b"name=Menu Option 2\nnameasbundle=Main Menu\n",
            ),
            ("Menu_Night/natives/stm/menu.tex.34", b"night-tex"),
            (
                "Menu_Day/MODINFO.INI",
                b"name=Menu Option 1\nnameasbundle=Main Menu\n",
            ),
            ("Menu_Day/preview.png", b"png-bytes"),
            ("Menu_Day/natives/stm/menu.tex.34", b"day-tex"),
            ("Menu_Day/helper.LUA", b"day-lua"),
            (
                "Divider/modinfo.ini",
                b"name=---Variants---\nnameasbundle=Main Menu\ndummymod=true\n",
            ),
            ("Divider/natives/stm/dummy.tex.34", b"dummy-tex"),
        ],
    );

    let prepared = ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": archive,
            "profileId": before["id"],
            "at": before["revision"],
            "target": { "kind": "append", "name": "Village Menu Bundle" },
        }),
    );

    let mut preview_paths: Vec<&str> = prepared["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    preview_paths.sort();
    assert_eq!(
        preview_paths,
        vec!["natives/stm/menu.tex.34", "reframework/autorun/helper.lua",]
    );

    let applied = ok(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    );
    let member = &applied["members"][0];
    let mod_root = fixture
        .app
        .join("mods")
        .join(member["modId"].as_str().unwrap());
    assert_eq!(
        tree_snapshot(&mod_root),
        BTreeMap::from([
            (
                PathBuf::from("natives/stm/menu.tex.34"),
                b"day-tex".to_vec()
            ),
            (
                PathBuf::from("reframework/autorun/helper.lua"),
                b"day-lua".to_vec(),
            ),
        ])
    );

    // Reinstall on the same bundle archive exercises reinstall_preview bundle routing too.
    let reinstalled = ok(
        &mut fixture.workspace,
        "reinstall_preview",
        json!({
            "archive": archive,
            "profileId": before["id"],
            "at": applied["revision"],
            "memberId": member["id"],
        }),
    );
    let mut reinstall_paths: Vec<&str> = reinstalled["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    reinstall_paths.sort();
    assert_eq!(reinstall_paths, preview_paths);
}

#[test]
fn addonfor_and_dummymod_bundle_stages_selected_loose_payload_and_overrides_optionals() {
    let mut fixture = Fixture::new("monster_hunter_wilds", 2246340, "MonsterHunterWilds.exe");
    let before = fixture.setup["profile"].clone();

    let archive = fixture.archive(
        "wilds-addonfor-bundle.zip",
        &[
            (
                "Pack/00_Root/modinfo.ini",
                b"name=BundleRoot\nDummymod=True\n",
            ),
            ("Pack/00_Root/natives/stm/ignored_dummy.mesh", b"root-dummy"),
            (
                "Pack/01_Color/modinfo.ini",
                b"name=Color\nDummymod=True\nAddonFor=BundleRoot\n",
            ),
            ("Pack/02_Red/modinfo.ini", b"name=Red\nAddonFor=Color\n"),
            ("Pack/02_Red/screenshot.PNG", b"red-preview"),
            ("Pack/02_Red/natives/stm/body.mesh", b"red-body"),
            ("Pack/02_Red/pak_mods/red.pak", b"red-pak"),
            ("Pack/02_Red/nested/script.LUA", b"red-lua"),
            ("Pack/03_Blue/modinfo.ini", b"name=Blue\nAddonFor=Color\n"),
            ("Pack/03_Blue/natives/stm/blue_only.mesh", b"blue-only"),
            (
                "Pack/04_Optional/modinfo.ini",
                b"name=Optional Decal\nAddonFor=BundleRoot\n",
            ),
            ("Pack/04_Optional/natives/stm/BODY.MESH", b"optional-body"),
            ("Pack/04_Optional/extra.pak", b"extra-pak"),
            ("Pack/04_Optional/nested/dinput8.dll", b"proxy-dll"),
        ],
    );

    let prepared = ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": archive,
            "profileId": before["id"],
            "at": before["revision"],
            "target": { "kind": "append", "name": "Wilds AddonFor Bundle" },
        }),
    );

    let mut preview_paths: Vec<&str> = prepared["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    preview_paths.sort();
    assert_eq!(
        preview_paths,
        vec![
            "dinput8.dll",
            "natives/stm/BODY.MESH",
            "pak_mods/extra.pak",
            "pak_mods/red.pak",
            "reframework/autorun/script.lua",
        ]
    );

    let applied = ok(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    );
    let mod_root = fixture
        .app
        .join("mods")
        .join(applied["members"][0]["modId"].as_str().unwrap());
    assert_eq!(
        tree_snapshot(&mod_root),
        BTreeMap::from([
            (PathBuf::from("dinput8.dll"), b"proxy-dll".to_vec()),
            (
                PathBuf::from("natives/stm/BODY.MESH"),
                b"optional-body".to_vec(),
            ),
            (PathBuf::from("pak_mods/extra.pak"), b"extra-pak".to_vec()),
            (PathBuf::from("pak_mods/red.pak"), b"red-pak".to_vec()),
            (
                PathBuf::from("reframework/autorun/script.lua"),
                b"red-lua".to_vec(),
            ),
        ])
    );

    // Post-strip FOMOD inside a selected bundle option must still be refused.
    let fomod_bundle = fixture.archive(
        "bundle-with-fomod.zip",
        &[
            ("OptA/modinfo.ini", b"name=OptA\nnameasbundle=FomodCheck\n"),
            ("OptA/fomod/ModuleConfig.xml", b"<config/>"),
            ("OptB/modinfo.ini", b"name=OptB\nnameasbundle=FomodCheck\n"),
            ("OptB/natives/stm/b.mesh", b"b"),
        ],
    );
    let err_fomod = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": fomod_bundle,
            "profileId": before["id"],
            "at": applied["revision"],
            "target": { "kind": "append", "name": "Bundle FOMOD" },
        }),
    );
    expect_code(&err_fomod, "UnsupportedInstaller");

    // Post-route collision inside a bundle (two files routing to pak_mods/dup.pak) must be refused.
    let collision_bundle = fixture.archive(
        "bundle-route-collision.zip",
        &[
            ("OptA/modinfo.ini", b"name=OptA\nnameasbundle=DupCheck\n"),
            ("OptA/one/dup.pak", b"one"),
            ("OptA/two/dup.pak", b"two"),
            ("OptB/modinfo.ini", b"name=OptB\nnameasbundle=DupCheck\n"),
            ("OptB/other.pak", b"other"),
        ],
    );
    let err_collision = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": collision_bundle,
            "profileId": before["id"],
            "at": applied["revision"],
            "target": { "kind": "append", "name": "Bundle Collision" },
        }),
    );
    expect_code(&err_collision, "InvalidPath");

    // Two plain modinfo.ini folders without nameasbundle or AddonFor must not trigger bundle selection.
    let non_bundle = fixture.archive(
        "non-bundle.zip",
        &[
            ("FolderA/modinfo.ini", b"name=Folder A\n"),
            ("FolderA/natives/stm/a.mesh", b"a"),
            ("FolderB/modinfo.ini", b"name=Folder B\n"),
            ("FolderB/natives/stm/b.mesh", b"b"),
        ],
    );
    let fallback = ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": non_bundle,
            "profileId": before["id"],
            "at": applied["revision"],
            "target": { "kind": "append", "name": "Non-Bundle Plain" },
        }),
    );
    let mut fallback_paths: Vec<&str> = fallback["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    fallback_paths.sort();
    assert_eq!(
        fallback_paths,
        vec!["natives/stm/a.mesh", "natives/stm/b.mesh"]
    );

    // An archive with two small bundle modinfo.ini files plus one oversized modinfo.ini
    // (> 64 KiB) must bail out of bundle detection rather than omitting the oversized one.
    let oversized_ini = vec![b'x'; 65 * 1024];
    let oversized_bundle = fixture.archive(
        "oversized-modinfo-bundle.zip",
        &[
            ("Opt1/modinfo.ini", b"name=Opt 1\nnameasbundle=BigBundle\n"),
            ("Opt1/natives/stm/opt1.tex.34", b"opt1"),
            ("Opt2/modinfo.ini", b"name=Opt 2\nnameasbundle=BigBundle\n"),
            ("Opt2/natives/stm/opt2.tex.34", b"opt2"),
            ("Opt3/modinfo.ini", &oversized_ini),
            ("Opt3/natives/stm/opt3.tex.34", b"opt3"),
        ],
    );
    let bailed = ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": oversized_bundle,
            "profileId": before["id"],
            "at": applied["revision"],
            "target": { "kind": "append", "name": "Oversized Modinfo" },
        }),
    );
    let mut bailed_paths: Vec<&str> = bailed["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    bailed_paths.sort();
    assert_eq!(
        bailed_paths,
        vec![
            "natives/stm/opt1.tex.34",
            "natives/stm/opt2.tex.34",
            "natives/stm/opt3.tex.34",
        ]
    );
}
