//! Frozen end-to-end oracle for `marduk headless`.
//!
//! Every witness here is a real child process: the built CLI is spawned with
//! piped stdin/stdout/stderr and the fixture catalog from [`support`]. The
//! direct-CLI comparison uses the same fixture shape and the same wire bytes,
//! so the two frontends cannot drift without failing here.
//!
//! The framing limits are pinned as literals, not imported from the server:
//! the oracle must not move when an implementation constant moves.

#![cfg(unix)]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};
use support::{Fixture, envelope};
use zip_fixture::{ClassicZip, Record};

/// Largest request frame, including its newline (A02).
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Deepest accepted container nesting, with the envelope object at depth 1.
const MAX_JSON_DEPTH: usize = 64;
/// Longest accepted correlation id, in UTF-8 bytes.
const MAX_ID_BYTES: usize = 128;

fn frame(id: &str, request: Value) -> Value {
    json!({ "v": 1, "id": id, "request": request })
}

fn status_frame(id: &str) -> Value {
    frame(id, json!({ "op": "status", "args": {} }))
}

/// A frame whose deepest container count is `levels`, including the envelope,
/// request and args objects.
fn depth_frame(levels: usize, id: &str) -> Value {
    let extra = levels.saturating_sub(3);
    let mut deep = json!(0);
    for _ in 0..extra {
        deep = json!([deep]);
    }
    frame(id, json!({ "op": "status", "args": { "deep": deep } }))
}

fn assert_invalid_frame(reply: &Value) {
    assert_eq!(reply["v"], 1, "{reply}");
    assert!(reply["id"].is_null(), "{reply}");
    assert_eq!(reply["response"]["ok"], false, "{reply}");
    assert_eq!(
        reply["response"]["error"]["code"], "InvalidRequest",
        "{reply}"
    );
}

/// One serialized line exactly `total` bytes long including the newline.
fn capped_status_line(id: &str, total: usize) -> Vec<u8> {
    let mut line = serde_json::to_vec(&status_frame(id)).expect("frame serializes");
    assert!(line.len() + 1 <= total, "the frame itself exceeds the cap");
    line.extend(std::iter::repeat_n(b' ', total - line.len() - 1));
    line.push(b'\n');
    line
}

/// Regular-file bytes under `root`, keyed by relative path.
fn contents(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let mut entries = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(root, &path, out);
            } else {
                out.push((
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(&path).unwrap(),
                ));
            }
        }
    }
    let mut out = Vec::new();
    visit(root, root, &mut out);
    out
}

