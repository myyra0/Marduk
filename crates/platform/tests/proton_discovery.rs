//! Steam Play discovery and recorded route witnesses.
//!
//! Fixtures use disposable libraries and synthetic Steam metadata and runtimes.
//! No Steam client or game process runs.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use marduk_platform::steam::{
    ProtonError, ProtonRoute, ProtonToolSource, RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamInstall,
    SteamProbe, discover_proton_route, scan_libraries, verify_proton_route,
};
use tempfile::TempDir;

const APP: u32 = 489830;
const RUNTIME_APP: u32 = 4183110;
const TOOL: &str = "proton-custom";
const VALVE_ALIAS: &str = "proton_experimental";
const VALVE_APP: u32 = 1493710;
const VALVE_DIR: &str = "Proton - Experimental";

struct Layout {
    temp: TempDir,
    client: PathBuf,
    library: PathBuf,
    steamapps: PathBuf,
    game: PathBuf,
    probe: SteamProbe,
}

impl Layout {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path().join("Steam");
        let library = temp.path().join("library");
        let steamapps = library.join("steamapps");
        let game = steamapps.join("common/Skyrim Special Edition");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::create_dir_all(client.join("steamapps")).unwrap();
        fs::create_dir_all(&steamapps).unwrap();
        fs::write(
            steamapps.join(format!("appmanifest_{APP}.acf")),
            format!(r#""AppState" {{ "appid" "{APP}" "installdir" "Skyrim Special Edition" }}"#),
        )
        .unwrap();
        fs::write(
            client.join("steamapps/libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
                library.display()
            ),
        )
        .unwrap();
        fs::create_dir_all(steamapps.join(format!("compatdata/{APP}/pfx/drive_c/users/steamuser")))
            .unwrap();
        write_executable(
            &steamapps
                .join("common/SteamLinuxRuntime_4")
                .join(RUNTIME_ENTRY_POINT),
            "#!/bin/sh\nexit 0\n",
        );
        write_executable(
            &steamapps
                .join("common/SteamLinuxRuntime_4")
                .join(RUNTIME_SANDBOX),
            "#!/bin/sh\nexit 0\n",
        );
        fs::write(
            steamapps.join(format!("appmanifest_{RUNTIME_APP}.acf")),
            format!(
                r#""AppState" {{ "appid" "{RUNTIME_APP}" "installdir" "SteamLinuxRuntime_4" }}"#
            ),
        )
        .unwrap();
        tool(&client, TOOL);
        config(&client, Some(TOOL), TOOL);

        let home = temp.path().join("home");
        fs::create_dir_all(home.join(".steam")).unwrap();
        fs::write(home.join(".steam/steam.pid"), b"4242\n").unwrap();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(home.join(".steam/steam.pipe"))
                .status()
                .unwrap()
                .success()
        );
        let proc_root = temp.path().join("proc");
        fs::create_dir_all(proc_root.join("4242")).unwrap();
        fs::write(proc_root.join("4242/comm"), b"steam\n").unwrap();
        Self {
            temp,
            client,
            library,
            steamapps,
            game,
            probe: SteamProbe {
                home,
                proc_root,
                extra_tool_paths: Vec::new(),
            },
        }
    }

    fn install(&self) -> SteamInstall {
        SteamInstall {
            app_id: APP,
            root: self.game.clone(),
            steamapps: self.steamapps.clone(),
        }
    }

    fn discover(&self) -> Result<ProtonRoute, ProtonError> {
        discover_proton_route(&[self.client.clone()], &self.install(), APP, &self.probe)
    }

    fn valve() -> Self {
        let layout = Self::new();
        let second = layout.second_steamapps();
        fs::create_dir_all(&second).unwrap();
        layout.list_second_library(second.parent().unwrap(), None);
        config(&layout.client, Some(VALVE_ALIAS), TOOL);
        write_appinfo(&layout.client, VALVE_APP);
        layout
    }

    fn list_second_library(&self, second: &Path, alias: Option<&Path>) {
        let alias = alias.map_or_else(String::new, |path| {
            format!(r#""2" {{ "path" "{}" }}"#, path.display())
        });
        fs::write(
            self.client.join("steamapps/libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "{}" }} {alias} }}"#,
                self.library.display(),
                second.display(),
            ),
        )
        .unwrap();
    }

    fn second_steamapps(&self) -> PathBuf {
        self.temp.path().join("second-library/steamapps")
    }
}

