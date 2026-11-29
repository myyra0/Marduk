//! Safety witnesses for the config-only OpenMW route.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::ids::ProfileRevision;
use marduk_workspace::{
    Code, Envelope, OpenMwConfigBindRequest, OpenMwConfigBoundProjectRequest, OpenMwConfigError,
    OpenMwConfigProjectPreview, SortProposal, Workspace,
};
use serde_json::{Value, json};
use support::{expect_ok, send};
use tempfile::TempDir;

const GAME: &str = "morrowind_openmw";
const BEFORE: &str = "# keep\ncontent=Old.esp\n";

fn error_code(response: Envelope<Value>) -> Option<Code> {
    match response {
        Envelope::Error { error } => Some(error.code),
        Envelope::Ok { .. } => None,
    }
}

struct Route {
    temp: TempDir,
    app: PathBuf,
    root: PathBuf,
    data: PathBuf,
    workspace: Workspace,
    installation_id: u64,
    profile_id: u64,
    revision: String,
}

impl Route {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Morrowind");
        fs::create_dir_all(root.join("Data Files")).unwrap();
        fs::write(root.join("Morrowind.exe"), b"morrowind marker").unwrap();
        let app = temp.path().join("app");
        let mut workspace = Workspace::open(&app).unwrap();
        let status = expect_ok(send(
            &mut workspace,
            "setup",
            json!({ "gameKey": GAME, "gameDir": root }),
        ));
        let id = |kind: &str| status[kind]["id"].as_str().unwrap().parse::<u64>().unwrap();
        Self {
            data: root.join("Data Files"),
            root,
            app,
            workspace,
            installation_id: id("installation"),
            profile_id: id("profile"),
            revision: status["profile"]["revision"].as_str().unwrap().to_owned(),
            temp,
        }
    }

    fn config_at(&self) -> PathBuf {
        let directory = self.temp.path().join("config");
        if !directory.exists() {
            fs::create_dir(&directory).unwrap();
        }
        let path = directory.join("openmw.cfg");
        fs::write(&path, BEFORE).unwrap();
        path
    }

    fn bind(&mut self, destination: &Path) {
        let preview = self
            .workspace
            .openmw_config_bind_preview(OpenMwConfigBindRequest {
                installation_id: self.installation_id,
                destination: destination.to_path_buf(),
            })
            .expect("reviewing the config binding");
        self.workspace
            .openmw_config_bind_apply(preview)
            .expect("binding the reviewed config");
    }

    fn bound_preview(&mut self) -> OpenMwConfigProjectPreview {
        self.workspace
            .openmw_config_project_bound_preview(OpenMwConfigBoundProjectRequest {
                installation_id: self.installation_id,
                profile_id: self.profile_id,
                fallback_archives: None,
            })
            .expect("reviewing the bound projection")
    }

    fn loadorder_path(&self) -> PathBuf {
        self.app
            .join("profiles")
            .join(self.profile_id.to_string())
            .join("loadorder.txt")
    }
}

#[test]
fn status_does_not_offer_deploy_for_a_config_only_game() {
    let mut route = Route::new();
    let status = expect_ok(send(&mut route.workspace, "status", json!({})));
    assert_eq!(status["availability"]["target"]["available"], true);
    for action in ["deploy", "restore"] {
        assert_eq!(
            status["availability"][action]["available"],
            json!(false),
            "{action} is not a route for a config-only game"
        );
        assert_eq!(
            status["availability"][action]["blocker"]["code"],
            json!("UnsupportedTarget"),
            "{action} names the capability refusal"
        );
    }
}

#[test]
fn status_omits_unsupported_modes_without_hiding_the_installation() {
    let mut route = Route::new();
    let status = expect_ok(send(&mut route.workspace, "status", json!({})));
    assert_eq!(
        status["modes"],
        json!({}),
        "a config-only game offers neither a physical nor a managed mode"
    );
    assert_eq!(
        status["installation"]["id"],
        json!(route.installation_id.to_string()),
        "omitting modes does not hide the bound installation"
    );
    assert_eq!(
        status["availability"]["target"]["available"],
        json!(true),
        "the installation itself stays available"
    );
    for action in ["deploy", "restore"] {
        assert_eq!(
            status["availability"][action]["available"],
            json!(false),
            "{action} has no mode to offer"
        );
        assert_eq!(
            status["availability"][action]["blocker"]["code"],
            json!("UnsupportedTarget"),
            "{action} names the game capability, not a platform limit"
        );
    }
}

