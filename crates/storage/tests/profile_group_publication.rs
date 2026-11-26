//! Frozen storage oracle for ordered profile groups, shared links and transfers.

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::import::{ImportError, ProfileEditError};
use marduk_storage::Catalog;
use marduk_storage::library::{HeaderPatch, ModlistEdit, ProfileViewRecord, RowPatch};
use marduk_storage::profile_groups::{
    GroupRecord, MoveMethod, PendingTransfer, ProfileTransferKind, ProfileTransferRequest,
    TransferApply, TransferBoundary,
};
use rusqlite::Connection;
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

fn cut_at(cut: TransferBoundary) -> impl FnMut(TransferBoundary) -> Result<(), ProfileEditError> {
    move |boundary| {
        if boundary == cut {
            Err(ProfileEditError::Storage)
        } else {
            Ok(())
        }
    }
}

fn pending_link_move(
    catalog: &mut Catalog,
    source: u64,
    member: u64,
    target: u64,
) -> PendingTransfer {
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Link,
            },
            source,
            member,
            target,
        ))
        .unwrap();
    match catalog
        .proof_apply_profile_transfer(&plan, cut_at(TransferBoundary::BeforeSourceRemoval))
        .unwrap()
    {
        TransferApply::TargetCommittedSourcePending(pending) => pending,
        TransferApply::Complete(_) => panic!("source write was refused after target publication"),
    }
}

fn lock_profile(catalog: &mut Catalog, profile: u64) {
    let at = catalog.profile_view(profile).unwrap().header.at;
    let header = catalog
        .edit_profile(
            profile,
            &at,
            HeaderPatch {
                locked: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(header.locked);
}

#[test]
fn move_persists_intent_before_target_publication() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, source_mod) =
        fixture.add_mod(&mut catalog, fixture.a, "Shared", SHARED, b"source");
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Copy,
            },
            fixture.a,
            member,
            fixture.b,
        ))
        .unwrap();
    catalog
        .proof_apply_profile_transfer(&plan, cut_at(TransferBoundary::TargetPublished))
        .expect_err("interrupt after the target row is written");
    drop(catalog);

    let mut catalog = fixture.open();
    let target = catalog.profile_view(fixture.b).unwrap();
    let [committed] = target.rows.as_slice() else {
        panic!("the cut must leave exactly one published target: {target:?}");
    };
    let target_mod = committed.mod_id.unwrap();
    assert_ne!(target_mod, source_mod);
    assert_eq!(
        row(&catalog.profile_view(fixture.a).unwrap(), member).mod_id,
        Some(source_mod)
    );
    assert_eq!(
        fs::read(fixture.mod_dir(target_mod).join(SHARED)).unwrap(),
        b"source"
    );
    let pending = catalog.pending_transfers(1).unwrap();
    let [intent] = pending.as_slice() else {
        panic!("reopen must report the intent for the already-published row: {pending:?}");
    };
    assert_eq!(
        (intent.source_profile, intent.source_member),
        (fixture.a, member)
    );
    assert_eq!(
        (
            intent.target_profile,
            intent.target_member,
            intent.target_mod
        ),
        (fixture.b, committed.member_id, target_mod)
    );

    let folders = fixture.mod_count();
    assert_eq!(catalog.finish_profile_transfer(intent).unwrap(), target);
    assert!(catalog.profile_view(fixture.a).unwrap().rows.is_empty());
    assert!(catalog.pending_transfers(1).unwrap().is_empty());
    assert_eq!(fixture.mod_count(), folders, "recovery must not copy again");
    assert_eq!(
        fs::read(fixture.mod_dir(source_mod).join(SHARED)).unwrap(),
        b"source"
    );
}