fn write_executable(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn tool(root: &Path, name: &str) -> PathBuf {
    let dir = root.join("compatibilitytools.d").join(name);
    write_executable(&dir.join("proton"), "#!/bin/sh\nexit 0\n");
    fs::write(
        dir.join("toolmanifest.vdf"),
        format!(
            r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{RUNTIME_APP}" }}"#
        ),
    )
    .unwrap();
    fs::write(
        dir.join("compatibilitytool.vdf"),
        format!(
            r#""compatibilitytools" {{ "compat_tools" {{ "{name}" {{ "install_path" "." "from_oslist" "windows" "to_oslist" "linux" }} }} }}"#
        ),
    )
    .unwrap();
    dir
}

fn config(client: &Path, per_app: Option<&str>, global: &str) {
    let per_app = per_app.map_or_else(String::new, |name| {
        format!(r#""apps" {{ "{APP}" {{ "CompatToolMapping" {{ "0" {{ "name" "{name}" }} }} }} }}"#)
    });
    fs::create_dir_all(client.join("config")).unwrap();
    fs::write(
        client.join("config/config.vdf"),
        format!(
            r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{
                {per_app}
                "CompatToolMapping" {{ "0" {{ "name" "{global}" }} }}
            }} }} }} }}"#
        ),
    )
    .unwrap();
}

fn config_info(layout: &Layout, tool_name: &str) {
    let path = layout
        .steamapps
        .join(format!("compatdata/{APP}/config_info"));
    fs::write(
        &path,
        format!(
            "Synthetic-1\n/run/host{}/files/share/fonts/\n",
            layout
                .client
                .join("compatibilitytools.d")
                .join(tool_name)
                .display()
        ),
    )
    .unwrap();
}

// One synthetic v41 registry record with indexed binary VDF keys.
fn write_appinfo(client: &Path, tool_app_id: u32) {
    let mut record = vec![0; 60]; // v41 record metadata
    for index in 0..4u32 {
        record.push(0x00);
        record.extend(index.to_le_bytes());
    }
    record.push(0x02);
    record.extend(4u32.to_le_bytes());
    record.extend(tool_app_id.to_le_bytes());
    for (index, value) in [(5u32, b"windows\0".as_slice()), (6, b"linux\0")] {
        record.push(0x01);
        record.extend(index.to_le_bytes());
        record.extend(value);
    }
    record.extend([0x08; 4]);

    let mut bytes = Vec::new();
    bytes.extend(0x0756_4429u32.to_le_bytes());
    bytes.extend(1u32.to_le_bytes()); // universe
    bytes.extend((16i64 + 8 + record.len() as i64 + 4).to_le_bytes());
    bytes.extend(891390u32.to_le_bytes());
    bytes.extend((record.len() as u32).to_le_bytes());
    bytes.extend(record);
    bytes.extend(0u32.to_le_bytes()); // end of records
    bytes.extend(7u32.to_le_bytes());
    bytes.extend(b"appinfo\0extended\0compat_tools\0");
    bytes.extend(VALVE_ALIAS.as_bytes());
    bytes.extend(b"\0appid\0from_oslist\0to_oslist\0");
    fs::create_dir_all(client.join("appcache")).unwrap();
    fs::write(client.join("appcache/appinfo.vdf"), bytes).unwrap();
}

