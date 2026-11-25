//! Regression for distinguishing an unknown mod from a registered mod with no
//! files. Kept out of the frozen `contract_tests.rs` oracle.

use std::fs;

use marduk_core::ids::{ModId, ProfileId};

use super::Catalog;

const FILE: &str = "textures/synthetic.dds";
const A: &[u8] = b"published bytes";

#[test]
fn resolved_inputs_distinguishes_unknown_from_empty_revisions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut catalog = Catalog::open_for_test(tmp.path()).unwrap();
    catalog.proof_seed_installation();
    let view = catalog.create_profile(1, "Default", &[]).unwrap();
    let profile = ProfileId::new(view.header.id);
    let at = view.modlist_at.clone();
    let view = catalog
        .edit_modlist(
            profile.get(),
            &at,
            super::ModlistEdit::CreateEmpty {
                name: "A".to_owned(),
            },
        )
        .unwrap();
    let mod_id = ModId::new(view.rows[0].mod_id.unwrap());
    let at = view.modlist_at.clone();
    // An empty registered folder is an empty manifest, not a missing one.
    let inputs = catalog.deployment_inputs(profile).unwrap();
    assert_eq!(inputs.manifests.get(&mod_id).map(Vec::len), Some(0));

    fs::create_dir_all(
        tmp.path()
            .join("mods")
            .join(mod_id.get().to_string())
            .join("textures"),
    )
    .unwrap();
    fs::write(
        tmp.path()
            .join("mods")
            .join(mod_id.get().to_string())
            .join(FILE),
        A,
    )
    .unwrap();
    let inputs = catalog.deployment_inputs(profile).unwrap();
    assert_eq!(
        inputs.manifests.get(&mod_id).map(Vec::len),
        Some(1),
        "a registered folder with files has a manifest"
    );

    // An enabled row that names an unregistered mod is refused, never an empty
    // successful scan.
    catalog
        .connection
        .execute(
            "DELETE FROM mods WHERE id = ?1",
            [i64::try_from(mod_id.get()).unwrap()],
        )
        .unwrap();
    assert!(catalog.deployment_inputs(profile).is_err());
    let _ = at;
}