#[test]
fn planning_refuses_a_config_only_deployment_before_effects() {
    let mut route = Route::new();
    let revision = ProfileRevision::parse_hex(&route.revision).expect("status token");
    let error = route
        .workspace
        .proof()
        .preview_deployment(revision)
        .expect_err("a config-only game has no deployment plan");
    assert_eq!(error.code, Code::UnsupportedTarget);
    assert_eq!(fs::read_dir(&route.data).unwrap().count(), 0);
    let ops = route.app.join("effects/ops");
    assert!(
        !ops.exists() || fs::read_dir(&ops).unwrap().next().is_none(),
        "a refused plan creates no operation-owned directory"
    );
    let views = route.app.join("views");
    assert!(
        !views.exists() || fs::read_dir(&views).unwrap().next().is_none(),
        "a refused plan records no preview receipt"
    );
}

#[test]
fn bound_apply_refuses_a_replaced_data_root() {
    let mut route = Route::new();
    let destination = route.config_at();
    route.bind(&destination);

    // The revision is unchanged by a rename of the live data directory, so the
    // apply must re-read the native spelling it reviewed.
    let spelling_drift = route.bound_preview();
    fs::rename(route.root.join("Data Files"), route.root.join("data files")).unwrap();
    assert_eq!(
        route.workspace.openmw_config_project_apply(spelling_drift),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    fs::rename(route.root.join("data files"), route.root.join("Data Files")).unwrap();

    // Replacing the directory keeps the installation revision but changes the
    // recorded data identity.
    let replaced = route.bound_preview();
    fs::rename(&route.data, route.root.join("retired data")).unwrap();
    fs::create_dir(&route.data).unwrap();
    assert_eq!(
        route.workspace.openmw_config_project_apply(replaced),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(fs::read_to_string(&destination).unwrap(), BEFORE);
}

#[test]
fn plugin_view_edit_and_sort_refuse_a_config_only_game() {
    let mut route = Route::new();
    let installation = route.installation_id.to_string();
    let profile = route.profile_id.to_string();
    let loadorder = route.loadorder_path();
    let before = fs::read(&loadorder).ok();

    assert_eq!(
        error_code(send(
            &mut route.workspace,
            "plugin_view",
            json!({ "installationId": installation, "profileId": profile }),
        )),
        Some(Code::UnsupportedTarget)
    );
    assert_eq!(
        error_code(send(
            &mut route.workspace,
            "plugin_edit",
            json!({
                "installationId": installation,
                "profileId": profile,
                "at": "",
                "entries": [],
            }),
        )),
        Some(Code::UnsupportedTarget)
    );
    assert_eq!(fs::read(&loadorder).ok(), before);

    let error = route
        .workspace
        .plugin_sort_proposal(route.installation_id, route.profile_id, &[])
        .expect_err("a config-only game has no plugin order to sort");
    assert_eq!(error.code, Code::UnsupportedTarget);

    let proposal = SortProposal {
        installation_id: installation,
        profile_id: profile,
        profile_token: String::new(),
        inventory: String::new(),
        rules: String::new(),
        entries: Vec::new(),
        diagnostics: Vec::new(),
    };
    let error = route
        .workspace
        .plugin_sort_apply(route.installation_id, route.profile_id, &[], &proposal)
        .expect_err("a config-only game has no plugin order to publish");
    assert_eq!(error.code, Code::UnsupportedTarget);
    assert_eq!(fs::read(&loadorder).ok(), before);
}

#[cfg(target_os = "linux")]
fn set_xattr(path: &Path, name: &std::ffi::CStr, value: &[u8]) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let result = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(target_os = "linux")]
#[test]
fn binding_accepts_a_config_with_a_user_xattr() {
    let mut route = Route::new();
    let destination = route.config_at();
    match set_xattr(&destination, c"user.marduk-test", b"x") {
        Ok(()) => {}
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(libc::EOPNOTSUPP) | Some(libc::EPERM)
            ) =>
        {
            eprintln!("not run: this scratch filesystem refuses user xattrs: {error}");
            return;
        }
        Err(error) => panic!("setting a test xattr failed: {error}"),
    }

    let preview = route
        .workspace
        .openmw_config_bind_preview(OpenMwConfigBindRequest {
            installation_id: route.installation_id,
            destination: destination.clone(),
        })
        .expect("an external config may carry a filesystem label");
    assert_eq!(
        route.workspace.openmw_config_bind_apply(preview),
        Ok(destination.clone())
    );
    assert_eq!(fs::read_to_string(&destination).unwrap(), BEFORE);
}