fn installed_manifest(steamapps: &Path, file_id: u32, app_id: u32, name: &str) {
    fs::write(
        steamapps.join(format!("appmanifest_{file_id}.acf")),
        format!(r#""AppState" {{ "appid" "{app_id}" "installdir" "{name}" }}"#),
    )
    .unwrap();
}

fn valve_tool(steamapps: &Path, app_id: u32, name: &str) -> PathBuf {
    let dir = steamapps.join("common").join(name);
    write_executable(&dir.join("proton"), "#!/bin/sh\nexit 0\n");
    fs::write(
        dir.join("toolmanifest.vdf"),
        format!(
            r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{RUNTIME_APP}" }}"#
        ),
    )
    .unwrap();
    installed_manifest(steamapps, app_id, app_id, name);
    dir
}

fn assert_valve_route(layout: &Layout, app_id: u32, dir: &Path) -> ProtonRoute {
    let expected = dir.canonicalize().unwrap();
    let route = layout.discover();
    assert_eq!(
        route
            .as_ref()
            .map(|route| (route.tool_source, route.tool_dir.as_path()))
            .map_err(|&err| err),
        Ok((ProtonToolSource::Valve { app_id }, expected.as_path())),
    );
    route.unwrap()
}

fn legacy_custom_record(layout: &Layout) -> Vec<u8> {
    fn string(bytes: &mut Vec<u8>, value: &str) {
        bytes.extend((value.len() as u32).to_le_bytes());
        bytes.extend(value.as_bytes());
    }

    let mut bytes = b"MRPR1".to_vec();
    bytes.extend(APP.to_le_bytes());
    string(&mut bytes, TOOL);
    for path in [
        layout.client.clone(),
        layout.steamapps.clone(),
        layout.steamapps.join("compatdata/489830"),
        layout.game.clone(),
        layout.client.join("compatibilitytools.d/proton-custom"),
        layout.steamapps.join("common/SteamLinuxRuntime_4"),
    ] {
        string(&mut bytes, path.to_str().unwrap());
    }
    bytes.extend(2u32.to_le_bytes());
    string(
        &mut bytes,
        layout.client.join("steamapps").to_str().unwrap(),
    );
    string(&mut bytes, layout.steamapps.to_str().unwrap());
    bytes.extend(1u32.to_le_bytes());
    string(
        &mut bytes,
        layout.client.join("compatibilitytools.d").to_str().unwrap(),
    );
    bytes
}

#[test]
fn container_config_info_resolves_the_declared_custom_tool() {
    let layout = Layout::new();
    config_info(&layout, TOOL);
    let route = layout.discover().expect("the container path resolves");
    assert_eq!(route.tool_name, TOOL);
    assert_eq!(
        route.tool_dir,
        layout.client.join("compatibilitytools.d").join(TOOL)
    );
    assert_eq!(
        route.runtime_dir,
        layout.steamapps.join("common/SteamLinuxRuntime_4")
    );
    assert!(route.entry_point().is_file());
    assert!(route.sandbox().is_file());
    assert!(
        route
            .library_paths
            .contains(&layout.library.join("steamapps"))
    );
    assert!(
        route
            .library_paths
            .contains(&layout.client.join("steamapps"))
    );
    assert_eq!(ProtonRoute::decode(&route.encode()), Some(route));
}

#[test]
fn library_paths_are_existing_steamapps_directories() {
    let layout = Layout::new();
    let extra = layout.temp.path().join("extra-library");
    fs::create_dir_all(extra.join("steamapps")).unwrap();
    let empty = layout.temp.path().join("empty-library");
    fs::create_dir_all(&empty).unwrap();
    fs::write(
        layout.client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "{}" }} "2" {{ "path" "{}" }} }}"#,
            layout.library.display(),
            extra.display(),
            empty.display()
        ),
    )
    .unwrap();

    let route = layout.discover().expect("the extra library is discovered");
    assert_eq!(
        route.library_paths,
        vec![
            layout.client.join("steamapps"),
            layout.library.join("steamapps"),
            extra.join("steamapps"),
        ],
        "Proton requires `steamapps` directories and a missing one is not listed"
    );
    assert_eq!(
        route.tool_paths,
        vec![layout.client.join("compatibilitytools.d")],
        "tool discovery still walks the library roots"
    );
}

