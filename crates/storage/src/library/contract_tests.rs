#[allow(dead_code)]
#[path = "../../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

// Keep the named witnesses discoverable by `cargo test --lib library_contract`.
mod library_contract {
    use std::path::{Path, PathBuf};

    use marduk_core::ids::{MemberId, ModId, ProfileId, ProfileRevision};
    use marduk_core::import::{
        ArchiveError, BeginImport, ImportError, ImportId, ImportTarget, PreparedImport,
    };
    use marduk_core::targets::RootRole;
    use sha2::{Digest, Sha256};

    use super::super::{Catalog, ModlistEdit};
    use super::zip_fixture::{ClassicZip, Record};

    const FILE: &str = "textures/synthetic.dds";
    const A: &[u8] = b"old revision bytes";
    const B: &[u8] = b"new revision bytes";

    fn open(root: &Path) -> (Catalog, ProfileId) {
        let mut catalog = Catalog::open_for_test(root).unwrap();
        catalog.proof_seed_installation();
        let view = catalog.create_profile(1, "Default", &[]).unwrap();
        (catalog, ProfileId::new(view.header.id))
    }

    /// Reopen the same catalog and keep the registered profile.
    fn reopen(root: &Path) -> (Catalog, ProfileId) {
        let mut catalog = Catalog::open_for_test(root).unwrap();
        let id = catalog.selected_profile(1).unwrap().unwrap();
        (catalog, ProfileId::new(id))
    }

    /// The visible bytes of an already-published import.
    fn published_bytes(catalog: &Catalog, root: &Path, id: ImportId) -> Vec<u8> {
        let mod_id: i64 = catalog
            .connection
            .query_row(
                "SELECT mod_id FROM imports WHERE id = ?1",
                [sql_id(id)],
                |row| row.get(0),
            )
            .unwrap();
        std::fs::read(root.join("mods").join(mod_id.to_string()).join(FILE)).unwrap()
    }

    fn append(name: &str) -> ImportTarget {
        ImportTarget::Append {
            display_name: name.to_owned(),
        }
    }

    fn zip(data: &[u8]) -> Vec<u8> {
        ClassicZip::new(&[Record::file(FILE.as_bytes(), data)]).bytes
    }

    fn prepare(
        catalog: &mut Catalog,
        profile: ProfileId,
        target: ImportTarget,
        bytes: &[u8],
    ) -> PreparedImport {
        let token = catalog.profile_token(profile).unwrap();
        let archive = zip(bytes);
        let prepared = catalog
            .prepare_import(
                archive.as_slice(),
                BeginImport {
                    profile,
                    expected_revision: token,
                    target,
                },
            )
            .expect("valid fixture ZIP must prepare");
        assert_eq!(prepared.profile, profile);
        let sha: [u8; 32] = Sha256::digest(&archive).into();
        assert_eq!(prepared.archive_sha256, sha);
        assert_eq!(prepared.files.len(), 1);
        assert_eq!(prepared.files[0].root, RootRole::Data);
        assert_eq!(prepared.files[0].relative.as_str(), FILE);
        prepared
    }

    fn payload(root: &Path, id: ImportId) -> PathBuf {
        root.join("revisions")
            .join(id.get().to_string())
            .join("payload")
            .join(FILE)
    }

    fn published_payload(root: &Path, mod_id: ModId) -> PathBuf {
        root.join("mods").join(mod_id.get().to_string()).join(FILE)
    }

    fn assert_payload(root: &Path, id: ImportId, bytes: &[u8]) {
        assert_eq!(std::fs::read(payload(root, id)).unwrap(), bytes);
    }

    fn assert_published(root: &Path, mod_id: ModId, bytes: &[u8]) {
        assert_eq!(
            std::fs::read(published_payload(root, mod_id)).unwrap(),
            bytes
        );
    }

    fn sql_id(id: ImportId) -> i64 {
        i64::try_from(id.get()).unwrap()
    }

