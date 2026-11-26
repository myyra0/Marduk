//! Frozen storage oracle for ordered profile groups, shared links and transfers.

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::import::{ImportError, ProfileEditError};
use marduk_storage::Catalog;
use marduk_storage::library::{ModlistEdit, ProfileViewRecord, RowPatch};
use marduk_storage::profile_groups::{
    GroupRecord, MoveMethod, ProfileTransferKind, ProfileTransferRequest, TransferApply,
};
use tempfile::TempDir;

const SHARED: &str = "textures/shared.dds";

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    a: u64,
    b: u64,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let mut catalog = Catalog::open(temp.path()).unwrap();
        catalog.proof_seed_installation();
        let a = catalog.create_profile(1, "A", &[]).unwrap().header.id;
        let b = catalog.create_profile(1, "B", &[]).unwrap().header.id;
        drop(catalog);
        Self {
            root: temp.path().to_path_buf(),
            _temp: temp,
            a,
            b,
        }
    }

    fn open(&self) -> Catalog {
        Catalog::open(&self.root).unwrap()
    }

    fn profile_dir(&self, profile: u64) -> PathBuf {
        self.root.join("profiles").join(profile.to_string())
    }

    fn modlist_path(&self, profile: u64) -> PathBuf {
        self.profile_dir(profile).join("modlist.toml")
    }

    fn mod_dir(&self, mod_id: u64) -> PathBuf {
        self.root.join("mods").join(mod_id.to_string())
    }

    fn mod_count(&self) -> usize {
        fs::read_dir(self.root.join("mods")).unwrap().count()
    }

    /// Create one empty mod row and fill its registered folder.
    fn add_mod(
        &self,
        catalog: &mut Catalog,
        profile: u64,
        name: &str,
        relative: &str,
        bytes: &[u8],
    ) -> (u64, u64) {
        let at = catalog.profile_view(profile).unwrap().modlist_at;
        let view = catalog
            .edit_modlist(profile, &at, ModlistEdit::CreateEmpty { name: name.into() })
            .unwrap();
        let row = view.rows.iter().find(|row| row.name == name).unwrap();
        let mod_id = row.mod_id.unwrap();
        let path = catalog.mod_path_for(mod_id).unwrap().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        (row.member_id, mod_id)
    }
}

fn row(view: &ProfileViewRecord, member: u64) -> &marduk_storage::library::ProfileRowRecord {
    view.rows
        .iter()
        .find(|row| row.member_id == member)
        .unwrap_or_else(|| panic!("no row {member}: {:?}", view.rows))
}

/// Deny the source profile's document replacement without denying reads.
fn deny_source_write(fixture: &Fixture, profile: u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            fixture.profile_dir(profile),
            fs::Permissions::from_mode(0o500),
        )
        .unwrap();
    }
    #[cfg(windows)]
    {
        let path = fixture.modlist_path(profile);
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
    }
}

fn allow_source_write(fixture: &Fixture, profile: u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            fixture.profile_dir(profile),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
    }
    #[cfg(windows)]
    {
        let path = fixture.modlist_path(profile);
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
    }
}

fn transfer(
    kind: ProfileTransferKind,
    source: u64,
    source_member: u64,
    target: u64,
) -> ProfileTransferRequest {
    ProfileTransferRequest {
        kind,
        source_profile: source,
        source_member,
        target_profile: target,
        before_member: None,
    }
}

