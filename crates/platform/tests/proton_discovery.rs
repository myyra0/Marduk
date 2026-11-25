//! Steam Play discovery witnesses: custom tools only, recorded evidence.
//!
//! Every case uses a disposable client/library with a declared custom tool and
//! a synthetic Steam Linux Runtime. No Steam client or game process runs.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use marduk_platform::steam::{
    ProtonError, ProtonRoute, RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamInstall, SteamProbe,
    discover_proton_route, scan_libraries, verify_proton_route,
};
use tempfile::TempDir;

const APP: u32 = 489830;
const RUNTIME_APP: u32 = 4183110;
const TOOL: &str = "proton-custom";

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
            root: self.game.clone(),
            steamapps: self.steamapps.clone(),
        }
    }

    fn discover(&self) -> Result<ProtonRoute, ProtonError> {
        discover_proton_route(&[self.client.clone()], &self.install(), APP, &self.probe)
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
