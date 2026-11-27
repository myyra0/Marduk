use marduk_games::{
    CURRENT_DEFINITION_REVISION, DefinitionError, DefinitionRegistry, DefinitionRevision,
    DefinitionSource, TargetRoute, definition, registered_definitions,
};

const BASE_DOCUMENT: &str = r#"{
  "schema": 1,
  "key": "my_game",
  "display_name": "My Game",
  "executable": "bin/MyGame.exe",
  "data_root": "Data",
  "target": "windows",
  "stores": [
    {"kind": "steam", "id": "12345"}
  ],
  "roles": [
    {"role": "data", "path": "Data"}
  ],
  "routing": [
    {"role": "game_root", "destination": "", "extensions": [".dll"]}
  ],
  "blacklist": [
    {"role": "data", "filenames": ["thumbs.db"]}
  ]
}"#;

const TWO_STORE_DOCUMENT: &str = r#"{
  "schema": 1,
  "key": "my_game",
  "display_name": "My Game",
  "executable": "bin/MyGame.exe",
  "data_root": "Data",
  "target": "windows",
  "stores": [
    {"kind": "steam", "id": "12345"},
    {"kind": "gog", "id": "gog_12345"}
  ],
  "roles": [
    {"role": "data", "path": "Data"}
  ],
  "routing": [],
  "blacklist": []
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
fn local_definition_validates_and_unknown_revision_preserves_active() {
    let mut registry = DefinitionRegistry::new();
    let loaded = registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("a valid user-local document loads");
    assert_eq!(loaded.source, DefinitionSource::UserLocal);
    assert_eq!(
        loaded.revision,
        DefinitionRevision::new(CURRENT_DEFINITION_REVISION)
    );
    assert_eq!(loaded.key(), "my_game");
    assert_eq!(loaded.display_name(), "My Game");
    assert_eq!(loaded.document.target, TargetRoute::Windows);
    assert_eq!(loaded.document.routing.len(), 1);
    assert_eq!(loaded.document.blacklist.len(), 1);
    assert!(registry.local("my_game").is_some());
    assert!(registry.local("skyrim_se").is_none());

    let before = definition("skyrim_se").expect("built-in Skyrim SE is callable");
    let snapshot = (
        before.key,
        before.display_name,
        before.layout.data,
        before.layout.markers,
        before.steam_app_id,
        before.target,
        before.executable,
        before.settings_directory,
        before.plugin_file,
        before.ini_files,
    );

    let future = BASE_DOCUMENT.replace("\"schema\": 1", "\"schema\": 2");
    let mut future_registry = DefinitionRegistry::new();
    assert!(matches!(
        future_registry.register(DefinitionSource::UserLocal, future.as_bytes()),
        Err(DefinitionError::UnknownRevision)
    ));
    assert!(future_registry.local("my_game").is_none());

    let after = definition("skyrim_se").expect("the active built-in still resolves");
    assert!(std::ptr::eq(before, after));
    assert_eq!(
        (
            after.key,
            after.display_name,
            after.layout.data,
            after.layout.markers,
            after.steam_app_id,
            after.target,
            after.executable,
            after.settings_directory,
            after.plugin_file,
            after.ini_files,
        ),
        snapshot
    );
}

#[test]
fn two_store_variants_remain_distinct() {
    let mut registry = DefinitionRegistry::new();
    let loaded = registry
        .register(DefinitionSource::UserLocal, TWO_STORE_DOCUMENT.as_bytes())
        .expect("two store variants are one valid document");
    assert_eq!(loaded.document.stores.len(), 2);

    let candidates = loaded.candidates();
    assert_eq!(candidates.len(), 2, "one candidate per store variant");
    assert_eq!(candidates[0].installation.game_key.as_str(), "my_game");
    assert_eq!(candidates[1].installation.game_key.as_str(), "my_game");
    assert_eq!(candidates[0].installation.store_id.id, "12345");
    assert_eq!(candidates[1].installation.store_id.id, "gog_12345");
    assert_ne!(
        candidates[0].installation, candidates[1].installation,
        "a shared game key must not collapse two store identities"
    );
    assert_eq!(candidates[0].revision, loaded.revision);
    assert_eq!(candidates[1].revision, loaded.revision);
}

#[test]
fn built_in_table_keeps_skyrim_first_and_never_substitutes() {
    let table = registered_definitions();
    assert_eq!(
        table.first().map(|definition| definition.key),
        Some("skyrim_se"),
        "the existing Skyrim SE definition is the first static entry"
    );
    assert_eq!(
        definition("skyrim_se").map(|definition| definition.key),
        Some("skyrim_se")
    );
    assert!(
        definition("my_game").is_none(),
        "an unknown key is never filled from a local candidate"
    );
    assert!(definition("Skyrim_SE").is_none());
}

#[test]
fn strict_schema_refuses_unknown_field() {
    expect_error(
        &with_extra_field(r#""command": "calc.exe""#),
        DefinitionError::UnknownField,
    );
    let nested = BASE_DOCUMENT.replace(
        r#"{"kind": "steam", "id": "12345"}"#,
        r#"{"kind": "steam", "id": "12345", "script": "payload.sh"}"#,
    );
    expect_error(&nested, DefinitionError::UnknownField);
}

#[test]
fn strict_schema_refuses_unknown_revision() {
    let future = BASE_DOCUMENT.replace("\"schema\": 1", "\"schema\": 999");
    expect_error(&future, DefinitionError::UnknownRevision);
}

#[test]
fn strict_schema_refuses_absolute_paths() {
    for path in ["/usr/games/MyGame.exe", r"C:\\Games\\MyGame.exe"] {
        let document = BASE_DOCUMENT.replace("\"bin/MyGame.exe\"", &format!("\"{path}\""));
        expect_error(&document, DefinitionError::AbsolutePath);
    }
}

#[test]
fn strict_schema_refuses_parent_traversal() {
    let document = BASE_DOCUMENT.replace("\"data_root\": \"Data\"", "\"data_root\": \"../Data\"");
    expect_error(&document, DefinitionError::ParentTraversal);
}

#[test]
fn strict_schema_refuses_embedded_commands() {
    for executable in ["run.sh", "launch.bat", "payload.dll", "loader.so"] {
        let document = BASE_DOCUMENT.replace("\"bin/MyGame.exe\"", &format!("\"{executable}\""));
        expect_error(&document, DefinitionError::EmbeddedCommand);
    }
}

#[test]
fn strict_schema_refuses_remote_transport() {
    let document = BASE_DOCUMENT.replace(
        r#"{"kind": "steam", "id": "12345"}"#,
        r#"{"kind": "manual", "id": "https://example.com/my_game"}"#,
    );
    expect_error(&document, DefinitionError::RemoteTransport);
}

#[test]
fn strict_schema_refuses_inherited_definition() {
    expect_error(
        &with_extra_field(r#""inherits": "skyrim_se""#),
        DefinitionError::InheritedDefinition,
    );
}

#[test]
fn duplicate_keys_are_refused() {
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("the first definition is admitted");
    let renamed = BASE_DOCUMENT.replace("\"My Game\"", "\"My Game Copy\"");
    assert!(matches!(
        registry.register(DefinitionSource::VerifiedCache, renamed.as_bytes()),
        Err(DefinitionError::DuplicateKey)
    ));
}
