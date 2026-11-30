//! Implementer-owned Linux root tests.

use std::ffi::CString;
use std::fs;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use tempfile::TempDir;

use super::*;

const FS_IMMUTABLE_FL: libc::c_long = 0x0000_0010;
const FS_APPEND_FL: libc::c_long = 0x0000_0020;
const FS_ENCRYPT_FL: libc::c_long = 0x0000_0800;
const FS_VERITY_FL: libc::c_long = 0x0010_0000;
const FS_NOCOW_FL: libc::c_long = 0x0080_0000;
const FS_DAX_FL: libc::c_long = 0x0200_0000;

const LAYOUT: GameLayout = GameLayout::nested(
    "Data",
    &[marduk_core::root_identity::MarkerGroup::install(&[
        "fixture.marker",
    ])],
);

fn scratch() -> TempDir {
    if let Some(parent) = std::env::var_os("MARDUK_M1_GAME_SCRATCH") {
        tempfile::tempdir_in(parent).expect("scratch parent")
    } else {
        // The oracle uses the same non-tmpfs default.
        tempfile::tempdir_in("/var/tmp").expect("Btrfs/ext4 scratch parent")
    }
}

fn layout_at(install: &Path) {
    fs::create_dir_all(install.join("Data")).expect("Data");
    fs::write(install.join("fixture.marker"), b"inert marker").expect("marker");
}

#[test]
fn extent_mapped_flags_are_supported() {
    assert!(flags_are_supported(0));
    assert!(flags_are_supported(0x0008_0000));
}

#[test]
fn library_staging_accepts_btrfs() {
    assert!(library_filesystem_qualified(BTRFS_SUPER_MAGIC));
}

#[test]
fn library_staging_accepts_tmpfs() {
    assert!(library_filesystem_qualified(TMPFS_SUPER_MAGIC));
}

#[test]
fn library_staging_refuses_ext4() {
    const EXT4_SUPER_MAGIC: u64 = 0xef53;
    assert!(!library_filesystem_qualified(EXT4_SUPER_MAGIC));
}

#[test]
fn library_staging_refuses_ntfs_mounts() {
    // ntfs-3g reports FUSE; the kernel `ntfs3` driver reports NTFS3. Neither
    // has run-time library evidence.
    const FUSE_SUPER_MAGIC: u64 = 0x6573_5546;
    const NTFS3_SUPER_MAGIC: u64 = 0x7366_7433;
    assert!(!library_filesystem_qualified(FUSE_SUPER_MAGIC));
    assert!(!library_filesystem_qualified(NTFS3_SUPER_MAGIC));
}

#[test]
fn library_staging_refuses_an_unrecognised_magic() {
    assert!(!library_filesystem_qualified(0));
    assert!(!library_filesystem_qualified(0x1234_5678));
}

#[test]
fn an_unrecognised_magic_maps_to_other_and_stays_unproven() {
    let class = volume_class(0x1234_5678);
    assert_eq!(class, VolumeClass::Other);
    for capability in [
        Capability::LibraryStaging,
        Capability::EffectPrimitives,
        Capability::NativeEffects,
    ] {
        for route in [Route::Adapter, Route::Import, Route::Deploy, Route::Restore] {
            assert!(
                !available(capability, route, Os::Linux, class),
                "{capability} {route:?} on an unrecognised Linux magic"
            );
        }
    }
}

#[test]
fn library_volume_qualification_reads_the_observed_root() {
    let directory = scratch();
    let file = open_directory(directory.path()).expect("scratch directory");
    let (magic, _) = statfs_of(&file).expect("statfs");
    assert_eq!(
        library_volume_qualified(directory.path()),
        library_filesystem_qualified(magic)
    );
    assert!(!library_volume_qualified(&directory.path().join("absent")));
}

#[test]
fn immutable_append_encrypt_verity_and_cow_flags_are_refused() {
    for flag in [
        FS_IMMUTABLE_FL,
        FS_APPEND_FL,
        FS_ENCRYPT_FL,
        FS_VERITY_FL,
        FS_NOCOW_FL,
        FS_DAX_FL,
    ] {
        assert!(!flags_are_supported(flag), "accepted {flag:#x}");
    }
}

#[test]
fn ordinary_user_modifiable_flags_are_refused() {
    const FS_SYNC_FL: libc::c_long = 0x0000_0008;
    const FS_NODUMP_FL: libc::c_long = 0x0000_0040;
    assert!(!flags_are_supported(FS_SYNC_FL));
    assert!(!flags_are_supported(FS_NODUMP_FL));
}

