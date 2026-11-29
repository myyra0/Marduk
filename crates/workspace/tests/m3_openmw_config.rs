use std::{collections::BTreeSet, ffi::OsString, fs, path::Path};

use marduk_games::DeployCapability;
use marduk_games::openmw::{ConfigPlan, GroundcoverSelection};
use marduk_workspace::{
    Code, ConfigCounts, ConfigError, ConfigPreview, ConfigPreviewRequest, ConfigToken, Workspace,
};
use sha2::{Digest, Sha256};

const BEFORE: &[u8] = b"# keep  \r\nContent = Old.esp\r\n\r\n";
const AFTER: &[u8] = b"# keep  \n\n\
    content=Morrowind.esm\n\
    content=Tribunal.esm\n\
    content=Bloodmoon.esm\n\
    content=Quest.esp\n\
    groundcover=Grass.esp\n\
    fallback-archive=Morrowind.bsa\n\
    fallback-archive=Tribunal.bsa\n\
    fallback-archive=Bloodmoon.bsa\n\
    fallback-archive=Extra.bsa\n";

fn request(destination: &Path) -> ConfigPreviewRequest {
    let title = marduk_games::titles::title("morrowind_openmw").unwrap();
    let DeployCapability::Config(spec) = title.deploy() else {
        panic!("expected config deploy");
    };
    ConfigPreviewRequest {
        destination: destination.to_owned(),
        spec,
        plan: ConfigPlan {
            data_dirs: Vec::new(),
            enabled_content: vec!["Quest.esp".into(), "Grass.esp".into()],
            groundcover: GroundcoverSelection::Explicit(vec!["Grass.esp".into()]),
            fallback_archives: Some(vec!["Extra.bsa".into()]),
        },
    }
}

fn token(bytes: &[u8]) -> ConfigToken {
    ConfigToken {
        len: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

fn names(parent: &Path) -> BTreeSet<OsString> {
    fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect()
}

#[track_caller]
fn preview(workspace: &Workspace, destination: &Path) -> ConfigPreview {
    let result = workspace.config_preview(request(destination));
    assert!(result.is_ok(), "preview refused: {result:?}");
    result.unwrap()
}

#[test]
fn openmw_config_preview_writes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    let destination = parent.join("openmw.cfg");
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, BEFORE).unwrap();
    let siblings = names(&parent);
    let modified = fs::metadata(&destination).unwrap().modified().unwrap();

    let data_dir = temp.path().join("User Mods");
    let mut args = request(&destination);
    args.plan.data_dirs.push(data_dir.clone());
    let report = workspace.config_preview(args);
    assert!(report.is_ok(), "preview refused: {report:?}");
    let report = report.unwrap();
    let mut rendered =
        format!("# keep  \n\ndata=\"{}\"\n", data_dir.to_str().unwrap()).into_bytes();
    rendered.extend_from_slice(AFTER.strip_prefix(b"# keep  \n\n").unwrap());
    assert_eq!(report.current(), token(BEFORE));
    assert_eq!(report.rendered(), token(&rendered));
    assert_eq!(
        report.managed(),
        ConfigCounts {
            data: 1,
            content: 4,
            groundcover: 1,
            fallback_archives: 4,
        }
    );
    assert_eq!(fs::read(&destination).unwrap(), BEFORE);
    assert_eq!(
        fs::metadata(&destination).unwrap().modified().unwrap(),
        modified
    );
    assert_eq!(names(&parent), siblings);
    assert!(!data_dir.exists());
}

#[test]
fn openmw_config_apply_refuses_a_changed_document() {
    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    let destination = parent.join("openmw.cfg");
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, BEFORE).unwrap();
    let siblings = names(&parent);
    let reviewed = preview(&workspace, &destination);

    // Same length as BEFORE: length alone cannot recognize this edit.
    let changed = b"# edit  \r\nContent = Old.esp\r\n\r\n";
    assert_eq!(changed.len(), BEFORE.len());
    fs::write(&destination, changed).unwrap();
    assert_eq!(
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(fs::read(&destination).unwrap(), changed);
    assert_eq!(names(&parent), siblings);

    let reviewed = preview(&workspace, &destination);
    let moved = temp.path().join("moved");
    fs::rename(&parent, &moved).unwrap();
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, changed).unwrap();
    assert_eq!(
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(fs::read(&destination).unwrap(), changed);
    assert_eq!(fs::read(moved.join("openmw.cfg")).unwrap(), changed);
    assert_eq!(names(&parent), siblings);
    assert_eq!(names(&moved), siblings);

    let reviewed = preview(&workspace, &destination);
    fs::remove_file(&destination).unwrap();
    assert_eq!(
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::StalePlan))
    );
    assert!(names(&parent).is_empty());
}

#[test]
fn openmw_config_apply_keeps_the_pre_image_and_normalizes_lines() {
    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    let destination = parent.join("openmw.cfg");
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, BEFORE).unwrap();
    let earlier = parent.join(".openmw.cfg.earlier.old");
    fs::write(&earlier, b"earlier backup").unwrap();
    let mut siblings = names(&parent);

    let reviewed = preview(&workspace, &destination);
    let applied = workspace.config_apply(reviewed);
    assert!(applied.is_ok(), "apply refused: {applied:?}");
    let applied = applied.unwrap();
    assert_eq!(applied.document, token(AFTER));
    assert_eq!(fs::read(&destination).unwrap(), AFTER);
    assert_eq!(applied.retained_path.parent(), Some(parent.as_path()));
    assert!(siblings.insert(applied.retained_path.file_name().unwrap().to_owned()));
    assert_eq!(fs::read(&applied.retained_path).unwrap(), BEFORE);
    assert_eq!(fs::read(&earlier).unwrap(), b"earlier backup");
    assert_eq!(names(&parent), siblings);
}

#[test]
fn openmw_config_refuses_invalid_utf8_a_link_or_a_missing_document() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    let destination = parent.join("openmw.cfg");
    fs::create_dir(&parent).unwrap();
    fs::write(&destination, b"# \xff\n").unwrap();

    let refused = |path: &Path, code| {
        assert_eq!(
            workspace.config_preview(request(path)).unwrap_err(),
            ConfigError::Refused(code),
            "{path:?}"
        );
    };
    refused(&destination, Code::InvalidRequest);
    assert_eq!(fs::read(&destination).unwrap(), b"# \xff\n");
    fs::remove_file(&destination).unwrap();
    refused(&destination, Code::TargetUnavailable);
    let missing = parent.join("missing");
    refused(&missing.join("openmw.cfg"), Code::TargetUnavailable);
    assert!(!missing.exists());
    assert!(names(&parent).is_empty());

    refused(Path::new("openmw.cfg"), Code::InvalidPath);
    let other = parent.join("other.cfg");
    fs::write(&other, BEFORE).unwrap();
    refused(&other, Code::InvalidPath);
    fs::create_dir(&destination).unwrap();
    refused(&destination, Code::InvalidPath);

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        fs::remove_dir(&destination).unwrap();
        symlink(&other, &destination).unwrap();
        refused(&destination, Code::InvalidPath);
        fs::remove_file(&destination).unwrap();
        fs::write(&destination, BEFORE).unwrap();
        let alias = temp.path().join("alias");
        symlink(&parent, &alias).unwrap();
        refused(&alias.join("openmw.cfg"), Code::InvalidPath);
        assert_eq!(fs::read(&destination).unwrap(), BEFORE);
        assert_eq!(fs::read(&other).unwrap(), BEFORE);
    }
}
