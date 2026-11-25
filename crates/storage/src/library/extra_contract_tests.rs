//! Post-freeze library witnesses.
//!
//! `contract_tests.rs` is frozen byte-for-byte; new witnesses are added here
//! instead so the oracle keeps its recorded content and the additions stay
//! distinguishable from it.

#[allow(dead_code)]
#[path = "../../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

// Keep the named witnesses discoverable by `cargo test --lib extra_contract_tests`.
mod library_contract {
    use marduk_core::ids::{MemberId, ProfileId};
    use marduk_core::import::{BeginImport, ImportTarget, NamedProfile, ProfileEditError};

    use super::super::Catalog;
    use super::zip_fixture::{ClassicZip, Record};

    const FILE: &str = "textures/synthetic.dds";
    const A: &[u8] = b"old revision bytes";
    const B: &[u8] = b"new revision bytes";

    fn open(root: &std::path::Path) -> (Catalog, ProfileId) {
        let mut catalog = Catalog::open_for_test(root).unwrap();
        catalog.proof_seed_installation();
        let view = catalog.create_profile(1, "Default", &[]).unwrap();
        (catalog, ProfileId::new(view.header.id))
    }

    fn append(catalog: &mut Catalog, profile: ProfileId, name: &str, bytes: &[u8]) -> MemberId {
        let token = catalog.profile_token(profile).unwrap();
        let archive = ClassicZip::new(&[Record::file(FILE.as_bytes(), bytes)]).bytes;
        let prepared = catalog
            .prepare_import(
                archive.as_slice(),
                BeginImport {
                    profile,
                    expected_revision: token,
                    target: ImportTarget::Append {
                        display_name: name.to_owned(),
                    },
                },
            )
            .unwrap();
        let snapshot = catalog.publish_import(prepared.id).unwrap();
        snapshot.members.last().unwrap().id
    }

    fn assert_named(named: NamedProfile, members: &[(MemberId, &str)]) {
        assert_eq!(named.snapshot.members.len(), members.len());
        assert_eq!(named.names.len(), members.len());
        for &(id, name) in members {
            assert_eq!(named.names.get(&id).map(String::as_str), Some(name));
        }
    }

    #[cfg(unix)]
    #[test]
    fn revisions_directory_is_private_to_the_owner() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let catalog = Catalog::open(tmp.path()).unwrap();
        for directory in ["revisions", "profiles", "mods"] {
            let path = tmp.path().join(directory);
            assert!(path.is_dir(), "{directory}");
            assert_eq!(
                path.metadata().unwrap().permissions().mode() & 0o777,
                0o700,
                "{directory}"
            );
        }
        drop(catalog);

        Catalog::open(tmp.path()).unwrap();
        assert_eq!(
            tmp.path()
                .join("revisions")
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }

    #[test]
    fn reorder_named_returns_names_from_the_same_transaction() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut catalog, profile) = open(tmp.path());
        let member_a = append(&mut catalog, profile, "A", A);
        let member_b = append(&mut catalog, profile, "B", B);
        let at = catalog.profile_token(profile).unwrap();

        let named = catalog.order(profile, at, &[member_b, member_a]).unwrap();
        assert_named(named, &[(member_b, "B"), (member_a, "A")]);

        let stale = catalog
            .order(profile, at, &[member_b, member_a])
            .unwrap_err();
        assert_eq!(stale, ProfileEditError::StalePlan);
    }
}
