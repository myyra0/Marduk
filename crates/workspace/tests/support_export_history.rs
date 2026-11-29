//! M3-A03 export reconciliation oracle.
//!
//! Frozen scope: the workspace keeps the last eight reviewed export plans in
//! memory, newest first, and reconciles what happened to each. A preview is
//! `reviewed`; apply is `attempted` before any destination-side write and ends
//! `published`, stays `attempted` when the outcome is unknown, or turns
//! `refused` only for a known pre-publication refusal. `support_exports` reads
//! that list and nothing else. Process death loses the list.

mod support;

use std::fs;

use marduk_workspace::SUPPORT_EXPORT_HISTORY_KEPT;
use serde_json::{Value, json};
use support::{Fixture, expect_code, ok, read};

fn destination(fixture: &Fixture, name: &str) -> std::path::PathBuf {
    fixture.temp.path().join(name)
}

fn history(fixture: &mut Fixture) -> Value {
    ok(&mut fixture.workspace, "support_exports", json!({}))
}

fn entries(history: &Value) -> &Vec<Value> {
    history["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("support_exports has no entries array: {history}"))
}

/// Review one snapshot against a fresh destination and return the preview.
fn preview(fixture: &mut Fixture, destination: &std::path::Path) -> Value {
    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    )
}

#[test]
fn support_export_history_records_reviewed_and_published() {
    let mut fixture = Fixture::new();
    let destination = destination(&fixture, "reviewed-report.txt");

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
    let bytes = preview["bytes"].as_u64().unwrap();
    let sha256 = preview["sha256"].as_str().unwrap().to_owned();

    let reviewed = history(&mut fixture);
    let rows = entries(&reviewed);
    assert_eq!(rows.len(), 1, "one reviewed plan: {reviewed}");
    let row = &rows[0];
    assert_eq!(row["planId"], plan_id);
    assert_eq!(row["snapshotId"], snapshot_id);
    assert_eq!(
        row["destination"].as_str(),
        Some(destination.to_str().unwrap())
    );
    assert_eq!(row["bytes"].as_u64(), Some(bytes));
    assert_eq!(row["sha256"].as_str(), Some(sha256.as_str()));
    assert_eq!(row["state"].as_str(), Some("reviewed"));
    assert!(
        !destination.exists(),
        "a reviewed plan is a preview and writes nothing"
    );

    ok(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );

    let published = history(&mut fixture);
    let rows = entries(&published);
    assert_eq!(rows.len(), 1, "success updates one entry: {published}");
    assert_eq!(rows[0]["planId"], plan_id);
    assert_eq!(rows[0]["state"].as_str(), Some("published"));
    assert_eq!(
        read(&destination),
        snapshot["text"].as_str().unwrap().as_bytes()
    );
}

#[cfg(unix)]
#[test]
fn support_export_history_marks_an_io_failure_attempted() {
    let mut fixture = Fixture::new();
    let destination = destination(&fixture, "unwritten-report.txt");
    let preview = preview(&mut fixture, &destination);
    let plan_id = preview["planId"].as_str().unwrap().to_owned();

    // Break the app-owned staging root only: the reviewed destination and its
    // parent stay valid, so the failure happens inside the publish attempt.
    fs::remove_dir_all(&fixture.app).unwrap();

    let error = support::err(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    expect_code(&error, "Io");

    let rows_owner = history(&mut fixture);
    let rows = entries(&rows_owner);
    let row = rows
        .iter()
        .find(|row| row["planId"] == plan_id)
        .unwrap_or_else(|| panic!("attempted plan left the history: {rows_owner}"));
    assert_eq!(
        row["state"].as_str(),
        Some("attempted"),
        "an Io failure may have written and is never called a refusal"
    );
    assert!(
        !destination.exists(),
        "the synthetic I/O failure never reached the destination"
    );
}

#[test]
fn support_export_history_is_bounded_to_eight() {
    assert_eq!(
        SUPPORT_EXPORT_HISTORY_KEPT, 8,
        "the frozen bound is eight reviewed plans"
    );
    let mut fixture = Fixture::new();
    let mut plan_ids = Vec::new();

    // Nine reviews: the tenth plan id is not reached, the first one is evicted.
    for index in 0..9 {
        let target = destination(&fixture, &format!("reviewed-{index}.txt"));
        let preview = preview(&mut fixture, &target);
        plan_ids.push(preview["planId"].as_str().unwrap().to_owned());
    }

    let bounded = history(&mut fixture);
    let rows = entries(&bounded);
    assert_eq!(rows.len(), SUPPORT_EXPORT_HISTORY_KEPT);
    let kept: Vec<String> = rows
        .iter()
        .map(|row| row["planId"].as_str().unwrap().to_owned())
        .collect();
    let expected: Vec<String> = plan_ids.iter().skip(1).rev().cloned().collect();
    assert_eq!(
        kept, expected,
        "history is newest first and keeps the last eight plans"
    );
}

#[test]
fn support_export_history_marks_a_pre_write_refusal_refused() {
    let mut fixture = Fixture::new();
    let destination = destination(&fixture, "appeared-report.txt");
    let preview = preview(&mut fixture, &destination);
    let plan_id = preview["planId"].as_str().unwrap().to_owned();

    // A regular file appeared at the reviewed absent destination. The apply is
    // refused before any destination-side write.
    fs::write(&destination, b"sentinel-appeared").unwrap();

    let error = support::err(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    expect_code(&error, "TargetCollision");
    assert_eq!(read(&destination), b"sentinel-appeared");

    let refused = history(&mut fixture);
    let rows = entries(&refused);
    let row = rows
        .iter()
        .find(|row| row["planId"] == plan_id)
        .unwrap_or_else(|| panic!("refused plan left the history: {refused}"));
    assert_eq!(row["state"].as_str(), Some("refused"));
}
