//! Settings leaf spelling witnesses.
//!
//! The case-variant refusal needs a case-sensitive filesystem to create both
//! spellings, so the witness is Linux-only. It uses disposable directories.

#![cfg(target_os = "linux")]

use std::fs;
use std::path::Path;

use marduk_core::root_identity::RootError;
use marduk_core::targets::RootRole;

fn binding(root: &Path) -> marduk_platform::settings::SettingsBinding {
    let plugins = root.join("PluginSettings");
    let ini = root.join("GameIni");
    fs::create_dir_all(&plugins).unwrap();
    fs::create_dir_all(&ini).unwrap();
    marduk_platform::settings::bind_settings(&plugins, &ini).unwrap()
}

#[test]
fn case_variant_settings_leaf_is_ambiguous_even_with_an_exact_entry() {
    let temp = tempfile::tempdir().unwrap();
    let settings = binding(temp.path());
    let plugins = temp.path().join("PluginSettings");
    fs::write(plugins.join("Skyrim.ini"), b"exact\n").unwrap();
    fs::write(plugins.join("skyrim.ini"), b"variant\n").unwrap();
    assert_eq!(
        settings.resolve_leaf(
            RootRole::PluginSettings,
            &marduk_core::targets::RelativePath::parse("Skyrim.ini").unwrap(),
        ),
        Err(RootError::AmbiguousName),
        "an exact entry plus a case variant is refused, not resolved by name"
    );

    // A unique case variant is still one existing spelling.
    fs::remove_file(plugins.join("Skyrim.ini")).unwrap();
    let resolved = settings
        .resolve_leaf(
            RootRole::PluginSettings,
            &marduk_core::targets::RelativePath::parse("Skyrim.ini").unwrap(),
        )
        .unwrap();
    assert_eq!(resolved.leaf, "skyrim.ini");
    assert_eq!(&resolved.parent, settings.identities().0);
}

#[test]
fn missing_settings_leaf_keeps_the_planned_spelling() {
    let temp = tempfile::tempdir().unwrap();
    let settings = binding(temp.path());
    let resolved = settings
        .resolve_leaf(
            RootRole::GameIni,
            &marduk_core::targets::RelativePath::parse("SkyrimPrefs.ini").unwrap(),
        )
        .unwrap();
    assert_eq!(resolved.leaf, "SkyrimPrefs.ini");
    assert!(!resolved.path.exists(), "nothing is created");
}
