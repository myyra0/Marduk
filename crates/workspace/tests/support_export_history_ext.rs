//! M3-A03 export reconciliation extension witnesses.
//!
//! The status read is in-memory only: it never appends to the session log.
//! Publication is terminal for the plan's history entry, and the list itself
//! does not outlive the process.

mod support;

use serde_json::{Value, json};
use support::{Fixture, expect_code, ok, read};

fn destination(fixture: &Fixture, name: &str) -> std::path::PathBuf {
    fixture.temp.path().join(name)
}

fn history(workspace: &mut marduk_workspace::Workspace) -> Value {
    ok(workspace, "support_exports", json!({}))
}

fn entries(history: &Value) -> &Vec<Value> {
    history["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("support_exports has no entries array: {history}"))
}

fn review(fixture: &mut Fixture, destination: &std::path::Path) -> (Vec<u8>, Value) {
    let snapshot = ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let text = snapshot["text"].as_str().unwrap().as_bytes().to_vec();
    let snapshot_id = snapshot["snapshotId"].as_str().unwrap().to_owned();
    let preview = ok(
        &mut fixture.workspace,
        "support_export_preview",
        json!({
            "snapshotId": snapshot_id,
            "destination": destination.to_str().unwrap(),
        }),
    );
    (text, preview)
}

#[test]
fn support_exports_read_keeps_the_session_log_unchanged() {
    let mut fixture = Fixture::new();
    // One ordinary request proves the active writer exists before the read.
    ok(&mut fixture.workspace, "support_snapshot", json!({}));
    let active = fixture.app.join("logs").join("session.log");
    let before = read(&active);

    ok(&mut fixture.workspace, "support_exports", json!({}));

    let after = read(&active);
    assert_eq!(
        after, before,
        "the status read is in-memory and appends no session record"
    );
    let text = String::from_utf8(after).expect("session log is UTF-8");
    assert!(text.contains("support_snapshot ok"));
    assert!(
        !text.contains("support_exports"),
        "a read-only status check must not grow the log it reports on"
    );
}

#[test]
fn a_published_export_cannot_be_downgraded_by_a_second_apply() {
    let mut fixture = Fixture::new();
    let target = destination(&fixture, "published-once.txt");
    let (expected_bytes, preview) = review(&mut fixture, &target);
    let plan_id = preview["planId"].as_str().unwrap().to_owned();

    ok(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    assert_eq!(read(&target), expected_bytes);

    // The plan is consumed by a successful publication, so a repeat apply is a
    // stale plan. It may not turn the published row back into a refusal.
    let error = support::err(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    expect_code(&error, "StalePlan");

    let rows_owner = history(&mut fixture.workspace);
    let rows = entries(&rows_owner);
    assert_eq!(rows.len(), 1, "one plan stays one entry: {rows_owner}");
    assert_eq!(rows[0]["planId"], plan_id);
    assert_eq!(
        rows[0]["state"].as_str(),
        Some("published"),
        "a confirmed publication is terminal: {rows_owner}"
    );
    assert_eq!(
        read(&target),
        expected_bytes,
        "the repeat apply never rewrites the destination"
    );
}

#[test]
fn reopening_the_workspace_loses_the_export_history() {
    let mut fixture = Fixture::new();
    let target = destination(&fixture, "lost-on-restart.txt");
    let (_, preview) = review(&mut fixture, &target);
    let plan_id = preview["planId"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "support_export_apply",
        json!({ "planId": plan_id }),
    );
    assert_eq!(entries(&history(&mut fixture.workspace)).len(), 1);

    let mut reopened = fixture.reopen();
    let rows_owner = history(&mut reopened);
    assert!(
        entries(&rows_owner).is_empty(),
        "the history is in memory only: {rows_owner}"
    );
}
