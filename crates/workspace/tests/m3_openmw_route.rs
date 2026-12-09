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
    Code, ConfigBindRequest, ConfigError, ConfigProjectRequest, Envelope, Workspace,
};
use serde_json::{Value, json};
use support::{Fixture, ok, send};

const GAME: &str = "morrowind_openmw";
const BEFORE: &str = "# untouched\ncontent=Old.esp\n";

#[cfg(target_os = "linux")]
#[test]
fn v17_reopens_the_exact_installation_config_binding() {
    use std::os::unix::ffi::OsStrExt;

    use marduk_storage::operation_journal::encode_root;
    use marduk_workspace::ExternalLaunchRequest;
    use rusqlite::{Connection, params};

    macro_rules! migration {
        ($file:literal) => {
            include_str!(concat!("../../storage/migrations/", $file, ".sql"))
        };
    }

    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let root = morrowind_at(&temp.path().join("Morrowind"), "Data Files");
    let other_root = morrowind_at(&temp.path().join("Other Morrowind"), "Data Files");
    let parent = temp
        .path()
        .join(std::ffi::OsStr::from_bytes(b"config \xff"));
    let destination = parent.join("openmw.cfg");
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, BEFORE).unwrap();

    let handle = marduk_platform::open_private_directory(&app).unwrap();
    marduk_platform::open_or_create_private_file(&handle, "catalog.sqlite3").unwrap();
    let db = Connection::open(app.join("catalog.sqlite3")).unwrap();
    for sql in [
        migration!("0001_library"),
        migration!("0002_operations"),
        migration!("0003_deployment_mode"),
        migration!("0004_private_views"),
        migration!("0005_usvfs_mode"),
        migration!("0006_launch_binding"),
        migration!("0007_plan_settings"),
        migration!("0008_steam_route"),
        migration!("0009_settings_roles"),
        migration!("0010_file_edits"),
        migration!("0011_game_root"),
        migration!("0012_capture_outputs"),
        migration!("0013_save_changes"),
        migration!("0014_preview_parents"),
        migration!("0015_preview_discards"),
        migration!("0016_openmw_config_bindings"),
        migration!("v2_recovery_proofs"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.execute_batch(
        "CREATE TABLE catalog_identity (
             singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
             id BLOB NOT NULL CHECK (length(id) = 16)
         ) STRICT;
         INSERT INTO catalog_identity VALUES (1, zeroblob(16));
         PRAGMA user_version = 17;",
    )
    .unwrap();

    let native_path = |path: &Path| [&[0], path.as_os_str().as_bytes()].concat();
    const LAYOUT: GameLayout =
        GameLayout::nested("Data Files", &[MarkerGroup::install(&["Morrowind.exe"])]);
    for (id, path) in [(23, &root), (41, &other_root)] {
        let binding = marduk_platform::bind_installation(path, &LAYOUT).unwrap();
        let (installation, data) = binding.identities();
        db.execute(
            "INSERT INTO installations (id, selected, location, installation, data, game_key, data_directory)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                id == 23,
                native_path(path),
                encode_root(installation),
                encode_root(data),
                GAME,
                binding.data_directory(),
            ],
        )
        .unwrap();
    }
    let parent_identity = marduk_platform::effects::directory_identity(&parent).unwrap();
    db.execute(
        "INSERT INTO openmw_config_bindings VALUES (23, ?1, ?2)",
        params![native_path(&destination), encode_root(&parent_identity)],
    )
    .unwrap();
    drop(db);

    let mut workspace = Workspace::open(&app).unwrap();
    let mut catalog = Catalog::open(&app).unwrap();
    let mut request = |installation_id| ConfigProjectRequest {
        installation_id,
        profile_id: catalog
            .create_profile(installation_id, "Default", &[])
            .unwrap()
            .header
            .id,
        fallback_archives: None,
    };
    let bound = request(23);
    let unbound = request(41);
    assert_eq!(
        workspace.config_project_preview(unbound).unwrap_err(),
        ConfigError::Refused(Code::MissingPrerequisite)
    );

    let saved = parent.join("saved.cfg");
    fs::write(&saved, b"# saved after binding\n").unwrap();
    fs::rename(saved, &destination).unwrap();
    let launch = workspace
        .external_launch_preview(ExternalLaunchRequest {
            installation_id: 23,
            executable: std::env::current_exe().unwrap(),
        })
        .unwrap();
    assert_eq!(launch.working_directory(), parent);
    let review = workspace.config_project_preview(bound.clone()).unwrap();
    assert_eq!(review.data_dirs(), &[root.join("Data Files")]);
    let applied = workspace.config_project_apply(review).unwrap();
    assert_eq!(applied.retained_path.parent(), Some(parent.as_path()));
    assert_eq!(
        fs::read(applied.retained_path).unwrap(),
        b"# saved after binding\n"
    );
    let rendered = fs::read(&destination).unwrap();
    assert!(rendered.starts_with(b"# saved after binding\n\n"));

    let retired = temp.path().join("retired");
    fs::rename(&parent, &retired).unwrap();
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, &rendered).unwrap();
    assert_eq!(
        Workspace::open(&app)
            .unwrap()
            .config_project_preview(bound)
            .unwrap_err(),
        ConfigError::Refused(Code::TargetUnavailable)
    );
    assert_eq!(fs::read(destination).unwrap(), rendered);
}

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
    request: ConfigProjectRequest,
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
            .select_verified_game_installation(
                &root,
                GAME,
                None,
                installation,
                data_identity,
                binding.data_directory(),
            )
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
            request: ConfigProjectRequest {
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

    fn bind_request(&self, destination: &Path) -> ConfigBindRequest {
        ConfigBindRequest {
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
fn group_creation_without_a_plugin_text_route_skips_the_plugin_seed() {
    let mut route = Route::new("Data Files");
    let profile = route.request.profile_id.to_string();
    let view = ok(
        &mut route.workspace,
        "profile_view",
        json!({ "profileId": profile }),
    );
    let view = ok(
        &mut route.workspace,
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": view["modlistAt"],
            "edit": { "kind": "create_empty", "name": "TES3 content" },
        }),
    );
    let row = view["rows"].as_array().unwrap().last().unwrap().clone();
    let member = row["memberId"].as_str().unwrap().to_owned();
    let mod_id = row["modId"].as_str().unwrap().to_owned();
    let plugin = route.app.join("mods").join(&mod_id).join("Morrowind.esm");
    fs::create_dir_all(plugin.parent().unwrap()).unwrap();
    // A TES3 header is not the TES4 header the plugin-text seed parses.
    fs::write(&plugin, b"TES3\0\0\0\0").unwrap();
    ok(
        &mut route.workspace,
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": view["modlistAt"],
            "edit": { "kind": "set_enabled", "memberIds": [member], "enabled": true },
        }),
    );

    let installation = route.request.installation_id.to_string();
    let preview = ok(
        &mut route.workspace,
        "group_preview",
        json!({
            "installationId": installation,
            "change": { "kind": "create", "name": "Combined", "members": [profile] },
        }),
    );
    let created = ok(
        &mut route.workspace,
        "group_apply",
        json!({ "installationId": installation, "planId": preview["planId"] }),
    );
    assert_eq!(created["profile"]["name"], "Combined");
    let group = created["profile"]["id"].as_str().unwrap();
    assert_eq!(
        fs::read(route.app.join("profiles").join(group).join("loadorder.txt")).unwrap(),
        b""
    );
}

