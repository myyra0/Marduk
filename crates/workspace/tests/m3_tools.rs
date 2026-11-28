//! Y03 first local tool: an inert positional xEdit-style fixture.
//!
//! The route reviews one absolute local executable, an exact argv/cwd/env, one
//! reviewed Data marker and one generated-output destination. Preview writes
//! nothing. Apply stages a private Data view, runs the tool once, rechecks every
//! identity and promotes only the named artifact through checked effects. A
//! missing binary, a stale executable or profile, a nonzero exit, a successful
//! exit without the artifact, an occupied destination or a live process group
//! after the direct child exits all refuse publication.
//!
//! The pinned Linux run is the witness. The native Windows participant
//! observation is not qualified in this slice and is recorded separately.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use support::{Fixture, code, expect_error, expect_ok, read, sha256_hex};

mod support;

const MARKER: &str = "tool-input.txt";
const INPUT: &[u8] = b"reviewed input\n";
const ARTIFACT: &str = "xedit-output.esp";
const PATH: &str = "/usr/local/bin:/usr/bin:/bin";

struct Tool {
    fixture: Fixture,
    installation: String,
    profile: String,
    revision: String,
}

impl Tool {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let status = expect_ok(fixture.send(
            "setup",
            json!({ "gameDir": fixture.game.to_str().unwrap() }),
        ));
        fs::write(fixture.game.join("Data").join(MARKER), INPUT).unwrap();
        Self {
            installation: status["installation"]["id"].as_str().unwrap().to_owned(),
            profile: status["profile"]["id"].as_str().unwrap().to_owned(),
            revision: status["profile"]["revision"].as_str().unwrap().to_owned(),
            fixture,
        }
    }

    fn marker(&self) -> PathBuf {
        self.fixture.game.join("Data").join(MARKER)
    }

    fn data_root(&self) -> PathBuf {
        self.fixture.game.join("Data")
    }

    fn output(&self, destination: &str) -> PathBuf {
        self.fixture
            .app
            .join("generated")
            .join(destination)
            .join(ARTIFACT)
    }

    fn args(&self, executable: &Path, mode: &str, destination: &str, conflict: &str) -> Value {
        json!({
            "installationId": self.installation,
            "atRevision": self.revision,
            "executable": executable,
            "mode": mode,
            "marker": MARKER,
            "destination": destination,
            "conflict": conflict,
        })
    }

    fn preview(
        &mut self,
        executable: &Path,
        mode: &str,
        destination: &str,
        conflict: &str,
    ) -> Value {
        let args = self.args(executable, mode, destination, conflict);
        expect_ok(self.fixture.send("tool_preview", args))
    }

    fn apply(&mut self, plan: &Value) -> Value {
        let args = json!({
            "installationId": self.installation,
            "planId": plan["planId"],
        });
        expect_ok(self.fixture.send("tool_apply", args))
    }

    fn apply_error(&mut self, plan: &Value) -> Value {
        let args = json!({
            "installationId": self.installation,
            "planId": plan["planId"],
        });
        expect_error(self.fixture.send("tool_apply", args))
    }
}

/// Write one inert fixture named `xedit-inert`. The body reads the reviewed
/// marker from the Data view named by `-d:` and writes fixed-prefix bytes.
fn executable(directory: &Path, prefix: &str, trailer: &str) -> PathBuf {
    fs::create_dir_all(directory).unwrap();
    let path = directory.join("xedit-inert");
    let body = format!(
        r#"#!/bin/sh
data=""
for arg in "$@"; do
  case "$arg" in
    -d:*) data="${{arg#-d:}}" ;;
  esac
done
[ -n "$data" ] || exit 9
printf '{prefix}:' > "$data/xedit-output.esp"
cat "$data/tool-input.txt" >> "$data/xedit-output.esp"
printf 'unreviewed' > "$data/extra.bin"
{trailer}
"#
    );
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn generated(prefix: &str) -> Vec<u8> {
    let mut bytes = format!("{prefix}:").into_bytes();
    bytes.extend_from_slice(INPUT);
    bytes
}

#[test]
fn missing_tool_is_a_prerequisite_not_a_download() {
    let mut tool = Tool::new();
    let missing = tool.fixture.temp.path().join("tools/missing/xedit-inert");
    // A same-named executable elsewhere is never a substitute.
    let other = executable(&tool.fixture.temp.path().join("tools/other"), "other", "");
    assert!(other.is_file());

    let args = tool.args(&missing, "interactive", "Missing", "refuse");
    let error = expect_error(tool.fixture.send("tool_preview", args));
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    assert!(!tool.output("Missing").exists());
    assert!(
        !tool.fixture.app.join("generated").exists(),
        "preview writes no generated output"
    );
    assert_eq!(read(&tool.marker()), INPUT);
    assert!(
        !missing.exists(),
        "a missing prerequisite is never created, downloaded or installed"
    );
}