#[test]
fn move_preserves_target_and_source_after_second_cut() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (source_member, source_mod) =
        fixture.add_mod(&mut catalog, fixture.a, "First", SHARED, b"first\n");
    let (second_member, _second_mod) = fixture.add_mod(
        &mut catalog,
        fixture.a,
        "Second",
        "textures/second.dds",
        b"second\n",
    );
    let source_payload = fs::read(fixture.mod_dir(source_mod).join(SHARED)).unwrap();

    // The source document replacement is refused after the target row commits.
    deny_source_write(&fixture, fixture.a);
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Copy,
            },
            fixture.a,
            source_member,
            fixture.b,
        ))
        .expect("reviewed move");
    let first = match catalog
        .apply_profile_transfer(&plan)
        .expect("target commits")
    {
        TransferApply::TargetCommittedSourcePending(pending) => pending,
        TransferApply::Complete(_) => panic!("a refused source removal must stay pending"),
    };
    allow_source_write(&fixture, fixture.a);

    // Both sides keep their rows and bytes after the second cut.
    assert_eq!(first.source_profile, fixture.a);
    assert_eq!(first.source_member, source_member);
    assert_ne!(
        first.target_mod, source_mod,
        "a Move by copy allocates a fresh ModId"
    );
    let target_bytes = fs::read(fixture.mod_dir(first.target_mod).join(SHARED)).unwrap();
    assert_eq!(target_bytes, source_payload);
    assert_eq!(
        fs::read(fixture.mod_dir(source_mod).join(SHARED)).unwrap(),
        source_payload,
        "the source payload is never deleted"
    );
    let a_view = catalog.profile_view(fixture.a).unwrap();
    assert_eq!(row(&a_view, source_member).mod_id, Some(source_mod));
    let b_view = catalog.profile_view(fixture.b).unwrap();
    let committed = row(&b_view, first.target_member);
    assert_eq!(committed.mod_id, Some(first.target_mod));
    assert_eq!(
        catalog.pending_transfers(1).unwrap(),
        vec![first.clone()],
        "the durable record exists before source removal"
    );

    // An unknown target receipt is reconciled from exact membership: the target
    // row is gone, so the record is refused without copying again.
    let target_at = b_view.modlist_at;
    catalog
        .edit_modlist(
            fixture.b,
            &target_at,
            ModlistEdit::Remove {
                member_ids: vec![first.target_member],
            },
        )
        .unwrap();
    let before_finish = fixture.mod_count();
    assert_eq!(
        catalog.finish_profile_transfer(&first).unwrap_err(),
        ProfileEditError::StalePlan
    );
    assert_eq!(
        fixture.mod_count(),
        before_finish,
        "recovery never copies the payload again"
    );
    assert_eq!(
        catalog.profile_view(fixture.a).unwrap().rows.len(),
        2,
        "the source rows are untouched"
    );
    assert!(
        catalog.pending_transfers(1).unwrap().is_empty(),
        "the reconciled record is discarded"
    );

    // Re-reviewing the still-present source row completes on the second attempt.
    deny_source_write(&fixture, fixture.a);
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Copy,
            },
            fixture.a,
            source_member,
            fixture.b,
        ))
        .unwrap();
    let second = match catalog.apply_profile_transfer(&plan).unwrap() {
        TransferApply::TargetCommittedSourcePending(pending) => pending,
        TransferApply::Complete(_) => panic!("the second cut must be pending"),
    };
    allow_source_write(&fixture, fixture.a);
    let completed = catalog.finish_profile_transfer(&second).unwrap();
    assert!(
        completed
            .rows
            .iter()
            .all(|row| row.member_id != source_member),
        "successful completion removes only the source row"
    );
    assert_eq!(
        row(
            &catalog.profile_view(fixture.b).unwrap(),
            second.target_member
        )
        .mod_id,
        Some(second.target_mod)
    );
    assert_eq!(
        fs::read(fixture.mod_dir(source_mod).join(SHARED)).unwrap(),
        source_payload,
        "the source folder survives the move"
    );
    assert_eq!(
        fs::read(fixture.mod_dir(second.target_mod).join(SHARED)).unwrap(),
        source_payload
    );
    assert!(catalog.pending_transfers(1).unwrap().is_empty());

    // Source cleanup refuses a document that changed after the cut.
    deny_source_write(&fixture, fixture.a);
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Copy,
            },
            fixture.a,
            second_member,
            fixture.b,
        ))
        .unwrap();
    let stale = match catalog.apply_profile_transfer(&plan).unwrap() {
        TransferApply::TargetCommittedSourcePending(pending) => pending,
        TransferApply::Complete(_) => panic!("the third cut must be pending"),
    };
    allow_source_write(&fixture, fixture.a);
    let at = catalog.profile_view(fixture.a).unwrap().modlist_at;
    catalog
        .edit_modlist(
            fixture.a,
            &at,
            ModlistEdit::AddSeparator {
                name: "After the cut".into(),
            },
        )
        .unwrap();
    assert_eq!(
        catalog.finish_profile_transfer(&stale).unwrap_err(),
        ProfileEditError::StalePlan,
        "a new source token is not the reviewed one"
    );
    let a_view = catalog.profile_view(fixture.a).unwrap();
    assert!(
        a_view.rows.iter().any(|row| row.member_id == second_member),
        "the stale source row is kept, not guessed"
    );
    assert_eq!(
        row(
            &catalog.profile_view(fixture.b).unwrap(),
            stale.target_member
        )
        .mod_id,
        Some(stale.target_mod)
    );
    assert_eq!(
        catalog.pending_transfers(1).unwrap(),
        vec![stale],
        "a stale refusal keeps the record for an explicit re-review"
    );
}

