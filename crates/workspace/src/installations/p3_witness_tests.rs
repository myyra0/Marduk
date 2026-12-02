//! Witnesses appended after the frozen `p3_tests` breadth oracle.
//!
//! They cover explicit registration when two declared ids are installed in the
//! same library, and the upgrade of a populated v17 catalog whose Steam rows
//! predate the recorded app id.

use super::*;
use marduk_core::root_identity::{DataRoot, GameLayout, MarkerGroup, MarkerRoot};

const FIRST: u32 = 91;
const SECOND: u32 = 92;
const SKYRIM: u32 = 489_830;
const TITLE: &str = "skyrim_se";
const SETTINGS: &str = "Skyrim Special Edition";
const LAYOUT: GameLayout = GameLayout {
    data: DataRoot::Child("Data"),
    markers: &[MarkerGroup {
        root: MarkerRoot::Install,
        any_of: &["edition.exe"],
    }],
};

fn edition(root: PathBuf) -> PathBuf {
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("edition.exe"), b"inert fixture").unwrap();
    root
}

fn manifest(client: &Path, filename_id: u32, app_id: u32, directory: &str) -> PathBuf {
    let steamapps = client.join("steamapps");
    fs::create_dir_all(&steamapps).unwrap();
    let path = steamapps.join(format!("appmanifest_{filename_id}.acf"));
    fs::write(
        &path,
        format!(r#""AppState" {{ "appid" "{app_id}" "installdir" "{directory}" }}"#),
    )
    .unwrap();
    path
}

#[test]
fn explicit_registration_matches_identity_before_stopping_at_the_first_library_hit() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    let steamapps = client.join("steamapps");
    let first = edition(steamapps.join("common/First"));
    let second = edition(steamapps.join("common/Second"));
    manifest(&client, FIRST, FIRST, "First");
    manifest(&client, SECOND, SECOND, "Second");
    for app_id in [FIRST, SECOND] {
        let scan = marduk_platform::steam::scan_libraries(std::slice::from_ref(&client), app_id);
        assert_eq!(
            scan.installs.len(),
            1,
            "id {app_id} is installed in the requested library"
        );
    }

    let binding = marduk_platform::bind_installation(&second, &LAYOUT).unwrap();
    let (installation, _) = binding.identities();
    let (verified, app_id) = verify_steam_library(&steamapps, installation, [FIRST, SECOND])
        .expect("the second declared id names this installation");
    assert_eq!(verified, steamapps);
    assert_eq!(app_id, SECOND);
    assert_ne!(
        marduk_platform::bind_installation(&first, &LAYOUT)
            .unwrap()
            .identities()
            .0,
        installation,
        "the first id points at a different installation"
    );
}