#[test]
fn success_without_required_output_is_a_failure() {
    let mut tool = Tool::new();
    let path = executable(
        &tool.fixture.temp.path().join("tools/silent"),
        "silent",
        "exit 0",
    );
    // The fixture reads the marker but writes no artifact.
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();

    let plan = tool.preview(&path, "interactive", "Silent", "refuse");
    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "ToolFailed", "{error}");
    assert!(
        !tool.output("Silent").exists(),
        "zero exit is not success without the reviewed artifact"
    );
    assert_eq!(read(&tool.marker()), INPUT);
}

#[test]
fn nonzero_tool_exit_is_a_typed_failure() {
    let mut tool = Tool::new();
    let path = executable(
        &tool.fixture.temp.path().join("tools/failing"),
        "failing",
        "exit 7",
    );
    let plan = tool.preview(&path, "interactive", "Failing", "refuse");
    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "ToolFailed", "{error}");
    assert!(
        !tool.output("Failing").exists(),
        "a failed tool publishes nothing even when it wrote bytes"
    );
    assert_eq!(read(&tool.marker()), INPUT);
}

#[test]
fn tool_output_promotes_only_reviewed_generated_bytes() {
    let mut tool = Tool::new();
    let path = executable(
        &tool.fixture.temp.path().join("tools/reviewed"),
        "reviewed",
        "",
    );
    let executable_before = read(&path);
    let sibling = tool
        .fixture
        .app
        .join("generated")
        .join("Other")
        .join(ARTIFACT);
    fs::create_dir_all(sibling.parent().unwrap()).unwrap();
    fs::write(&sibling, b"other generated output").unwrap();

    let plan = tool.preview(&path, "interactive", "Generated", "refuse");
    assert_eq!(plan["artifact"], json!(ARTIFACT));
    assert_eq!(plan["collision"], json!("clear"));
    assert_eq!(
        plan["outputRoot"],
        json!(tool.fixture.app.join("generated/Generated"))
    );
    assert_eq!(plan["dataRoot"], json!(tool.data_root()));
    let staging = plan["stagingData"].as_str().unwrap().to_owned();
    assert!(
        !Path::new(&staging).exists(),
        "preview creates no staging view"
    );

    let applied = tool.apply(&plan);
    assert_eq!(tool.output("Generated").exists(), true);
    assert_eq!(read(&tool.output("Generated")), generated("reviewed"));
    assert_eq!(applied["sha256"], json!(sha256_hex(&generated("reviewed"))));
    assert_eq!(applied["len"], json!(generated("reviewed").len()));
    assert_eq!(applied["artifact"], json!(ARTIFACT));
    assert_eq!(applied["stagingRemoved"], json!(true));
    // Only the reviewed artifact is promoted; the tool's other writes stay in
    // the discarded private view.
    let published: Vec<_> = fs::read_dir(tool.fixture.app.join("generated/Generated"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(published, [std::ffi::OsString::from(ARTIFACT)]);
    assert_eq!(read(&sibling), b"other generated output");
    assert_eq!(read(&tool.marker()), INPUT);
    assert_eq!(read(&path), executable_before);

    // An occupied destination without an explicit replace choice refuses
    // before a new plan exists.
    let args = tool.args(&path, "interactive", "Generated", "refuse");
    let error = expect_error(tool.fixture.send("tool_preview", args));
    assert_eq!(code(&error), "TargetCollision", "{error}");

    // Replace is a separate reviewed choice.
    fs::write(tool.output("Generated"), b"displaced").unwrap();
    let plan = tool.preview(&path, "interactive", "Generated", "replace");
    assert_eq!(plan["collision"], json!("replace"));
    tool.apply(&plan);
    assert_eq!(read(&tool.output("Generated")), generated("reviewed"));
}

#[test]
fn same_name_binary_and_lookalike_profile_are_not_substituted() {
    let mut tool = Tool::new();
    let first = executable(&tool.fixture.temp.path().join("tools/first"), "first", "");
    let second = executable(&tool.fixture.temp.path().join("tools/second"), "second", "");
    assert_eq!(first.file_name(), second.file_name());

    let plan = tool.preview(&first, "interactive", "Identity", "refuse");
    assert_eq!(plan["executable"], json!(first));
    tool.apply(&plan);
    assert_eq!(read(&tool.output("Identity")), generated("first"));

    // The reviewed path is re-read: a same-path binary whose bytes changed is a
    // stale plan, never the new binary.
    let plan = tool.preview(&first, "interactive", "Stale", "refuse");
    executable(&tool.fixture.temp.path().join("tools/first"), "changed", "");
    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(!tool.output("Stale").exists());

    // A byte-identical copied profile is still a different profile.
    let plan = tool.preview(&first, "interactive", "Lookalike", "refuse");
    let copied = expect_ok(tool.fixture.send(
        "copy_profile",
        json!({ "profileId": tool.profile, "name": "Lookalike" }),
    ));
    let copy = copied["profile"]["id"].as_str().unwrap().to_owned();
    expect_ok(tool.fixture.send(
        "select_profile",
        json!({ "installationId": tool.installation, "profileId": copy }),
    ));
    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(!tool.output("Lookalike").exists());
}

#[test]
fn argv_cwd_env_are_exact_for_both_routes() {
    let mut tool = Tool::new();
    let path = executable(&tool.fixture.temp.path().join("tools/argv"), "argv", "");
    let expected_environment = json!([{ "name": "PATH", "value": PATH }]);

    let interactive = tool.preview(&path, "interactive", "Interactive", "refuse");
    let staging = interactive["stagingData"].as_str().unwrap();
    assert_eq!(
        interactive["argv"],
        json!([path.to_str().unwrap(), format!("-d:{staging}")])
    );
    assert_eq!(
        interactive["workingDirectory"],
        json!(path.parent().unwrap())
    );
    assert_eq!(interactive["environment"], expected_environment);
    assert_eq!(interactive["mode"], json!("interactive"));
    assert_eq!(interactive["executable"], json!(path));
    assert_eq!(
        interactive["executableSha256"],
        json!(sha256_hex(&read(&path)))
    );
    assert_eq!(interactive["marker"], json!(MARKER));
    assert_eq!(interactive["profileId"], json!(tool.profile));
    assert_eq!(interactive["at"], json!(tool.revision));

    let batch = tool.preview(&path, "quickautoclean_all", "Batch", "refuse");
    let staging = batch["stagingData"].as_str().unwrap();
    assert_eq!(
        batch["argv"],
        json!([
            path.to_str().unwrap(),
            "-quickautoclean",
            format!("-d:{staging}"),
            "-autoload",
            "-autoexit",
        ])
    );

    let applied = tool.apply(&interactive);
    assert_eq!(applied["argv"], interactive["argv"]);
    assert_eq!(applied["workingDirectory"], interactive["workingDirectory"]);
    assert_eq!(applied["environment"], interactive["environment"]);
    assert_eq!(applied["executable"], interactive["executable"]);
    assert_eq!(applied["executableSha256"], interactive["executableSha256"]);
}

#[test]
fn tool_child_outliving_parent_blocks_promotion() {
    let mut tool = Tool::new();
    let path = executable(
        &tool.fixture.temp.path().join("tools/lingering"),
        "lingering",
        "(sleep 1) &\nexit 0",
    );
    let plan = tool.preview(&path, "interactive", "Lingering", "refuse");
    let staging = plan["stagingData"].as_str().unwrap().to_owned();
    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "ToolFailed", "{error}");
    assert!(
        !tool.output("Lingering").exists(),
        "a live child keeps its output unpromoted"
    );
    assert!(
        Path::new(&staging).join(ARTIFACT).exists(),
        "a zero exit still retains the private view while its group is alive"
    );
    assert_eq!(read(&tool.marker()), INPUT);
    // Let the fixture's child exit before the temporary tree is removed.
    std::thread::sleep(Duration::from_millis(1_500));
}

#[test]
fn hard_linked_executable_is_accepted() {
    let mut tool = Tool::new();
    let source = executable(&tool.fixture.temp.path().join("tools/linked"), "linked", "");
    let picked = tool.fixture.temp.path().join("picked/xedit-inert");
    fs::create_dir_all(picked.parent().unwrap()).unwrap();
    fs::hard_link(&source, &picked).unwrap();
    assert!(
        fs::metadata(&picked).unwrap().nlink() > 1,
        "the picked executable shares its inode"
    );

    let plan = tool.preview(&picked, "interactive", "Linked", "refuse");
    assert_eq!(plan["executable"], json!(picked));
    assert_eq!(plan["executableSha256"], json!(sha256_hex(&read(&picked))));
    tool.apply(&plan);
    assert_eq!(read(&tool.output("Linked")), generated("linked"));
    assert_eq!(read(&tool.marker()), INPUT);
}

#[test]
fn hard_linked_marker_is_accepted() {
    let mut tool = Tool::new();
    let linked = tool.fixture.temp.path().join("marker-link.txt");
    fs::hard_link(tool.marker(), &linked).unwrap();
    assert!(fs::metadata(&linked).unwrap().nlink() > 1);

    let path = executable(&tool.fixture.temp.path().join("tools/marker"), "marker", "");
    let plan = tool.preview(&path, "interactive", "Marker", "refuse");
    tool.apply(&plan);
    assert_eq!(read(&tool.output("Marker")), generated("marker"));
}

#[test]
fn nonzero_exit_with_a_lingering_child_retains_staging() {
    let mut tool = Tool::new();
    let path = executable(
        &tool.fixture.temp.path().join("tools/lingering-fail"),
        "lingering-fail",
        "(sleep 1) &\nexit 7",
    );
    let plan = tool.preview(&path, "interactive", "LingeringFail", "refuse");
    let staging = plan["stagingData"].as_str().unwrap().to_owned();
    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "ToolFailed", "{error}");
    assert!(
        !tool.output("LingeringFail").exists(),
        "a nonzero exit with a live child promotes nothing"
    );
    assert!(
        Path::new(&staging).join(ARTIFACT).exists(),
        "the private view is retained while a started tree is still alive"
    );
    assert_eq!(read(&tool.marker()), INPUT);
    // Let the fixture's child exit before the temporary tree is removed.
    std::thread::sleep(Duration::from_millis(1_500));
}

