//! Apply-time drift in the OpenMW profile projection. Fixture setup uses
//! existing profile operations.

mod support;

use std::fs;
use std::path::PathBuf;

use marduk_workspace::{
    Code, OpenMwConfigBindRequest, OpenMwConfigBoundProjectRequest, OpenMwConfigError,
    OpenMwConfigProjectPreview,
};
use serde_json::{Value, json};
use support::{Fixture, expect_ok};

const BEFORE: &str = "# keep  \r\ncontent=Old.esp\r\nfallback-archive=Old.bsa\r\n";

struct Project {
    fixture: Fixture,
    request: OpenMwConfigBoundProjectRequest,
    destination: PathBuf,
}

impl Project {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let root = fixture.temp.path().join("Morrowind");
        let data_dir = root.join("Data Files");
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(root.join("Morrowind.exe"), b"morrowind marker").unwrap();
        let status = expect_ok(fixture.send(
            "setup",
            json!({ "gameKey": "morrowind_openmw", "gameDir": root }),
        ));
        let id = |kind: &str| status[kind]["id"].as_str().unwrap().parse::<u64>().unwrap();
        let config_dir = fixture.temp.path().join("config");
        fs::create_dir(&config_dir).unwrap();
        let destination = config_dir.join("openmw.cfg");
        fs::write(&destination, BEFORE).unwrap();
        let request = OpenMwConfigBindRequest {
            installation_id: id("installation"),
            destination: destination.clone(),
        };
        let review = fixture
            .workspace
            .openmw_config_bind_preview(request)
            .unwrap();
        fixture.workspace.openmw_config_bind_apply(review).unwrap();
        Self {
            fixture,
            request: OpenMwConfigBoundProjectRequest {
                installation_id: id("installation"),
                profile_id: id("profile"),
                fallback_archives: None,
            },
            destination,
        }
    }

    fn edit_modlist(&mut self, edit: Value) -> Value {
        let profile = self.request.profile_id.to_string();
        let view = expect_ok(
            self.fixture
                .send("profile_view", json!({ "profileId": profile })),
        );
        expect_ok(self.fixture.send(
            "edit_modlist",
            json!({ "profileId": profile, "at": view["modlistAt"], "edit": edit }),
        ))
    }

    fn add_mod(&mut self, name: &str) -> PathBuf {
        let view = self.edit_modlist(json!({ "kind": "create_empty", "name": name }));
        let row = view["rows"].as_array().unwrap().last().unwrap();
        self.fixture
            .app
            .join("mods")
            .join(row["modId"].as_str().unwrap())
    }

    fn profile_path(&self, name: &str) -> PathBuf {
        self.fixture
            .app
            .join("profiles")
            .join(self.request.profile_id.to_string())
            .join(name)
    }

    #[track_caller]
    fn preview(&mut self) -> OpenMwConfigProjectPreview {
        let result = self
            .fixture
            .workspace
            .openmw_config_project_bound_preview(self.request.clone());
        assert!(result.is_ok(), "projection preview refused: {result:?}");
        result.unwrap()
    }

    fn fresh_preview_error(&mut self) -> OpenMwConfigError {
        self.fixture
            .workspace
            .openmw_config_project_bound_preview(self.request.clone())
            .unwrap_err()
    }

    #[track_caller]
    fn apply(&mut self, preview: OpenMwConfigProjectPreview) -> OpenMwConfigError {
        self.fixture
            .workspace
            .openmw_config_project_apply(preview)
            .expect_err("apply must refuse a projection that drifted after preview")
    }

    #[track_caller]
    fn assert_only_config(&self) {
        assert_eq!(fs::read_to_string(&self.destination).unwrap(), BEFORE);
        assert_eq!(
            fs::read_dir(self.destination.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>(),
            ["openmw.cfg"]
        );
    }
}

#[track_caller]
fn assert_stale(error: OpenMwConfigError) {
    assert_eq!(error, OpenMwConfigError::Refused(Code::StalePlan));
}

#[test]
fn apply_refuses_a_profile_that_became_malformed_after_preview() {
    let mut project = Project::new();
    project.add_mod("Mod");
    let modlist = project.profile_path("modlist.toml");
    let original = fs::read(&modlist).unwrap();

    let preview = project.preview();
    fs::write(&modlist, "this is not a modlist document\n").unwrap();
    assert_eq!(
        project.fresh_preview_error(),
        OpenMwConfigError::Refused(Code::Io)
    );
    assert_stale(project.apply(preview));
    project.assert_only_config();

    fs::write(&modlist, &original).unwrap();
    let preview = project.preview();
    fs::remove_file(project.profile_path("loadorder.txt")).unwrap();
    assert_eq!(
        project.fresh_preview_error(),
        OpenMwConfigError::Refused(Code::Io)
    );
    assert_stale(project.apply(preview));
    project.assert_only_config();
}

#[test]
fn apply_refuses_a_newly_added_bsa_name_as_stale() {
    let mut project = Project::new();
    let folder = project.add_mod("Mod");
    fs::write(folder.join("Old.bsa"), b"").unwrap();

    let preview = project.preview();
    fs::write(folder.join(" New.bsa"), b"").unwrap();
    assert_eq!(
        project.fresh_preview_error(),
        OpenMwConfigError::Refused(Code::InvalidRequest)
    );
    assert_stale(project.apply(preview));
    project.assert_only_config();
}
