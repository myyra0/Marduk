use marduk_core::{
    file_index::{FileOrigin, LocalRequirement, conflict_index, requirement_status},
    ids::{MemberId, ModId, ProfileId, ProfileRevision},
    profiles::{ProfileMember, ProfileSnapshot},
    resolve::{
        FileOverride, FileResolutionError, ResolvedInputs, resolve_files,
        resolve_files_with_overrides,
    },
    targets::{RelativePath, RootRole, TargetFile},
};

const A_PATH: &str = "Textures/Winner.dds";
const B_PATH: &str = "textures/winner.dds";

fn target(root: RootRole, path: &str) -> TargetFile {
    TargetFile {
        root,
        relative: RelativePath::parse(path).unwrap(),
    }
}

fn pair() -> (ProfileSnapshot, ResolvedInputs) {
    (
        ProfileSnapshot {
            id: ProfileId::new(3),
            revision: ProfileRevision::from_u64(13),
            members: [(11, 41), (7, 29)]
                .into_iter()
                .map(|(member, installed)| ProfileMember {
                    id: MemberId::new(member),
                    mod_id: ModId::new(installed),
                    enabled: true,
                })
                .collect(),
        },
        ResolvedInputs {
            manifests: [
                (
                    ModId::new(41),
                    vec![
                        target(RootRole::Data, A_PATH),
                        target(RootRole::GameIni, A_PATH),
                    ],
                ),
                (ModId::new(29), vec![target(RootRole::Data, B_PATH)]),
            ]
            .into_iter()
            .collect(),
            inventory: None,
        },
    )
}

fn loose_origin(member_id: u64, mod_id: u64, source: &str) -> FileOrigin {
    FileOrigin::Mod {
        member: MemberId::new(member_id),
        mod_id: ModId::new(mod_id),
        source: RelativePath::parse(source).unwrap(),
    }
}

#[test]
fn display_export_deploy_share_winner() {
    // The composed export, effect, and live-file stale checks are in the
    // Workspace companion; core has no Workspace or native dependencies.
    let (mut profile, inputs) = pair();
    let a = loose_origin(11, 41, A_PATH);
    let b = loose_origin(7, 29, B_PATH);
    for (candidates, winner, spelling) in [
        (vec![a.clone(), b.clone()], b, B_PATH),
        (vec![a.clone()], a.clone(), A_PATH),
    ] {
        let resolved = resolve_files(&profile, &inputs).unwrap();
        let index = conflict_index(&resolved, &[]);
        assert_eq!(index.revision, profile.revision);
        assert_eq!(
            index.loose.len(),
            2,
            "same spelling in GameIni is a distinct row"
        );
        let data = index
            .loose
            .iter()
            .find(|row| row.target.root == RootRole::Data)
            .unwrap();
        assert_eq!(data.target.relative.as_str(), spelling);
        assert_eq!(data.candidates, candidates);
        assert_eq!(data.winner, winner);
        let ini = index
            .loose
            .iter()
            .find(|row| row.target.root == RootRole::GameIni)
            .unwrap();
        assert_eq!(ini.target.relative.as_str(), A_PATH);
        assert_eq!(ini.candidates, [a.clone()]);
        assert_eq!(ini.winner, a);
        assert!(index.packed.is_empty());
        profile.members[1].enabled = false;
    }
}

#[test]
fn suppression_is_not_requirement_satisfaction() {
    let (mut profile, inputs) = pair();
    let a = profile.members[0].mod_id;
    let b = profile.members[1].mod_id;
    profile.members[1].enabled = false;
    let requirement = LocalRequirement {
        owner: a,
        required: b,
    };
    let metadata = [requirement];
    let before = resolve_files(&profile, &inputs).unwrap();

    let shown = requirement_status(&profile, &metadata, &[]);
    let hidden = requirement_status(&profile, &metadata, &[requirement]);
    assert_eq!(
        shown.len(),
        1,
        "disabled dependency still has a requirement"
    );
    assert_eq!(
        hidden.len(),
        1,
        "suppression hides the warning, not the requirement"
    );
    assert_eq!(shown[0].requirement, requirement);
    assert!(!shown[0].satisfied);
    assert!(shown[0].warning);
    assert_eq!(hidden[0].requirement, requirement);
    assert!(!hidden[0].satisfied);
    assert!(!hidden[0].warning);
    assert_eq!(metadata, [requirement]);
    assert!(!profile.members[1].enabled);
    let after = resolve_files(&profile, &inputs).unwrap();
    assert_eq!(
        after.entries[0].candidates.len(),
        before.entries[0].candidates.len()
    );
    assert_eq!(after.entries[0].winner().unwrap().mod_id, a);

    profile.members[1].enabled = true;
    let satisfied = requirement_status(&profile, &metadata, &[]);
    assert_eq!(satisfied.len(), 1);
    assert!(satisfied[0].satisfied);
    assert!(!satisfied[0].warning);
}

#[test]
fn file_override_refuses_an_ineligible_origin() {
    let (mut profile, mut inputs) = pair();
    let choice = FileOverride {
        target: target(RootRole::Data, B_PATH),
        member: MemberId::new(11),
        mod_id: ModId::new(41),
        source: RelativePath::parse(A_PATH).unwrap(),
    };
    profile.members[0].enabled = false;
    let refused = resolve_files_with_overrides(&profile, &inputs, std::slice::from_ref(&choice));
    assert!(
        matches!(
            refused,
            Err(FileResolutionError::IneligibleOverride { index: 0 })
        ),
        "disabled origin must not fall back to B: {refused:?}"
    );

    profile.members[0].enabled = true;
    let selected = resolve_files_with_overrides(&profile, &inputs, std::slice::from_ref(&choice));
    assert!(
        selected.is_ok(),
        "eligible override must resolve: {selected:?}"
    );
    let selected = selected.unwrap();
    let data = &selected.entries[0];
    assert_eq!(data.target.relative.as_str(), A_PATH);
    assert_eq!(data.winner().unwrap().member, choice.member);
    assert_eq!(
        data.candidates
            .iter()
            .map(|candidate| candidate.member.get())
            .collect::<Vec<_>>(),
        [11, 7],
        "reviewed winner does not rewrite priority order"
    );

    inputs.manifests.get_mut(&choice.mod_id).unwrap()[0] = target(RootRole::Data, B_PATH);
    let refused = resolve_files_with_overrides(&profile, &inputs, &[choice]);
    assert!(
        matches!(
            refused,
            Err(FileResolutionError::IneligibleOverride { index: 0 })
        ),
        "same mod and member with a different exact source spelling is stale: {refused:?}"
    );
}
