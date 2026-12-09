//! OpenMW profile projection oracle. Fixture setup uses existing profile operations.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_workspace::{
    Code, ConfigApplied, ConfigBindRequest, ConfigCounts, ConfigError, ConfigProjectPreview,
    ConfigProjectRequest, GroundcoverEditRequest,
};
use serde_json::{Value, json};
use support::{Fixture, expect_ok};

const BEFORE: &str = "# keep  \r\ncontent=Old.esp\r\nfallback-archive=Old.bsa\r\n";
const VANILLA: [&str; 3] = ["Morrowind.esm", "Tribunal.esm", "Bloodmoon.esm"];

struct Project {
    fixture: Fixture,
    request: ConfigProjectRequest,
    data_dir: PathBuf,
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
        let request = ConfigBindRequest {
            installation_id: id("installation"),
            destination: destination.clone(),
        };
        let review = fixture.workspace.config_bind_preview(request).unwrap();
        fixture.workspace.config_bind_apply(review).unwrap();
        Self {
            fixture,
            request: ConfigProjectRequest {
                installation_id: id("installation"),
                profile_id: id("profile"),
                fallback_archives: None,
            },
            data_dir,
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

    fn add_mod(&mut self, name: &str) -> (Value, PathBuf) {
        let view = self.edit_modlist(json!({ "kind": "create_empty", "name": name }));
        let row = view["rows"].as_array().unwrap().last().unwrap();
        let path = self
            .fixture
            .app
            .join("mods")
            .join(row["modId"].as_str().unwrap());
        (row["memberId"].clone(), path)
    }

    fn profile_path(&self, name: &str) -> PathBuf {
        self.fixture
            .app
            .join("profiles")
            .join(self.request.profile_id.to_string())
            .join(name)
    }

    fn loadorder(&self, text: &str) {
        fs::write(self.profile_path("loadorder.txt"), text).unwrap();
    }

    #[track_caller]
    fn preview(&mut self) -> ConfigProjectPreview {
        let result = self
            .fixture
            .workspace
            .config_project_preview(self.request.clone());
        assert!(result.is_ok(), "projection preview refused: {result:?}");
        result.unwrap()
    }

    fn apply(&mut self, preview: ConfigProjectPreview) -> Result<ConfigApplied, ConfigError> {
        self.fixture.workspace.config_project_apply(preview)
    }

    fn config(&self) -> String {
        fs::read_to_string(&self.destination).unwrap()
    }

    fn assert_only_config(&self, expected: &str) {
        assert_eq!(self.config(), expected);
        assert_eq!(
            fs::read_dir(self.destination.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>(),
            ["openmw.cfg"]
        );
    }
}

fn assignments<'a>(config: &'a str, key: &str) -> Vec<&'a str> {
    config
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter_map(|(name, value)| (name == key).then_some(value))
        .collect()
}

fn data_lines(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| format!("\"{}\"", path.to_str().unwrap().replace('&', "&&")))
        .collect()
}

fn assert_same_data_dirs(actual: &[PathBuf], expected: &[PathBuf]) {
    let canonicalize = |paths: &[PathBuf]| {
        paths
            .iter()
            .map(|path| fs::canonicalize(path).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(canonicalize(actual), canonicalize(expected));
}

#[test]
fn projects_enabled_mods_in_priority_order_with_vanilla_first() {
    let mut project = Project::new();
    let (upper, upper_path) = project.add_mod("Alpha");
    let (lower, lower_path) = project.add_mod("Zulu");
    let view = project.edit_modlist(json!({ "kind": "add_separator", "name": "Group" }));
    let separator = view["rows"][2]["memberId"].clone();
    project.edit_modlist(json!({ "kind": "reorder", "memberIds": [lower, separator, upper] }));
    let vanilla = project.data_dir.clone();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&project.destination, fs::Permissions::from_mode(0o640)).unwrap();
    }

    let preview = project.preview();
    assert_same_data_dirs(preview.data_dirs(), &[vanilla, lower_path, upper_path]);
    let reviewed_data = data_lines(preview.data_dirs());
    let applied = project.apply(preview).unwrap();
    assert_eq!(assignments(&project.config(), "data"), reviewed_data);
    assert_eq!(fs::read(&applied.retained_path).unwrap(), BEFORE.as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&project.destination, &applied.retained_path] {
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o640
            );
        }
    }
}