#[test]
fn move_finish_completes_after_source_removal() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (committed, _) = fixture.add_mod(&mut catalog, fixture.a, "Moved", SHARED, b"moved");
    let (discarded, discard_mod) =
        fixture.add_mod(&mut catalog, fixture.a, "Retained", SHARED, b"retained");
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Link,
            },
            fixture.a,
            committed,
            fixture.b,
        ))
        .unwrap();
    catalog
        .proof_apply_profile_transfer(&plan, cut_at(TransferBoundary::SourceRemoved))
        .expect_err("interrupt after removing the source and before receipt cleanup");
    drop(catalog);

    let mut catalog = fixture.open();
    let source = catalog.profile_view(fixture.a).unwrap();
    assert_eq!(source.rows.len(), 1);
    assert_eq!(source.rows[0].member_id, discarded);
    let pending = catalog.pending_transfers(1).unwrap();
    let [receipt] = pending.as_slice() else {
        panic!("the cut must retain one receipt: {pending:?}");
    };
    assert_eq!(receipt.source_member, committed);
    let target = catalog.profile_view(fixture.b).unwrap();
    let finish_committed = catalog.finish_profile_transfer(receipt);
    let after_finish = catalog.pending_transfers(1).unwrap();

    let to_discard = pending_link_move(&mut catalog, fixture.a, discarded, fixture.b);
    catalog.discard_pending_transfer(&to_discard).unwrap();
    let finish_discarded = catalog.finish_profile_transfer(&to_discard);
    let after_discard = catalog.profile_view(fixture.a).unwrap();
    assert!(
        finish_committed == Ok(target)
            && after_finish.is_empty()
            && finish_discarded == Err(ProfileEditError::StalePlan)
            && after_discard == source,
        "already-removed source must complete and clear its receipt; discarded receipt must \
         refuse Finish without removing its source: complete={finish_committed:?}, \
         receipts={after_finish:?}, discarded={finish_discarded:?}, source={after_discard:?}"
    );
    assert_eq!(
        fs::read(fixture.mod_dir(discard_mod).join(SHARED)).unwrap(),
        b"retained"
    );
}

#[test]
fn locked_group_and_target_refuse_mutation() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, _) = fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"source");
    let move_source = catalog
        .create_profile(1, "Move source", &[])
        .unwrap()
        .header
        .id;
    let (move_member, _) = fixture.add_mod(&mut catalog, move_source, "Move", SHARED, b"move");
    let target = catalog
        .create_profile(1, "Move target", &[])
        .unwrap()
        .header
        .id;
    let finish_target = catalog
        .create_profile(1, "Finish target", &[])
        .unwrap()
        .header
        .id;
    let group = catalog
        .create_group_profile(1, "Group", &[fixture.a, fixture.b])
        .unwrap();
    let group_path = fixture.profile_dir(group.header.id).join("group.toml");
    let group_before = fs::read(&group_path).unwrap();
    let link_request = transfer(ProfileTransferKind::Link, fixture.a, member, fixture.b);
    let move_request = transfer(
        ProfileTransferKind::Move {
            method: MoveMethod::Link,
        },
        move_source,
        move_member,
        target,
    );
    let link = catalog.review_profile_transfer(&link_request).unwrap();
    let move_plan = catalog.review_profile_transfer(&move_request).unwrap();
    let pending = pending_link_move(&mut catalog, fixture.a, member, finish_target);
    let source_before = fs::read(fixture.modlist_path(fixture.a)).unwrap();
    let move_source_before = fs::read(fixture.modlist_path(move_source)).unwrap();
    let link_target_before = fs::read(fixture.modlist_path(fixture.b)).unwrap();
    let move_target_before = fs::read(fixture.modlist_path(target)).unwrap();

    lock_profile(&mut catalog, group.header.id);
    lock_profile(&mut catalog, fixture.b);
    let edit_result = catalog.edit_group(
        group.header.id,
        &group.group_at,
        &[fixture.b, fixture.a],
        &[],
    );
    let link_review = catalog.review_profile_transfer(&link_request);
    let link_result = catalog.apply_profile_transfer(&link);
    lock_profile(&mut catalog, fixture.a);
    lock_profile(&mut catalog, move_source);
    let move_review = catalog.review_profile_transfer(&move_request);
    let move_result = catalog.apply_profile_transfer(&move_plan);
    let finish_result = catalog.finish_profile_transfer(&pending);
    assert!(
        matches!(edit_result, Err(ProfileEditError::ProfileLocked))
            && matches!(link_review, Err(ProfileEditError::ProfileLocked))
            && matches!(link_result, Err(ProfileEditError::ProfileLocked))
            && matches!(move_review, Err(ProfileEditError::ProfileLocked))
            && matches!(move_result, Err(ProfileEditError::ProfileLocked))
            && matches!(finish_result, Err(ProfileEditError::ProfileLocked)),
        "locked writes must refuse: group={edit_result:?}, link review={link_review:?}, \
         link={link_result:?}, move review={move_review:?}, move={move_result:?}, finish={finish_result:?}"
    );
    assert_eq!(fs::read(group_path).unwrap(), group_before);
    assert_eq!(
        fs::read(fixture.modlist_path(fixture.b)).unwrap(),
        link_target_before
    );
    assert_eq!(
        fs::read(fixture.modlist_path(fixture.a)).unwrap(),
        source_before
    );
    assert_eq!(
        fs::read(fixture.modlist_path(move_source)).unwrap(),
        move_source_before
    );
    assert_eq!(
        fs::read(fixture.modlist_path(target)).unwrap(),
        move_target_before
    );
    assert_eq!(catalog.pending_transfers(1).unwrap(), vec![pending]);
}