/// Every entry under `root` with the identity a rewrite would change.
fn fingerprint(root: &Path) -> Vec<(PathBuf, u64, i64, i64, bool, Vec<u8>)> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, u64, i64, i64, bool, Vec<u8>)>) {
        let mut entries = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for path in entries {
            let metadata = fs::symlink_metadata(&path).unwrap();
            let bytes = if metadata.is_dir() {
                Vec::new()
            } else {
                fs::read(&path).unwrap()
            };
            out.push((
                path.strip_prefix(root).unwrap().to_path_buf(),
                metadata.ino(),
                metadata.mtime(),
                metadata.mtime_nsec(),
                metadata.is_dir(),
                bytes,
            ));
            if metadata.is_dir() {
                visit(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(root, root, &mut out);
    out
}

fn directory_entries(path: &Path) -> usize {
    fs::read_dir(path).map_or(0, |entries| entries.count())
}

#[test]
fn stdio_never_dispatches_invalid_frames() {
    let fixture = Fixture::new();
    let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(setup.status.code(), Some(0), "{setup:?}");
    let before = envelope(&fixture.run(&["status", "--json"]));
    let profile_before = contents(&fixture.app_root().join("profiles/1"));
    let game_before = fingerprint(&fixture.game);

    let long_id = "i".repeat(MAX_ID_BYTES + 1);
    let invalid: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"   ".to_vec(),
        b"{".to_vec(),
        br#"{"v":2,"id":"v2","request":{"op":"status","args":{}}}"#.to_vec(),
        br#"{"id":"missing-v","request":{"op":"status","args":{}}}"#.to_vec(),
        br#"{"v":1,"id":7,"request":{"op":"status","args":{}}}"#.to_vec(),
        format!(r#"{{"v":1,"id":"{long_id}","request":{{"op":"status","args":{{}}}}}}"#).into_bytes(),
        br#"{"v":1,"id":"trailing","request":{"op":"status","args":{}}} {}"#.to_vec(),
        br#"{"v":1,"v":1,"id":"dup-v","request":{"op":"status","args":{}}}"#.to_vec(),
        br#"{"v":1,"id":"dup-id","id":"dup-id-2","request":{"op":"status","args":{}}}"#.to_vec(),
        br#"{"v":1,"id":"dup-request","request":{"op":"status","args":{}},"request":{"op":"status","args":{}}}"#.to_vec(),
        br#"{"v":1,"id":"request-type","request":"status"}"#.to_vec(),
        br#"{"v":1,"id":"unknown-key","request":{"op":"status","args":{}},"extra":1}"#.to_vec(),
        serde_json::to_vec(&depth_frame(MAX_JSON_DEPTH + 1, "depth-65")).unwrap(),
        vec![0xff, 0xfe],
    ];

    let mut stdio = fixture.stdio();
    for line in &invalid {
        stdio.send_line(line);
        assert_invalid_frame(&stdio.frame());
    }
    assert_eq!(
        invalid.len(),
        15,
        "the frozen invalid matrix grew or shrank"
    );

    // The stream stays aligned after every non-terminal rejection: one valid
    // frame still dispatches and observes the untouched profile.
    stdio.send_frame(&status_frame("after"));
    let served = stdio.frame();
    assert_eq!(served["id"], "after", "{served}");
    assert_eq!(served["response"]["ok"], true, "{served}");
    assert_eq!(served["response"]["result"], before["result"], "{served}");

    // An over-cap line cannot be resynchronized; it is answered once and ends
    // the session, so it is the last frame this client sends.
    let mut over = vec![b'x'; MAX_FRAME_BYTES];
    over.push(b'\n');
    stdio.send(&over);
    assert_invalid_frame(&stdio.frame());

    let finished = stdio.finish();
    assert_eq!(
        finished.status.code(),
        Some(0),
        "stderr: {}",
        finished.stderr
    );
    assert!(finished.trailing_stdout.is_empty(), "{finished:?}");
    let diagnostics = finished.stderr.lines().collect::<Vec<_>>();
    assert_eq!(
        diagnostics.len(),
        invalid.len() + 1,
        "one stderr diagnostic per rejected line, stdout stays JSON: {}",
        finished.stderr
    );
    for line in diagnostics {
        assert!(line.starts_with("marduk headless: "), "diagnostic: {line}");
    }

    // No rejected frame may change the selected profile or the game tree.
    let after = envelope(&fixture.run(&["status", "--json"]));
    assert_eq!(after["result"], before["result"], "{after}");
    assert_eq!(
        contents(&fixture.app_root().join("profiles/1")),
        profile_before
    );
    assert_eq!(fingerprint(&fixture.game), game_before);
}

#[test]
#[ignore = "needs a qualified staging filesystem (tmpfs); run with TMPDIR=/dev/shm cargo test -p marduk-cli --test stdio -- --ignored --test-threads=1"]
fn stdio_reconnect_observes_without_reapplying_claimed_plan() {
    let fixture = Fixture::new();
    let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(setup.status.code(), Some(0), "{setup:?}");
    let setup = envelope(&setup);
    let status = envelope(&fixture.run(&["status", "--json"]));
    assert_eq!(
        status["result"]["availability"]["import"]["available"], true,
        "this effect lane needs a qualified import stage: {status}"
    );
    assert_eq!(
        status["result"]["availability"]["deploy"]["available"], true,
        "this effect lane needs a qualified deploy stage: {status}"
    );
    let token = setup["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let profile = setup["result"]["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let target = fixture.game.join("Data/winner.dds");
    fs::write(&target, b"base\n").unwrap();
    let archive = fixture.temp.path().join("mod.zip");
    fs::write(
        &archive,
        ClassicZip::new(&[Record::file(b"winner.dds", b"mod bytes\n")]).bytes,
    )
    .unwrap();

    let preview = fixture.run(&[
        "import",
        "preview",
        "--archive",
        archive.to_str().unwrap(),
        "--profile",
        &profile,
        "--at",
        &token,
        "--name",
        "Example",
        "--json",
    ]);
    assert_eq!(preview.status.code(), Some(0), "{preview:?}");
    let preview = envelope(&preview);
    let imported = fixture.run(&[
        "import",
        "apply",
        preview["result"]["id"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(imported.status.code(), Some(0), "{imported:?}");
    let imported = envelope(&imported);
    let revision = imported["result"]["revision"].as_str().unwrap().to_owned();

    let preview = fixture.run(&["deploy", "preview", "--at-revision", &revision, "--json"]);
    assert_eq!(preview.status.code(), Some(0), "{preview:?}");
    let plan = envelope(&preview)["result"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // The first session claims the reviewed plan and records its operation.
    let mut first = fixture.stdio();
    first.send_frame(&frame(
        "claim",
        json!({ "op": "deploy_apply", "args": { "planId": plan } }),
    ));
    let claimed = first.frame();
    assert_eq!(claimed["response"]["ok"], true, "{claimed}");
    let operation = &claimed["response"]["result"];
    assert_eq!(operation["phase"], "completed", "{operation}");
    let operation_id = operation["id"]
        .as_str()
        .expect("an operation id")
        .to_owned();
    let generation = operation["generationId"]
        .as_str()
        .expect("a recorded generation")
        .to_owned();
    let retained = operation["retainedFiles"]
        .as_array()
        .expect("the claimed operation reports its retained bytes");
    let original = retained
        .iter()
        .find(|file| file["slot"] == "original")
        .unwrap_or_else(|| panic!("the displaced original is reported: {operation}"));
    assert_eq!(
        fs::read(original["path"].as_str().unwrap()).unwrap(),
        b"base\n",
        "the receipt names the real displaced bytes"
    );
    for file in retained {
        assert!(
            Path::new(file["path"].as_str().unwrap()).exists(),
            "every reported retained location exists: {file}"
        );
    }
    first.finish().assert_clean();

    let game_after_effect = fingerprint(&fixture.game);
    let revisions = directory_entries(&fixture.app_root().join("revisions"));
    let profile_after_effect = contents(&fixture.app_root().join("profiles/1"));

    // A new process observes the same durable claim; it sends no apply.
    let mut second = fixture.stdio();
    second.send_frame(&status_frame("status"));
    let observed_status = second.frame();
    let observed = &observed_status["response"]["result"];
    assert_eq!(
        observed["installation"]["id"],
        setup["result"]["installation"]["id"]
    );
    assert_eq!(observed["profile"]["id"], json!(profile.clone()));
    assert_eq!(observed["profile"]["revision"], json!(revision.clone()));
    assert_eq!(observed["activeGenerationId"], json!(generation.clone()));
    assert_eq!(observed["pending"], Value::Null);

    second.send_frame(&frame(
        "observe",
        json!({ "op": "operation", "args": { "operationId": operation_id } }),
    ));
    let observed = second.frame();
    assert_eq!(observed["response"]["ok"], true, "{observed}");
    assert_eq!(
        serde_json::to_vec(&observed["response"]["result"]).unwrap(),
        serde_json::to_vec(operation).unwrap(),
        "the reconnected session reports the exact claimed operation bytes"
    );
    second.finish().assert_clean();

    // The direct CLI reads the same recorded operation byte for byte.
    let direct = fixture.run(&["operation", &operation_id, "--json"]);
    assert_eq!(direct.status.code(), Some(0), "{direct:?}");
    assert_eq!(
        serde_json::to_vec(&envelope(&direct)).unwrap(),
        serde_json::to_vec(&observed["response"]).unwrap()
    );

    // Observation must not re-apply the plan: same files, bytes and identity,
    // and no second generation.
    assert_eq!(fingerprint(&fixture.game), game_after_effect);
    assert_eq!(
        directory_entries(&fixture.app_root().join("revisions")),
        revisions
    );
    assert_eq!(
        contents(&fixture.app_root().join("profiles/1")),
        profile_after_effect
    );
    assert_eq!(fs::read(&target).unwrap(), b"mod bytes\n");
}

#[test]
#[ignore = "needs a qualified staging filesystem (tmpfs); run with TMPDIR=/dev/shm cargo test -p marduk-cli --test stdio -- --ignored --test-threads=1"]
fn stdio_and_cli_return_same_profile_effect() {
    let direct = Fixture::new();
    let piped = Fixture::new();

    let mut tokens = Vec::new();
    let mut profiles = Vec::new();
    for fixture in [&direct, &piped] {
        let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
        assert_eq!(setup.status.code(), Some(0), "{setup:?}");
        let setup = envelope(&setup);
        tokens.push(
            setup["result"]["profile"]["revision"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        profiles.push(
            setup["result"]["profile"]["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        assert_eq!(
            setup["result"]["availability"]["import"]["available"], true,
            "this effect lane needs a qualified import stage: {setup}"
        );
    }
    assert_eq!(tokens[0], tokens[1], "identical fixtures share a revision");

    // The same archive bytes land in each isolated fixture.
    let bytes = ClassicZip::new(&[Record::file(b"same.dds", b"shared bytes\n")]).bytes;
    let direct_archive = direct.temp.path().join("same.zip");
    let piped_archive = piped.temp.path().join("same.zip");
    fs::write(&direct_archive, &bytes).unwrap();
    fs::write(&piped_archive, &bytes).unwrap();

    // Direct CLI: preview, then apply the returned durable import id.
    let preview = direct.run(&[
        "import",
        "preview",
        "--archive",
        direct_archive.to_str().unwrap(),
        "--profile",
        &profiles[0],
        "--at",
        &tokens[0],
        "--name",
        "Example",
        "--json",
    ]);
    assert_eq!(preview.status.code(), Some(0), "{preview:?}");
    let direct_preview = envelope(&preview);
    let direct_applied = direct.run(&[
        "import",
        "apply",
        direct_preview["result"]["id"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(direct_applied.status.code(), Some(0), "{direct_applied:?}");
    let direct_applied = envelope(&direct_applied);

    // stdio: the same two requests over one session.
    let mut stdio = piped.stdio();
    stdio.send_frame(&frame(
        "preview",
        json!({
            "op": "import_preview",
            "args": {
                "profileId": profiles[1],
                "at": tokens[1],
                "target": { "kind": "append", "name": "Example" },
                "archive": piped_archive,
            },
        }),
    ));
    let piped_preview = stdio.frame();
    assert_eq!(piped_preview["response"]["ok"], true, "{piped_preview}");
    assert_eq!(
        serde_json::to_vec(&piped_preview["response"]).unwrap(),
        serde_json::to_vec(&direct_preview).unwrap(),
        "the preview response bytes must match the direct CLI"
    );

    let import_id = piped_preview["response"]["result"]["id"]
        .as_str()
        .expect("a durable import id")
        .to_owned();
    stdio.send_frame(&frame(
        "apply",
        json!({ "op": "import_apply", "args": { "importId": import_id } }),
    ));
    let piped_applied = stdio.frame();
    stdio.finish().assert_clean();

    assert_eq!(
        serde_json::to_vec(&piped_applied["response"]).unwrap(),
        serde_json::to_vec(&direct_applied).unwrap(),
        "the applied profile effect must match the direct CLI byte for byte"
    );

    let piped_revision = piped_applied["response"]["result"]["revision"]
        .as_str()
        .expect("a revision");
    assert_eq!(piped_revision.len(), 64, "a revision token is 64 hex chars");
    assert!(piped_revision.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(
        piped_revision,
        direct_applied["result"]["revision"].as_str().unwrap()
    );
    assert_eq!(
        piped_applied["response"]["result"],
        direct_applied["result"]
    );

    // The profile documents and mod bytes are identical in both catalogs.
    for relative in ["profiles/1", "mods/1"] {
        assert_eq!(
            contents(&direct.app_root().join(relative)),
            contents(&piped.app_root().join(relative)),
            "{relative} differs between the direct and stdio routes"
        );
    }

    // A profile edit installs nothing into the game tree.
    assert_eq!(contents(&direct.game), contents(&piped.game));
}

#[test]
fn stdio_invalid_frame_leaves_the_stream_aligned() {
    let fixture = Fixture::new();
    let mut stdio = fixture.stdio();

    stdio.send_line(b"{not json");
    assert_invalid_frame(&stdio.frame());

    // Two exact boundaries accepted after the rejection: maximum depth and a
    // maximum-length id.
    stdio.send_frame(&depth_frame(MAX_JSON_DEPTH, "deep-64"));
    let deep = stdio.frame();
    assert_eq!(
        deep["id"], "deep-64",
        "a frame at the depth cap passes framing and keeps its id: {deep}"
    );
    // The workspace still refuses the placeholder args; that refusal proves
    // framing accepted the line, because a framing rejection carries a null id.
    assert_eq!(deep["response"]["ok"], false, "{deep}");
    assert_eq!(
        deep["response"]["error"]["code"], "InvalidRequest",
        "{deep}"
    );

    let long_id = "u".repeat(MAX_ID_BYTES);
    stdio.send_frame(&status_frame(&long_id));
    let long = stdio.frame();
    assert_eq!(long["id"], long_id, "{long}");
    assert_eq!(long["response"]["ok"], true, "{long}");

    let finished = stdio.finish();
    assert_eq!(
        finished.status.code(),
        Some(0),
        "stderr: {}",
        finished.stderr
    );
    assert!(finished.trailing_stdout.is_empty(), "{finished:?}");
    assert_eq!(finished.stderr.lines().count(), 1, "{}", finished.stderr);
}

#[test]
fn stdio_rejects_invalid_utf8_then_serves_the_next_frame() {
    let fixture = Fixture::new();
    let mut stdio = fixture.stdio();

    // A lone continuation byte and a truncated two-byte sequence are not text.
    stdio.send_line(&[0xff, 0xfe, 0xc3]);
    assert_invalid_frame(&stdio.frame());

    stdio.send_frame(&status_frame("next"));
    let served = stdio.frame();
    assert_eq!(served["id"], "next", "{served}");
    assert_eq!(served["response"]["ok"], true, "{served}");

    let finished = stdio.finish();
    assert_eq!(
        finished.status.code(),
        Some(0),
        "stderr: {}",
        finished.stderr
    );
    assert!(finished.trailing_stdout.is_empty(), "{finished:?}");
    let diagnostics = finished.stderr.lines().collect::<Vec<_>>();
    assert_eq!(diagnostics.len(), 1, "{}", finished.stderr);
    assert!(diagnostics[0].starts_with("marduk headless: "));
}

#[test]
fn stdio_accepts_a_frame_exactly_at_the_byte_cap() {
    let fixture = Fixture::new();

    let mut stdio = fixture.stdio();
    stdio.send(&capped_status_line("cap", MAX_FRAME_BYTES));
    let served = stdio.frame();
    assert_eq!(served["id"], "cap", "{served}");
    assert_eq!(served["response"]["ok"], true, "{served}");
    stdio.finish().assert_clean();

    // One byte over the same cap is terminal and answered exactly once.
    let mut stdio = fixture.stdio();
    let mut over = vec![b'x'; MAX_FRAME_BYTES];
    over.push(b'\n');
    stdio.send(&over);
    assert_invalid_frame(&stdio.frame());
    let finished = stdio.finish();
    assert_eq!(
        finished.status.code(),
        Some(0),
        "stderr: {}",
        finished.stderr
    );
    assert!(finished.trailing_stdout.is_empty(), "{finished:?}");
    assert_eq!(finished.stderr.lines().count(), 1, "{}", finished.stderr);
}

#[test]
fn stdio_rejects_an_unterminated_final_line() {
    let fixture = Fixture::new();
    let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(setup.status.code(), Some(0), "{setup:?}");
    let profiles = envelope(&fixture.run(&["profiles", "--installation-id", "1", "--json"]));
    assert_eq!(profiles["result"].as_array().unwrap().len(), 1);

    let mut stdio = fixture.stdio();
    // A complete request object with no terminating newline is not a frame; if
    // it dispatched, this create_profile would add a second profile.
    let line = serde_json::to_vec(&frame(
        "truncated",
        json!({
            "op": "create_profile",
            "args": { "installationId": "1", "name": "Tail" },
        }),
    ))
    .unwrap();
    stdio.send(&line);
    stdio.close_stdin();

    assert_invalid_frame(&stdio.frame());
    let finished = stdio.finish();
    assert_eq!(
        finished.status.code(),
        Some(0),
        "stderr: {}",
        finished.stderr
    );
    assert!(finished.trailing_stdout.is_empty(), "{finished:?}");
    assert_eq!(finished.stderr.lines().count(), 1, "{}", finished.stderr);

    let profiles = envelope(&fixture.run(&["profiles", "--installation-id", "1", "--json"]));
    assert_eq!(
        profiles["result"].as_array().unwrap().len(),
        1,
        "an unterminated line must not dispatch: {profiles}"
    );
}

#[test]
fn stdio_writer_failure_does_not_retry_the_frame() {
    let fixture = Fixture::new();
    let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(setup.status.code(), Some(0), "{setup:?}");

    let mut stdio = fixture.stdio();
    stdio.drop_stdout();
    stdio.send_frame(&frame(
        "one",
        json!({
            "op": "create_profile",
            "args": { "installationId": "1", "name": "Once" },
        }),
    ));

    let finished = stdio.finish();
    assert_ne!(
        finished.status.code(),
        Some(0),
        "a client that stopped reading ends the session"
    );
    assert!(
        finished.stderr.starts_with("marduk headless: "),
        "stderr: {}",
        finished.stderr
    );

    // The accepted request ran exactly once: the default profile plus one
    // created profile. A retry after the failed write would add another.
    let profiles = envelope(&fixture.run(&["profiles", "--installation-id", "1", "--json"]));
    let rows = profiles["result"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "no automatic retry: {profiles}");
    assert_eq!(
        rows.iter()
            .filter(|row| row["name"] == json!("Once"))
            .count(),
        1,
        "the dispatched profile exists once: {profiles}"
    );
}

#[test]
fn stdio_replies_on_stdout_when_stderr_is_closed() {
    let fixture = Fixture::new();
    let mut child = fixture
        .command(fixture.temp.path(), &["headless"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the headless child starts");
    // Closing the read end makes the diagnostic write fail with EPIPE; the
    // structured reply on stdout must survive.
    drop(child.stderr.take());
    let mut stdin = child.stdin.take().expect("a piped stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("a piped stdout"));

    stdin.write_all(b"\n").expect("the child reads stdin");
    stdin.flush().expect("the child reads stdin");
    let mut line = String::new();
    stdout.read_line(&mut line).expect("the child answers");
    let reply: Value = serde_json::from_str(&line).expect("one JSON reply line");
    assert_invalid_frame(&reply);

    child.kill().expect("the session is still running");
    child.wait().expect("the child exits");
}
