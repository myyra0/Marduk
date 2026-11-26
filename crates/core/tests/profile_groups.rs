//! Frozen composition oracle for ordered profile groups.

use marduk_core::ids::{MemberId, ModId, ProfileId, ProfileRevision};
use marduk_core::profile_groups::{
    GroupDigest, GroupEntry, GroupEntryStatus, GroupError, GroupMemberKey, GroupRow, GroupSource,
    GroupSpec, GroupView, compose_group,
};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};

const SHARED: &str = "textures/X.dds";

fn profile_of(value: u64) -> ProfileId {
    ProfileId::new(value)
}

fn member_of(value: u64) -> MemberId {
    MemberId::new(value)
}

fn modulo(value: u64) -> ModId {
    ModId::new(value)
}

fn key(profile: u64, member: u64) -> GroupMemberKey {
    GroupMemberKey {
        profile: profile_of(profile),
        member: member_of(member),
    }
}

fn file(spelling: &str) -> TargetFile {
    TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(spelling).unwrap(),
    }
}

fn row(member_id: u64, mod_id: u64, name: &str, enabled: bool, files: &[&str]) -> GroupRow {
    GroupRow {
        member: member_of(member_id),
        mod_id: modulo(mod_id),
        name: name.to_owned(),
        enabled,
        available: true,
        files: files.iter().map(|spelling| file(spelling)).collect(),
    }
}

fn source(profile_id: u64, token: u64, rows: Vec<GroupRow>) -> GroupSource {
    GroupSource {
        profile: profile_of(profile_id),
        revision: ProfileRevision::from_u64(token),
        rows,
    }
}

fn spec(group: u64, members: &[u64], exclusions: &[GroupMemberKey]) -> GroupSpec {
    GroupSpec {
        group: profile_of(group),
        members: members.iter().map(|value| profile_of(*value)).collect(),
        exclusions: exclusions.to_vec(),
    }
}

fn winner<'a>(view: &'a GroupView, spelling: &str) -> &'a GroupMemberKey {
    let target = view
        .winners
        .iter()
        .find(|winner| winner.target.relative.as_str() == spelling)
        .unwrap_or_else(|| panic!("no winner for {spelling}: {:?}", view.winners));
    &target.owner
}

fn entry<'a>(view: &'a GroupView, owner: GroupMemberKey) -> &'a GroupEntry {
    view.entries
        .iter()
        .find(|entry| entry.owner == owner)
        .unwrap_or_else(|| panic!("no entry owned by {owner:?}: {:?}", view.entries))
}