#[test]
fn marker_named_like_the_artifact_cannot_be_published() {
    let mut tool = Tool::new();
    let reserved = tool.fixture.game.join("Data").join(ARTIFACT);
    fs::write(&reserved, b"staged input\n").unwrap();
    let path = executable(
        &tool.fixture.temp.path().join("tools/reserved"),
        "reserved",
        "",
    );

    let args = json!({
        "installationId": tool.installation,
        "atRevision": tool.revision,
        "executable": path,
        "mode": "interactive",
        "marker": ARTIFACT,
        "destination": "Reserved",
        "conflict": "refuse",
    });
    let error = expect_error(tool.fixture.send("tool_preview", args));
    assert_eq!(code(&error), "InvalidName", "{error}");
    assert!(
        !tool.fixture.app.join("generated").exists(),
        "preview writes no generated output"
    );
    assert_eq!(read(&reserved), b"staged input\n");
    assert_eq!(read(&tool.marker()), INPUT);
}

#[test]
fn lowercase_data_root_spelling_is_used_for_review_and_apply() {
    let mut fixture = Fixture::new();
    fs::rename(fixture.game.join("Data"), fixture.game.join("data")).unwrap();
    let status = expect_ok(fixture.send(
        "setup",
        json!({ "gameDir": fixture.game.to_str().unwrap() }),
    ));
    let data_root = fixture.game.join("data");
    fs::write(data_root.join(MARKER), INPUT).unwrap();
    let installation = status["installation"]["id"].as_str().unwrap().to_owned();
    let revision = status["profile"]["revision"].as_str().unwrap().to_owned();
    let path = executable(&fixture.temp.path().join("tools/lowercase"), "lower", "");

    let args = json!({
        "installationId": installation,
        "atRevision": revision,
        "executable": path,
        "mode": "interactive",
        "marker": MARKER,
        "destination": "Lowercase",
        "conflict": "refuse",
    });
    let plan = expect_ok(fixture.send("tool_preview", args));
    assert_eq!(plan["dataRoot"], json!(data_root));
    let staging = plan["stagingData"].as_str().unwrap();
    assert_eq!(Path::new(staging).file_name().unwrap(), "data");

    let applied = expect_ok(fixture.send(
        "tool_apply",
        json!({ "installationId": installation, "planId": plan["planId"] }),
    ));
    assert_eq!(applied["dataRoot"], json!(data_root));
    assert_eq!(
        read(&fixture.app.join("generated/Lowercase").join(ARTIFACT)),
        generated("lower")
    );
    assert_eq!(read(&data_root.join(MARKER)), INPUT);
}