#[test]
fn two_rows_share_bytes_but_not_member_settings() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (source_member, mod_id) =
        fixture.add_mod(&mut catalog, fixture.a, "Shared", SHARED, b"shared\n");
    let a_before = fs::read(fixture.modlist_path(fixture.a)).unwrap();

    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Link,
            fixture.a,
            source_member,
            fixture.b,
        ))
        .expect("a link is reviewed from one row");
    let linked = match catalog.apply_profile_transfer(&plan).expect("link applies") {
        TransferApply::Complete(view) => view,
        TransferApply::TargetCommittedSourcePending(_) => panic!("a Link has no second step"),
    };
    let target = linked.rows.first().expect("one linked row");
    assert_eq!(target.mod_id, Some(mod_id), "a Link shares the exact ModId");
    assert_ne!(
        target.member_id, source_member,
        "a Link allocates a fresh row"
    );
    assert_eq!(
        fs::read(fixture.modlist_path(fixture.a)).unwrap(),
        a_before,
        "the shared source profile is not rewritten"
    );

    // Member settings are independent even though the folder is shared.
    let at = linked.modlist_at;
    catalog
        .edit_modlist(
            fixture.b,
            &at,
            ModlistEdit::SetMember {
                member_id: target.member_id,
                patch: RowPatch {
                    name: Some("Linked copy".into()),
                    enabled: Some(false),
                    notes: Some("B only".into()),
                    url: None,
                    properties: None,
                },
            },
        )
        .unwrap();
    let b_view = catalog.profile_view(fixture.b).unwrap();
    let b_row = row(&b_view, target.member_id);
    assert_eq!(b_row.name, "Linked copy");
    assert!(!b_row.enabled);
    assert_eq!(b_row.notes, "B only");
    let a_view = catalog.profile_view(fixture.a).unwrap();
    let a_row = row(&a_view, source_member);
    assert_eq!(a_row.name, "Shared");
    assert!(a_row.enabled);
    assert_eq!(a_row.notes, "");

    // Removing the link leaves the shared folder and the source row untouched.
    let at = catalog.profile_view(fixture.b).unwrap().modlist_at;
    let emptied = catalog
        .edit_modlist(
            fixture.b,
            &at,
            ModlistEdit::Remove {
                member_ids: vec![target.member_id],
            },
        )
        .unwrap();
    assert!(emptied.rows.is_empty());
    assert_eq!(fixture.mod_count(), 1, "no second payload folder exists");
    assert_eq!(
        fs::read(fixture.mod_dir(mod_id).join(SHARED)).unwrap(),
        b"shared\n",
        "removal never deletes backing bytes"
    );
    assert_eq!(
        row(&catalog.profile_view(fixture.a).unwrap(), source_member).mod_id,
        Some(mod_id)
    );
}

