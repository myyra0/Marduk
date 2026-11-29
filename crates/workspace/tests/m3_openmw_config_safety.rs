use std::{collections::BTreeSet, ffi::OsString, fs, path::Path};

use marduk_games::DeployCapability;
use marduk_games::openmw::{ConfigPlan, GroundcoverSelection};
use marduk_workspace::{Code, ConfigError, ConfigPreview, ConfigPreviewRequest, Workspace};

const BEFORE: &[u8] = b"# keep\r\nContent = Old.esp\r\n";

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
fn preview(workspace: &Workspace, destination: &Path) -> ConfigPreview {
    let result = workspace.config_preview(request(destination));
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
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::StalePlan))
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
            .config_preview(request(&alias.join("config").join("openmw.cfg")))
            .unwrap_err(),
        ConfigError::Refused(Code::InvalidPath)
    );
    assert_eq!(
        workspace
            .config_preview(request(
                &config.join("..").join("config").join("openmw.cfg")
            ))
            .unwrap_err(),
        ConfigError::Refused(Code::InvalidPath)
    );

    // The immediate parent is untouched; only a higher ancestor becomes a link.
    let reviewed = preview(&workspace, &destination);
    let moved = temp.path().join("moved");
    fs::rename(&real, &moved).unwrap();
    symlink(&moved, &real).unwrap();
    assert_eq!(
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::StalePlan))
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
    let applied = workspace.config_apply(reviewed);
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
    let applied = workspace.config_apply(reviewed);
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
    let applied = workspace.config_apply(reviewed);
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

#[cfg(target_os = "linux")]
#[test]
fn published_document_refuses_a_different_owner_or_group() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    fs::create_dir(&parent).unwrap();
    let destination = parent.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o640)).unwrap();
    let original = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    let spelling = std::ffi::CString::new(destination.as_os_str().as_bytes()).unwrap();

    // Same mode bits, different access: the owner sees the file through a
    // different identity, or the group names a different set of readers. The
    // staged sibling is always created by this process, so either change makes
    // it disagree with the original.
    let changed = if (unsafe { libc::geteuid() }) == 0 {
        (unsafe { libc::chown(spelling.as_ptr(), 1, u32::MAX) }) == 0
    } else {
        let mut groups = [0 as libc::gid_t; 64];
        let count = unsafe { libc::getgroups(groups.len() as i32, groups.as_mut_ptr()) };
        if count < 0 {
            panic!("getgroups failed: {}", std::io::Error::last_os_error());
        }
        let current = fs::metadata(&destination).unwrap().gid();
        groups[..count as usize]
            .iter()
            .copied()
            .find(|gid| *gid != current)
            .is_some_and(|gid| (unsafe { libc::chown(spelling.as_ptr(), u32::MAX, gid) }) == 0)
    };
    if !changed {
        eprintln!(
            "not run: the test user cannot give the document a different owner or group; \
             the mismatch refusal is not witnessed here"
        );
        return;
    }

    let reviewed = preview(&workspace, &destination);
    assert_eq!(
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::Io))
    );
    assert_eq!(fs::read(&destination).unwrap(), BEFORE);
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        original
    );
    assert_eq!(
        names(&parent),
        BTreeSet::from([OsString::from("openmw.cfg")])
    );
}

#[cfg(target_os = "linux")]
#[test]
fn published_document_refuses_an_extended_access_acl() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    const ACL_UNDEFINED_ID: u32 = u32::MAX;
    // `struct posix_acl_xattr_entry` for a read grant to the owner and the
    // owning group, plus the required mask. A five-entry ACL (rather than a
    // mode-equivalent three-entry one) is what an extended access ACL stores.
    const USER_OBJ: u16 = 0x01;
    const USER: u16 = 0x02;
    const GROUP_OBJ: u16 = 0x04;
    const MASK: u16 = 0x10;
    const OTHER: u16 = 0x20;

    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let parent = temp.path().join("config");
    fs::create_dir(&parent).unwrap();
    let destination = parent.join("openmw.cfg");
    fs::write(&destination, BEFORE).unwrap();
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o640)).unwrap();
    let original = fs::metadata(&destination).unwrap().permissions().mode() & 0o777;
    let spelling = std::ffi::CString::new(destination.as_os_str().as_bytes()).unwrap();
    let owner = fs::metadata(&destination).unwrap().uid();

    let mut blob = 2u32.to_le_bytes().to_vec();
    for (tag, perm, id) in [
        (USER_OBJ, 6u16, ACL_UNDEFINED_ID),
        (USER, 4, owner),
        (GROUP_OBJ, 4, ACL_UNDEFINED_ID),
        (MASK, 4, ACL_UNDEFINED_ID),
        (OTHER, 0, ACL_UNDEFINED_ID),
    ] {
        blob.extend_from_slice(&tag.to_le_bytes());
        blob.extend_from_slice(&perm.to_le_bytes());
        blob.extend_from_slice(&id.to_le_bytes());
    }
    let set = unsafe {
        libc::setxattr(
            spelling.as_ptr(),
            c"system.posix_acl_access".as_ptr(),
            blob.as_ptr().cast(),
            blob.len(),
            0,
        )
    };
    if set != 0 {
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(code) if code == libc::ENOTSUP || code == libc::EOPNOTSUPP => {
                eprintln!("not run: the filesystem has no POSIX ACL support: {error}");
                return;
            }
            _ => panic!("setting a test access ACL failed: {error}"),
        }
    }

    let reviewed = preview(&workspace, &destination);
    assert_eq!(
        workspace.config_apply(reviewed),
        Err(ConfigError::Refused(Code::Io))
    );
    assert_eq!(fs::read(&destination).unwrap(), BEFORE);
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        original
    );
    assert_eq!(
        names(&parent),
        BTreeSet::from([OsString::from("openmw.cfg")])
    );
}
