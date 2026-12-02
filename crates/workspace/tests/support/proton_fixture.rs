use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use marduk_platform::steam::{RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamProbe};
use marduk_workspace::Workspace;
use serde_json::{Value, json};

use super::ok;

pub fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

pub fn script(path: &Path, body: &str) {
    put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn manifest(client: &Path, id: u32, folder: &str) {
    put(
        &client.join(format!("steamapps/appmanifest_{id}.acf")),
        format!(r#""AppState" {{ "appid" "{id}" "installdir" "{folder}" }}"#).as_bytes(),
    );
}

pub struct SteamFixture {
    pub workspace: Workspace,
    pub temp: tempfile::TempDir,
    pub app: PathBuf,
    pub client: PathBuf,
    pub game: PathBuf,
    pub prefix: PathBuf,
    pub log: PathBuf,
    pub game_id: String,
    probe: SteamProbe,
}

impl SteamFixture {
    pub fn new(
        key: &str,
        app_id: u32,
        folder: &str,
        executable: &str,
        proton: bool,
        user_root: Option<&str>,
    ) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let game = client.join("steamapps/common").join(folder);
        let log = temp.path().join("launch.log");
        put(&game.join(executable), b"MZ fixture");
        fs::create_dir_all(game.join("Data")).unwrap();
        manifest(&client, app_id, folder);
        let compat = client.join(format!("steamapps/compatdata/{app_id}"));
        let prefix = compat.join("pfx");
        if let Some(relative) = user_root {
            fs::create_dir_all(prefix.join(relative)).unwrap();
        }
        let home = temp.path().join("home");
        let proc_root = temp.path().join("proc");
        if proton {
            let runtime_id = 4_183_110;
            let runtime = client.join("steamapps/common/SteamLinuxRuntime");
            manifest(&client, runtime_id, "SteamLinuxRuntime");
            script(&runtime.join(RUNTIME_SANDBOX), "exit 0");
            script(
                &runtime.join(RUNTIME_ENTRY_POINT),
                &format!(
                    "printf '%s\\n' \"$STEAM_COMPAT_DATA_PATH\" \"$WINEDLLOVERRIDES\" \"$@\" > '{}'",
                    log.display()
                ),
            );
            let tool = client.join("compatibilitytools.d/fixture-proton");
            script(&tool.join("proton"), "exit 0");
            put(
                &tool.join("toolmanifest.vdf"),
                format!(r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{runtime_id}" }}"#).as_bytes(),
            );
            put(&tool.join("compatibilitytool.vdf"), br#""compatibilitytools" { "compat_tools" { "fixture-proton" { "install_path" "." "from_oslist" "windows" "to_oslist" "linux" } } }"#);
            put(
                &client.join("config/config.vdf"),
                format!(r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{app_id}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#).as_bytes(),
            );
            fs::create_dir_all(tool.join("files/share/fonts")).unwrap();
            fs::create_dir_all(&prefix).unwrap();
            fs::create_dir_all(prefix.join("dosdevices")).unwrap();
            std::os::unix::fs::symlink("/", prefix.join("dosdevices/z:")).unwrap();
            put(
                &compat.join("config_info"),
                format!(
                    "Synthetic-1\n/run/host{}/files/share/fonts/\n",
                    tool.display()
                )
                .as_bytes(),
            );
            put(&home.join(".steam/steam.pid"), b"4242\n");
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(home.join(".steam/steam.pipe"))
                    .status()
                    .unwrap()
                    .success()
            );
            put(&proc_root.join("4242/comm"), b"steam\n");
        }
        let probe = SteamProbe {
            home,
            proc_root,
            extra_tool_paths: Vec::new(),
        };
        let mut workspace = Workspace::open(&app).unwrap();
        workspace
            .proof()
            .set_steam_route_inputs(vec![client.clone()], probe.clone());
        let scan = workspace
            .proof()
            .scan_installations_for(key, std::slice::from_ref(&client))
            .unwrap();
        let [candidate] = scan.candidates.as_slice() else {
            panic!("{scan:?}")
        };
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        let game_id = setup["installation"]["id"].as_str().unwrap().to_owned();
        Self {
            workspace,
            temp,
            app,
            client,
            game,
            prefix,
            log,
            game_id,
            probe,
        }
    }

    pub fn reopen(&mut self) {
        self.workspace = Workspace::open(&self.app).unwrap();
        self.workspace
            .proof()
            .set_steam_route_inputs(vec![self.client.clone()], self.probe.clone());
    }

    pub fn revision(&mut self) -> Value {
        ok(&mut self.workspace, "status", json!({}))["profile"]["revision"].clone()
    }

    pub fn launch_args(&mut self, executable: Value) -> Value {
        json!({ "installationId": self.game_id, "atRevision": self.revision(), "executable": executable })
    }

    pub fn launch_log(&self) -> String {
        for _ in 0..100 {
            if let Ok(log) = fs::read_to_string(&self.log)
                && !log.is_empty()
            {
                return log;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("synthetic Steam Runtime produced no launch log");
    }
}
