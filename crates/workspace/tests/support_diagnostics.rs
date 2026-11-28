//! M3-A03 local support diagnostics oracle.
//!
//! Frozen scope: one immutable redacted snapshot, local export bound to the
//! reviewed bytes and destination, and an explicit clear that keeps the active
//! writer and the recovery journal. No remote share or network path exists.

mod support;

use std::fs;
use std::path::Path;

use marduk_workspace::{SUPPORT_LOG_TAIL_BYTES, SUPPORT_SNAPSHOT_BYTES};
use serde_json::{Value, json};
use support::{Fixture, err, expect_code, ok, read};

/// Every manager-owned session log starts with this line; ownership is proven
/// by the header, never by a filename or an age.
const LOG_HEADER: &str = "# marduk session log v1";
/// Active log rotation threshold in bytes.
const SESSION_LOG_ROTATE_BYTES: u64 = 1_048_576;
/// Longest line one dispatch may append: the op name and outcome code.
const SESSION_LOG_LINE_BYTES: usize = 128;

/// Read the active log and return its records after the owner header.
fn active_records(fixture: &Fixture) -> Vec<String> {
    let bytes = read(&fixture.app.join("logs").join("session.log"));
    let text = String::from_utf8(bytes).expect("session log is UTF-8");
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some(LOG_HEADER),
        "the active log keeps its owner header"
    );
    lines.map(str::to_owned).collect()
}

fn logs(fixture: &Fixture) -> std::path::PathBuf {
    let logs = fixture.app.join("logs");
    fs::create_dir_all(&logs).unwrap();
    logs
}

fn write_log(directory: &Path, name: &str, body: &str) {
    fs::write(directory.join(name), format!("{LOG_HEADER}\n{body}")).unwrap();
}

#[test]
fn support_snapshot_does_not_reread_live_log() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    write_log(&directory, "session.log", "boot\nbefore-review\n");

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let reviewed = snapshot["text"].as_str().unwrap().to_owned();
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    assert!(reviewed.contains("before-review"));
    assert!(reviewed.starts_with("marduk support snapshot v1\n"));
    assert!(reviewed.contains("root: app-data\n"));

    // Later writes, a rotation and a filter change must not reach the review.
    let active = directory.join("session.log");
    let mut appended = fs::read(&active).unwrap();
    appended.extend_from_slice(b"after-review\n");
    fs::write(&active, appended).unwrap();
    fs::rename(&active, directory.join("session-1.log")).unwrap();
    write_log(&directory, "session.log", "rotated\n");

    let destination = fixture.temp.path().join("support-snapshot.txt");
    let preview = ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );
    assert_eq!(preview["snapshotId"], snapshot_id);
    assert_eq!(preview["bytes"], reviewed.len() as u64);
    let plan_id = preview["planId"].as_str().unwrap().to_owned();

    ok(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    let exported = read(&destination);
    assert_eq!(exported, reviewed.as_bytes());
    let exported_text = String::from_utf8(exported).unwrap();
    assert!(!exported_text.contains("after-review"));
    assert!(!exported_text.contains("rotated"));

    // A refresh is a new review and may observe the rotated log.
    let refreshed = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    assert_ne!(refreshed["snapshotId"], Value::String(snapshot_id));
    assert!(refreshed["text"].as_str().unwrap().contains("rotated"));
}

#[test]
fn support_snapshot_redacts_credentials_and_paths() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    write_log(
        &directory,
        "session.log",
        concat!(
            "boot\n",
            "token=sk-live-TOPSECRET\n",
            "password=correct-horse-battery\n",
            "Authorization: Bearer abc.def.ghi\n",
            "loaded C:\\Users\\Synthetic\\Private\\notes.txt\n",
            "saved /home/synthetic/Private Project/save.dat\n",
            "remote https://synthetic:synthetic-pass@example.invalid/path\n",
        ),
    );

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let text = snapshot["text"].as_str().unwrap();

    for secret in [
        "sk-live-TOPSECRET",
        "correct-horse-battery",
        "abc.def.ghi",
        "C:\\Users\\Synthetic",
        "/home/synthetic",
        "synthetic-pass",
    ] {
        assert!(!text.contains(secret), "snapshot leaked {secret:?}");
    }
    assert!(text.contains("boot"), "ordinary log lines are retained");
    assert!(text.contains("[redacted]"));
    assert!(text.contains("<path>"));
    assert!(snapshot["redactions"].as_u64().unwrap() >= 4);
    assert_eq!(snapshot["facts"]["rootRole"], "app-data");
    assert!(!text.contains(fixture.temp.path().to_str().unwrap()));
}

