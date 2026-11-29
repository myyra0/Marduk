//! Frozen witnesses for installation-owned OpenMW projection.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::{
    ids::ProfileId,
    root_identity::{GameLayout, MarkerGroup},
};
use marduk_storage::{library::Catalog, operation_journal::OperationJournal};
use marduk_workspace::{
    Code, Envelope, OpenMwConfigBindRequest, OpenMwConfigBoundProjectRequest, OpenMwConfigError,
    Workspace,
};
use serde_json::{Value, json};
use support::{Fixture, ok, send};

const GAME: &str = "morrowind_openmw";
const BEFORE: &str = "# untouched\ncontent=Old.esp\n";

fn morrowind_at(root: &Path, data_name: &str) -> PathBuf {
    fs::create_dir_all(root.join(data_name)).unwrap();
    // An inert marker, not an OpenMW executable.
    fs::write(root.join("Morrowind.exe"), b"morrowind marker").unwrap();
    root.to_path_buf()
}

fn error_code(response: Envelope<Value>) -> Option<Code> {
    match response {
        Envelope::Error { error } => Some(error.code),
        Envelope::Ok { .. } => None,
    }
}

#[test]
fn registers_a_morrowind_install_as_openmw() {
    let mut fixture = Fixture::new();
    let root = fixture.temp.path().join("Morrowind");
    fs::create_dir_all(root.join("Data Files")).unwrap();
    assert_eq!(
        error_code(fixture.send("setup", json!({ "gameKey": GAME, "gameDir": root }))),
        Some(Code::UnsupportedTarget)
    );
    assert_eq!(
        ok(&mut fixture.workspace, "list_installations", json!({})),
        json!([])
    );

    morrowind_at(&root, "Data Files");
    let response = fixture.send("setup", json!({ "gameKey": GAME, "gameDir": root }));
    assert!(
        matches!(&response, Envelope::Ok { .. }),
        "manual setup with no Steam metadata and no OpenMW binary: {response:?}"
    );
    let status = support::expect_ok(response);
    let id = &status["installation"]["id"];
    assert!(id.is_string());
    assert_eq!(status["availability"]["target"]["available"], true);
    let mut reopened = fixture.reopen();
    let listed = ok(&mut reopened, "list_installations", json!({}));
    assert_eq!(listed[0]["id"], *id);
    assert_eq!(listed[0]["gameKey"], GAME);
    assert_eq!(listed[0]["target"]["available"], true);
    assert_eq!(listed[0]["settings"]["available"], false);
    assert_eq!(
        listed[0]["settings"]["blocker"]["code"],
        json!("UnsupportedTarget")
    );
    let game = marduk_games::titles::title(GAME).unwrap();
    assert_eq!(game.steam_app_id(), Some(22320));
    assert!(!matches!(
        game.settings(),
        marduk_games::SettingsCapability::Ini(_)
    ));
    assert_eq!(game.saves(), marduk_games::SaveCapability::None);

    fs::rename(root.join("Data Files"), root.join("retired")).unwrap();
    fs::create_dir(root.join("Data Files")).unwrap();
    let listed = ok(&mut reopened, "list_installations", json!({}));
    assert_eq!(listed[0]["id"], *id);
    assert_eq!(listed[0]["target"]["available"], false);
}

struct Route {
    _temp: tempfile::TempDir,
    app: PathBuf,
    root: PathBuf,
    data: PathBuf,
    workspace: Workspace,
    request: OpenMwConfigBoundProjectRequest,
    revision: String,
}

impl Route {
    fn new(data_name: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = morrowind_at(&temp.path().join("Morrowind"), data_name);
        let data = root.join(data_name);
        let app = temp.path().join("app");
        let workspace = Workspace::open(&app).unwrap();
        // Seed through the existing storage API so a broken setup cannot mask
        // the independent launch, deployment, binding or projection failures.
        const LAYOUT: GameLayout =
            GameLayout::nested("Data Files", &[MarkerGroup::install(&["Morrowind.exe"])]);
        let binding = marduk_platform::bind_installation(&root, &LAYOUT).unwrap();
        let (installation, data_identity) = binding.identities();
        let selected = OperationJournal::open(&app)
            .unwrap()
            .select_verified_game_installation(&root, GAME, None, installation, data_identity)
            .unwrap();
        let mut catalog = Catalog::open(&app).unwrap();
        let profile = catalog
            .create_profile(selected.id, "Default", &[])
            .unwrap()
            .header
            .id;
        let snapshot = catalog
            .named_profile(ProfileId::new(profile))
            .unwrap()
            .snapshot;
        Self {
            _temp: temp,
            app,
            root,
            data,
            workspace,
            request: OpenMwConfigBoundProjectRequest {
                installation_id: selected.id,
                profile_id: profile,
                fallback_archives: None,
            },
            revision: snapshot
                .revision
                .as_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        }
    }

