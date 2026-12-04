//! The reviewed Steam/Proton route survives the durable launch record.
//!
//! A native Linux launch leaves `steam_route` NULL; a Windows target records
//! the exact tool and runtime roots so Apply can re-verify that record rather
//! than re-read a changed Steam mapping.

use std::path::PathBuf;

use marduk_core::ids::ProfileRevision;
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_platform::steam::ProtonRoute;
use marduk_storage::Catalog;
use marduk_storage::private_views::{NewPrivateView, PrivateViewStore};

fn root(id: u8) -> RootIdentity {
    RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
        fs_magic: 0x9123_683e,
        fs_id: [id; 16],
        tree_id: Some(u64::from(id)),
        ino: u64::from(id) + 10,
        birth: (100, 0),
    })
}

fn record(steam_route: Option<ProtonRoute>) -> NewPrivateView {
    NewPrivateView {
        installation_id: 1,
        locator: PathBuf::from("/game"),
        installation: root(1),
        data: root(2),
        game_key: "skyrim_se".to_owned(),
        profile_id: 1,
        revision: *ProfileRevision::from_u64(3).as_bytes(),
        mode: "linux_private_view".to_owned(),
        executable_kind: "game".to_owned(),
        executable: PathBuf::from("/game/SkyrimSE.exe"),
        working_directory: PathBuf::from("/game"),
        game_root: PathBuf::from("/game"),
        data_root: PathBuf::from("/game/Data"),
        output_directory: PathBuf::from("/app/profiles/1/output"),
        runtime: None,
        runtime_hash: None,
        steam_route,
        binding: Vec::new(),
        archive_seal: None,
    }
}

fn route() -> ProtonRoute {
    ProtonRoute {
        app_id: 489830,
        tool_name: "proton-custom".to_owned(),
        tool_source: marduk_platform::steam::ProtonToolSource::Custom,
        client_root: PathBuf::from("/steam"),
        steamapps: PathBuf::from("/library/steamapps"),
        compatdata: PathBuf::from("/library/steamapps/compatdata/489830"),
        game_root: PathBuf::from("/game"),
        tool_dir: PathBuf::from("/steam/compatibilitytools.d/proton-custom"),
        runtime_dir: PathBuf::from("/library/steamapps/common/SteamLinuxRuntime_4"),
        library_paths: vec![PathBuf::from("/steam"), PathBuf::from("/library")],
        tool_paths: vec![PathBuf::from("/steam/compatibilitytools.d")],
    }
}

#[test]
fn completed_cleanup_settles_a_recorded_launch() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut catalog = Catalog::open(dir.path()).unwrap();
        catalog.proof_seed_installation();
        catalog.create_profile(1, "Default", &[]).unwrap();
    }
    let mut store = PrivateViewStore::open(dir.path()).unwrap();
    let (id, _, _) = store.create(&record(None), &[]).unwrap();

    let listed = store.unresolved_launches(1).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);
    assert_eq!(
        (listed[0].launch.as_str(), listed[0].cleanup.as_str()),
        ("prepared", "pending")
    );
    assert!(store.unresolved_for_installation(1).unwrap());

    store.mark_complete(id).unwrap();
    assert!(
        store.unresolved_launches(1).unwrap().is_empty(),
        "a finished cleanup is settled whatever its earlier launch state"
    );
    assert!(!store.unresolved_for_installation(1).unwrap());
}

#[test]
fn steam_route_round_trips_through_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut catalog = Catalog::open(dir.path()).unwrap();
        catalog.proof_seed_installation();
        catalog.create_profile(1, "Default", &[]).unwrap();
    }
    let mut store = PrivateViewStore::open(dir.path()).unwrap();
    let route = route();
    let (id, _, _) = store.create(&record(Some(route.clone())), &[]).unwrap();
    let stored = store.get(id).unwrap().unwrap();
    assert_eq!(stored.steam_route, Some(route.clone()));
    assert_eq!(
        ProtonRoute::decode(&route.encode()),
        Some(route),
        "the encoded record is the same route"
    );

    let (native, _, _) = store.create(&record(None), &[]).unwrap();
    assert_eq!(
        store.get(native).unwrap().unwrap().steam_route,
        None,
        "a native launch stays NULL, not a synthetic route"
    );
}