#[test]
fn move_into_group_target_is_refused() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (source_member, _) = fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"source");
    let group = catalog
        .create_group_profile(1, "Group", &[fixture.b])
        .unwrap()
        .header
        .id;
    let request = transfer(
        ProfileTransferKind::Move {
            method: MoveMethod::Link,
        },
        fixture.a,
        source_member,
        group,
    );
    let source = catalog.profile_view(fixture.a).unwrap();
    let target = catalog.profile_view(group).unwrap();
    let group_path = fixture.profile_dir(group).join("group.toml");
    let parked = fixture.root.join("parked-group.toml");
    let group_review = catalog.review_profile_transfer(&request);

    // group.toml classifies a profile without changing its modlist token.
    fs::rename(&group_path, &parked).unwrap();
    let normal_review = catalog.review_profile_transfer(&request).unwrap();
    fs::rename(&parked, &group_path).unwrap();
    let group_apply = catalog.apply_profile_transfer(&normal_review);
    assert!(
        matches!(group_review, Err(ProfileEditError::InvalidRequest))
            && matches!(
                group_apply,
                Err(ProfileEditError::InvalidRequest | ProfileEditError::StalePlan)
            ),
        "group target must refuse at both boundaries: review={group_review:?}, apply={group_apply:?}"
    );
    assert_eq!(catalog.profile_view(fixture.a).unwrap(), source);
    assert_eq!(catalog.profile_view(group).unwrap(), target);
    assert!(catalog.pending_transfers(1).unwrap().is_empty());
}

fn catalog_db(fixture: &Fixture) -> Connection {
    Connection::open(fixture.root.join("catalog.sqlite3")).unwrap()
}

fn registered_mods(db: &Connection) -> Vec<u64> {
    db.prepare("SELECT id FROM mods ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get::<_, i64>(0))
        .unwrap()
        .map(|id| u64::try_from(id.unwrap()).unwrap())
        .collect()
}

#[test]
fn copy_failure_leaves_no_registered_partial_mod() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, source_mod) = fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"first");
    let second = "other.dds";
    fs::write(fixture.mod_dir(source_mod).join(second), b"second").unwrap();
    let request = transfer(ProfileTransferKind::Copy, fixture.a, member, fixture.b);
    let plan = catalog.review_profile_transfer(&request).unwrap();
    let target_before = catalog.profile_view(fixture.b).unwrap();
    catalog
        .proof_apply_profile_transfer(&plan, cut_at(TransferBoundary::CopyFileWritten))
        .expect_err("a copy that lost its disk after only one file must fail");
    let db = catalog_db(&fixture);
    let after_failure = registered_mods(&db);
    drop(catalog);

    let mut catalog = fixture.open();
    assert_eq!(catalog.profile_view(fixture.b).unwrap(), target_before);
    let retry = catalog.review_profile_transfer(&request).unwrap();
    let TransferApply::Complete(copied) = catalog.apply_profile_transfer(&retry).unwrap() else {
        panic!("a Copy must complete without a source removal");
    };
    assert_eq!(copied.rows.len(), 1);
    let copy_mod = copied.rows[0].mod_id.unwrap();
    assert_ne!(copy_mod, source_mod);
    assert_eq!(
        fs::read(fixture.mod_dir(copy_mod).join(SHARED)).unwrap(),
        b"first"
    );
    assert_eq!(
        fs::read(fixture.mod_dir(copy_mod).join(second)).unwrap(),
        b"second"
    );
    assert_eq!(
        after_failure,
        vec![source_mod],
        "no partial copy may be registered"
    );
    assert_eq!(registered_mods(&db), vec![source_mod, copy_mod]);
}

