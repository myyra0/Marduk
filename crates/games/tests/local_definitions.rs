use marduk_games::titles::{registered_titles, title};
use marduk_games::{
    DefinitionError, DefinitionRegistry, DefinitionSource, cached_title_from_document,
    load_definition,
};
use sha2::{Digest, Sha256};

const BASE_DOCUMENT: &str = r#"{
  "id": "my_game",
  "name": "My Game",
  "behaviour": "plain_files",
  "folder": "MyGame",
  "exe": "bin/MyGame.exe",
  "data": "Data",
  "steam": 12345,
  "stores": ["steam", "manual"]
}"#;

fn with_extra_field(field: &str) -> String {
    let body = BASE_DOCUMENT.trim_end_matches('}');
    format!("{body},\n  {field}\n}}")
}

fn expect_error(document: &str, expected: DefinitionError) {
    let mut registry = DefinitionRegistry::new();
    let error = registry
        .register(DefinitionSource::UserLocal, document.as_bytes())
        .unwrap_err();
    assert_eq!(error, expected, "{document}");
}

#[test]
fn local_definition_validates_and_unknown_behaviour_preserves_active() {
    let mut registry = DefinitionRegistry::new();
    let loaded = registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("a valid user-local socket document loads");
    assert_eq!(loaded.source, DefinitionSource::UserLocal);
    assert_eq!(loaded.key(), "my_game");
    assert_eq!(loaded.display_name(), "My Game");
    assert_eq!(loaded.behaviour(), "plain_files");
    assert_eq!(
        loaded.sha256(),
        <[u8; 32]>::from(Sha256::digest(BASE_DOCUMENT.as_bytes()))
    );
    let expanded = cached_title_from_document(loaded);
    assert_eq!(expanded.key(), "my_game");
    assert!(expanded.admits_manual_selection());
    assert!(registry.local("my_game").is_some());
    assert!(registry.local("skyrim_se").is_none());

    let before = title("skyrim_se").expect("built-in Skyrim SE is callable");
    let snapshot = (
        before.key(),
        before.display_name(),
        before.layout().data,
        before.layout().markers,
        before.steam_app_id(),
        before.installation_target(),
        before.launch(),
        before.settings_directory(),
        before.plugins(),
        before.settings(),
    );

    let bad_behaviour = BASE_DOCUMENT.replace("\"plain_files\"", "\"unknown_plug\"");
    let mut next_registry = DefinitionRegistry::new();
    assert_eq!(
        next_registry.register(DefinitionSource::UserLocal, bad_behaviour.as_bytes()),
        Err(DefinitionError::InvalidDocument)
    );
    assert!(next_registry.local("my_game").is_none());

    let after = title("skyrim_se").expect("the active built-in still resolves");
    assert!(std::ptr::eq(before, after));
    assert_eq!(
        (
            after.key(),
            after.display_name(),
            after.layout().data,
            after.layout().markers,
            after.steam_app_id(),
            after.installation_target(),
            after.launch(),
            after.settings_directory(),
            after.plugins(),
            after.settings(),
        ),
        snapshot
    );
}

#[test]
fn built_in_table_keeps_skyrim_first_and_never_substitutes() {
    let table = registered_titles();
    assert_eq!(
        table.first().map(|title| title.key()),
        Some("skyrim_se"),
        "the existing Skyrim SE title is the first static entry"
    );
    assert_eq!(title("skyrim_se").map(|title| title.key()), Ok("skyrim_se"));
    assert!(
        title("my_game").is_err(),
        "an unknown key is never filled from a local candidate"
    );
    assert!(title("Skyrim_SE").is_err());
}

#[test]
fn strict_schema_refuses_unknown_and_legacy_fields() {
    expect_error(
        &with_extra_field(r#""command": "calc.exe""#),
        DefinitionError::InvalidDocument,
    );
    expect_error(
        &with_extra_field(r#""inherits": "skyrim_se""#),
        DefinitionError::InvalidDocument,
    );
    let legacy = r#"{
        "schema": 1,
        "key": "my_game",
        "display_name": "My Game",
        "executable": "bin/MyGame.exe",
        "data_root": "Data",
        "target": "windows",
        "stores": [{"kind": "steam", "id": "12345"}],
        "roles": [{"role": "data", "path": "Data"}]
    }"#;
    assert_eq!(
        load_definition(DefinitionSource::UserLocal, legacy.as_bytes()),
        Err(DefinitionError::InvalidDocument)
    );
}

#[test]
fn strict_schema_refuses_absolute_and_parent_paths() {
    for path in ["/usr/games/MyGame.exe", r"C:\Games\MyGame.exe"] {
        let document =
            BASE_DOCUMENT.replace("\"bin/MyGame.exe\"", &serde_json::to_string(path).unwrap());
        expect_error(&document, DefinitionError::InvalidPath);
    }
    let parent = BASE_DOCUMENT.replace("\"data\": \"Data\"", "\"data\": \"../Data\"");
    expect_error(&parent, DefinitionError::InvalidPath);
}

#[test]
fn duplicate_keys_are_refused() {
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("the first definition is admitted");
    let renamed = BASE_DOCUMENT.replace("\"My Game\"", "\"My Game Copy\"");
    assert_eq!(
        registry.register(DefinitionSource::VerifiedCache, renamed.as_bytes()),
        Err(DefinitionError::DuplicateKey)
    );
}