#[test]
fn group_order_exclusions_and_renames_are_identity_bound() {
    let a = source(1, 11, vec![row(100, 10, "A Textures", true, &[SHARED])]);
    let b = source(2, 22, vec![row(200, 11, "B Textures", true, &[SHARED])]);

    // Declared A then B: B is the later eligible row, so B wins.
    let forward = compose_group(&spec(3, &[1, 2], &[]), &[a.clone(), b.clone()]).expect("valid");
    assert_eq!(
        forward.entries.len(),
        2,
        "both distinct ModIds stay visible"
    );
    assert_eq!(
        forward.entries[0].owner,
        key(1, 100),
        "A keeps its declared slot"
    );
    assert_eq!(
        forward.entries[1].owner,
        key(2, 200),
        "B keeps its declared slot"
    );
    assert_eq!(
        winner(&forward, SHARED),
        &key(2, 200),
        "later eligible row wins"
    );
    assert_eq!(entry(&forward, key(2, 200)).mod_id, modulo(11));

    // Reverse the declared order: the meaning of "later" follows the order.
    let reverse = compose_group(&spec(3, &[2, 1], &[]), &[a.clone(), b.clone()]).expect("valid");
    assert_eq!(winner(&reverse, SHARED), &key(1, 100));

    // Exclusions are applied before merging, so B never contributes a winner.
    let excluded =
        compose_group(&spec(3, &[1, 2], &[key(2, 200)]), &[a.clone(), b.clone()]).expect("valid");
    assert_eq!(excluded.entries.len(), 1, "the excluded row is gone");
    assert_eq!(winner(&excluded, SHARED), &key(1, 100));

    // A rename changes display text only: identity and winner stay put.
    let renamed = source(2, 22, vec![row(200, 11, "Renamed B", true, &[SHARED])]);
    let renamed_view = compose_group(&spec(3, &[1, 2], &[]), &[a.clone(), renamed]).expect("valid");
    assert_eq!(winner(&renamed_view, SHARED), &key(2, 200));
    assert_eq!(entry(&renamed_view, key(2, 200)).mod_id, modulo(11));
    assert_eq!(entry(&renamed_view, key(2, 200)).name, "Renamed B");

    // The digest covers the spec and every member token.
    assert_ne!(renamed_view.digest, GroupDigest::ZERO);
    let repeated = compose_group(
        &spec(3, &[1, 2], &[]),
        &[
            a.clone(),
            source(2, 22, vec![row(200, 11, "Renamed B", true, &[SHARED])]),
        ],
    )
    .expect("valid");
    assert_eq!(
        renamed_view.digest, repeated.digest,
        "same inputs, same digest"
    );
    let token_changed = compose_group(
        &spec(3, &[1, 2], &[]),
        &[
            a.clone(),
            source(2, 99, vec![row(200, 11, "Renamed B", true, &[SHARED])]),
        ],
    )
    .expect("valid");
    assert_ne!(
        renamed_view.digest, token_changed.digest,
        "a member token change changes the digest"
    );
    let exclusion_changed =
        compose_group(&spec(3, &[1, 2], &[key(2, 200)]), &[a.clone(), b.clone()]).expect("valid");
    assert_ne!(
        renamed_view.digest, exclusion_changed.digest,
        "an exclusion change changes the digest"
    );

    // A group never nests or repeats its member profiles.
    assert_eq!(
        compose_group(&spec(3, &[3], &[]), &[source(3, 33, vec![])]).unwrap_err(),
        GroupError::NestedGroup {
            profile: profile_of(3)
        }
    );
    assert_eq!(
        compose_group(&spec(3, &[1, 1], &[]), &[a.clone()]).unwrap_err(),
        GroupError::DuplicateMember {
            profile: profile_of(1)
        }
    );
    assert_eq!(
        compose_group(&spec(3, &[1], &[key(2, 200)]), &[a.clone()]).unwrap_err(),
        GroupError::ForeignExclusion { key: key(2, 200) }
    );

    // A source outside the ordered members, a duplicated source, a missing
    // source and a missing token are all refused before merging.
    assert_eq!(
        compose_group(&spec(3, &[1], &[]), &[a.clone(), b.clone()]).unwrap_err(),
        GroupError::ForeignSource {
            profile: profile_of(2)
        }
    );
    assert_eq!(
        compose_group(&spec(3, &[1, 2], &[]), &[a.clone(), a.clone(), b.clone()]).unwrap_err(),
        GroupError::DuplicateSource {
            profile: profile_of(1)
        }
    );
    assert_eq!(
        compose_group(&spec(3, &[1, 2], &[]), &[a.clone()]).unwrap_err(),
        GroupError::MissingSource {
            profile: profile_of(2)
        }
    );
    let untokened = GroupSource {
        profile: profile_of(1),
        revision: ProfileRevision::from_u64(0),
        rows: vec![row(100, 10, "A Textures", true, &[SHARED])],
    };
    assert_eq!(
        compose_group(&spec(3, &[1], &[]), &[untokened]).unwrap_err(),
        GroupError::MissingToken {
            profile: profile_of(1)
        }
    );
}

#[test]
fn shared_group_identity_uses_enabling_owner_without_collapsing_local_duplicates() {
    let a = source(1, 11, vec![row(100, 10, "Shared", false, &[SHARED])]);
    let b = source(
        2,
        22,
        vec![
            row(200, 10, "Shared", true, &[SHARED]),
            row(201, 10, "Shared Extra", true, &[SHARED]),
            // Same display name as the shared row, distinct identity.
            row(202, 20, "Shared", true, &["textures/other.dds"]),
        ],
    );
    let c = source(3, 33, vec![row(300, 10, "Shared", true, &[SHARED])]);

    let merged = compose_group(
        &spec(4, &[1, 2, 3], &[]),
        &[a.clone(), b.clone(), c.clone()],
    )
    .expect("valid");

    // A is disabled when the first enabled occurrence sits in B, so B owns the
    // merged slot and the merged row is enabled.
    let primary = merged
        .entries
        .iter()
        .find(|entry| entry.mod_id == modulo(10))
        .expect("one merged row for the shared ModId");
    assert_eq!(
        primary.owner,
        key(2, 200),
        "first enabled origin owns the slot"
    );
    assert_eq!(primary.status, GroupEntryStatus::Active);
    assert_eq!(
        merged.entries[0].owner,
        key(2, 200),
        "the merged row takes B's declared slot"
    );

    // B's second row for the same ModId stays separately addressable and C's
    // occurrence folds into the merged row.
    assert_eq!(
        entry(&merged, key(2, 201)).mod_id,
        modulo(10),
        "B's second row stays identifiable"
    );
    assert!(
        merged
            .entries
            .iter()
            .all(|entry| entry.owner != key(1, 100) && entry.owner != key(3, 300)),
        "disabled A and duplicate C occurrences fold into the merged row"
    );

    // An unrelated ModId with the same display name remains a distinct row.
    let unrelated: Vec<_> = merged
        .entries
        .iter()
        .filter(|entry| entry.mod_id == modulo(20))
        .collect();
    assert_eq!(unrelated.len(), 1);
    assert_eq!(unrelated[0].name, primary.name);
    assert_eq!(unrelated[0].owner, key(2, 202));

    // With every occurrence disabled the merged row keeps the first listed
    // origin and reports disabled rather than disappearing.
    let all_disabled = compose_group(
        &spec(4, &[1, 2, 3], &[]),
        &[
            source(1, 11, vec![row(100, 10, "Shared", false, &[SHARED])]),
            source(
                2,
                22,
                vec![
                    row(200, 10, "Shared", false, &[SHARED]),
                    row(202, 20, "Shared", false, &["textures/other.dds"]),
                ],
            ),
            source(3, 33, vec![row(300, 10, "Shared", false, &[SHARED])]),
        ],
    )
    .expect("valid");
    let disabled = disabled_primary(&all_disabled, modulo(10));
    assert_eq!(
        disabled.owner,
        key(1, 100),
        "first listed owns a disabled merge"
    );
    assert_eq!(disabled.status, GroupEntryStatus::Disabled);
}