#[test]
fn fallback_is_used_only_when_config_info_is_absent() {
    let layout = Layout::new();
    let route = layout.discover().expect("absent config_info falls back");
    assert_eq!(
        route.tool_dir,
        layout.client.join("compatibilitytools.d").join(TOOL)
    );

    config_info(&layout, TOOL);
    fs::write(
        layout
            .steamapps
            .join(format!("compatdata/{APP}/config_info")),
        "Synthetic-1\n/nonexistent/tool/path\n",
    )
    .unwrap();
    assert_eq!(
        layout.discover(),
        Err(ProtonError::ConfigInfoUnusable),
        "an unusable config_info never falls back to another tool"
    );
}

#[test]
fn per_app_mapping_precedes_the_global_mapping() {
    let layout = Layout::new();
    tool(&layout.client, "proton-other");
    config(&layout.client, Some("proton-other"), TOOL);
    let route = layout.discover().expect("the per-app mapping wins");
    assert_eq!(route.tool_name, "proton-other");
    assert_eq!(
        route.tool_dir,
        layout.client.join("compatibilitytools.d/proton-other")
    );
}

#[test]
fn valve_shaped_tool_without_a_custom_declaration_is_refused() {
    let layout = Layout::new();
    let valve = layout
        .library
        .join("steamapps/common/Proton - Experimental");
    write_executable(&valve.join("proton"), "#!/bin/sh\nexit 0\n");
    fs::write(
        valve.join("toolmanifest.vdf"),
        format!(r#""manifest" {{ "version" "2" "require_tool_appid" "{RUNTIME_APP}" }}"#),
    )
    .unwrap();
    config_info(&layout, TOOL);
    fs::write(
        layout
            .steamapps
            .join(format!("compatdata/{APP}/config_info")),
        format!("Synthetic-1\n{}/files\n", valve.display()),
    )
    .unwrap();
    assert_eq!(layout.discover(), Err(ProtonError::ConfigInfoUnusable));

    fs::remove_file(
        layout
            .steamapps
            .join(format!("compatdata/{APP}/config_info")),
    )
    .unwrap();
    config(&layout.client, None, "Proton - Experimental");
    assert_eq!(layout.discover(), Err(ProtonError::ToolUnavailable));
}

#[test]
fn client_presence_needs_a_live_pid_comm_and_pipe() {
    let mut layout = Layout::new();
    let pipe = layout.probe.home.join(".steam/steam.pipe");
    fs::remove_file(&pipe).unwrap();
    assert_eq!(layout.discover(), Err(ProtonError::ClientNotRunning));

    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        layout.probe.proc_root.join("4242/comm"),
        b"steamwebhelper\n",
    )
    .unwrap();
    assert_eq!(layout.discover(), Err(ProtonError::ClientNotRunning));

    fs::write(layout.probe.proc_root.join("4242/comm"), b"steam\n").unwrap();
    let route = layout.discover().expect("live evidence resolves");
    fs::remove_file(&pipe).unwrap();
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::ClientNotRunning),
        "apply rechecks the recorded client evidence"
    );

    // Keep the fixture alive until the pipe assertions finish.
    let _ = &mut layout.temp;
}

#[test]
fn a_missing_runtime_or_declaration_refuses_the_route() {
    let layout = Layout::new();
    let route = layout.discover().unwrap();
    fs::remove_file(route.sandbox()).unwrap();
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::RuntimeUnavailable)
    );

    // Restore the runtime, then break only the declaration.
    write_executable(&route.sandbox(), "#!/bin/sh\nexit 0\n");
    fs::write(route.tool_dir.join("compatibilitytool.vdf"), "").unwrap();
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::ToolNotDeclared)
    );
}

#[test]
fn scan_and_discovery_agree_on_the_installed_library() {
    let layout = Layout::new();
    let scan = scan_libraries(&[layout.client.clone()], APP);
    assert_eq!(scan.installs.len(), 1);
    let route = discover_proton_route(
        &[layout.client.clone()],
        &scan.installs[0],
        APP,
        &layout.probe,
    )
    .unwrap();
    assert_eq!(route.game_root, layout.game);
}