#[test]
fn support_export_refuses_replaced_destination() {
    let mut fixture = Fixture::new();
    let destination = fixture.temp.path().join("reviewed-report.txt");
    fs::write(&destination, b"sentinel-A").unwrap();

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    let preview = ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );
    assert_eq!(preview["replaces"], true);
    let plan_id = preview["planId"].as_str().unwrap().to_owned();

    // The reviewed destination identity is gone; the replacement is a
    // different file with the same spelling.
    fs::remove_file(&destination).unwrap();
    fs::write(&destination, b"sentinel-B").unwrap();

    let error = err(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    expect_code(&error, "StalePlan");
    assert_eq!(read(&destination), b"sentinel-B");
}

#[test]
fn support_snapshot_caps_multibyte_tail() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    // A 3-byte scalar repeated past the tail budget guarantees the byte cut is
    // not a character boundary, and the final marker proves the tail end.
    let body = format!("{}\nEND\n", "€".repeat(30_000));
    write_log(&directory, "session.log", &body);

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let text = snapshot["text"].as_str().unwrap();
    assert!(text.len() <= SUPPORT_SNAPSHOT_BYTES);
    assert!(std::str::from_utf8(text.as_bytes()).is_ok());
    assert!(
        !text.contains('\u{FFFD}'),
        "a split scalar is trimmed, not replaced"
    );
    assert_eq!(snapshot["log"]["truncated"], true);
    assert!(snapshot["log"]["omittedBytes"].as_u64().unwrap() > 0);
    assert!(snapshot["log"]["tailBytes"].as_u64().unwrap() <= SUPPORT_LOG_TAIL_BYTES as u64);
    assert!(text.contains("END"));
    assert!(text.contains("omitted"));
}

#[test]
fn support_export_preview_leaves_the_log_and_destination_unchanged() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    write_log(&directory, "session.log", "before-preview\n");
    let destination = fixture.temp.path().join("existing-report.txt");
    fs::write(&destination, b"sentinel-destination").unwrap();

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    let active = directory.join("session.log");
    let log_before = read(&active);
    let destination_before = read(&destination);

    let preview = ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );
    assert_eq!(preview["replaces"], true);

    assert_eq!(
        read(&active),
        log_before,
        "a preview is a non-writing review and is not logged"
    );
    assert_eq!(
        read(&destination),
        destination_before,
        "a preview never touches the reviewed destination"
    );
}

#[test]
fn existing_empty_or_headerless_session_log_is_never_claimed() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    let active = directory.join("session.log");

    fs::write(&active, b"").unwrap();
    ok(&mut fixture.workspace, "status", json!({}));
    assert_eq!(
        read(&active),
        b"",
        "an existing zero-byte file is not claimed or given a header"
    );
    assert!(
        !fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name() != "session.log"),
        "an unowned empty file is not rotated"
    );

    // A headerless file large enough to cross the rotation threshold is still a
    // user file: it is neither appended to nor rotated.
    let filler = "user notes\n".repeat(SESSION_LOG_ROTATE_BYTES as usize / 5);
    fs::write(&active, filler.as_bytes()).unwrap();
    let before = read(&active);
    ok(&mut fixture.workspace, "status", json!({}));
    assert_eq!(
        read(&active),
        before,
        "a headerless file is left byte-identical"
    );
    assert!(
        !fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name() != "session.log"),
        "a headerless file is not rotated"
    );
}

#[test]
fn rendered_tail_cap_holds_after_redaction_expansion() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    // Raw credential records are shorter than their `[redacted]` replacement,
    // so the redacted tail is larger than the raw tail that was read.
    write_log(&directory, "session.log", &"token=a\n".repeat(10_000));

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let text = snapshot["text"].as_str().unwrap();
    let marker = "--- log ---\n";
    let tail = text
        .split_once(marker)
        .map(|(_, tail)| tail)
        .expect("the snapshot renders a log section");
    assert!(
        tail.len() <= SUPPORT_LOG_TAIL_BYTES,
        "the rendered tail including its notice exceeds the cap: {} bytes",
        tail.len()
    );
    assert_eq!(snapshot["log"]["truncated"], true);
    assert!(snapshot["log"]["omittedBytes"].as_u64().unwrap() > 0);
    assert!(text.contains("[redacted]"));
    assert!(!text.contains("token=a"), "credential records are redacted");
}