#[test]
fn binds_an_openmw_config_and_projects_from_the_installation() {
    // The OS binding, not a join with the definition's spelling, supplies this path.
    let mut route = Route::new("data files");
    let destination = route.config_at("reviewed config");
    let decoy = route.root.join("openmw.cfg");
    fs::write(&decoy, BEFORE).unwrap();

    let request = route.bind_request(&destination);
    let preview = route.workspace.config_bind_preview(request);
    assert!(
        preview.is_ok(),
        "existing config binding preview: {preview:?}"
    );
    let preview = preview.unwrap();
    assert_eq!(preview.destination(), destination);
    assert_eq!(fs::read_to_string(&destination).unwrap(), BEFORE);
    assert_eq!(
        route.workspace.config_bind_apply(preview),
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
        .config_project_preview(route.request.clone())
        .unwrap();
    let [reviewed_data] = preview.data_dirs() else {
        panic!(
            "expected one reviewed data directory: {:?}",
            preview.data_dirs()
        );
    };
    assert_eq!(
        fs::canonicalize(reviewed_data).unwrap(),
        fs::canonicalize(&route.data).unwrap()
    );
    let expected_data_line = format!("data=\"{}\"", reviewed_data.display());
    let applied = route.workspace.config_project_apply(preview).unwrap();
    assert_eq!(fs::read_to_string(&applied.retained_path).unwrap(), BEFORE);
    assert_eq!(applied.retained_path.parent(), destination.parent());
    let rendered = fs::read_to_string(&destination).unwrap();
    assert!(rendered.lines().any(|line| line == expected_data_line));
    assert_eq!(fs::read_to_string(decoy).unwrap(), BEFORE);

    let old_projection = route
        .workspace
        .config_project_preview(route.request.clone())
        .unwrap();
    // A committed baseline owns its destination and parent. Settle it before
    // moving this installation's association to the new config.
    assert_eq!(
        route
            .workspace
            .config_restore(route.request.installation_id),
        Ok(())
    );
    let request = route.bind_request(&destination);
    let superseded = route.workspace.config_bind_preview(request).unwrap();
    let rebound = route.config_at("new config");
    fs::write(&rebound, &rendered).unwrap();
    let request = route.bind_request(&rebound);
    let review = route.workspace.config_bind_preview(request).unwrap();
    assert_eq!(
        route.workspace.config_bind_apply(review),
        Ok(rebound.clone())
    );
    assert_eq!(
        route.workspace.config_bind_apply(superseded),
        Err(ConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(
        route.workspace.config_project_apply(old_projection),
        Err(ConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(fs::read_dir(rebound.parent().unwrap()).unwrap().count(), 1);
    let mut expected = vec![destination.clone()];
    if cfg!(windows) {
        // Restore copies the retained original on Windows; Linux exchanges it back.
        assert_eq!(fs::read_to_string(&applied.retained_path).unwrap(), BEFORE);
        expected.push(applied.retained_path);
    }
    let mut siblings = fs::read_dir(destination.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    siblings.sort();
    expected.sort();
    assert_eq!(siblings, expected);
    assert_eq!(fs::read_to_string(&rebound).unwrap(), rendered);
    assert_eq!(fs::read_to_string(&destination).unwrap(), BEFORE);

    // Reusing the same config spelling and bytes does not adopt a new directory.
    fs::rename(rebound.parent().unwrap(), route.root.join("former config")).unwrap();
    fs::create_dir(rebound.parent().unwrap()).unwrap();
    fs::write(&rebound, &rendered).unwrap();
    assert_eq!(
        route
            .workspace
            .config_project_preview(route.request.clone())
            .unwrap_err(),
        ConfigError::Refused(Code::TargetUnavailable)
    );
}

#[test]
fn openmw_config_bind_refuses_a_changed_or_linked_file() {
    let mut route = Route::new("Data Files");
    let destination = route.config_at("active");
    let invalid = route.config_path("missing");
    let request = route.bind_request(&invalid);
    let refused = route.workspace.config_bind_preview(request);
    assert_eq!(
        refused.err(),
        Some(ConfigError::Refused(Code::TargetUnavailable))
    );
    assert!(!invalid.parent().unwrap().exists());

    let request = route.bind_request(&destination);
    let review = route.workspace.config_bind_preview(request).unwrap();
    route.workspace.config_bind_apply(review).unwrap();
    let candidate = route.config_at("candidate");
    let request = route.bind_request(&candidate);
    let review = route
        .workspace
        .config_bind_preview(request.clone())
        .unwrap();
    fs::write(&candidate, "# edited after review\n").unwrap();
    assert_eq!(
        route.workspace.config_bind_apply(review),
        Err(ConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(
        fs::read_to_string(&candidate).unwrap(),
        "# edited after review\n"
    );
    let review = route
        .workspace
        .config_bind_preview(request.clone())
        .unwrap();
    fs::rename(&candidate, candidate.with_extension("previous")).unwrap();
    fs::write(&candidate, "# edited after review\n").unwrap();
    assert_eq!(
        route.workspace.config_bind_apply(review),
        Err(ConfigError::Refused(Code::StalePlan)),
        "replacing a file with equal bytes must invalidate its bind review"
    );

    fs::remove_file(&candidate).unwrap();
    fs::create_dir(&candidate).unwrap();
    assert_eq!(
        route
            .workspace
            .config_bind_preview(request.clone())
            .unwrap_err(),
        ConfigError::Refused(Code::InvalidPath)
    );
    fs::remove_dir(&candidate).unwrap();
    fs::hard_link(&destination, &candidate).unwrap();
    assert_eq!(
        route
            .workspace
            .config_bind_preview(request.clone())
            .unwrap_err(),
        ConfigError::Refused(Code::InvalidPath)
    );
    fs::remove_file(&candidate).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&destination, &candidate).unwrap();
        assert_eq!(
            route.workspace.config_bind_preview(request).unwrap_err(),
            ConfigError::Refused(Code::InvalidPath)
        );
    }

    let projection = route
        .workspace
        .config_project_preview(route.request.clone())
        .unwrap();
    let applied = route.workspace.config_project_apply(projection).unwrap();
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
            .config_project_preview(route.request.clone())
            .err(),
        Some(ConfigError::Refused(Code::MissingPrerequisite))
    );
    assert_eq!(fs::read_to_string(decoy).unwrap(), BEFORE);
}