#[test]
fn valve_alias_from_the_registry_resolves_the_installed_tool() {
    let layout = Layout::valve();
    let valve = valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    assert!(!valve.join("compatibilitytool.vdf").exists());

    let route = assert_valve_route(&layout, VALVE_APP, &valve);
    assert_eq!(route.tool_name, VALVE_ALIAS);
    assert_eq!(route.app_id, APP);
    assert_eq!(
        route.runtime_dir,
        layout.steamapps.join("common/SteamLinuxRuntime_4"),
    );
}

fn duplicate_runtime_spellings() -> (Layout, PathBuf, PathBuf) {
    let layout = Layout::valve();
    let second = layout.second_steamapps();
    let valve = valve_tool(&second, VALVE_APP, VALVE_DIR);
    let alias = layout.temp.path().join("runtime-library-alias");
    symlink(&layout.library, &alias).unwrap();
    layout.list_second_library(second.parent().unwrap(), Some(&alias));
    (layout, valve, alias)
}

#[test]
fn duplicate_runtime_spellings_do_not_hide_the_runtime() {
    let (layout, valve, _) = duplicate_runtime_spellings();
    let route = assert_valve_route(&layout, VALVE_APP, &valve);
    assert_eq!(
        route.runtime_dir.canonicalize().unwrap(),
        layout
            .steamapps
            .join("common/SteamLinuxRuntime_4")
            .canonicalize()
            .unwrap(),
    );
}

#[test]
fn valve_verification_accepts_reordered_equivalent_runtime_spelling() {
    let (layout, valve, alias) = duplicate_runtime_spellings();
    let route = assert_valve_route(&layout, VALVE_APP, &valve);
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));

    fs::write(
        layout.client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "2" {{ "path" "{}" }} "1" {{ "path" "{}" }} "0" {{ "path" "{}" }} }}"#,
            alias.display(),
            layout.second_steamapps().parent().unwrap().display(),
            layout.library.display(),
        ),
    )
    .unwrap();
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));
}

#[test]
fn valve_discovery_uses_the_registry_app_id_and_manifest_directory() {
    let layout = Layout::valve();
    let alternate_app = 660001;
    write_appinfo(&layout.client, alternate_app);
    valve_tool(&layout.steamapps, VALVE_APP, VALVE_DIR);
    let alternate = valve_tool(&layout.second_steamapps(), alternate_app, "Tool Build 42");

    assert_valve_route(&layout, alternate_app, &alternate);
}

#[test]
fn valve_discovery_does_not_use_v41_when_v42_shard_is_absent() {
    let layout = Layout::valve();
    let valve = valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    assert_valve_route(&layout, VALVE_APP, &valve);

    fs::create_dir(layout.client.join("appcache/appinfo")).unwrap();
    assert_eq!(layout.discover(), Err(ProtonError::ToolUnavailable));
}

#[test]
fn valve_route_ignores_identically_named_decoys() {
    let layout = Layout::valve();
    let valve = valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    let wrong_app = VALVE_APP + 1;
    valve_tool(&layout.steamapps, wrong_app, VALVE_DIR);
    assert_valve_route(&layout, VALVE_APP, &valve);

    installed_manifest(&layout.steamapps, VALVE_APP, wrong_app, VALVE_DIR);
    assert_valve_route(&layout, VALVE_APP, &valve);
}

