use super::*;
use marduk_core::{
    deployment::DeployError,
    root_identity::{DataRoot, GameLayout, MarkerGroup, MarkerRoot},
};
use marduk_platform::steam::SteamIssueKind;

const FIRST: u32 = 91;
const SECOND: u32 = 92;
const TITLE: &str = "skyrim_se";
#[cfg(target_os = "linux")]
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
fn multi_app_scan_keeps_distinct_pairs_and_the_discovering_id_despite_invalid_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let a = temp.path().join("a");
    let b = temp.path().join("b");
    let c = temp.path().join("c");
    let one = edition(a.join("steamapps/common/Same name"));
    let two = edition(b.join("steamapps/common/Same name"));
    edition(c.join("steamapps/common/Decoy"));
    manifest(&a, FIRST, FIRST, "Same name");
    manifest(&a, SECOND, SECOND, "Same name");
    let wrong = manifest(&c, FIRST, 999, "Decoy");
    manifest(&b, SECOND, SECOND, "Same name");
    fs::create_dir_all(c.join("steamapps/common/Classic/Data")).unwrap();
    fs::write(c.join("steamapps/common/Classic/classic.exe"), []).unwrap();
    manifest(&c, SECOND, SECOND, "Classic");

    let (admitted, issues) = scan_steam_installations(&[a, b, c], &LAYOUT, [FIRST, SECOND]);
    assert_eq!(
        admitted
            .iter()
            .map(|entry| (&entry.install.root, entry.install.app_id))
            .collect::<Vec<_>>(),
        [(&one, FIRST), (&two, SECOND)]
    );
    assert_ne!(admitted[0].installation, admitted[1].installation);
    assert_ne!(admitted[0].data, admitted[1].data);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].path, wrong);
    assert_eq!(issues[0].kind, SteamIssueKind::InvalidMetadata);
}

#[test]
fn wrong_version_manifest_does_not_admit_an_otherwise_valid_install() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    edition(client.join("steamapps/common/Looks valid"));
    let wrong = manifest(&client, SECOND, FIRST, "Looks valid");

    let (admitted, issues) = scan_steam_installations(&[client], &LAYOUT, [SECOND]);
    assert!(admitted.is_empty());
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].path, wrong);
    assert_eq!(issues[0].kind, SteamIssueKind::InvalidMetadata);
}

#[cfg(target_os = "linux")]
#[test]
fn manifest_directory_alias_does_not_mint_a_second_admission() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    let real = temp.path().join("real");
    let root = edition(real.join("steamapps/common/Actual"));
    fs::create_dir_all(client.join("steamapps/common")).unwrap();
    std::os::unix::fs::symlink(&root, client.join("steamapps/common/Alias")).unwrap();
    manifest(&client, FIRST, FIRST, "Alias");
    manifest(&real, FIRST, FIRST, "Actual");

    let (admitted, issues) = scan_steam_installations(&[client.clone()], &LAYOUT, [FIRST]);
    assert!(admitted.is_empty());
    assert!(issues.is_empty());
    let (admitted, _) = scan_steam_installations(&[client, real], &LAYOUT, [FIRST]);
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].install.root, root);
}

#[test]
fn same_pair_under_another_title_refuses_without_changing_registration() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let first = edition(temp.path().join("first"));
    let second = edition(temp.path().join("second"));
    let mut workspace = Workspace::open(&app).unwrap();
    let journal = &mut workspace.journal;
    let first_binding = marduk_platform::bind_installation(&first, &LAYOUT).unwrap();
    let second_binding = marduk_platform::bind_installation(&second, &LAYOUT).unwrap();
    let (first_install, first_data) = first_binding.identities();
    let (second_install, second_data) = second_binding.identities();
    let registered = journal
        .select_verified_game_installation(
            &first,
            TITLE,
            None,
            first_install,
            first_data,
            first_binding.data_directory(),
        )
        .unwrap();
    let other = journal
        .select_verified_game_installation(
            &second,
            "morrowind_openmw",
            None,
            second_install,
            second_data,
            second_binding.data_directory(),
        )
        .unwrap();
    assert_ne!(registered.id, other.id);

    assert_eq!(
        journal.select_verified_game_installation(
            &first,
            "morrowind_openmw",
            None,
            first_install,
            first_data,
            first_binding.data_directory(),
        ),
        Err(DeployError::InstallationConflict)
    );
    assert_eq!(journal.selected_installation().unwrap(), Some(other));
    let records = journal.installations().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].game_key, TITLE);
    assert_eq!(records[0].locator, first);
    assert!(!records[0].selected);
}