#[cfg(target_os = "linux")]
#[test]
fn support_export_refuses_a_symlinked_destination_parent() {
    let mut fixture = Fixture::new();
    let real = fixture.temp.path().join("real-parent");
    fs::create_dir_all(&real).unwrap();
    let linked = fixture.temp.path().join("linked-parent");
    std::os::unix::fs::symlink(&real, &linked).unwrap();
    let destination = linked.join("support.txt");

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    let error = err(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );
    expect_code(&error, "InvalidPath");
    assert!(!destination.exists());
    assert!(!real.join("support.txt").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn support_export_rechecks_the_reviewed_parent_identity_on_apply() {
    let mut fixture = Fixture::new();
    let parent = fixture.temp.path().join("reviewed-parent");
    fs::create_dir_all(&parent).unwrap();
    let destination = parent.join("support.txt");

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    let preview = ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );
    let plan_id = preview["planId"].as_str().unwrap().to_owned();

    // Replace the reviewed directory with a different real directory at the
    // same spelling. The chain still has no link, but the identity changed.
    let moved = fixture.temp.path().join("moved-parent");
    fs::rename(&parent, &moved).unwrap();
    fs::create_dir(&parent).unwrap();

    let error = err(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    expect_code(&error, "StalePlan");
    assert!(!destination.exists());
    assert!(!moved.join("support.txt").exists());
}

#[test]
fn support_clear_keeps_active_log_and_recovery_journal() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    write_log(&directory, "session.log", "active-line\n");
    write_log(&directory, "session-1.log", "inactive-owned\n");
    // A lookalike user file with the same naming shape but no ownership header.
    fs::write(directory.join("session-2.log"), b"user notes\n").unwrap();
    let journal = fixture.app.join("catalog.sqlite3");
    assert!(
        journal.exists(),
        "the operation journal exists before clear"
    );

    let cleared = ok(&mut fixture.workspace, "support_clear", json!({}));
    assert_eq!(cleared["removed"], 1);
    assert_eq!(cleared["retained"], 1);

    assert_eq!(
        read(&directory.join("session.log")),
        format!("{LOG_HEADER}\nactive-line\n").as_bytes()
    );
    assert!(!directory.join("session-1.log").exists());
    assert_eq!(read(&directory.join("session-2.log")), b"user notes\n");
    assert!(journal.exists(), "clear never removes the recovery journal");
}

#[test]
fn dispatch_writes_bounded_op_only_log() {
    let mut fixture = Fixture::new();
    ok(&mut fixture.workspace, "status", json!({}));
    let error = err(
        &mut fixture.workspace,
        "status",
        json!({ "unexpected": "argument" }),
    );
    expect_code(&error, "InvalidRequest");

    let records = active_records(&fixture);
    assert_eq!(records, ["status ok", "status InvalidRequest"]);
    for record in &records {
        assert!(
            record.len() <= SESSION_LOG_LINE_BYTES,
            "log record exceeds {SESSION_LOG_LINE_BYTES} bytes: {record:?}"
        );
        assert_eq!(
            record.split_whitespace().count(),
            2,
            "log record is exactly the op name and outcome code: {record:?}"
        );
    }
}

#[test]
fn successful_file_index_leaves_the_support_log_bytes_unchanged() {
    let mut fixture = Fixture::new();
    let status = ok(
        &mut fixture.workspace,
        "setup",
        json!({ "gameDir": fixture.game.to_str().unwrap() }),
    );
    let installation = status["installation"]["id"].as_str().unwrap();
    let profile = status["profile"]["id"].as_str().unwrap();
    let active = fixture.app.join("logs").join("session.log");
    let before = read(&active);

    ok(
        &mut fixture.workspace,
        "file_index",
        json!({ "installationId": installation, "profileId": profile }),
    );

    assert_eq!(
        read(&active),
        before,
        "a successful inventory read is deliberately omitted from the session log"
    );
}

#[test]
fn session_log_rotation_keeps_owned_inactive() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    let active = directory.join("session.log");
    let filler = "a".repeat(SESSION_LOG_ROTATE_BYTES as usize - LOG_HEADER.len() - 1);
    write_log(&directory, "session.log", &filler);
    assert_eq!(
        fs::metadata(&active).unwrap().len(),
        SESSION_LOG_ROTATE_BYTES
    );

    ok(&mut fixture.workspace, "status", json!({}));

    let rotated: Vec<_> = fs::read_dir(&directory)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name != "session.log" && name.starts_with("session-") && name.ends_with(".log")
                })
        })
        .collect();
    assert_eq!(rotated.len(), 1, "one active log rotates once");
    let name = rotated[0].file_name().unwrap().to_str().unwrap();
    let stamp = name
        .strip_prefix("session-")
        .and_then(|rest| rest.strip_suffix(".log"))
        .expect("rotated log is named session-<unix>.log");
    assert!(
        stamp.parse::<u64>().is_ok(),
        "rotated log carries a unix-second stamp: {name}"
    );
    let kept = read(&rotated[0]);
    assert_eq!(kept.len() as u64, SESSION_LOG_ROTATE_BYTES);
    assert!(
        kept.starts_with(format!("{LOG_HEADER}\n").as_bytes()),
        "the inactive log keeps the owner header"
    );

    let restarted = read(&active);
    assert_eq!(
        restarted,
        format!("{LOG_HEADER}\nstatus ok\n").as_bytes(),
        "the new active log keeps the header and appends one bounded record"
    );
    assert!((restarted.len() as u64) < SESSION_LOG_ROTATE_BYTES);
}

