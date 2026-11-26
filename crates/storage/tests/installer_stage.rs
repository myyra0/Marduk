#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs::{self, File};
use std::io::Cursor;
use std::path::Path;

use marduk_archive::{M1_ZIP_LIMITS, admit_archive};
use marduk_core::ids::ProfileId;
use marduk_core::import::{
    ArchiveError, BeginImport, ImportError, ImportId, ImportTarget, LimitKind, SelectiveMapping,
};
use marduk_core::targets::{RelativePath, RootRole};
use marduk_storage::Catalog;
use sha2::{Digest, Sha256};
use zip_fixture::{ClassicZip, Record};

fn zip(choice: &[u8]) -> Vec<u8> {
    ClassicZip::new(&[
        Record::file(b"base.dds", b"base\n"),
        Record::file(b"skip.dds", b"ignored\n"),
        Record::file(b"b.dds", choice),
    ])
    .bytes
}

fn path(spelling: &str) -> RelativePath {
    RelativePath::parse(spelling).unwrap()
}

fn mapping(targets: &[&[&str]]) -> SelectiveMapping {
    SelectiveMapping {
        label: "reviewed".into(),
        targets_by_entry: targets
            .iter()
            .map(|group| group.iter().map(|name| path(name)).collect())
            .collect(),
    }
}

fn catalog_fixture(root: &Path) -> (Catalog, BeginImport) {
    let mut catalog = Catalog::open(root).unwrap();
    catalog.proof_seed_installation();
    catalog.create_profile(1, "Fixture", &[]).unwrap();
    let profile = ProfileId::new(1);
    let plan = BeginImport {
        profile,
        expected_revision: catalog.profile_token(profile).unwrap(),
        target: ImportTarget::Append {
            display_name: "Selected".into(),
        },
    };
    (catalog, plan)
}

#[track_caller]
fn assert_unpublished(catalog: &mut Catalog, plan: &BeginImport, prepared: &[ImportId]) {
    let snapshot = catalog.snapshot(plan.profile).unwrap();
    assert_eq!(snapshot.revision, plan.expected_revision);
    assert!(snapshot.members.is_empty());
    assert!(
        fs::read_dir(catalog.root().join("mods"))
            .unwrap()
            .next()
            .is_none()
    );
    assert_eq!(catalog.reconcile().unwrap().prepared, prepared);
}

fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, prefix: &str, files: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().into_string().unwrap());
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                walk(&entry.path(), &format!("{name}/"), files);
            } else {
                assert!(kind.is_file(), "not a regular file: {name}");
                files.push((name, fs::read(entry.path()).unwrap()));
            }
        }
    }

    let mut files = Vec::new();
    walk(root, "", &mut files);
    files.sort();
    files
}