#[test]
fn profile_removal_and_copy_respect_pending_move() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let source = catalog.create_profile(1, "Source", &[]).unwrap().header.id;
    let spare = catalog.create_profile(1, "Spare", &[]).unwrap().header;
    let (member, mod_id) = fixture.add_mod(&mut catalog, source, "Move", SHARED, b"source");
    let pending = pending_link_move(&mut catalog, source, member, fixture.b);
    let copy = catalog.copy_profile(fixture.b, "Target copy").unwrap();
    assert_eq!(copy.rows.len(), 1);
    assert_eq!(copy.rows[0].mod_id, Some(mod_id));
    assert_ne!(copy.rows[0].member_id, pending.target_member);
    let copied_receipt = fs::symlink_metadata(
        fixture
            .profile_dir(copy.header.id)
            .join("pending-transfer.toml"),
    );
    let visible_pending = catalog.pending_transfers(1).unwrap();
    let source_before = catalog.profile_view(source).unwrap();
    let target_before = catalog.profile_view(fixture.b).unwrap();
    let remove_source = catalog.remove_profile(source, &source_before.header.at);
    let remove_target = catalog.remove_profile(fixture.b, &target_before.header.at);

    catalog_db(&fixture)
        .execute(
            "INSERT INTO installations (id, selected, location, installation, data, game_key) \
             VALUES (2, 0, x'02', x'02', x'02', 'skyrim_se')",
            [],
        )
        .unwrap();
    let foreign = catalog
        .create_profile(2, "Unrelated", &[])
        .unwrap()
        .header
        .id;
    for file in ["group.toml", "pending-transfer.toml"] {
        fs::write(fixture.profile_dir(foreign).join(file), b"broken TOML").unwrap();
    }
    let remove_spare = catalog.remove_profile(spare.id, &spare.at);
    assert!(
        matches!(copied_receipt, Err(ref e) if e.kind() == std::io::ErrorKind::NotFound)
            && visible_pending == vec![pending]
            && remove_source == Err(ProfileEditError::ProfileInUse)
            && remove_target == Err(ProfileEditError::ProfileInUse)
            && remove_spare.is_ok(),
        "pending Move belongs to its exact profiles and installation: copied={copied_receipt:?}, \
         pending={visible_pending:?}, remove source={remove_source:?}, remove target={remove_target:?}, \
         remove unrelated={remove_spare:?}"
    );
    assert_eq!(catalog.profile_view(source).unwrap(), source_before);
    assert_eq!(catalog.profile_view(fixture.b).unwrap(), target_before);
}

#[test]
fn apply_revalidates_plan_scope() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, _) = fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"source");
    let third = catalog.create_profile(1, "Not reviewed", &[]).unwrap();
    let target = catalog.profile_view(fixture.b).unwrap();
    assert_eq!(target.modlist_at, third.modlist_at);
    let source = catalog.profile_view(fixture.a).unwrap();
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Link,
            fixture.a,
            member,
            fixture.b,
        ))
        .unwrap();
    let mut redirected = plan.clone();
    redirected.target_profile = third.header.id;
    let mut changed_row = plan;
    changed_row.notes = "not the reviewed row metadata".into();
    let wrong_target = catalog.apply_profile_transfer(&redirected);
    let wrong_row = catalog.apply_profile_transfer(&changed_row);
    assert!(
        matches!(
            wrong_target,
            Err(ProfileEditError::StalePlan | ProfileEditError::InvalidRequest)
        ) && matches!(
            wrong_row,
            Err(ProfileEditError::StalePlan | ProfileEditError::InvalidRequest)
        ),
        "modlist token alone cannot authorize another profile or changed metadata: \
         redirected={wrong_target:?}, changed row={wrong_row:?}"
    );
    assert_eq!(catalog.profile_view(fixture.a).unwrap(), source);
    assert_eq!(catalog.profile_view(fixture.b).unwrap(), target);
    assert_eq!(catalog.profile_view(third.header.id).unwrap(), third);
}