    fn config_path(&self, folder: &str) -> PathBuf {
        self.root.parent().unwrap().join(folder).join("openmw.cfg")
    }

    fn config_at(&self, folder: &str) -> PathBuf {
        let path = self.config_path(folder);
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, BEFORE).unwrap();
        path
    }

    fn bind_request(&self, destination: &Path) -> OpenMwConfigBindRequest {
        OpenMwConfigBindRequest {
            installation_id: self.request.installation_id,
            destination: destination.to_path_buf(),
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn openmw_route_refuses_file_deployment_and_launch() {
    let mut route = Route::new("Data Files");
    let deploy = send(
        &mut route.workspace,
        "deploy_preview",
        json!({ "atRevision": route.revision, "mode": "linux_hardlink", "settings": "assets_only" }),
    );
    let launch = send(
        &mut route.workspace,
        "launch_preview",
        json!({
            "installationId": route.request.installation_id.to_string(),
            "atRevision": route.revision,
            "executable": { "kind": "game" },
        }),
    );
    assert_eq!(
        (error_code(deploy), error_code(launch)),
        (
            Some(Code::UnsupportedTarget),
            Some(Code::MissingPrerequisite)
        )
    );
    assert_eq!(fs::read_dir(&route.data).unwrap().count(), 0);
    let views = route.app.join("views");
    assert!(!views.exists() || fs::read_dir(views).unwrap().next().is_none());
}

#[test]
fn binds_an_openmw_config_and_projects_from_the_installation() {
    // The OS binding, not a join with the definition's spelling, supplies this path.
    let mut route = Route::new("data files");
    let destination = route.config_at("reviewed config");
    let decoy = route.root.join("openmw.cfg");
    fs::write(&decoy, BEFORE).unwrap();

    let request = route.bind_request(&destination);
    let preview = route.workspace.openmw_config_bind_preview(request);
    assert!(
        preview.is_ok(),
        "existing config binding preview: {preview:?}"
    );
    let preview = preview.unwrap();
    assert_eq!(preview.destination(), destination);
    assert_eq!(fs::read_to_string(&destination).unwrap(), BEFORE);
    assert_eq!(
        route.workspace.openmw_config_bind_apply(preview),
        Ok(destination.clone())
    );
    assert_eq!(fs::read_to_string(&destination).unwrap(), BEFORE);
    assert_eq!(
        fs::read_dir(destination.parent().unwrap()).unwrap().count(),
        1
    );

    route.workspace = Workspace::open(&route.app).unwrap();
    let preview = route
        .workspace
        .openmw_config_project_bound_preview(route.request.clone())
        .unwrap();
    assert_eq!(preview.data_dirs(), &[route.data.clone()]);
    let applied = route
        .workspace
        .openmw_config_project_apply(preview)
        .unwrap();
    assert_eq!(fs::read_to_string(&applied.retained_path).unwrap(), BEFORE);
    assert_eq!(applied.retained_path.parent(), destination.parent());
    let expected_data_line = format!("data=\"{}\"", route.data.display());
    let rendered = fs::read_to_string(&destination).unwrap();
    assert!(rendered.lines().any(|line| line == expected_data_line));
    assert_eq!(fs::read_to_string(decoy).unwrap(), BEFORE);

    let old_projection = route
        .workspace
        .openmw_config_project_bound_preview(route.request.clone())
        .unwrap();
    let request = route.bind_request(&destination);
    let superseded = route.workspace.openmw_config_bind_preview(request).unwrap();
    let rebound = route.config_at("new config");
    fs::write(&rebound, &rendered).unwrap();
    let request = route.bind_request(&rebound);
    let review = route.workspace.openmw_config_bind_preview(request).unwrap();
    assert_eq!(
        route.workspace.openmw_config_bind_apply(review),
        Ok(rebound.clone())
    );
    assert_eq!(
        route.workspace.openmw_config_bind_apply(superseded),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(
        route.workspace.openmw_config_project_apply(old_projection),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(fs::read_dir(rebound.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(
        fs::read_dir(destination.parent().unwrap()).unwrap().count(),
        2
    );
    assert_eq!(fs::read_to_string(&rebound).unwrap(), rendered);
    assert_eq!(fs::read_to_string(&destination).unwrap(), rendered);

    // Reusing the same config spelling and bytes does not adopt a new directory.
    fs::rename(rebound.parent().unwrap(), route.root.join("former config")).unwrap();
    fs::create_dir(rebound.parent().unwrap()).unwrap();
    fs::write(&rebound, &rendered).unwrap();
    assert_eq!(
        route
            .workspace
            .openmw_config_project_bound_preview(route.request.clone())
            .unwrap_err(),
        OpenMwConfigError::Refused(Code::TargetUnavailable)
    );
}

#[test]
fn openmw_config_bind_refuses_a_changed_or_linked_file() {
    let mut route = Route::new("Data Files");
    let destination = route.config_at("active");
    let invalid = route.config_path("missing");
    let request = route.bind_request(&invalid);
    let refused = route.workspace.openmw_config_bind_preview(request);
    assert_eq!(
        refused.err(),
        Some(OpenMwConfigError::Refused(Code::TargetUnavailable))
    );
    assert!(!invalid.parent().unwrap().exists());

    let request = route.bind_request(&destination);
    let review = route.workspace.openmw_config_bind_preview(request).unwrap();
    route.workspace.openmw_config_bind_apply(review).unwrap();
    let candidate = route.config_at("candidate");
    let request = route.bind_request(&candidate);
    let review = route
        .workspace
        .openmw_config_bind_preview(request.clone())
        .unwrap();
    fs::write(&candidate, "# edited after review\n").unwrap();
    assert_eq!(
        route.workspace.openmw_config_bind_apply(review),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(
        fs::read_to_string(&candidate).unwrap(),
        "# edited after review\n"
    );
    let review = route
        .workspace
        .openmw_config_bind_preview(request.clone())
        .unwrap();
    fs::rename(&candidate, candidate.with_extension("previous")).unwrap();
    fs::write(&candidate, "# edited after review\n").unwrap();
    assert_eq!(
        route.workspace.openmw_config_bind_apply(review),
        Err(OpenMwConfigError::Refused(Code::StalePlan)),
        "replacing a file with equal bytes must invalidate its bind review"
    );

    fs::remove_file(&candidate).unwrap();
    fs::create_dir(&candidate).unwrap();
    assert_eq!(
        route
            .workspace
            .openmw_config_bind_preview(request.clone())
            .unwrap_err(),
        OpenMwConfigError::Refused(Code::InvalidPath)
    );
    fs::remove_dir(&candidate).unwrap();
    fs::hard_link(&destination, &candidate).unwrap();
    assert_eq!(
        route
            .workspace
            .openmw_config_bind_preview(request.clone())
            .unwrap_err(),
        OpenMwConfigError::Refused(Code::InvalidPath)
    );
    fs::remove_file(&candidate).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&destination, &candidate).unwrap();
        assert_eq!(
            route
                .workspace
                .openmw_config_bind_preview(request)
                .unwrap_err(),
            OpenMwConfigError::Refused(Code::InvalidPath)
        );
    }

    let projection = route
        .workspace
        .openmw_config_project_bound_preview(route.request.clone())
        .unwrap();
    let applied = route
        .workspace
        .openmw_config_project_apply(projection)
        .unwrap();
    assert_eq!(applied.retained_path.parent(), destination.parent());
}

#[test]
fn projection_refuses_a_missing_config_binding() {
    let mut route = Route::new("Data Files");
    let decoy = route.root.join("openmw.cfg");
    fs::write(&decoy, BEFORE).unwrap();
    assert_eq!(
        route
            .workspace
            .openmw_config_project_bound_preview(route.request.clone())
            .err(),
        Some(OpenMwConfigError::Refused(Code::MissingPrerequisite))
    );
    assert_eq!(fs::read_to_string(decoy).unwrap(), BEFORE);
}
