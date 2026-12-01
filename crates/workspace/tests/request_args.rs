//! Frozen acceptance tests: request args must be JSON objects at the workspace
//! seam. Non-objects are refused as `InvalidRequest` before any handler or
//! progress feed runs. Object-shaped requests keep their existing validation.

mod support;

use marduk_workspace::{Code, Envelope, FileIndexRequest, Op, Progress, Request};
use serde_json::{Value, json};
use support::{Fixture, expect_ok};

#[track_caller]
fn assert_code(envelope: Envelope<Value>, expected: Code) {
    match envelope {
        Envelope::Ok { result } => panic!("expected {expected:?}, got ok: {result}"),
        Envelope::Error { error } => assert_eq!(error.code, expected),
    }
}

fn session_log(fixture: &Fixture) -> String {
    std::fs::read_to_string(fixture.app.join("logs").join("session.log")).unwrap()
}

fn assert_logged(fixture: &Fixture, expected: &str) {
    let log = session_log(fixture);
    assert!(
        log.lines().any(|line| line == expected),
        "session log is missing {expected:?}:\n{log}"
    );
}

#[test]
fn workspace_refuses_array_args_for_status() {
    let mut fixture = Fixture::new();
    assert_code(
        fixture
            .workspace
            .dispatch(Request::new(Op::Status, json!([]))),
        Code::InvalidRequest,
    );
    assert_logged(&fixture, "status InvalidRequest");
    expect_ok(fixture.workspace.dispatch(Request::status()));
}

#[test]
fn omitted_args_default_to_an_empty_object() {
    let mut fixture = Fixture::new();
    let omitted: Request = serde_json::from_value(json!({ "op": "status" })).unwrap();
    assert_eq!(omitted.args, json!({}));
    expect_ok(fixture.workspace.dispatch(omitted));

    let explicit: Request = serde_json::from_value(json!({ "op": "status", "args": {} })).unwrap();
    expect_ok(fixture.workspace.dispatch(explicit));
}

#[test]
fn workspace_refuses_positional_file_index_args() {
    let mut fixture = Fixture::new();
    let setup = expect_ok(fixture.workspace.dispatch(Request::setup_from_path(
        fixture.game.to_str().unwrap(),
        None,
    )));
    let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
    let profile = setup["profile"]["id"].as_str().unwrap().to_owned();

    assert_code(
        fixture
            .workspace
            .dispatch(Request::new(Op::FileIndex, json!([installation, profile]))),
        Code::InvalidRequest,
    );
    expect_ok(
        fixture
            .workspace
            .dispatch(Request::file_index(&FileIndexRequest {
                installation_id: installation,
                profile_id: profile,
            })),
    );
}

#[test]
fn workspace_refuses_positional_installer_get_args() {
    let mut fixture = Fixture::new();
    assert_code(
        fixture
            .workspace
            .dispatch(Request::new(Op::InstallerGet, json!(["1"]))),
        Code::InvalidRequest,
    );
    assert_code(
        fixture
            .workspace
            .dispatch(Request::new(Op::InstallerGet, json!({ "sessionId": "1" }))),
        Code::MissingInput,
    );
}

#[test]
fn workspace_refuses_positional_reconfigure_args() {
    let mut fixture = Fixture::new();
    let at = "0".repeat(64);
    assert_code(
        fixture.workspace.dispatch(Request::new(
            Op::GameReconfigurePreview,
            json!(["1", at, { "kind": "rebind", "selectionId": "7" }]),
        )),
        Code::InvalidRequest,
    );
    assert_code(
        fixture.workspace.dispatch(Request::new(
            Op::GameReconfigurePreview,
            json!({
                "installationId": "1",
                "at": at,
                "destination": { "kind": "rebind", "selectionId": "7" },
            }),
        )),
        Code::TargetUnavailable,
    );
}

#[test]
fn workspace_refuses_non_object_launch_preview_args() {
    let mut fixture = Fixture::new();
    for args in [
        json!([]),
        Value::Null,
        json!(false),
        json!(1),
        json!("text"),
    ] {
        assert_code(
            fixture
                .workspace
                .dispatch(Request::new(Op::LaunchPreview, args.clone())),
            Code::InvalidRequest,
        );
    }
    assert_code(
        fixture
            .workspace
            .dispatch(Request::new(Op::LaunchPreview, json!({}))),
        Code::TargetUnavailable,
    );
}

#[test]
fn workspace_refuses_positional_streaming_restore_args() {
    let mut fixture = Fixture::new();
    let mut progress: Vec<Progress> = Vec::new();
    assert_code(
        fixture
            .workspace
            .dispatch_streaming(Request::new(Op::Restore, json!(["1"])), |event| {
                progress.push(event)
            }),
        Code::InvalidRequest,
    );
    assert!(progress.is_empty(), "refused request emitted progress");
    assert_logged(&fixture, "restore InvalidRequest");

    let mut object_progress: Vec<Progress> = Vec::new();
    assert_code(
        fixture.workspace.dispatch_streaming(
            Request::new(Op::Restore, json!({ "installationId": "1" })),
            |event| object_progress.push(event),
        ),
        Code::TargetUnavailable,
    );
    assert!(object_progress.is_empty(), "missing installation streamed");
}