#[test]
fn ambiguous_data_spelling_is_a_prerequisite_at_preview() {
    let mut tool = Tool::new();
    // A case-insensitive cognate with a different identity is not the bound
    // Data directory. The platform binding refuses the pair, so Preview must
    // refuse instead of issuing a plan that Apply later rejects as stale.
    fs::create_dir(tool.fixture.game.join("data")).unwrap();
    let path = executable(
        &tool.fixture.temp.path().join("tools/ambiguous-data"),
        "ambiguous",
        "",
    );

    let args = tool.args(&path, "interactive", "Ambiguous", "refuse");
    let error = expect_error(tool.fixture.send("tool_preview", args));
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    assert!(
        !tool.fixture.app.join("generated").exists(),
        "preview writes no generated output"
    );
    assert!(
        !tool.fixture.app.join("tools").exists(),
        "preview creates no staging view"
    );
    assert_eq!(read(&tool.marker()), INPUT);
    assert!(
        tool.fixture
            .game
            .join("data")
            .read_dir()
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn missing_data_root_entry_is_a_prerequisite() {
    let mut tool = Tool::new();
    fs::rename(
        tool.fixture.game.join("Data"),
        tool.fixture.game.join("Renamed"),
    )
    .unwrap();
    let path = executable(
        &tool.fixture.temp.path().join("tools/missing-data"),
        "md",
        "",
    );

    let args = tool.args(&path, "interactive", "NoData", "refuse");
    let error = expect_error(tool.fixture.send("tool_preview", args));
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    assert!(!tool.fixture.app.join("generated").exists());
}

#[test]
fn marker_changed_between_preview_and_apply_is_stale() {
    let mut tool = Tool::new();
    let path = executable(&tool.fixture.temp.path().join("tools/marker"), "marker", "");
    let plan = tool.preview(&path, "interactive", "ChangedMarker", "refuse");
    fs::write(tool.marker(), b"changed input\n").unwrap();

    let error = tool.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(
        !tool.output("ChangedMarker").exists(),
        "a changed reviewed marker publishes nothing"
    );
}

#[test]
fn setgid_executable_is_a_prerequisite() {
    let mut tool = Tool::new();
    let setgid = executable(&tool.fixture.temp.path().join("tools/setgid"), "setgid", "");
    fs::set_permissions(&setgid, fs::Permissions::from_mode(0o2755)).unwrap();
    let error = tool.fixture.send(
        "tool_preview",
        tool.args(&setgid, "interactive", "Setgid", "refuse"),
    );
    assert_eq!(code(&expect_error(error)), "MissingPrerequisite");
    assert!(!tool.fixture.app.join("generated").exists());
}

#[test]
fn reviewed_paths_must_be_absolute_and_single_component() {
    let mut tool = Tool::new();
    let path = executable(&tool.fixture.temp.path().join("tools/paths"), "paths", "");

    let relative = tool.args(
        Path::new("tools/paths/xedit-inert"),
        "interactive",
        "Rel",
        "refuse",
    );
    let error = expect_error(tool.fixture.send("tool_preview", relative));
    assert_eq!(code(&error), "InvalidPath", "{error}");

    for destination in ["../x", "a/b"] {
        let args = tool.args(&path, "interactive", destination, "refuse");
        let error = expect_error(tool.fixture.send("tool_preview", args));
        assert_eq!(code(&error), "InvalidName", "{error} for {destination:?}");
    }
    assert!(!tool.fixture.app.join("generated").exists());
}

#[test]
fn missing_non_regular_and_setuid_executables_are_prerequisites() {
    let mut tool = Tool::new();
    let directory = tool.fixture.temp.path().join("tools/not-a-file");
    fs::create_dir_all(directory.join("xedit-inert")).unwrap();
    let error = tool.fixture.send(
        "tool_preview",
        tool.args(
            &directory.join("xedit-inert"),
            "interactive",
            "Directory",
            "refuse",
        ),
    );
    assert_eq!(code(&expect_error(error)), "MissingPrerequisite");

    let plain = executable(&tool.fixture.temp.path().join("tools/plain"), "plain", "");
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o644)).unwrap();
    let error = tool.fixture.send(
        "tool_preview",
        tool.args(&plain, "interactive", "Plain", "refuse"),
    );
    assert_eq!(code(&expect_error(error)), "MissingPrerequisite");

    let setuid = executable(&tool.fixture.temp.path().join("tools/setuid"), "setuid", "");
    fs::set_permissions(&setuid, fs::Permissions::from_mode(0o4755)).unwrap();
    let error = tool.fixture.send(
        "tool_preview",
        tool.args(&setuid, "interactive", "Setuid", "refuse"),
    );
    assert_eq!(code(&expect_error(error)), "MissingPrerequisite");
    assert!(!tool.fixture.app.join("generated").exists());
}