#[test]
fn selected_entries_preserve_review_order_and_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = root.join("reviewed.zip");
    let archive = zip(b"b\n");
    let digest: [u8; 32] = Sha256::digest(&archive).into();
    fs::write(&source, &archive).unwrap();

    let (mut catalog, plan) = catalog_fixture(root);
    let prepared = catalog.prepare_import_selected(
        File::open(&source).unwrap(),
        plan.clone(),
        digest,
        |entries| {
            assert_eq!(
                entries.iter().map(RelativePath::as_str).collect::<Vec<_>>(),
                ["base.dds", "skip.dds", "b.dds"]
            );
            Ok(mapping(&[
                &["textures/base.dds"],
                &[],
                &["textures/choice.dds", "backup/choice.dds"],
            ]))
        },
    );
    if !marduk_platform::library_volume_qualified(root) {
        assert_eq!(prepared.unwrap_err(), ImportError::StageUnavailable);
        assert_unpublished(&mut catalog, &plan, &[]);
        return;
    }
    let prepared = prepared.expect("reviewed selective mapping must prepare successfully");
    assert_eq!(prepared.mapping, "reviewed");
    assert_eq!(prepared.archive_sha256, digest);
    assert_eq!(
        prepared
            .files
            .iter()
            .map(|file| (file.root, file.relative.as_str()))
            .collect::<Vec<_>>(),
        [
            (RootRole::Data, "textures/base.dds"),
            (RootRole::Data, "textures/choice.dds"),
            (RootRole::Data, "backup/choice.dds"),
        ]
    );
    let expected_files = [
        ("backup/choice.dds".into(), b"b\n".to_vec()),
        ("textures/base.dds".into(), b"base\n".to_vec()),
        ("textures/choice.dds".into(), b"b\n".to_vec()),
    ];
    let staged_payload = root
        .join("revisions")
        .join(prepared.id.get().to_string())
        .join("payload");
    assert_eq!(files(&staged_payload), expected_files);
    assert_unpublished(&mut catalog, &plan, &[prepared.id]);

    let changed = zip(b"c\n");
    assert_eq!(changed.len(), archive.len());
    assert_ne!(changed, archive);
    fs::write(&source, changed).unwrap();
    let stale =
        catalog.prepare_import_selected(File::open(&source).unwrap(), plan.clone(), digest, |_| {
            panic!("a stale archive must be refused before invoking the mapper")
        });
    assert_eq!(stale.unwrap_err(), ImportError::StalePlan);
    assert_unpublished(&mut catalog, &plan, &[prepared.id]);

    let invalid_mappings: &[(&str, &[&[&str]])] = &[
        (
            "duplicate canonical destination",
            &[&["textures/base.dds"], &[], &["textures/BASE.dds"]],
        ),
        (
            "file/directory overlap",
            &[&["textures"], &[], &["textures/choice.dds"]],
        ),
        ("zero selected outputs", &[&[], &[], &[]]),
        ("too few source groups", &[&["textures/base.dds"], &[]]),
        (
            "too many source groups",
            &[&["textures/base.dds"], &[], &["textures/choice.dds"], &[]],
        ),
        (
            "mixed-case parent directories",
            &[&["Textures/a.dds"], &[], &["textures/b.dds"]],
        ),
    ];
    for &(case, targets) in invalid_mappings {
        let invalid = catalog
            .prepare_import_selected(archive.as_slice(), plan.clone(), digest, |_| {
                Ok(mapping(targets))
            })
            .unwrap_err();
        assert_eq!(invalid, ImportError::InvalidPath, "{case}");
        assert_unpublished(&mut catalog, &plan, &[prepared.id]);
    }

    let published = catalog.publish_import(prepared.id).unwrap();
    let [member] = published.members.as_slice() else {
        panic!("expected exactly one published member: {published:?}");
    };
    let published_mod = catalog.mod_path_for(member.mod_id.get()).unwrap();
    assert_eq!(files(&published_mod), expected_files);
}

#[test]
fn skipped_member_is_crc_checked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (mut catalog, plan) = catalog_fixture(root);
    let mut skipped = Record::file(b"skip.dds", b"ignored\n");
    skipped.crc ^= 1;
    let archive = ClassicZip::new(&[Record::file(b"base.dds", b"base\n"), skipped]).bytes;
    let corrupt = ArchiveError::CorruptEntry { index: 1 };
    let mut admitted = admit_archive(Cursor::new(&archive), M1_ZIP_LIMITS).unwrap();
    assert_eq!(admitted.stream_entries(|_, _| Ok(())), Err(corrupt.clone()));

    let digest = Sha256::digest(&archive).into();
    let result = catalog.prepare_import_selected(archive.as_slice(), plan.clone(), digest, |_| {
        Ok(mapping(&[&["textures/base.dds"], &[]]))
    });
    let expected = if marduk_platform::library_volume_qualified(root) {
        ImportError::Archive(corrupt)
    } else {
        ImportError::StageUnavailable
    };
    assert_eq!(result.unwrap_err(), expected);
    assert_unpublished(&mut catalog, &plan, &[]);
}

#[test]
fn selected_fan_out_charges_total_extent() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (mut catalog, plan) = catalog_fixture(root);
    let bytes = vec![b'x'; 512 * 1024];
    let archive = ClassicZip::new(&[Record::file(b"base.dds", &bytes)]).bytes;
    let admitted = admit_archive(Cursor::new(&archive), M1_ZIP_LIMITS).unwrap();
    let [entry] = admitted.entries() else {
        panic!("expected exactly one admitted entry");
    };
    let outputs = M1_ZIP_LIMITS.max_total_bytes / entry.uncompressed_len + 1;
    assert!(outputs <= M1_ZIP_LIMITS.max_entries as u64);

    let digest = Sha256::digest(&archive).into();
    let result = catalog.prepare_import_selected(archive.as_slice(), plan.clone(), digest, |_| {
        Ok(SelectiveMapping {
            label: "reviewed".into(),
            targets_by_entry: vec![
                (0..outputs)
                    .map(|index| path(&format!("copies/{index}.dds")))
                    .collect(),
            ],
        })
    });
    let expected = if marduk_platform::library_volume_qualified(root) {
        ImportError::Archive(ArchiveError::LimitExceeded {
            kind: LimitKind::TotalBytes,
        })
    } else {
        ImportError::StageUnavailable
    };
    assert_eq!(result.unwrap_err(), expected);
    assert_unpublished(&mut catalog, &plan, &[]);
}