#[test]
fn session_log_never_records_arguments_or_paths() {
    const SECRET: &str = "sk-live-SESSION-TOPSECRET";
    let mut fixture = Fixture::new();
    ok(&mut fixture.workspace, "status", json!({}));

    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap();
    let destination = fixture
        .temp
        .path()
        .join("Private Project")
        .join(SECRET)
        .join("save.dat");
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );

    let error = err(
        &mut fixture.workspace,
        "status",
        json!({
            "token": SECRET,
            "path": destination.to_str().unwrap(),
            "clipboard": "clipboard-SENTINEL",
        }),
    );
    expect_code(&error, "InvalidRequest");

    let records = active_records(&fixture);
    assert!(!records.is_empty());
    for record in &records {
        assert!(!record.contains(SECRET), "log leaked a token: {record:?}");
        assert!(
            !record.contains("Private Project"),
            "log leaked a path: {record:?}"
        );
        assert!(
            !record.contains("clipboard-SENTINEL"),
            "log leaked clipboard text: {record:?}"
        );
        assert!(
            !record.contains(fixture.temp.path().to_str().unwrap()),
            "log leaked the workspace root: {record:?}"
        );
        assert!(
            !record.contains("destination") && !record.contains("snapshotId"),
            "log names only the op and outcome: {record:?}"
        );
    }
}

#[test]
fn support_clear_removes_rotated_not_active() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    write_log(&directory, "session.log", "active-line\n");
    write_log(&directory, "session-1700000000.log", "rotated-line\n");
    // A rotated lookalike without the owner header is a user file.
    fs::write(directory.join("session-1700000001.log"), b"user notes\n").unwrap();
    let journal = fixture.app.join("catalog.sqlite3");
    assert!(
        journal.exists(),
        "the operation journal exists before clear"
    );

    let cleared = ok(&mut fixture.workspace, "support_clear", json!({}));
    assert_eq!(cleared["removed"], 1);
    assert_eq!(cleared["retained"], 1);

    let active = read(&directory.join("session.log"));
    assert!(
        active.starts_with(format!("{LOG_HEADER}\n").as_bytes()),
        "clear never removes or rewrites the active writer"
    );
    assert!(String::from_utf8_lossy(&active).contains("active-line"));
    assert!(!directory.join("session-1700000000.log").exists());
    assert_eq!(
        read(&directory.join("session-1700000001.log")),
        b"user notes\n"
    );
    assert!(journal.exists(), "clear never removes the recovery journal");
}
