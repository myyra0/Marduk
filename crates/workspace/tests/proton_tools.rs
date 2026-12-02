#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "support/proton_fixture.rs"]
mod proton_fixture;
mod support;

use proton_fixture::{SteamFixture, put, script};
use serde_json::json;
use support::{err, expect_code, ok};

fn fixture(proton: bool) -> SteamFixture {
    let mut f = SteamFixture::new(
        "skyrim_se",
        489830,
        "Skyrim Special Edition",
        "SkyrimSE.exe",
        proton,
        None,
    );
    put(&f.game.join("Data/base.esm"), b"base");
    put(&f.game.join("skse64_loader.exe"), b"MZ tool");
    f.workspace.proof().set_settings_roles(Vec::new());
    f
}

#[test]
fn bundled_windows_tool_runs_through_the_selected_games_prefix() {
    let mut f = fixture(true);
    let arg = f.temp.path().join("path with space/asset.txt");
    let args = f.launch_args(json!({"kind":"tool", "id":"1", "arguments":[arg,"--literal"]}));
    let plan = ok(&mut f.workspace, "launch_preview", args);
    let launch_id = &plan["launchId"];
    assert_eq!(
        plan["executable"]["path"],
        json!(f.game.join("skse64_loader.exe"))
    );
    ok(
        &mut f.workspace,
        "launch_apply",
        json!({"launchId":launch_id}),
    );
    let log = f.launch_log();
    assert_eq!(
        log.lines().next().unwrap(),
        f.prefix.parent().unwrap().to_str().unwrap()
    );
    let expected = format!("Z:{}", arg.to_str().unwrap().replace('/', "\\"));
    let expected_exe = f.game.join("skse64_loader.exe");
    assert!(
        log.lines()
            .any(|line| line == expected_exe.to_str().unwrap())
    );
    assert!(log.lines().any(|line| line == expected));
    assert!(log.lines().any(|line| line == "--literal"));
}

#[test]
fn missing_proton_runtime_does_not_fall_back_to_direct_execution() {
    let mut f = fixture(false);
    let args = f.launch_args(json!({"kind":"tool","id":"1"}));
    let failure = err(&mut f.workspace, "launch_preview", args);
    expect_code(&failure, "UnsupportedTarget");
    assert!(
        failure["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Proton")
    );
    assert!(!f.log.exists());
}

#[test]
fn custom_tools_persist_for_the_installation_and_bundle_entries_are_discovered() {
    let mut f = fixture(true);
    let exe = f.temp.path().join("custom.exe");
    put(&exe, b"MZ custom");
    let added = ok(
        &mut f.workspace,
        "launch_tool_add",
        json!({
            "installationId": f.game_id, "name": "Custom", "executable": exe,
        }),
    );
    f.reopen();
    f.workspace.proof().set_settings_roles(Vec::new());
    let entries = ok(
        &mut f.workspace,
        "launch_tools",
        json!({"installationId": f.game_id}),
    );
    let entries = entries.as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|entry| entry["id"] == "1" && entry["bundled"] == true)
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry == &added && entry["bundled"] == false)
    );
    let args = f.launch_args(json!({"kind":"tool","id":added["id"]}));
    let plan = ok(&mut f.workspace, "launch_preview", args);
    put(&exe, b"MZ replaced after review");
    expect_code(
        &err(
            &mut f.workspace,
            "launch_apply",
            json!({"launchId":plan["launchId"]}),
        ),
        "StalePlan",
    );
    assert!(!f.log.exists());
}

#[test]
fn native_tool_runs_directly_with_literal_arguments() {
    let mut f = fixture(false);
    let wrapper = f.temp.path().join("bwrap-fixture");
    script(
        &wrapper,
        r#"case "$1" in --help) printf '  --bind\n  --dev-bind\n'; exit 0;; esac
while [ "$1" != -- ]; do shift; done
shift
exec "$@""#,
    );
    f.workspace.proof().set_view_wrapper(wrapper);
    let exe = f.temp.path().join("custom script");
    script(
        &exe,
        &format!("printf '%s\\n' \"$@\" > '{}'", f.log.display()),
    );
    let added = ok(
        &mut f.workspace,
        "launch_tool_add",
        json!({
            "installationId": f.game_id, "name": "Native", "executable": exe,
        }),
    );
    let args = f.launch_args(json!({
        "kind":"tool","id":added["id"],"arguments":["/some/literal path", "$(exit 24)"],
    }));
    let plan = ok(&mut f.workspace, "launch_preview", args);
    ok(
        &mut f.workspace,
        "launch_apply",
        json!({"launchId":plan["launchId"]}),
    );
    assert_eq!(f.launch_log(), "/some/literal path\n$(exit 24)\n");
}

#[test]
fn replaced_proton_prefix_invalidates_the_review_even_when_path_is_unchanged() {
    let mut f = fixture(true);
    let args = f.launch_args(json!({"kind":"tool","id":"1"}));
    let plan = ok(&mut f.workspace, "launch_preview", args);
    std::fs::rename(&f.prefix, f.prefix.with_extension("old")).unwrap();
    std::fs::create_dir(&f.prefix).unwrap();
    expect_code(
        &err(
            &mut f.workspace,
            "launch_apply",
            json!({"launchId":plan["launchId"]}),
        ),
        "StalePlan",
    );
    assert!(!f.log.exists());
}
