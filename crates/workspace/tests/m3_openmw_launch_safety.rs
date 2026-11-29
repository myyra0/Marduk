#![cfg(target_os = "linux")]

mod support;

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use marduk_workspace::{Code, OpenMwConfigBindRequest, OpenMwLaunchRequest};
use serde_json::json;
use support::{Fixture, canonical_id, ok};

const GAME: &str = "morrowind_openmw";
const CONFIG: &[u8] = b"# bound config\n";
// The script is a native source file for the interpreter, not a native program.
// It reports its pid and exits at once, so the launch route has a program whose
// exit a leftover child would expose as a zombie.
const QUICK: &[u8] = br#"#!/bin/sh
base=${0%/*}
printf '%s' "$$" > "$base/pid.tmp"
/bin/mv -- "$base/pid.tmp" "$base/pid"
exit 0
"#;

struct Launch {
    fixture: Fixture,
    request: OpenMwLaunchRequest,
}

impl Launch {
    fn new(program: &[u8], mode: u32) -> Self {
        let mut fixture = Fixture::new();
        let root = fixture.temp.path().join("Morrowind");
        fs::create_dir_all(root.join("Data Files")).unwrap();
        fs::write(root.join("Morrowind.exe"), b"inert admission marker").unwrap();
        let installation_id = register(&mut fixture, &root);

        let config = fixture
            .temp
            .path()
            .join("Morrowind profile")
            .join("openmw.cfg");
        fs::create_dir(config.parent().unwrap()).unwrap();
        fs::write(&config, CONFIG).unwrap();
        let executable = fixture.temp.path().join("fake OpenMW");
        fs::write(&executable, program).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(mode)).unwrap();

        let mut launch = Self {
            fixture,
            request: OpenMwLaunchRequest {
                installation_id,
                executable,
            },
        };
        launch.bind(config);
        launch
    }

    fn bind(&mut self, destination: PathBuf) {
        let workspace = &mut self.fixture.workspace;
        let preview = workspace
            .openmw_config_bind_preview(OpenMwConfigBindRequest {
                installation_id: self.request.installation_id,
                destination,
            })
            .unwrap();
        workspace.openmw_config_bind_apply(preview).unwrap();
    }

    fn preview_result(&mut self) -> Result<marduk_workspace::OpenMwLaunchPreview, Code> {
        self.fixture
            .workspace
            .openmw_launch_preview(self.request.clone())
    }

    #[track_caller]
    fn assert_not_spawned(&self) {
        // A mistakenly started fake can appear after the API call returns.
        thread::sleep(Duration::from_millis(150));
        assert!(
            !self.fixture.temp.path().join("pid").exists(),
            "the fake ran"
        );
    }
}

fn register(fixture: &mut Fixture, root: &Path) -> u64 {
    let status = ok(
        &mut fixture.workspace,
        "setup",
        json!({ "gameKey": GAME, "gameDir": root }),
    );
    canonical_id(status["installation"]["id"].as_str().unwrap())
}

#[test]
fn preview_refuses_a_file_the_effective_user_cannot_execute() {
    // Root bypasses the permission bits, so this mode cannot express the
    // condition; the CI runners and ordinary users are non-root.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let mut launch = Launch::new(QUICK, 0o641);
    let metadata = fs::metadata(&launch.request.executable).unwrap();
    assert_eq!(
        metadata.permissions().mode() & 0o777,
        0o641,
        "the fixture mode is the witness"
    );
    assert_eq!(
        metadata.permissions().mode() & 0o100,
        0,
        "the owner has no execute bit while another class does"
    );
    assert_eq!(
        launch.preview_result().err(),
        Some(Code::MissingPrerequisite)
    );
    launch.assert_not_spawned();
}

#[test]
fn preview_refuses_a_script_without_a_native_program_permission() {
    // The Linux analogue of the Windows `.exe` shape: a shebang script the
    // effective user cannot execute is not a native program.
    let mut launch = Launch::new(QUICK, 0o600);
    assert_eq!(
        launch.preview_result().err(),
        Some(Code::MissingPrerequisite)
    );
    launch.assert_not_spawned();
}

#[test]
fn launch_apply_returns_a_pid_and_leaves_no_zombie() {
    let mut launch = Launch::new(QUICK, 0o700);
    let preview = launch.preview_result().expect("launch preview");
    let started = launch
        .fixture
        .workspace
        .openmw_launch_apply(preview)
        .expect("launch apply");
    assert!(started.started);
    assert!(started.pid > 0);

    let pid_file = launch.fixture.temp.path().join("pid");
    let deadline = Instant::now() + Duration::from_secs(5);
    let reported = loop {
        match fs::read_to_string(&pid_file) {
            Ok(reported) => break reported,
            Err(error) if error.kind() == ErrorKind::NotFound && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("the fake did not report its pid: {error}"),
        }
    };
    assert_eq!(
        reported,
        started.pid.to_string(),
        "Apply reports the pid of the program it started"
    );

    // The program is not Marduk's child: it is reparented and its entry leaves
    // /proc once the reaper has collected it. A zombie is terminal, so stop
    // waiting when the scan sees one.
    let exit_deadline = Instant::now() + Duration::from_secs(5);
    let program = format!("/proc/{}", started.pid);
    while Path::new(&program).exists()
        && !zombie_children(std::process::id()).contains(&started.pid)
        && Instant::now() < exit_deadline
    {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        zombie_children(std::process::id()),
        Vec::<u32>::new(),
        "Marduk accumulated a zombie child"
    );
    assert!(
        !Path::new(&program).exists(),
        "the started program is still present"
    );
}

/// Direct child processes of `parent` whose state is `Z`.
fn zombie_children(parent: u32) -> Vec<u32> {
    let mut zombies = Vec::new();
    let entries = fs::read_dir("/proc").expect("read /proc");
    for entry in entries.flatten() {
        let Some(process) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{process}/stat")) else {
            continue;
        };
        // The command name may contain spaces and parentheses; the fields
        // after the last `)` are the state and the parent pid.
        let Some((_, rest)) = stat.rsplit_once(')') else {
            continue;
        };
        let mut fields = rest.split_whitespace();
        let state = fields.next().unwrap_or_default();
        let owner = fields.next().and_then(|field| field.parse::<u32>().ok());
        if state == "Z" && owner == Some(parent) {
            zombies.push(process);
        }
    }
    zombies
}