#[test]
fn existing_file_with_user_xattr_is_unsupported_metadata() {
    let directory = scratch();
    let install = directory.path().join("game");
    layout_at(&install);
    let file = install.join("Data/mod.dds");
    fs::write(&file, b"payload").expect("fixture file");

    let path = CString::new(file.as_os_str().as_bytes()).expect("path");
    let name = c"user.marduk_test";
    let value = b"x";
    let set = unsafe {
        libc::setxattr(
            path.as_ptr(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };
    if set != 0 {
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EOPNOTSUPP) | Some(libc::EPERM) => {
                eprintln!("not run: scratch filesystem refuses user xattrs: {error}");
                return;
            }
            _ => panic!("setting a test xattr failed: {error}"),
        }
    }

    let binding = bind_installation(&install, &LAYOUT).expect("bind installation");
    let target = resolve_existing_parent(&binding, &RelativePath::parse("mod.dds").unwrap())
        .expect("resolve existing leaf");
    assert!(matches!(
        observe_target(&target),
        Ok(TargetObservation::Unsupported {
            reason: UnsupportedReason::Metadata
        })
    ));
}

#[test]
fn existing_file_with_nocow_flag_is_unsupported_metadata_or_not_run() {
    // `_IOW('f', 2, long)` from `linux/fs.h`.
    const FS_IOC_SETFLAGS: libc::c_ulong = 0x4008_6602;

    let directory = scratch();
    let install = directory.path().join("game");
    layout_at(&install);
    let file = install.join("Data/nocow.dds");
    fs::File::create(&file).expect("empty fixture file");
    let handle = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&file)
        .expect("open fixture");

    let mut flags: libc::c_long = 0;
    if unsafe { libc::ioctl(handle.as_raw_fd(), FS_IOC_GETFLAGS, &mut flags) } != 0 {
        eprintln!(
            "not run: GETFLAGS unavailable: {}",
            std::io::Error::last_os_error()
        );
        return;
    }
    let wanted = flags | FS_NOCOW_FL;
    if unsafe { libc::ioctl(handle.as_raw_fd(), FS_IOC_SETFLAGS, &wanted) } != 0 {
        eprintln!(
            "not run: scratch filesystem refuses FS_NOCOW_FL: {}",
            std::io::Error::last_os_error()
        );
        return;
    }
    drop(handle);

    let binding = bind_installation(&install, &LAYOUT).expect("bind installation");
    let target = resolve_existing_parent(&binding, &RelativePath::parse("nocow.dds").unwrap())
        .expect("resolve existing leaf");
    assert!(matches!(
        observe_target(&target),
        Ok(TargetObservation::Unsupported {
            reason: UnsupportedReason::Metadata
        })
    ));
}

#[test]
fn deploy_target_reuses_the_existing_spelling() {
    let directory = scratch();
    let install = directory.path().join("game");
    layout_at(&install);
    fs::create_dir(install.join("Data/Textures")).expect("textures");
    fs::write(install.join("Data/Textures/winner.dds"), b"vanilla").expect("vanilla");

    let binding = bind_installation(&install, &LAYOUT).expect("bind installation");
    let target = resolve_existing_parent(
        &binding,
        &RelativePath::parse("textures/WINNER.DDS").unwrap(),
    )
    .expect("resolve target");
    assert_eq!(
        target.public_path(),
        install.join("Data/Textures/winner.dds")
    );
    assert_eq!(target.leaf(), "winner.dds");
}

#[test]
fn deploy_and_overlay_resolve_the_same_existing_spelling() {
    let directory = scratch();
    let install = directory.path().join("game");
    layout_at(&install);
    fs::create_dir(install.join("Data/Textures")).expect("textures");
    fs::write(install.join("Data/Textures/Winner.dds"), b"vanilla").expect("winner");

    let binding = bind_installation(&install, &LAYOUT).expect("bind installation");
    let deploy = resolve_existing_parent(
        &binding,
        &RelativePath::parse("textures/winner.dds").unwrap(),
    )
    .expect("deploy target");
    let overlay =
        crate::effects::resolve_existing_spelling(&install.join("Data"), "textures/winner.dds")
            .expect("overlay spelling");

    assert_eq!(overlay, install.join("Data/Textures/Winner.dds"));
    assert_eq!(deploy.public_path(), overlay);
}

#[test]
fn deploy_target_refuses_two_case_aliases() {
    let directory = scratch();
    let install = directory.path().join("game");
    layout_at(&install);
    fs::create_dir(install.join("Data/Textures")).expect("Textures");
    fs::create_dir(install.join("Data/textures")).expect("textures");

    let binding = bind_installation(&install, &LAYOUT).expect("bind installation");
    assert_eq!(
        resolve_existing_parent(
            &binding,
            &RelativePath::parse("TEXTURES/winner.dds").unwrap()
        )
        .err(),
        Some(RootError::AmbiguousName)
    );
}