fn disabled_primary(view: &GroupView, mod_id: ModId) -> &marduk_core::profile_groups::GroupEntry {
    view.entries
        .iter()
        .find(|entry| entry.mod_id == mod_id)
        .expect("the shared ModId keeps one merged row")
}

/// A row whose owner folder is unavailable stays visible as a blocker.
#[test]
fn missing_owner_is_visible_not_dropped() {
    let mut missing = row(100, 10, "Unavailable", true, &[SHARED]);
    missing.available = false;
    let view = compose_group(&spec(3, &[1], &[]), &[source(1, 11, vec![missing])])
        .expect("a missing folder is a visible blocker, not a refusal");
    assert_eq!(view.entries.len(), 1);
    assert_eq!(view.entries[0].status, GroupEntryStatus::Missing);
}

#[test]
fn group_case_collisions_have_one_winner() {
    let members = [
        source(
            1,
            11,
            vec![row(100, 10, "Upper", true, &["Textures/X.dds"])],
        ),
        source(
            2,
            22,
            vec![row(200, 20, "Lower", true, &["textures/x.dds"])],
        ),
    ];
    for (order, owner, spelling) in [
        ([1, 2], key(2, 200), "textures/x.dds"),
        ([2, 1], key(1, 100), "Textures/X.dds"),
    ] {
        let view = compose_group(&spec(3, &order, &[]), &members).unwrap();
        assert_eq!(view.winners.len(), 1, "case aliases: {:?}", view.winners);
        assert_eq!(view.winners[0].owner, owner);
        assert_eq!(view.winners[0].target.relative.as_str(), spelling);
    }
}

#[test]
fn losing_profile_duplicates_remain_addressable() {
    let members = [
        source(1, 11, vec![row(100, 10, "A", true, &[SHARED])]),
        source(
            2,
            22,
            vec![
                row(200, 10, "B first", true, &[SHARED]),
                row(201, 10, "B second", false, &[SHARED]),
            ],
        ),
    ];
    let view = compose_group(&spec(3, &[1, 2], &[]), &members).unwrap();
    assert_eq!(view.entries[0].owner, key(1, 100));
    assert_eq!(view.entries[0].status, GroupEntryStatus::Active);
    for (owner, name) in [(key(2, 200), "B first"), (key(2, 201), "B second")] {
        let own = entry(&view, owner);
        assert_eq!(own.mod_id, modulo(10));
        assert_eq!(own.name, name);
    }
    assert_eq!(entry(&view, key(2, 201)).status, GroupEntryStatus::Disabled);
}

#[test]
fn group_disabled_duplicate_does_not_reorder_winners() {
    let mut members = [
        source(1, 11, vec![row(100, 10, "A", true, &[SHARED])]),
        source(2, 22, vec![row(200, 20, "B", true, &[SHARED])]),
        source(
            3,
            33,
            vec![
                row(300, 10, "C first", true, &[SHARED]),
                row(301, 10, "C later", false, &[SHARED]),
            ],
        ),
    ];
    let group = spec(4, &[1, 2, 3], &[]);
    let disabled = compose_group(&group, &members).unwrap();
    assert_eq!(entry(&disabled, key(3, 300)).mod_id, modulo(10));
    assert_eq!(
        entry(&disabled, key(3, 301)).status,
        GroupEntryStatus::Disabled
    );
    assert_eq!(
        winner(&disabled, SHARED),
        &key(2, 200),
        "C's first occurrence stays addressable but folds into A"
    );

    members[2].rows[1].enabled = true;
    members[2].revision = ProfileRevision::from_u64(34);
    let enabled = compose_group(&group, &members).unwrap();
    assert_eq!(
        winner(&enabled, SHARED),
        &key(3, 301),
        "C's later occurrence competes at its own position when enabled"
    );
}