/// A v17 catalog has verified Steam rows but no `steam_app_id` column. The
/// upgrade must restore the historical id so settings, launch and prefix saves
/// keep the same route the v17 build used.
#[cfg(target_os = "linux")]
#[test]
fn v17_steam_registration_keeps_resolving_settings_launch_and_saves() {
    use std::{os::unix::fs::PermissionsExt, process::Command};

    use crate::launch::{LaunchExecutableArg, LaunchPreviewArgs};
    use crate::{SaveAvailabilityDto, SaveLocationKindDto, SaveScope, SaveStore};
    use marduk_platform::steam::{RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamProbe};

    fn executable(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("steam");
    let steamapps = client.join("steamapps");
    let root = steamapps.join("common/Game");
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("SkyrimSE.exe"), []).unwrap();
    manifest(&client, SKYRIM, SKYRIM, "Game");
    let user = steamapps.join(format!("compatdata/{SKYRIM}/pfx/drive_c/users/steamuser"));
    fs::create_dir_all(user.join("AppData/Local").join(SETTINGS)).unwrap();
    fs::create_dir_all(user.join("Documents/My Games").join(SETTINGS)).unwrap();

    let mut workspace = Workspace::open(&app).unwrap();
    workspace
        .setup(Selection::CliPath(root), Some(&steamapps), Some(TITLE))
        .unwrap();
    drop(workspace);

    // Reduce the catalog to the exact state a v17 build left: the verified
    // library is recorded, the per-id column does not exist.
    let connection = rusqlite::Connection::open(app.join("catalog.sqlite3")).unwrap();
    connection
        .execute_batch(
            "ALTER TABLE installations DROP COLUMN steam_app_id; \
             ALTER TABLE private_views DROP COLUMN tool_review; \
             DROP TABLE installation_user_data; \
             DROP TABLE installation_tools; \
             DROP TABLE openmw_config_writes; PRAGMA user_version = 17;",
        )
        .unwrap();
    drop(connection);

    let mut workspace = Workspace::open(&app).unwrap();
    let selected = workspace.journal.selected_installation().unwrap().unwrap();
    assert_eq!(
        selected.steam_app_id,
        Some(SKYRIM),
        "the upgrade restores the historical id instead of leaving the row unregistered"
    );

    let paths = workspace
        .selected_settings_paths(&selected, titles::title(TITLE).unwrap())
        .unwrap();
    assert_eq!(paths.plugins, user.join("AppData/Local").join(SETTINGS));
    assert_eq!(paths.ini, user.join("Documents/My Games").join(SETTINGS));

    let saves = user.join("Documents/My Games/Skyrim Special Edition/Saves");
    fs::create_dir(&saves).unwrap();
    let profile = workspace.current_profile().unwrap();
    let locations = workspace
        .save_locations(SaveScope {
            installation_id: selected.id.to_string(),
            profile_id: profile.get().to_string(),
            store: SaveStore::Steam,
            native_documents: None,
            prefix_documents: None,
            manual: None,
        })
        .unwrap()
        .locations;
    let prefix = locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Prefix)
        .expect("the upgraded registration still has a prefix save location");
    assert_eq!(Path::new(&prefix.path), saves);
    assert_eq!(prefix.availability, SaveAvailabilityDto::Available);

    fs::create_dir(client.join("config")).unwrap();
    fs::write(
        client.join("config/config.vdf"),
        format!(
            r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{
                "apps" {{ "{SKYRIM}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }}
            }} }} }} }}"#
        ),
    )
    .unwrap();
    let tool = client.join("compatibilitytools.d/fixture-proton");
    executable(&tool.join("proton"));
    fs::write(
        tool.join("compatibilitytool.vdf"),
        r#""compatibilitytools" { "compat_tools" { "fixture-proton" { "install_path" "." } } }"#,
    )
    .unwrap();
    fs::write(
        tool.join("toolmanifest.vdf"),
        r#""manifest" { "require_tool_appid" "93" }"#,
    )
    .unwrap();
    manifest(&client, 93, 93, "Runtime");
    let runtime = steamapps.join("common/Runtime");
    executable(&runtime.join(RUNTIME_ENTRY_POINT));
    executable(&runtime.join(RUNTIME_SANDBOX));
    fs::write(client.join("steam.pid"), b"4242\n").unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(client.join("steam.pipe"))
            .status()
            .unwrap()
            .success()
    );
    let proc_root = temp.path().join("proc");
    fs::create_dir_all(proc_root.join("4242")).unwrap();
    fs::write(proc_root.join("4242/comm"), b"steam\n").unwrap();
    workspace.proof().set_steam_route_inputs(
        vec![client],
        SteamProbe {
            home: temp.path().join("home"),
            proc_root,
            extra_tool_paths: Vec::new(),
        },
    );

    let revision = workspace
        .catalog
        .named_profile(profile)
        .unwrap()
        .snapshot
        .revision;
    let preview = workspace.launch_preview(LaunchPreviewArgs {
        installation_id: selected.id.to_string(),
        at_revision: revision.to_hex(),
        executable: LaunchExecutableArg {
            arguments: Vec::new(),
            kind: "game".to_owned(),
            id: None,
        },
    });
    assert!(preview.is_ok(), "{preview:?}");
    let id = preview.unwrap().launch_id.parse().unwrap();
    let route = workspace
        .views
        .get(id)
        .unwrap()
        .unwrap()
        .steam_route
        .unwrap();
    assert_eq!(route.app_id, SKYRIM);
    assert_eq!(
        route.compatdata,
        steamapps.join(format!("compatdata/{SKYRIM}"))
    );
    assert_eq!(route.tool_dir, tool);
}
