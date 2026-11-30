//! P25: literal catalogue rows and exact executable admission, not runtime qualification.

use std::{collections::BTreeMap, fs, path::Path};

use marduk_core::root_identity::{DataRoot, MarkerRoot, RootError, UnsupportedReason};
use marduk_games::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec,
    titles::{TitleSource, title},
};
use marduk_platform::bind_installation;
use serde_json::Value;

fn cases() -> BTreeMap<String, Value> {
    let mut cases = BTreeMap::new();
    for entry in
        fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/p25")).unwrap()
    {
        let path = entry.unwrap().path();
        let row: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let id = row["id"].as_str().unwrap().to_owned();
        assert_eq!(path.file_stem().unwrap().to_str(), Some(id.as_str()));
        assert!(cases.insert(id, row).is_none());
    }
    assert_eq!(cases.len(), 37);
    cases
}

#[test]
fn p25_documents_and_descriptors_match_each_frozen_row() {
    let cases = cases();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    let missing: Vec<_> = cases
        .keys()
        .filter(|id| !directory.join(format!("{id}.json")).is_file())
        .collect();
    assert!(
        missing.is_empty(),
        "missing P25 catalogue documents: {missing:?}"
    );

    for (id, row) in &cases {
        let actual: Value =
            serde_json::from_slice(&fs::read(directory.join(format!("{id}.json"))).unwrap())
                .unwrap();
        assert_eq!(&actual, row, "{id}: v2 document");
        assert!(!actual.as_object().unwrap().contains_key("deploy"), "{id}");

        let game = title(id).unwrap_or_else(|_| panic!("{id}: not registered"));
        let steam = row["steam"].as_u64().map(|app| u32::try_from(app).unwrap());
        let store = steam.map_or(StoreSpec::Manual, StoreSpec::Steam);
        let exe = row["exe"].as_str().unwrap();
        let data = row["data"].as_str().unwrap();
        let (deploy, launch) = match row["preset"].as_str().unwrap() {
            "unreal@1" => (
                DeployCapability::Files,
                match row["launch"]["kind"].as_str() {
                    None => Some(exe),
                    Some("none") => None,
                    other => panic!("{id}: unexpected launch {other:?}"),
                },
            ),
            "data-only@1" => (DeployCapability::None, None),
            preset => panic!("{id}: unexpected preset {preset}"),
        };
        assert_eq!(game.source(), TitleSource::Builtin, "{id}: source");
        assert_eq!(
            game.display_name(),
            row["name"].as_str().unwrap(),
            "{id}: name"
        );
        assert_eq!(game.folder(), row["folder"].as_str(), "{id}: folder");
        assert_eq!(game.steam_identity(), steam, "{id}: Steam identity");
        assert_eq!(game.steam_app_id(), steam, "{id}: Steam admission");
        assert_eq!(game.stores(), &[store], "{id}: stores");
        assert_eq!(
            game.installation_target(),
            GameTarget::Windows,
            "{id}: target"
        );
        match game.layout().data {
            DataRoot::Install => assert_eq!(data, "install", "{id}: data root"),
            DataRoot::Child(path) => assert_eq!(path, data, "{id}: data root"),
            other => panic!("{id}: unexpected data root {other:?}"),
        }
        let [marker] = game.layout().markers else {
            panic!("{id}: expected a single executable marker")
        };
        assert_eq!(marker.root, MarkerRoot::Install, "{id}: marker root");
        assert_eq!(marker.any_of, &[exe], "{id}: install-relative executable");
        assert_eq!(game.deploy(), deploy, "{id}: Deploy");
        match game.launch() {
            LaunchCapability::InRoot(program) => assert_eq!(Some(program), launch, "{id}: Play"),
            LaunchCapability::None => assert_eq!(None, launch, "{id}: Play"),
            other => panic!("{id}: unexpected launch {other:?}"),
        }
        assert_eq!(game.plugins(), PluginCapability::None, "{id}: plugins");
        assert_eq!(game.settings(), SettingsCapability::None, "{id}: settings");
        assert_eq!(game.settings_directory(), "", "{id}: settings directory");
        assert_eq!(game.saves(), SaveCapability::None, "{id}: saves");
        assert_eq!(game.archives(), ArchiveCapability::None, "{id}: archives");
        assert!(game.tools().is_empty(), "{id}: tools");
        assert!(game.installers().is_empty(), "{id}: installers");
    }
}

#[test]
fn unreal_layouts_require_the_declared_executable_in_the_outer_install() {
    let cases = cases();
    let missing: Vec<_> = cases.keys().filter(|id| title(id).is_err()).collect();
    assert!(missing.is_empty(), "missing P25 descriptors: {missing:?}");
    let fixture = tempfile::tempdir().unwrap();
    let refusal = Some(RootError::UnsupportedTarget(
        UnsupportedReason::Configuration,
    ));
    for (id, row) in &cases {
        let root = fixture.path().join(id);
        let exe = root.join(row["exe"].as_str().unwrap());
        let data = row["data"].as_str().unwrap();
        if data != "install" {
            fs::create_dir_all(root.join(data)).unwrap();
        }
        fs::create_dir_all(&exe).unwrap();
        fs::write(exe.parent().unwrap().join("UE4SS.dll"), []).unwrap();
        fs::write(root.join("OtherEdition.exe"), []).unwrap();
        if exe.parent().unwrap() != root {
            fs::write(root.join(exe.file_name().unwrap()), []).unwrap();
        }
        let layout = title(id).unwrap().layout();
        assert_eq!(bind_installation(&root, layout).err(), refusal, "{id}");
        fs::remove_dir(&exe).unwrap();
        assert_eq!(bind_installation(&root, layout).err(), refusal, "{id}");
        fs::write(&exe, []).unwrap();
        let binding = bind_installation(&root, layout)
            .unwrap_or_else(|error| panic!("{id}: exact layout refused: {error:?}"));
        let (installation, data_root) = binding.identities();
        assert_eq!(installation == data_root, data == "install", "{id}");
    }
}