#[test]
fn group_edit_that_loses_source_refuses_publish() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let group: GroupRecord = catalog
        .create_group_profile(1, "Combined", &[fixture.a, fixture.b])
        .expect("a group over two normal profiles");
    assert!(group.header.id > 0);
    assert_eq!(group.members, vec![fixture.a, fixture.b]);
    assert_eq!(group.group_at.len(), 64, "group.toml has a content token");
    let group_path = fixture.profile_dir(group.header.id).join("group.toml");
    let published = fs::read(&group_path).unwrap();

    // One member's modlist document is gone: the edit cannot check every source
    // and must leave the published spec alone.
    let b_modlist = fixture.modlist_path(fixture.b);
    let b_bytes = fs::read(&b_modlist).unwrap();
    fs::remove_file(&b_modlist).unwrap();
    let refused = catalog
        .edit_group(
            group.header.id,
            &group.group_at,
            &[fixture.b, fixture.a],
            &[],
        )
        .unwrap_err();
    match refused {
        ProfileEditError::InvalidProfileFile { path } => {
            assert_eq!(Path::new(&path), b_modlist);
        }
        other => panic!("a lost member source must name the document: {other:?}"),
    }
    assert_eq!(
        fs::read(&group_path).unwrap(),
        published,
        "a refused edit leaves the previous group.toml at its name"
    );
    assert_eq!(
        catalog.group_view(group.header.id).unwrap().members,
        vec![fixture.a, fixture.b]
    );

    // A member profile named by a group is in use and keeps its bytes.
    fs::write(&b_modlist, &b_bytes).unwrap();
    let b_at = catalog.profile_view(fixture.b).unwrap().header.at;
    assert_eq!(
        catalog.remove_profile(fixture.b, &b_at).unwrap_err(),
        ProfileEditError::ProfileInUse
    );
    assert!(fixture.profile_dir(fixture.b).is_dir());
    assert_eq!(fs::read(&fixture.modlist_path(fixture.b)).unwrap(), b_bytes);

    // Group members are unique normal profiles; nesting and duplicates refuse
    // before anything is allocated.
    assert_eq!(
        catalog
            .create_group_profile(1, "Nested", &[group.header.id])
            .unwrap_err(),
        ImportError::InvalidRequest
    );
    assert_eq!(
        catalog
            .create_group_profile(1, "Duplicate", &[fixture.a, fixture.a])
            .unwrap_err(),
        ImportError::InvalidRequest
    );
}

#[test]
fn v8_fixture_keeps_existing_profile_and_marker_ids() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member_id, mod_id) =
        fixture.add_mod(&mut catalog, fixture.a, "Existing", SHARED, b"existing\n");
    let catalog_id = catalog.id();
    let selected = catalog.selected_profile(1).unwrap();
    let a_before = catalog.profile_view(fixture.a).unwrap();
    let b_before = catalog.profile_view(fixture.b).unwrap();
    let a_modlist = fs::read(fixture.modlist_path(fixture.a)).unwrap();

    let group = catalog
        .create_group_profile(1, "Combined", &[fixture.a])
        .expect("additive group publication");
    let group_id = group.header.id;
    drop(catalog);

    // Reopening the same file-backed layout keeps every existing identity.
    let mut reopened = fixture.open();
    assert_eq!(
        reopened.id(),
        catalog_id,
        "the catalog ownership marker is unchanged"
    );
    assert_eq!(
        reopened.selected_profile(1).unwrap(),
        selected,
        "the installation selection is unchanged"
    );
    let a_after = reopened.profile_view(fixture.a).unwrap();
    assert_eq!(a_after.header.id, fixture.a);
    assert_eq!(
        a_after.header.at, a_before.header.at,
        "profile.toml is untouched"
    );
    assert_eq!(
        a_after.modlist_at, a_before.modlist_at,
        "modlist.toml is untouched"
    );
    assert_eq!(
        fs::read(fixture.modlist_path(fixture.a)).unwrap(),
        a_modlist
    );
    assert_eq!(
        row(&a_after, member_id).mod_id,
        Some(mod_id),
        "existing row and mod identities are unchanged"
    );
    assert_eq!(
        reopened.profile_view(fixture.b).unwrap().header.at,
        b_before.header.at
    );
    let headers = reopened.profile_headers(1).unwrap();
    assert!(headers.iter().any(|header| header.id == fixture.a));
    assert!(headers.iter().any(|header| header.id == fixture.b));
    let group_after = reopened.group_view(group_id).unwrap();
    assert_eq!(group_after.header.id, group_id);
    assert_eq!(group_after.members, vec![fixture.a]);
    assert_eq!(group_after.group_at, group.group_at);
    assert!(fixture.profile_dir(group_id).join("group.toml").is_file());
}