#[test]
fn project_skips_disabled_mods_and_keeps_plugin_order() {
    let mut project = Project::new();
    let (_, enabled) = project.add_mod("Enabled");
    let (disabled, disabled_path) = project.add_mod("Disabled");
    for name in ["A.omwaddon", "Z.esp", "Off.esp"] {
        fs::write(enabled.join(name), b"").unwrap();
    }
    fs::write(disabled_path.join("Disabled.bsa"), b"").unwrap();
    project
        .edit_modlist(json!({ "kind": "set_enabled", "memberIds": [disabled], "enabled": false }));
    project.loadorder("*Z.esp\nOff.esp\n*A.omwaddon\n*builtin.omwscripts\n*morrowind.esm\n");

    let preview = project.preview();
    assert_same_data_dirs(preview.data_dirs(), &[project.data_dir.clone(), enabled]);
    let reviewed_data = data_lines(preview.data_dirs());
    let content = [
        "Morrowind.esm",
        "Tribunal.esm",
        "Bloodmoon.esm",
        "Z.esp",
        "A.omwaddon",
    ];
    assert_eq!(preview.content(), &content);
    project.apply(preview).unwrap();
    let config = project.config();
    assert_eq!(assignments(&config, "content"), content);
    assert_eq!(assignments(&config, "data"), reviewed_data);
    assert_eq!(
        assignments(&config, "fallback-archive"),
        ["Morrowind.bsa", "Tribunal.bsa", "Bloodmoon.bsa"]
    );
}

#[test]
fn project_separates_groundcover_and_collects_mod_bsas() {
    let mut project = Project::new();
    let (_, low) = project.add_mod("Lower");
    let (_, high) = project.add_mod("Higher");
    for (directory, names) in [
        (
            &low,
            &["Grass.esp", "Z-low.BSA", "A-shared.bsa", "morrowind.BSA"][..],
        ),
        (
            &high,
            &["Quest.esp", "High.bsa", "a-SHARED.BSA", "Readme.txt"][..],
        ),
    ] {
        for name in names {
            fs::write(directory.join(name), b"").unwrap();
        }
    }
    fs::create_dir(low.join("nested")).unwrap();
    fs::write(low.join("nested/Nested.bsa"), b"").unwrap();
    fs::create_dir(high.join("Directory.bsa")).unwrap();
    project.loadorder("*Grass.esp\n*Quest.esp\nOffGrass.esp\n");
    fs::write(
        &project.destination,
        format!("{BEFORE}groundcover=Old Grass.esp\n"),
    )
    .unwrap();
    project
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: project.request.profile_id.to_string(),
            at: None,
            names: vec!["grass.ESP".into(), "OffGrass.esp".into()],
            classified: true,
        })
        .unwrap();

    let preview = project.preview();
    let content = [
        "Morrowind.esm",
        "Tribunal.esm",
        "Bloodmoon.esm",
        "Quest.esp",
    ];
    assert_eq!(preview.content(), &content);
    project.apply(preview).unwrap();
    let config = project.config();
    assert_eq!(assignments(&config, "content"), content);
    assert_eq!(assignments(&config, "groundcover"), ["grass.ESP"]);
    assert_eq!(
        assignments(&config, "fallback-archive"),
        [
            "Morrowind.bsa",
            "Tribunal.bsa",
            "Bloodmoon.bsa",
            "A-shared.bsa",
            "Z-low.BSA",
            "High.bsa"
        ]
    );

    project.request.fallback_archives = Some(vec!["Override.bsa".into(), "override.BSA".into()]);
    let preview = project.preview();
    project.apply(preview).unwrap();
    assert_eq!(
        assignments(&project.config(), "fallback-archive"),
        [
            "Morrowind.bsa",
            "Tribunal.bsa",
            "Bloodmoon.bsa",
            "Override.bsa"
        ]
    );
}

