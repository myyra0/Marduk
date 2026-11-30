//! P7 source-boundary oracle. Behavior is pinned by the OpenMW integration tests.

use std::fs;
use std::path::{Path, PathBuf};

const WORKSPACE: &str = "crates/workspace/src";
const TAURI: &str = "app/src-tauri/src";
const FRONTEND: &str = "app/src";
const FEATURE: &str = "crates/games/src/features/openmw";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn source(file: &str) -> String {
    fs::read_to_string(repo().join(file)).unwrap_or_default()
}

fn production_sources(root: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            if name != "tests" && name != "fixtures" {
                paths.extend(production_sources(&path));
            }
        } else if !name.ends_with("_tests.rs")
            && !name.contains(".test.")
            && !name.contains(".spec.")
            && matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("rs" | "ts" | "tsx" | "js" | "jsx")
            )
        {
            paths.push(path);
        }
    }
    paths.sort();
    paths
}

#[test]
fn workspace_has_no_openmw_production_modules() {
    let root = repo().join(WORKSPACE);
    for lane in ["config_deploy.rs", "external_launch.rs"] {
        assert!(root.join(lane).is_file(), "missing workspace lane: {lane}");
    }
    let old_modules: Vec<_> = production_sources(&root)
        .into_iter()
        .filter(|path| {
            path.file_stem()
                .unwrap()
                .to_string_lossy()
                .starts_with("openmw")
        })
        .collect();
    assert!(
        old_modules.is_empty(),
        "title-specific modules: {old_modules:?}"
    );
}

#[test]
fn games_owns_openmw_config_format_and_argv() {
    let root = repo().join(FEATURE);
    assert!(root.is_dir(), "missing games feature: {FEATURE}");
    let feature = production_sources(&root)
        .iter()
        .map(|path| fs::read_to_string(path).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let workspace = ["config_deploy.rs", "external_launch.rs"]
        .map(|lane| source(&format!("{WORKSPACE}/{lane}")))
        .join("\n");
    let descriptor = source("crates/games/src/titles/morrowind_openmw.rs");
    let tauri = source(&format!("{TAURI}/commands.rs"));

    assert!(
        feature.contains("fn render_config("),
        "renderer is outside the games feature"
    );
    for rule in [
        "\"openmw.cfg\"",
        "\"--replace\"",
        "\"--config\"",
        "\"content\"",
        "\"groundcover\"",
        "\"fallback-archive\"",
        "\"data\"",
    ] {
        assert!(
            feature.contains(rule),
            "OpenMW policy missing from games feature: {rule}"
        );
        assert!(
            !workspace.contains(rule),
            "OpenMW policy in workspace lane: {rule}"
        );
        assert!(
            !descriptor.contains(rule),
            "OpenMW policy in title wiring: {rule}"
        );
        assert!(!tauri.contains(rule), "OpenMW policy in Tauri: {rule}");
    }
    assert!(
        !tauri.contains("&[\"cfg\"]"),
        "the desktop picker must not hardcode a config file extension"
    );
    for effect in ["std::fs", "std::process", "Command::new"] {
        assert!(
            !feature.contains(effect),
            "games feature contains an effect: {effect}"
        );
    }
}

#[test]
fn config_deploy_is_selected_by_deploy_capability() {
    let lane = source(&format!("{WORKSPACE}/config_deploy.rs"));
    assert!(
        lane.contains("DeployCapability::Config("),
        "missing Config dispatch"
    );
    for other_route in [
        "PluginCapability",
        "LaunchCapability",
        "marduk_games::openmw",
        "features::openmw",
        "ConfigFormat::OpenMw",
    ] {
        assert!(
            !lane.contains(other_route),
            "config deploy must get its format from ConfigSpec, not {other_route}"
        );
    }
    assert!(
        lane.contains("ConfigSpec"),
        "workspace must receive the adapter through ConfigSpec"
    );
}

#[test]
fn external_launch_is_selected_by_launch_capability() {
    let lane = source(&format!("{WORKSPACE}/external_launch.rs"));
    assert!(
        lane.contains("LaunchCapability::ExternalProgram("),
        "missing ExternalProgram dispatch"
    );
    for other_route in [
        "DeployCapability",
        "config_directory_args(",
        "features::openmw",
    ] {
        assert!(
            !lane.contains(other_route),
            "external launch must get reviewed argv shape from ExternalProgramSpec, not {other_route}"
        );
    }
}

#[test]
fn production_dispatch_and_api_names_are_not_openmw_specific() {
    let repo = repo();
    let keys: Vec<_> = marduk_games::titles::registered_titles()
        .iter()
        .map(|title| title.key().to_ascii_uppercase())
        .collect();
    let mut offences = Vec::new();
    for root in [WORKSPACE, TAURI, FRONTEND] {
        let files = production_sources(&repo.join(root));
        assert!(!files.is_empty(), "dispatch guard did not scan {root}");
        for file in files {
            let text = fs::read_to_string(&file).unwrap();
            let relative = file
                .strip_prefix(&repo)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            // Inline test modules in the guarded Rust sources are at the end.
            let production = text.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
            for (number, line) in production.lines().enumerate() {
                let line = line.split("//").next().unwrap().trim();
                // An external test module's name and filename aren't production API.
                if line.ends_with("_tests;") || line.contains("_tests.rs\"") {
                    continue;
                }
                for name in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    let upper = name.to_ascii_uppercase();
                    let title_key = keys.iter().any(|key| {
                        upper.strip_suffix("_KEY") == Some(key.as_str())
                            || (upper == *key
                                && (key.contains('_')
                                    || ['"', '\'', '`'].iter().any(|quote| {
                                        line.contains(&format!("{quote}{name}{quote}"))
                                    })))
                    });
                    if !title_key && !upper.contains("OPENMW") {
                        continue;
                    }
                    // These are catalogue identity/display data, not routes.
                    if (relative == "app/src/data/demoApi.ts"
                        && matches!(name, "skyrim_se" | "morrowind_openmw" | "OpenMW"))
                        || (relative == "app/src/data/demo.ts" && name == "skyrim_se")
                    {
                        continue;
                    }
                    // P9 owns the separate existing Skyrim policy imports.
                    if name == "skyrim_se"
                        && (line == "use marduk_games::skyrim_se;" || line.contains("skyrim_se::"))
                    {
                        continue;
                    }
                    // Optional groundcover editing is outside the P7 lanes.
                    if relative == "crates/workspace/src/content_edits.rs" && name == "openmw" {
                        continue;
                    }
                    offences.push(format!("{relative}:{}: {name}", number + 1));
                }
            }
        }
    }
    assert!(
        offences.is_empty(),
        "title-specific production names:\n{}",
        offences.join("\n")
    );
}
