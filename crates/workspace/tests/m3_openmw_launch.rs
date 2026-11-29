#![cfg(target_os = "linux")]

mod support;

use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::{ffi::OsStringExt, fs::PermissionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use marduk_workspace::{
    Code, ConfigBindRequest, ConfigProjectPreview, ConfigProjectRequest, ExternalLaunchPreview,
    ExternalLaunchRequest, ExternalPlayError,
};
use serde_json::json;
use support::{Fixture, canonical_id, ok};

const GAME: &str = "morrowind_openmw";
const CONFIG: &[u8] = b"# bound config\n";
// The shebang belongs to the fake, not to the launch route. Record even a
// wrong cwd beside the executable. The timeout makes a waiting Apply fail
// without stranding the test, and the parent's release lets the fake exit.
const FAKE: &[u8] = br#"#!/bin/sh
base=${0%/*}
printf '%s\000' "$0" "$@" "$(pwd -P)" "$$" "${HOME-}" > "$base/argv.tmp"
/bin/mv -- "$base/argv.tmp" "$base/argv"
i=0
while [ "$i" -lt 100 ]; do
    [ ! -e "$base/release" ] || exit 0
    /bin/sleep 0.05
    i=$((i + 1))
done
: > "$base/timed-out"
# inert fake
"#;

struct Launch {
    fixture: Fixture,
    root: PathBuf,
    config: PathBuf,
    profile_id: u64,
    request: ExternalLaunchRequest,
}

impl Launch {
    fn new(bound: bool) -> Self {
        let mut fixture = Fixture::new();
        let root = fixture.temp.path().join("Morrowind");
        fs::create_dir_all(root.join("Data Files")).unwrap();
        fs::write(root.join("Morrowind.exe"), b"inert admission marker").unwrap();
        let (installation_id, profile_id) = register(&mut fixture, &root);

        let config = fixture
            .temp
            .path()
            .join(OsString::from_vec(b"Profile ; & ' \xff".to_vec()))
            .join("openmw.cfg");
        fs::create_dir(config.parent().unwrap()).unwrap();
        fs::write(&config, CONFIG).unwrap();
        let executable = fixture.temp.path().join("fake OpenMW");
        fs::write(&executable, FAKE).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();

        let mut launch = Self {
            fixture,
            root,
            config,
            profile_id,
            request: ExternalLaunchRequest {
                installation_id,
                executable,
            },
        };
        if bound {
            launch.bind(launch.config.clone());
        }
        launch
    }

    fn bind(&mut self, destination: PathBuf) {
        let workspace = &mut self.fixture.workspace;
        let preview = workspace
            .config_bind_preview(ConfigBindRequest {
                installation_id: self.request.installation_id,
                destination,
            })
            .unwrap();
        workspace.config_bind_apply(preview).unwrap();
    }

    fn preview_result(&mut self) -> Result<ExternalLaunchPreview, Code> {
        self.fixture
            .workspace
            .external_launch_preview(self.request.clone())
    }

    #[track_caller]
    fn preview(&mut self) -> ExternalLaunchPreview {
        let preview = self.preview_result();
        assert!(preview.is_ok(), "launch preview refused: {preview:?}");
        preview.unwrap()
    }

    #[track_caller]
    fn project_preview(&mut self) -> ConfigProjectPreview {
        let preview = self
            .fixture
            .workspace
            .config_project_preview(ConfigProjectRequest {
                installation_id: self.request.installation_id,
                profile_id: self.profile_id,
                fallback_archives: None,
            });
        assert!(preview.is_ok(), "projection preview refused: {preview:?}");
        preview.unwrap()
    }

    fn cwd(&self) -> &Path {
        self.config.parent().unwrap()
    }

    fn expected_argv(&self) -> [OsString; 5] {
        [
            self.request.executable.clone().into_os_string(),
            "--replace".into(),
            "config".into(),
            "--config".into(),
            self.cwd().as_os_str().to_owned(),
        ]
    }

    #[track_caller]
    fn assert_not_spawned(&self) {
        // A mistakenly detached fake can start after the API call returns.
        thread::sleep(Duration::from_millis(150));
        for name in ["argv.tmp", "argv"] {
            assert!(
                !self.fixture.temp.path().join(name).exists(),
                "the fake ran: {name}"
            );
        }
    }
}

fn register(fixture: &mut Fixture, root: &Path) -> (u64, u64) {
    let status = ok(
        &mut fixture.workspace,
        "setup",
        json!({ "gameKey": GAME, "gameDir": root }),
    );
    (
        canonical_id(status["installation"]["id"].as_str().unwrap()),
        canonical_id(status["profile"]["id"].as_str().unwrap()),
    )
}

#[test]
fn launch_preview_builds_the_documented_argv_without_spawning() {
    let mut launch = Launch::new(true);
    let preview = launch.preview();
    assert_eq!(preview.argv(), launch.expected_argv());
    assert_eq!(preview.working_directory(), launch.cwd());
    assert!(preview.environment().is_empty());
    launch.assert_not_spawned();
}

#[test]
fn launch_apply_spawns_with_the_reviewed_argv_and_cwd() {
    let mut launch = Launch::new(true);
    let preview = launch.preview();
    // A normal config save can replace the file inside the bound directory.
    let saved = launch.config.with_extension("new");
    fs::write(&saved, b"# saved after review\n").unwrap();
    fs::rename(saved, &launch.config).unwrap();
    let applied = launch.fixture.workspace.external_launch_apply(preview);
    assert!(applied.is_ok(), "launch apply refused: {applied:?}");
    let applied = applied.unwrap();
    let base = launch.fixture.temp.path();
    fs::write(base.join("release"), []).unwrap();
    assert!(applied.started);
    assert!(applied.pid > 0);
    assert!(
        !base.join("timed-out").exists(),
        "Apply waited for the fake"
    );

    let expected: Vec<u8> = launch
        .expected_argv()
        .into_iter()
        .chain([
            launch.cwd().as_os_str().to_owned(),
            applied.pid.to_string().into(),
            std::env::var_os("HOME").unwrap_or_default(),
        ])
        .flat_map(|arg| arg.into_vec().into_iter().chain([0]))
        .collect();
    let marker = base.join("argv");
    let deadline = Instant::now() + Duration::from_secs(5);
    let observed = loop {
        match fs::read(&marker) {
            Ok(bytes) => break bytes,
            Err(error) if error.kind() == ErrorKind::NotFound && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("fake did not report argv and cwd: {error}"),
        }
    };
    assert_eq!(observed, expected, "argv, cwd, pid and inherited HOME");

    let mut invalid = Launch::new(true);
    fs::write(&invalid.request.executable, b"#!/nonexistent/interpreter\n").unwrap();
    let preview = invalid.preview();
    assert_eq!(
        invalid.fixture.workspace.external_launch_apply(preview),
        Err(Code::Io)
    );
}

#[test]
fn launch_apply_refuses_a_changed_executable_or_binding() {
    type Change = (&'static str, fn(&mut Launch));
    let changes: [Change; 8] = [
        ("same-length executable edit", |launch| {
            let mut bytes = FAKE.to_vec();
            let i = bytes.len() - 2;
            bytes[i] = b'!';
            fs::write(&launch.request.executable, bytes).unwrap();
        }),
        ("identical executable at a new inode", |launch| {
            let executable = &launch.request.executable;
            let replacement = executable.with_extension("new");
            fs::copy(executable, &replacement).unwrap();
            fs::rename(replacement, executable).unwrap();
        }),
        ("executable permission removed", |launch| {
            fs::set_permissions(
                &launch.request.executable,
                fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }),
        (
            "config rebound while the old file remains valid",
            |launch| {
                let other = launch.fixture.temp.path().join("other config");
                fs::create_dir(&other).unwrap();
                let destination = other.join("openmw.cfg");
                fs::write(&destination, CONFIG).unwrap();
                launch.bind(destination);
            },
        ),
        ("identical config in a substituted parent", |launch| {
            let cwd = launch.cwd();
            fs::rename(cwd, cwd.with_file_name("retired config")).unwrap();
            fs::create_dir(cwd).unwrap();
            fs::write(&launch.config, CONFIG).unwrap();
        }),
        ("bound config disappeared", |launch| {
            fs::remove_file(&launch.config).unwrap();
        }),
        ("Data Files replaced", |launch| {
            let data = launch.root.join("Data Files");
            fs::rename(&data, launch.root.join("retired data")).unwrap();
            fs::create_dir(&data).unwrap();
        }),
        ("same installation registered at a new path", |launch| {
            let moved = launch.root.with_file_name("moved Morrowind");
            fs::rename(&launch.root, &moved).unwrap();
            assert_eq!(
                register(&mut launch.fixture, &moved).0,
                launch.request.installation_id
            );
        }),
    ];
    for (reason, change) in changes {
        let mut launch = Launch::new(true);
        let preview = launch.preview();
        change(&mut launch);
        assert_eq!(
            launch.fixture.workspace.external_launch_apply(preview),
            Err(Code::StalePlan),
            "{reason}"
        );
        launch.assert_not_spawned();
    }
}

#[test]
fn launch_refuses_an_unbound_or_non_openmw_installation() {
    let mut launch = Launch::new(false);
    let unbound = launch.preview_result().err();
    let status = ok(
        &mut launch.fixture.workspace,
        "setup",
        json!({ "gameDir": launch.fixture.game }),
    );
    launch.request.installation_id = canonical_id(status["installation"]["id"].as_str().unwrap());
    let other_game = launch.preview_result().err();
    assert_eq!(
        (unbound, other_game),
        (
            Some(Code::MissingPrerequisite),
            Some(Code::UnsupportedTarget)
        )
    );
    launch.assert_not_spawned();
}

#[test]
fn play_apply_rechecks_the_executable_before_writing_the_config() {
    let mut launch = Launch::new(true);
    let project = launch.project_preview();
    let review = launch.preview();
    let before = fs::read(&launch.config).unwrap();
    let history = |launch: &Launch| {
        let mut names: Vec<_> = fs::read_dir(launch.cwd())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let before_history = history(&launch);

    // The engine is replaced after both reviews, before Apply.
    let replacement = launch.request.executable.with_extension("new");
    fs::write(&replacement, b"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&replacement, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(&replacement, &launch.request.executable).unwrap();

    assert_eq!(
        launch
            .fixture
            .workspace
            .external_play_apply(project, review),
        Err(ExternalPlayError::Refused(Code::StalePlan))
    );
    launch.assert_not_spawned();
    assert_eq!(fs::read(&launch.config).unwrap(), before);
    assert_eq!(
        history(&launch),
        before_history,
        "a stale launch must not leave a retained config sibling"
    );
}

#[test]
fn launch_refuses_a_non_executable_file() {
    let mut launch = Launch::new(true);
    let file = launch.request.executable.clone();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let non_executable = launch.preview_result().err();
    fs::remove_file(file).unwrap();
    let absent = launch.preview_result().err();
    launch.request.executable = "openmw".into();
    let relative = launch.preview_result().err();
    assert_eq!(
        (non_executable, absent, relative),
        (
            Some(Code::MissingPrerequisite),
            Some(Code::MissingPrerequisite),
            Some(Code::InvalidPath)
        )
    );
    launch.assert_not_spawned();
}