#[test]
fn valve_route_refuses_missing_or_duplicate_installed_candidates() {
    let layout = Layout::valve();
    let second = layout.second_steamapps();
    assert_eq!(layout.discover(), Err(ProtonError::ToolUnavailable));

    let valve = valve_tool(&second, VALVE_APP, VALVE_DIR);
    let nested = format!("nested/{VALVE_DIR}");
    valve_tool(&layout.steamapps, VALVE_APP, &nested);
    assert_valve_route(&layout, VALVE_APP, &valve);

    let outside = valve_tool(
        &layout.temp.path().join("unlisted/steamapps"),
        VALVE_APP,
        VALVE_DIR,
    );
    symlink(&outside, layout.steamapps.join("common").join(VALVE_DIR)).unwrap();
    installed_manifest(&layout.steamapps, VALVE_APP, VALVE_APP, VALVE_DIR);
    assert_valve_route(&layout, VALVE_APP, &valve);

    fs::remove_file(layout.steamapps.join("common").join(VALVE_DIR)).unwrap();
    valve_tool(&layout.steamapps, VALVE_APP, VALVE_DIR);
    assert_eq!(layout.discover(), Err(ProtonError::ToolUnavailable));

    fs::remove_file(
        layout
            .steamapps
            .join(format!("appmanifest_{VALVE_APP}.acf")),
    )
    .unwrap();
    let second_alias = layout.temp.path().join("second-library-alias");
    let second_root = second.parent().unwrap();
    symlink(second_root, &second_alias).unwrap();
    layout.list_second_library(second_root, Some(&second_alias));
    assert_valve_route(&layout, VALVE_APP, &valve);
}

#[test]
fn mismatching_config_info_cannot_redirect_a_valve_route() {
    let layout = Layout::valve();
    let valve = valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    config_info(&layout, TOOL);
    assert_valve_route(&layout, VALVE_APP, &valve);
}

#[test]
fn valve_and_custom_candidates_are_not_guessed() {
    let layout = Layout::valve();
    valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    tool(&layout.client, VALVE_ALIAS);
    assert_eq!(layout.discover(), Err(ProtonError::ToolAmbiguous));
}

#[test]
fn config_info_custom_candidate_is_ambiguous_with_valve() {
    let layout = Layout::valve();
    let declared = tool(&layout.client, VALVE_ALIAS);
    // The declaration matches the alias, but the directory scan cannot find it.
    let configured = declared.with_file_name("configured-proton");
    fs::rename(&declared, &configured).unwrap();
    config_info(&layout, "configured-proton");
    let route = layout.discover().unwrap();
    assert_eq!(route.tool_source, ProtonToolSource::Custom);
    assert_eq!(route.tool_dir, configured);

    valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    assert_eq!(layout.discover(), Err(ProtonError::ToolAmbiguous));
}

#[test]
fn working_custom_without_appinfo_still_uses_the_old_path() {
    let layout = Layout::new();
    let route = layout.discover().unwrap();
    assert_eq!(route.tool_source, ProtonToolSource::Custom);
    assert_eq!(
        route.tool_dir,
        layout.client.join("compatibilitytools.d/proton-custom"),
    );
    let record = legacy_custom_record(&layout);
    assert_eq!(route.encode(), record);
    assert_eq!(ProtonRoute::decode(&record), Some(route));
}

#[test]
fn valve_route_refuses_moved_or_changed_reviewed_tool() {
    let layout = Layout::valve();
    let second = layout.second_steamapps();
    let valve = valve_tool(&second, VALVE_APP, VALVE_DIR);
    let route = assert_valve_route(&layout, VALVE_APP, &valve);
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));

    let other_app = VALVE_APP + 1;
    valve_tool(&second, other_app, "Other Proton");
    write_appinfo(&layout.client, other_app);
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::ToolUnavailable),
        "a changed alias with an installed replacement cannot replace the review",
    );

    write_appinfo(&layout.client, VALVE_APP);
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));
    installed_manifest(&second, VALVE_APP, VALVE_APP, "Other Proton");
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::ToolUnavailable),
        "a changed manifest cannot redirect the review even while the original exists",
    );

    installed_manifest(&second, VALVE_APP, VALVE_APP, VALVE_DIR);
    fs::rename(&valve, second.join("common/Moved Proton")).unwrap();
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::ToolUnavailable),
        "the verifier does not search for a moved directory",
    );
}

#[test]
fn valve_verification_requires_the_runtime_sandbox_and_live_client_pipe() {
    let layout = Layout::valve();
    let valve = valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    let route = assert_valve_route(&layout, VALVE_APP, &valve);
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));

    fs::remove_file(route.sandbox()).unwrap();
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::RuntimeUnavailable),
    );

    write_executable(&route.sandbox(), "#!/bin/sh\nexit 0\n");
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));
    fs::remove_file(layout.probe.home.join(".steam/steam.pipe")).unwrap();
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::ClientNotRunning),
    );
}

