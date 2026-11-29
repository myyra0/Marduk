use std::{collections::BTreeSet, ffi::OsString, fs, path::Path};

use marduk_games::openmw::{ConfigPlan, GroundcoverSelection};
use marduk_workspace::{
    Code, OpenMwConfigError, OpenMwConfigPreview, OpenMwConfigPreviewRequest, Workspace,
};

const BEFORE: &[u8] = b"# keep\r\nContent = Old.esp\r\n";

fn request(destination: &Path) -> OpenMwConfigPreviewRequest {
    OpenMwConfigPreviewRequest {
        destination: destination.to_owned(),
        plan: ConfigPlan {
            data_dirs: Vec::new(),
            enabled_content: vec!["Quest.esp".into()],
            groundcover: GroundcoverSelection::Explicit(Vec::new()),
            fallback_archives: Some(Vec::new()),
        },
    }
}

fn names(parent: &Path) -> BTreeSet<OsString> {
    fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect()
}

#[track_caller]
fn preview(workspace: &Workspace, destination: &Path) -> OpenMwConfigPreview {
    let result = workspace.openmw_config_preview(request(destination));
    assert!(result.is_ok(), "preview refused: {result:?}");
    result.unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn apply_refuses_a_fifo_without_writing() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::FileTypeExt;

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    fs::create_dir(&parent).unwrap();
    let destination = parent.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();
    let reviewed = preview(&workspace, &destination);

    fs::remove_file(&destination).unwrap();
    let spelling = std::ffi::CString::new(destination.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(spelling.as_ptr(), 0o600) }, 0);
    assert_eq!(
        workspace.openmw_config_apply(reviewed),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    assert!(
        fs::symlink_metadata(&destination)
            .unwrap()
            .file_type()
            .is_fifo()
    );
    assert_eq!(
        names(&parent),
        BTreeSet::from([OsString::from("openmw.cfg")])
    );
}

#[cfg(unix)]
#[test]
fn preview_and_apply_refuse_a_linked_ancestor() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let real = temp.path().join("real");
    let config = real.join("config");
    fs::create_dir_all(&config).unwrap();
    let destination = config.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();

    let alias = temp.path().join("alias");
    symlink(&real, &alias).unwrap();
    assert_eq!(
        workspace
            .openmw_config_preview(request(&alias.join("config").join("openmw.cfg")))
            .unwrap_err(),
        OpenMwConfigError::Refused(Code::InvalidPath)
    );
    assert_eq!(
        workspace
            .openmw_config_preview(request(
                &config.join("..").join("config").join("openmw.cfg")
            ))
            .unwrap_err(),
        OpenMwConfigError::Refused(Code::InvalidPath)
    );

    // The immediate parent is untouched; only a higher ancestor becomes a link.
    let reviewed = preview(&workspace, &destination);
    let moved = temp.path().join("moved");
    fs::rename(&real, &moved).unwrap();
    symlink(&moved, &real).unwrap();
    assert_eq!(
        workspace.openmw_config_apply(reviewed),
        Err(OpenMwConfigError::Refused(Code::StalePlan))
    );
    assert_eq!(
        fs::read(moved.join("config").join("openmw.cfg")).unwrap(),
        BEFORE
    );
    assert_eq!(
        names(&moved.join("config")),
        BTreeSet::from([OsString::from("openmw.cfg")])
    );
}

#[cfg(unix)]
#[test]
fn published_document_keeps_a_read_only_originals_mode() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    fs::create_dir(&parent).unwrap();
    let destination = parent.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o400)).unwrap();
    let original = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    assert_eq!(original, 0o400);

    let reviewed = preview(&workspace, &destination);
    let applied = workspace.openmw_config_apply(reviewed);
    assert!(applied.is_ok(), "apply refused: {applied:?}");
    let applied = applied.unwrap();

    let published = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        published, original,
        "published mode {published:o} must equal the read-only original {original:o}"
    );
    assert_eq!(fs::read(&applied.retained_path).unwrap(), BEFORE);
}

#[cfg(unix)]
#[test]
fn retained_document_is_not_broader_than_the_original() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    fs::create_dir(&parent).unwrap();
    let destination = parent.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o604)).unwrap();
    let original = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    assert_eq!(original, 0o604);

    let reviewed = preview(&workspace, &destination);
    let applied = workspace.openmw_config_apply(reviewed);
    assert!(applied.is_ok(), "apply refused: {applied:?}");
    let applied = applied.unwrap();

    let retained = fs::metadata(&applied.retained_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        retained & !original,
        0,
        "retained mode {retained:o} is broader than the original {original:o}"
    );
    assert_eq!(
        retained, original,
        "retained mode {retained:o} must equal the original {original:o}"
    );
    assert_eq!(fs::read(&applied.retained_path).unwrap(), BEFORE);
}

#[cfg(unix)]
#[test]
fn published_document_is_not_broader_than_the_original() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    fs::create_dir(&parent).unwrap();
    let destination = parent.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o640)).unwrap();
    let original = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    assert_eq!(original, 0o640);

    let reviewed = preview(&workspace, &destination);
    let applied = workspace.openmw_config_apply(reviewed);
    assert!(applied.is_ok(), "apply refused: {applied:?}");
    let applied = applied.unwrap();

    let published = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        published & !original,
        0,
        "published mode {published:o} is broader than the original {original:o}"
    );
    assert_eq!(
        published, original,
        "published mode {published:o} must equal the original {original:o}"
    );
    let retained = fs::metadata(&applied.retained_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        retained, original,
        "the retained pre-image must stay the original bytes object"
    );
    assert_eq!(fs::read(&applied.retained_path).unwrap(), BEFORE);
}