#[test]
fn transfer_insertion_preserves_same_name_identity() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, source_mod) =
        fixture.add_mod(&mut catalog, fixture.a, "Shared", SHARED, b"source");
    let (same_name, other_mod) =
        fixture.add_mod(&mut catalog, fixture.b, "Shared", SHARED, b"other");
    let (anchor, _) = fixture.add_mod(&mut catalog, fixture.b, "Anchor", SHARED, b"anchor");
    assert_ne!(source_mod, other_mod);
    let target = catalog.profile_view(fixture.b).unwrap();
    let mut request = transfer(ProfileTransferKind::Link, fixture.a, member, fixture.b);
    request.before_member = Some(anchor);
    let plan = catalog.review_profile_transfer(&request).unwrap();
    let TransferApply::Complete(linked) = catalog.apply_profile_transfer(&plan).unwrap() else {
        panic!("Link must not enter source cleanup");
    };
    let [existing, inserted, before] = linked.rows.as_slice() else {
        panic!("inserting a link must retain the existing rows: {linked:?}");
    };
    assert_eq!(existing, row(&target, same_name));
    assert_eq!(existing.mod_id, Some(other_mod));
    assert_eq!(before, row(&target, anchor));
    assert_eq!(inserted.name, existing.name);
    assert_ne!(inserted.member_id, member);
    assert_eq!(inserted.mod_id, Some(source_mod));
    assert_eq!(
        row(&catalog.profile_view(fixture.a).unwrap(), member).mod_id,
        Some(source_mod)
    );
}

#[test]
fn first_move_receipt_is_atomic() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, mod_id) = fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"source");
    let spare = catalog.create_profile(1, "Spare", &[]).unwrap().header;
    let request = transfer(
        ProfileTransferKind::Move {
            method: MoveMethod::Link,
        },
        fixture.a,
        member,
        fixture.b,
    );
    let plan = catalog.review_profile_transfer(&request).unwrap();
    let source = catalog.profile_view(fixture.a).unwrap();
    let target = catalog.profile_view(fixture.b).unwrap();
    let directory = fixture.profile_dir(fixture.b);
    let receipt = directory.join("pending-transfer.toml");
    let paths = || {
        fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>()
    };
    let before = paths();
    let mut partial = Vec::new();
    let interrupted = catalog.proof_apply_profile_transfer(&plan, |boundary| {
        if boundary == TransferBoundary::FirstReceiptWriteStarted {
            partial = paths()
                .into_iter()
                .filter(|path| !before.contains(path))
                .map(|path| (fs::read(&path).unwrap(), path))
                .collect();
            return Err(ProfileEditError::Storage);
        }
        Ok(())
    });
    drop(catalog);

    let mut catalog = fixture.open();
    let final_receipt = fs::symlink_metadata(&receipt);
    let pending = catalog.pending_transfers(1);
    let removal = catalog.remove_profile(spare.id, &spare.at);
    assert_eq!(catalog.profile_view(fixture.a).unwrap(), source);
    assert_eq!(catalog.profile_view(fixture.b).unwrap(), target);
    assert!(
        matches!(interrupted, Err(ProfileEditError::Storage))
            && matches!(partial.as_slice(), [(bytes, path)] if bytes.len() == 1 && path != &receipt)
            && matches!(final_receipt, Err(ref error) if error.kind() == std::io::ErrorKind::NotFound)
            && matches!(&pending, Ok(records) if records.is_empty())
            && removal.is_ok(),
        "a cut must leave the partial write off the final name: partial={partial:?}, \
         final receipt={final_receipt:?}, discovery={pending:?}, removal={removal:?}, \
         interrupted={interrupted:?}"
    );

    // A destination that appears before publication must not be replaced.
    let prior = b"pending = []\n";
    let collision = catalog.proof_apply_profile_transfer(&plan, |boundary| {
        if boundary == TransferBoundary::FirstReceiptWriteStarted {
            fs::write(&receipt, prior).unwrap();
        }
        Ok(())
    });
    assert!(
        collision.is_err(),
        "receipt publication replaced its destination"
    );
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    assert_eq!(catalog.profile_view(fixture.a).unwrap(), source);
    assert_eq!(catalog.profile_view(fixture.b).unwrap(), target);
    fs::remove_file(&receipt).unwrap();

    let committed = pending_link_move(&mut catalog, fixture.a, member, fixture.b);
    drop(catalog);
    let mut catalog = fixture.open();
    assert_eq!(
        catalog.pending_transfers(1).unwrap(),
        vec![committed.clone()]
    );
    assert_eq!(catalog.profile_view(fixture.a).unwrap(), source);
    assert_eq!(
        row(
            &catalog.profile_view(fixture.b).unwrap(),
            committed.target_member
        )
        .mod_id,
        Some(mod_id)
    );
}