    fn published(catalog: &Catalog) -> Vec<i64> {
        catalog
            .connection
            .prepare("SELECT id FROM imports WHERE state = 'committed' ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn state(catalog: &Catalog, id: ImportId) -> (String, Option<Vec<u8>>) {
        catalog
            .connection
            .query_row(
                "SELECT state, result_revision FROM imports WHERE id = ?1",
                [sql_id(id)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    }

    fn token(catalog: &Catalog, profile: ProfileId) -> ProfileRevision {
        catalog.profile_token(profile).unwrap()
    }

    fn members(catalog: &mut Catalog, profile: ProfileId) -> Vec<(MemberId, ModId, bool)> {
        catalog
            .snapshot(profile)
            .unwrap()
            .members
            .into_iter()
            .map(|member| (member.id, member.mod_id, member.enabled))
            .collect()
    }

    fn publish_a(catalog: &mut Catalog, profile: ProfileId) -> (ImportId, MemberId, ModId) {
        let a = prepare(catalog, profile, append("A"), A).id;
        let snapshot = catalog.publish_import(a).unwrap();
        assert_eq!(snapshot.members.len(), 1);
        let member = snapshot.members[0].id;
        (a, member, snapshot.members[0].mod_id)
    }

    #[test]
    fn failed_reinstall_keeps_previous_revision_and_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mut catalog, profile) = open(root);
        let (a, member, mod_a) = publish_a(&mut catalog, profile);
        let b = prepare(&mut catalog, profile, ImportTarget::Replace { member }, B).id;
        assert_ne!(a, b);
        assert_eq!(state(&catalog, b).0, "prepared");
        assert_eq!(members(&mut catalog, profile), [(member, mod_a, true)]);
        assert_payload(root, b, B);

        // This packet publishes ZIP appends only; the prepared Replace is left
        // as a receipt and the visible modlist is not rewritten.
        let before = std::fs::read(
            root.join("profiles")
                .join(profile.get().to_string())
                .join("modlist.toml"),
        )
        .unwrap();
        assert_eq!(
            catalog.publish_import(b).unwrap_err(),
            ImportError::UnsupportedTarget
        );
        assert_eq!(published(&catalog), [sql_id(a)]);
        assert_eq!(state(&catalog, b).0, "prepared");
        assert_eq!(
            std::fs::read(
                root.join("profiles")
                    .join(profile.get().to_string())
                    .join("modlist.toml"),
            )
            .unwrap(),
            before
        );
        assert_published(root, mod_a, A);
        let _ = token(&catalog, profile);
    }

    #[test]
    fn stale_install_preview_publishes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mut catalog, profile) = open(root);
        let (a, _member, mod_a) = publish_a(&mut catalog, profile);
        let b = prepare(&mut catalog, profile, append("B"), B).id;
        // A real intervening document edit changes the scoped token.
        let view = catalog.profile_view(profile.get()).unwrap();
        catalog
            .edit_modlist(
                profile.get(),
                &view.modlist_at,
                ModlistEdit::AddSeparator {
                    name: "After preview".to_owned(),
                },
            )
            .unwrap();
        let mod_dirs_before = std::fs::read_dir(root.join("mods")).unwrap().count();
        assert_eq!(
            catalog.publish_import(b).unwrap_err(),
            ImportError::StalePlan
        );
        assert_eq!(published(&catalog), [sql_id(a)]);
        assert_eq!(state(&catalog, b).0, "prepared");
        assert_eq!(
            std::fs::read_dir(root.join("mods")).unwrap().count(),
            mod_dirs_before
        );
        assert_published(root, mod_a, A);
        assert_payload(root, b, B);
    }

    #[test]
    fn published_import_replay_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mut catalog, profile) = open(root);
        let (a, member_a, mod_a) = publish_a(&mut catalog, profile);
        drop(catalog);

        let (mut catalog, profile) = reopen(root);
        let first = catalog.publish_import(a).unwrap();
        assert_eq!(first.members.len(), 1);
        assert_eq!(first.members[0].id, member_a);
        assert_eq!(first.members[0].mod_id, mod_a);

        let b = prepare(&mut catalog, profile, append("B"), B).id;
        let changed = catalog.publish_import(b).unwrap();
        assert_eq!(changed.members.len(), 2);
        let member_b = changed.members[1].id;
        assert_ne!(member_a, member_b);
        let replay_a = catalog.publish_import(a).unwrap();
        assert_eq!(replay_a.members.len(), 1);
        assert_eq!(replay_a.members[0].id, member_a);
        let (count, name): (i64, String) = catalog
            .connection
            .query_row(
                "SELECT count(*), min(display_name) FROM import_result_members WHERE import_id = ?1",
                [sql_id(a)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((count, name.as_str()), (1, "A"));
        assert_eq!(state(&catalog, a).0, "committed");
        assert_eq!(
            members(&mut catalog, profile),
            [
                (member_a, mod_a, true),
                (member_b, changed.members[1].mod_id, true)
            ]
        );
        assert_eq!(published(&catalog), [sql_id(a), sql_id(b)]);
        assert_published(root, mod_a, A);
        assert_published(root, changed.members[1].mod_id, B);
    }

    #[test]
    fn reconciliation_never_reclaims_referenced_payload() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mut catalog, profile) = open(root);
        let (a, member, mod_a) = publish_a(&mut catalog, profile);
        let b = prepare(&mut catalog, profile, append("B"), B).id;
        let invalid = zip(B);
        let truncated = &invalid[..invalid.len() - 22]; // Missing EOCD.
        let token = catalog.profile_token(profile).unwrap();
        assert_eq!(
            catalog
                .prepare_import(
                    truncated,
                    BeginImport {
                        profile,
                        expected_revision: token,
                        target: append("Abandoned"),
                    },
                )
                .unwrap_err(),
            ImportError::Archive(ArchiveError::InvalidContainer),
        );
        let (id, count): (i64, i64) = catalog
            .connection
            .query_row(
                "SELECT max(id), count(*) FROM imports WHERE state = 'writing'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        let abandoned = ImportId::try_from_u64(u64::try_from(id).unwrap()).unwrap();
        assert_ne!(abandoned, a);
        assert_ne!(abandoned, b);
        assert_eq!(published(&catalog), [sql_id(a)]);
        drop(catalog);

        let (mut catalog, profile) = reopen(root);
        assert_eq!(catalog.reconcile().unwrap(), [b]);
        let (quarantined, result) = state(&catalog, abandoned);
        assert!(matches!(quarantined.as_str(), "writing" | "discarded"));
        assert_eq!(result, None);
        assert_eq!(
            catalog.publish_import(abandoned).unwrap_err(),
            ImportError::ImportNotPrepared
        );
        assert_eq!(state(&catalog, b).0, "prepared");
        assert_eq!(
            catalog.discard_import(a),
            Err(ImportError::ImportNotPrepared)
        );
        assert_eq!(state(&catalog, a).0, "committed");
        assert_eq!(published(&catalog), [sql_id(a)]);
        assert_eq!(members(&mut catalog, profile), [(member, mod_a, true)]);
        assert_published(root, mod_a, A);
        assert_payload(root, b, B);
    }

    #[test]
    fn append_and_replace_preserve_priority_and_immutable_revisions() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mut catalog, profile) = open(root);
        let (a, member_a, mod_a) = publish_a(&mut catalog, profile);
        let b = prepare(&mut catalog, profile, append("A2"), B).id;
        let appended = catalog.publish_import(b).unwrap();
        assert_eq!(appended.members.len(), 2);
        let member_b = appended.members[1].id;
        let mod_b = appended.members[1].mod_id;
        assert_ne!(member_a, member_b);
        assert_ne!(mod_a, mod_b);
        assert_eq!(
            members(&mut catalog, profile),
            [(member_a, mod_a, true), (member_b, mod_b, true)]
        );
        // A prepared Replace changes no row, no order and no shared folder.
        let c = prepare(
            &mut catalog,
            profile,
            ImportTarget::Replace { member: member_a },
            b"C",
        )
        .id;
        assert_ne!(a, c);
        assert_ne!(b, c);
        assert_eq!(published(&catalog), [sql_id(a), sql_id(b)]);
        assert_eq!(
            catalog.publish_import(c).unwrap_err(),
            ImportError::UnsupportedTarget
        );
        assert_eq!(
            members(&mut catalog, profile),
            [(member_a, mod_a, true), (member_b, mod_b, true)]
        );
        assert_published(root, mod_a, A);
        assert_published(root, mod_b, B);
        assert_payload(root, c, b"C");
    }

    #[test]
    fn reorder_requires_exact_permutation_and_advances_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut catalog, profile) = open(tmp.path());
        let (_, member_a, mod_a) = publish_a(&mut catalog, profile);
        let b = prepare(&mut catalog, profile, append("B"), B).id;
        let snapshot = catalog.publish_import(b).unwrap();
        assert_eq!(snapshot.members.len(), 2);
        let member_b = snapshot.members[1].id;
        let mod_b = snapshot.members[1].mod_id;
        let at_two = token(&catalog, profile);
        let unknown = MemberId::new(u64::try_from(i64::MAX).unwrap());
        for order in [
            &[MemberId::new(1)][..],
            &[member_a, unknown],
            &[member_a, member_a],
            &[member_a],
        ] {
            assert_eq!(
                catalog.order(profile, at_two, order).unwrap_err(),
                marduk_core::import::ProfileEditError::InvalidOrder,
                "order {order:?}",
            );
            assert_eq!(
                members(&mut catalog, profile),
                [(member_a, mod_a, true), (member_b, mod_b, true)]
            );
        }
        let order = [member_b, member_a];
        let reversed = catalog.order(profile, at_two, &order).unwrap();
        assert_eq!(
            reversed
                .snapshot
                .members
                .iter()
                .map(|member| member.id)
                .collect::<Vec<_>>(),
            [member_b, member_a]
        );
        assert_eq!(
            catalog.order(profile, at_two, &order).unwrap_err(),
            marduk_core::import::ProfileEditError::StalePlan,
        );
        let at_three = token(&catalog, profile);
        let identical = catalog.order(profile, at_three, &order).unwrap();
        assert_eq!(token(&catalog, profile), at_three);
        assert_eq!(identical.snapshot.members.len(), 2);
        assert_eq!(
            catalog
                .snapshot(profile)
                .unwrap()
                .members
                .iter()
                .map(|member| member.id)
                .collect::<Vec<_>>(),
            [member_b, member_a]
        );
    }

    #[test]
    fn names_are_trimmed_bounded_utf8_labels_not_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        let (mut catalog, profile) = open(&root);
        let too_long = format!("{}x", "é".repeat(60));
        let archive = zip(A);
        for invalid in ["", "   ", "A\0B", "A\nB", "A\u{0085}B", &too_long] {
            let token = catalog.profile_token(profile).unwrap();
            assert_eq!(
                catalog
                    .prepare_import(
                        archive.as_slice(),
                        BeginImport {
                            profile,
                            expected_revision: token,
                            target: append(invalid),
                        },
                    )
                    .unwrap_err(),
                ImportError::InvalidName,
                "label {invalid:?}",
            );
        }
        assert!(members(&mut catalog, profile).is_empty());
        assert!(published(&catalog).is_empty());
        let mut expected = Vec::new();
        let max = "é".repeat(60);
        for label in ["x", max.as_str(), "../label-only/child"] {
            let id = prepare(&mut catalog, profile, append(&format!("  {label}  ")), A).id;
            let snapshot = catalog.publish_import(id).unwrap();
            let member = snapshot.members.last().unwrap();
            expected.push((member.id, member.mod_id));
            assert_published(&root, member.mod_id, A);
            assert_eq!(published_bytes(&catalog, &root, id), A);
        }
        assert_eq!(members(&mut catalog, profile).len(), expected.len());
        assert!(!tmp.path().join("label-only").exists());
        assert!(!root.join("label-only").exists());
    }

    #[test]
    fn changed_prepared_payload_is_never_published() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (mut catalog, profile) = open(root);
        let a = prepare(&mut catalog, profile, append("A"), A).id;
        assert!(members(&mut catalog, profile).is_empty());
        assert!(published(&catalog).is_empty());
        assert_payload(root, a, A);
        let changed = vec![b'X'; A.len()];
        std::fs::write(payload(root, a), &changed).unwrap();
        let mod_dirs = std::fs::read_dir(root.join("mods")).unwrap().count();
        assert_eq!(
            catalog.publish_import(a).unwrap_err(),
            ImportError::StageChanged
        );
        drop(catalog);

        let (mut catalog, profile) = reopen(root);
        assert!(members(&mut catalog, profile).is_empty());
        assert!(published(&catalog).is_empty());
        let results: i64 = catalog
            .connection
            .query_row("SELECT count(*) FROM import_result_members", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(results, 0);
        assert_eq!(
            std::fs::read_dir(root.join("mods")).unwrap().count(),
            mod_dirs
        );
        assert_payload(root, a, &changed);
    }

    #[test]
    fn sqlite_pragmas_and_published_state_survive_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let assert_pragmas = |catalog: &Catalog| {
            let pragma = |name| {
                catalog
                    .connection
                    .pragma_query_value(None, name, |row| row.get::<_, i64>(0))
                    .unwrap()
            };
            let mode: String = catalog
                .connection
                .pragma_query_value(None, "journal_mode", |row| row.get(0))
                .unwrap();
            assert_eq!(pragma("foreign_keys"), 1);
            assert_eq!(mode, "wal");
            assert_eq!(pragma("synchronous"), 2);
        };
        let (mut catalog, profile) = open(root);
        assert_pragmas(&catalog);
        assert!(root.join("catalog.sqlite3").is_file());
        assert!(members(&mut catalog, profile).is_empty());
        let (a, member, mod_a) = publish_a(&mut catalog, profile);
        drop(catalog);

        let (mut catalog, profile) = reopen(root);
        assert_pragmas(&catalog);
        assert_eq!(members(&mut catalog, profile), [(member, mod_a, true)]);
        let (id, revision): (i64, Vec<u8>) = catalog
            .connection
            .query_row(
                "SELECT id, result_revision FROM imports WHERE state = 'committed'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            ImportId::try_from_u64(u64::try_from(id).unwrap()).unwrap(),
            a
        );
        assert_eq!(revision, token(&catalog, profile).as_bytes());
        assert_published(root, mod_a, A);
    }

    #[test]
    fn signed_sqlite_boundary_round_trips_without_revision_wrap() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut catalog, profile) = open(tmp.path());
        let (a, member_a, mod_a) = publish_a(&mut catalog, profile);
        let near_max = i64::MAX - 1;
        assert_eq!(
            catalog
                .connection
                .execute(
                    "UPDATE sqlite_sequence SET seq = ?1 WHERE name = 'imports'",
                    [near_max],
                )
                .unwrap(),
            1
        );
        let b = prepare(&mut catalog, profile, append("B"), B).id;
        assert_eq!(b.get(), u64::try_from(i64::MAX).unwrap());
        let snapshot = catalog.publish_import(b).unwrap();
        assert_eq!(snapshot.members.len(), 2);
        let member_b = snapshot.members[1].id;
        let mod_b = snapshot.members[1].mod_id;
        assert_eq!(
            members(&mut catalog, profile),
            [(member_a, mod_a, true), (member_b, mod_b, true)]
        );
        drop(catalog);

        let (mut catalog, profile) = reopen(tmp.path());
        assert_eq!(state(&catalog, b).0, "committed");
        assert_eq!(published(&catalog), [sql_id(a), i64::MAX]);
        let replay = catalog.publish_import(b).unwrap();
        assert_eq!(replay.members.len(), 2);
        assert_published(tmp.path(), mod_b, B);
        let _ = token(&catalog, profile);
    }
}