#[test]
fn project_preview_reports_without_writing() {
    let mut project = Project::new();
    let (_, folder) = project.add_mod("Grass");
    for name in ["Grass.esp", "Grass.bsa"] {
        fs::write(folder.join(name), b"").unwrap();
    }
    let loadorder = "*Grass.esp\n";
    project.loadorder(loadorder);
    let before = format!("{BEFORE}groundcover=Grass.esp\n");
    fs::write(&project.destination, &before).unwrap();
    let modified = fs::metadata(&project.destination)
        .unwrap()
        .modified()
        .unwrap();
    let modlist = fs::read(project.profile_path("modlist.toml")).unwrap();

    let preview = project.preview();
    assert_same_data_dirs(preview.data_dirs(), &[project.data_dir.clone(), folder]);
    assert_eq!(preview.content(), &VANILLA);
    assert_eq!(
        preview.managed(),
        ConfigCounts {
            data: 2,
            content: 3,
            groundcover: 1,
            fallback_archives: 4
        }
    );
    project.assert_only_config(&before);
    assert_eq!(
        fs::metadata(&project.destination)
            .unwrap()
            .modified()
            .unwrap(),
        modified
    );
    assert_eq!(
        fs::read(project.profile_path("loadorder.txt")).unwrap(),
        loadorder.as_bytes()
    );
    assert_eq!(
        fs::read(project.profile_path("modlist.toml")).unwrap(),
        modlist
    );
    assert!(!project.profile_path("groundcover.txt").exists());

    project.apply(preview).unwrap();
    assert_eq!(assignments(&project.config(), "groundcover"), ["Grass.esp"]);
}

#[test]
fn project_apply_refuses_a_changed_profile_or_config() {
    let mut project = Project::new();
    let (_, folder) = project.add_mod("Mod");
    project.loadorder("*Quest.esp\n");
    fs::write(folder.join("Quest.esp"), b"").unwrap();
    let changed_config = BEFORE.replace("# keep", "# edit");
    for input in [
        "modlist",
        "loadorder",
        "groundcover",
        "archives",
        "config",
        "selection",
    ] {
        let preview = project.preview();
        match input {
            "modlist" => {
                let path = project.profile_path("modlist.toml");
                let old = fs::read_to_string(&path).unwrap();
                fs::write(path, format!("{old}\n# review must bind the bytes\n")).unwrap();
            }
            "loadorder" => project.loadorder("*Quest.esp\n# same enabled rows\n"),
            "groundcover" => fs::write(project.profile_path("groundcover.txt"), b"").unwrap(),
            "archives" => fs::write(folder.join("New.bsa"), b"").unwrap(),
            "config" => fs::write(&project.destination, &changed_config).unwrap(),
            "selection" => {
                let installation = project.request.installation_id.to_string();
                let other = expect_ok(project.fixture.send(
                    "create_profile",
                    json!({ "installationId": installation, "name": "Other" }),
                ));
                expect_ok(project.fixture.send(
                    "select_profile",
                    json!({ "installationId": installation, "profileId": other["profile"]["id"] }),
                ));
            }
            _ => unreachable!(),
        }
        assert_eq!(
            project.apply(preview),
            Err(ConfigError::Refused(Code::StalePlan)),
            "changed {input}"
        );
        project.assert_only_config(if matches!(input, "config" | "selection") {
            &changed_config
        } else {
            BEFORE
        });
    }
    let result = project
        .fixture
        .workspace
        .config_project_preview(project.request.clone());
    assert_eq!(result.unwrap_err(), ConfigError::Refused(Code::StalePlan));
}

#[test]
fn project_refuses_a_missing_mod_folder() {
    let mut project = Project::new();
    let (_, missing) = project.add_mod("Missing");
    let saved = project.fixture.temp.path().join("moved-mod");
    fs::rename(&missing, &saved).unwrap();
    let result = project
        .fixture
        .workspace
        .config_project_preview(project.request.clone());
    assert_eq!(
        result.unwrap_err(),
        ConfigError::Refused(Code::TargetUnavailable)
    );
    project.assert_only_config(BEFORE);

    fs::rename(&saved, &missing).unwrap();
    project.request.fallback_archives = Some(Vec::new());
    let preview = project.preview();
    fs::remove_dir(&missing).unwrap();
    assert_eq!(
        project.apply(preview),
        Err(ConfigError::Refused(Code::TargetUnavailable))
    );
    project.assert_only_config(BEFORE);
}