#[test]
fn finish_refuses_missing_copied_target_payload() {
    let outcomes = [false, true].map(|replace_folder| {
        let fixture = Fixture::new();
        let mut catalog = fixture.open();
        let (member, source_mod) =
            fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"source");
        let source = catalog.profile_view(fixture.a).unwrap();
        let plan = catalog
            .review_profile_transfer(&transfer(
                ProfileTransferKind::Move {
                    method: MoveMethod::Copy,
                },
                fixture.a,
                member,
                fixture.b,
            ))
            .unwrap();
        let TransferApply::TargetCommittedSourcePending(pending) = catalog
            .proof_apply_profile_transfer(&plan, cut_at(TransferBoundary::BeforeSourceRemoval))
            .unwrap()
        else {
            panic!("the copy must commit before the source-removal cut");
        };
        assert_ne!(pending.target_mod, source_mod);
        let copied = catalog.mod_path_for(pending.target_mod).unwrap();
        assert_eq!(fs::read(copied.join(SHARED)).unwrap(), b"source");
        // Keep the original directory alive so a replacement gets a different identity.
        fs::rename(&copied, fixture.root.join("parked-copy")).unwrap();
        if replace_folder {
            fs::create_dir_all(copied.join(SHARED).parent().unwrap()).unwrap();
            fs::write(copied.join(SHARED), b"source").unwrap();
        }
        drop(catalog);

        let mut catalog = fixture.open();
        assert!(catalog.mod_path_for(pending.target_mod).is_err());
        let target = catalog.profile_view(fixture.b).unwrap();
        assert_eq!(
            row(&target, pending.target_member).mod_id,
            Some(pending.target_mod)
        );
        assert_eq!(catalog.pending_transfers(1).unwrap(), vec![pending.clone()]);

        let result = catalog.finish_profile_transfer(&pending);
        let kept_receipt = catalog.pending_transfers(1).unwrap() == vec![pending];
        let kept_source = catalog.profile_view(fixture.a).unwrap() == source;
        assert_eq!(catalog.profile_view(fixture.b).unwrap(), target);
        assert_eq!(
            fs::read(fixture.mod_dir(source_mod).join(SHARED)).unwrap(),
            b"source"
        );
        (result, kept_receipt, kept_source)
    });
    assert!(
        outcomes
            .iter()
            .all(|(result, receipt, source)| result.is_err() && *receipt && *source),
        "Finish must refuse with missing or mismatched folder identity: {outcomes:?}"
    );
}

#[test]
fn finish_completes_after_locked_cleaned_source() {
    let fixture = Fixture::new();
    let mut catalog = fixture.open();
    let (member, mod_id) = fixture.add_mod(&mut catalog, fixture.a, "Source", SHARED, b"source");
    let plan = catalog
        .review_profile_transfer(&transfer(
            ProfileTransferKind::Move {
                method: MoveMethod::Link,
            },
            fixture.a,
            member,
            fixture.b,
        ))
        .unwrap();
    catalog
        .proof_apply_profile_transfer(&plan, cut_at(TransferBoundary::SourceRemoved))
        .expect_err("interrupt before clearing the receipt");
    lock_profile(&mut catalog, fixture.a);
    drop(catalog);

    let mut catalog = fixture.open();
    let source = catalog.profile_view(fixture.a).unwrap();
    assert!(source.header.locked && source.rows.is_empty());
    let target = catalog.profile_view(fixture.b).unwrap();
    let pending = catalog.pending_transfers(1).unwrap();
    let [receipt] = pending.as_slice() else {
        panic!("the source-removal cut must leave one receipt: {pending:?}");
    };
    assert_eq!(receipt.source_member, member);
    assert_eq!(row(&target, receipt.target_member).mod_id, Some(mod_id));
    let finish = catalog.finish_profile_transfer(receipt);
    drop(catalog);

    let mut catalog = fixture.open();
    let remaining = catalog.pending_transfers(1).unwrap();
    assert_eq!(catalog.profile_view(fixture.a).unwrap(), source);
    assert_eq!(catalog.profile_view(fixture.b).unwrap(), target);
    assert!(
        finish == Ok(target) && remaining.is_empty(),
        "a locked source that needs no write must not block receipt cleanup: \
         finish={finish:?}, receipts={remaining:?}"
    );
}