#[cfg(target_os = "linux")]
fn register_second(root: &Path) -> (Workspace, SelectedInstallation, PathBuf, PathBuf) {
    let app = root.join("app");
    let client = root.join("steam");
    let steamapps = client.join("steamapps");
    let root = edition(steamapps.join("common/Game"));
    fs::write(root.join("SkyrimSE.exe"), []).unwrap();
    manifest(&client, SECOND, SECOND, "Game");
    let user = steamapps.join("compatdata/92/pfx/drive_c/users/steamuser");
    fs::create_dir_all(user.join("AppData/Local").join(SETTINGS)).unwrap();
    fs::create_dir_all(user.join("Documents/My Games").join(SETTINGS)).unwrap();

    let mut workspace = Workspace::open(&app).unwrap();
    let (admitted, _) = scan_steam_installations(std::slice::from_ref(&client), &LAYOUT, [SECOND]);
    let [candidate]: [SteamAdmission; 1] = admitted.try_into().ok().unwrap();
    let picked = workspace
        .remember_steam_installation(TITLE, candidate)
        .unwrap();
    let registered = workspace
        .setup(Selection::Desktop(picked), None, None)
        .unwrap();
    drop(workspace);
    (Workspace::open(&app).unwrap(), registered, client, user)
}

#[cfg(target_os = "linux")]
#[test]
fn registered_matching_app_id_survives_reopen_and_selects_its_settings_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, registered, _, user) = register_second(temp.path());
    let selected = workspace.journal.selected_installation().unwrap().unwrap();
    assert_eq!(selected.id, registered.id);
    assert_eq!(selected.steam_app_id, Some(SECOND));
    let [item]: [ListedInstallation; 1] = workspace
        .list_installations()
        .unwrap()
        .try_into()
        .ok()
        .unwrap();
    assert!(item.settings.available, "{:?}", item.settings.blocker);
    let paths = workspace
        .selected_settings_paths(&selected, titles::title(TITLE).unwrap())
        .unwrap();
    assert_eq!(paths.plugins, user.join("AppData/Local").join(SETTINGS));
    assert_eq!(paths.ini, user.join("Documents/My Games").join(SETTINGS));
}

#[cfg(target_os = "linux")]
#[test]
fn saves_use_the_registered_app_prefix_not_the_titles_first_app_id() {
    use crate::{SaveAvailabilityDto, SaveLocationKindDto, SaveScope, SaveStore};

    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, registered, _, user) = register_second(temp.path());
    let saves = user.join("Documents/My Games/Skyrim Special Edition/Saves");
    fs::create_dir(&saves).unwrap();
    let profile = workspace.current_profile().unwrap();
    let locations = workspace
        .save_locations(SaveScope {
            installation_id: registered.id.to_string(),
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
        .expect("a registered Windows-on-Linux install has a prefix save location");
    assert_eq!(Path::new(&prefix.path), saves);
    assert_eq!(prefix.availability, SaveAvailabilityDto::Available);
}

#[cfg(target_os = "linux")]
#[test]
fn launch_preview_records_the_registered_apps_compatibility_route() {
    use std::{os::unix::fs::PermissionsExt, process::Command};

    use crate::launch::{LaunchExecutableArg, LaunchPreviewArgs};
    use marduk_platform::steam::{RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamProbe};

    fn executable(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, registered, client, user) = register_second(temp.path());
    let steamapps = client.join("steamapps");
    workspace.proof().set_settings_roles(vec![
        (
            "PluginSettings".to_owned(),
            user.join("AppData/Local").join(SETTINGS),
        ),
        (
            "GameIni".to_owned(),
            user.join("Documents/My Games").join(SETTINGS),
        ),
    ]);

    fs::create_dir(client.join("config")).unwrap();
    fs::write(
        client.join("config/config.vdf"),
        r#""InstallConfigStore" { "Software" { "Valve" { "Steam" {
            "apps" { "92" { "CompatToolMapping" { "0" { "name" "fixture-proton" } } } }
        } } } }"#,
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

    let profile = workspace.current_profile().unwrap();
    let revision = workspace
        .catalog
        .named_profile(profile)
        .unwrap()
        .snapshot
        .revision;
    let preview = workspace.launch_preview(LaunchPreviewArgs {
        installation_id: registered.id.to_string(),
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
    assert_eq!(route.app_id, SECOND);
    assert_eq!(route.compatdata, steamapps.join("compatdata/92"));
    assert_eq!(route.tool_dir, tool);
}