#[test]
fn valve_verification_refuses_changed_runtime_declaration() {
    let layout = Layout::valve();
    let valve = valve_tool(&layout.second_steamapps(), VALVE_APP, VALVE_DIR);
    let route = assert_valve_route(&layout, VALVE_APP, &valve);
    assert_eq!(verify_proton_route(&route, &layout.probe), Ok(()));

    let replacement_app = RUNTIME_APP + 1;
    let replacement = layout.steamapps.join("common/Replacement Runtime");
    installed_manifest(
        &layout.steamapps,
        replacement_app,
        replacement_app,
        "Replacement Runtime",
    );
    for executable in [RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX] {
        write_executable(&replacement.join(executable), "#!/bin/sh\nexit 0\n");
    }
    fs::write(
        valve.join("toolmanifest.vdf"),
        format!(
            r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{replacement_app}" }}"#
        ),
    )
    .unwrap();
    assert_eq!(
        assert_valve_route(&layout, VALVE_APP, &valve)
            .runtime_dir
            .canonicalize()
            .unwrap(),
        replacement.canonicalize().unwrap(),
    );
    assert_eq!(
        verify_proton_route(&route, &layout.probe),
        Err(ProtonError::RuntimeUnavailable),
    );
}

#[test]
fn valve_route_encoding_round_trips_and_rejects_unknown_or_extra_fields() {
    let layout = Layout::new();
    let custom = layout.discover().unwrap();
    let custom_record = legacy_custom_record(&layout);
    assert_eq!(custom.encode(), custom_record);
    assert_eq!(ProtonRoute::decode(&custom_record), Some(custom.clone()));
    let mut extra_custom = custom_record.clone();
    extra_custom.push(0);
    assert_eq!(ProtonRoute::decode(&extra_custom), None);

    let valve = ProtonRoute {
        tool_source: ProtonToolSource::Valve { app_id: VALVE_APP },
        ..custom
    };
    let mut record = custom_record;
    record[..5].copy_from_slice(b"MRPR2");
    let app_id_offset = record.len();
    record.extend(VALVE_APP.to_le_bytes());
    assert_eq!(ProtonRoute::decode(&record), Some(valve.clone()));
    assert_eq!(valve.encode(), record);

    for retained in 0..4 {
        assert_eq!(
            ProtonRoute::decode(&record[..app_id_offset + retained]),
            None,
            "{retained} bytes of the tool app id",
        );
    }
    let mut zero_id = record.clone();
    zero_id[app_id_offset..].fill(0);
    assert_eq!(ProtonRoute::decode(&zero_id), None);
    let mut unknown = record.clone();
    unknown[..5].copy_from_slice(b"MRPR3");
    assert_eq!(ProtonRoute::decode(&unknown), None);
    record.push(0);
    assert_eq!(ProtonRoute::decode(&record), None);
}

#[test]
fn disabled_or_unreadable_appinfo_does_not_beat_a_custom_candidate() {
    let layout = Layout::new();
    let route = layout.discover().unwrap();
    fs::create_dir_all(layout.client.join("appcache")).unwrap();
    fs::write(
        layout.client.join("appcache/appinfo.vdf"),
        0x0756_4429u32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(layout.discover(), Ok(route.clone()));

    fs::remove_dir_all(&route.tool_dir).unwrap();
    assert_eq!(layout.discover(), Err(ProtonError::ToolCatalogUnusable));
}

#[test]
fn malformed_appinfo_beats_unusable_config_info() {
    let layout = Layout::valve();
    fs::create_dir(layout.client.join("compatibilitytools.d/not-a-tool")).unwrap();
    config_info(&layout, "not-a-tool");
    assert_eq!(layout.discover(), Err(ProtonError::ConfigInfoUnusable));

    fs::write(
        layout.client.join("appcache/appinfo.vdf"),
        0x0756_4429u32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(layout.discover(), Err(ProtonError::ToolCatalogUnusable));
}
