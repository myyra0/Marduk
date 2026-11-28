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
