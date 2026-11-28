use marduk_games::{DefinitionError, DefinitionRegistry, DefinitionSource, definition};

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

fn quoted(value: &str) -> String {
    serde_json::to_string(value).expect("a string serialises")
}

fn expect_error(document: &str, expected: DefinitionError) {
    let mut registry = DefinitionRegistry::new();
    let error = registry
        .register(DefinitionSource::UserLocal, document.as_bytes())
        .expect_err("the document must be refused");
    assert_eq!(error, expected, "{document}");
}

fn with_executable(value: &str) -> String {
    BASE_DOCUMENT.replace("\"bin/MyGame.exe\"", &quoted(value))
}

fn with_key(key: &str) -> String {
    BASE_DOCUMENT.replace("\"key\": \"my_game\"", &format!("\"key\": {}", quoted(key)))
}

fn with_data_root(value: &str) -> String {
    BASE_DOCUMENT.replace(
        "\"data_root\": \"Data\"",
        &format!("\"data_root\": {}", quoted(value)),
    )
}

fn with_role_path(value: &str) -> String {
    BASE_DOCUMENT.replace(
        "{\"role\": \"data\", \"path\": \"Data\"}",
        &format!("{{\"role\": \"data\", \"path\": {}}}", quoted(value)),
    )
}

fn with_routing_destination(value: &str) -> String {
    BASE_DOCUMENT.replace(
        "\"destination\": \"\"",
        &format!("\"destination\": {}", quoted(value)),
    )
}

fn with_routing_folder(value: &str) -> String {
    BASE_DOCUMENT.replace(
        "\"extensions\": [\".dll\"]",
        &format!(
            "\"extensions\": [\".dll\"], \"folders\": [{}]",
            quoted(value)
        ),
    )
}

fn with_blacklist_folder(value: &str) -> String {
    BASE_DOCUMENT.replace(
        "\"filenames\": [\"thumbs.db\"]",
        &format!(
            "\"filenames\": [\"thumbs.db\"], \"folders\": [{}]",
            quoted(value)
        ),
    )
}

fn path_documents(value: &str) -> Vec<String> {
    vec![
        with_data_root(value),
        with_role_path(value),
        with_routing_destination(value),
        with_routing_folder(value),
        with_blacklist_folder(value),
    ]
}

fn with_store_id(kind: &str, id: &str) -> String {
    BASE_DOCUMENT.replace(
        "{\"kind\": \"steam\", \"id\": \"12345\"}",
        &format!("{{\"kind\": \"{kind}\", \"id\": {}}}", quoted(id)),
    )
}

#[test]
fn windows_executable_spellings_cannot_bypass_refusal() {
    for executable in [
        "cmd.exe ",
        "cmd.exe.",
        "cmd.exe::$DATA",
        r"C:\Windows\cmd.exe",
        "CMD.EXE",
        "MyGame",
        "bin/MyGame",
    ] {
        expect_error(
            &with_executable(executable),
            DefinitionError::EmbeddedCommand,
        );
    }
    for executable in [" ", "bin/", "."] {
        expect_error(&with_executable(executable), DefinitionError::InvalidPath);
    }
}

#[test]
fn native_executable_without_extension_is_accepted() {
    let document = BASE_DOCUMENT
        .replace("\"target\": \"windows\"", "\"target\": \"native\"")
        .replace("\"bin/MyGame.exe\"", &quoted("bin/mygame"));
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, document.as_bytes())
        .unwrap_or_else(|error| panic!("{error:?} refused a native executable"));
    assert!(registry.local("my_game").is_some());
}

#[test]
fn allowed_executable_spellings_still_load() {
    for executable in [
        "bin/MyGame.exe",
        "bin/MyGame.EXE",
        "bin/MyGame.exe.",
        "bin/MyGame.exe ",
    ] {
        let mut registry = DefinitionRegistry::new();
        registry
            .register(
                DefinitionSource::UserLocal,
                with_executable(executable).as_bytes(),
            )
            .unwrap_or_else(|error| panic!("{error:?} refused {executable}"));
        assert!(registry.local("my_game").is_some(), "{executable}");
    }
}

#[test]
fn malformed_path_components_are_refused() {
    for value in ["NUL", "Data ", "Data/COM1", "Data//x", "./Data"] {
        for document in path_documents(value) {
            expect_error(&document, DefinitionError::InvalidPath);
        }
    }
}

#[test]
fn absolute_paths_are_refused() {
    for value in [r"/abs/Data", r"C:\Games\Data", r"\\server\share", r"\Data"] {
        for document in path_documents(value) {
            expect_error(&document, DefinitionError::AbsolutePath);
        }
    }
}

#[test]
fn parent_traversal_paths_are_refused() {
    for value in ["..", "../Data", "Data/../x", r"Data\..\x"] {
        for document in path_documents(value) {
            expect_error(&document, DefinitionError::ParentTraversal);
        }
    }
}

#[test]
fn valid_relative_paths_are_accepted() {
    for value in ["Data", r"Data\Sub"] {
        for document in path_documents(value) {
            let mut registry = DefinitionRegistry::new();
            registry
                .register(DefinitionSource::UserLocal, document.as_bytes())
                .unwrap_or_else(|error| panic!("{error:?} refused a valid relative path"));
            assert!(registry.local("my_game").is_some());
        }
    }
}

#[test]
fn empty_routing_destination_is_the_role_root() {
    let mut registry = DefinitionRegistry::new();
    let loaded = registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("an empty routing destination is the role root");
    assert_eq!(loaded.document.routing.len(), 1);
    assert_eq!(loaded.document.routing[0].destination, "");
}

#[test]
fn remote_store_identities_are_refused() {
    let long = "x".repeat(65);
    for id in [
        "sftp://host/x",
        "gopher://x",
        "tcp://x",
        "..",
        ".",
        "a/b",
        r"C:\Games",
        "",
        long.as_str(),
    ] {
        expect_error(
            &with_store_id("manual", id),
            DefinitionError::RemoteTransport,
        );
    }
}

#[test]
fn local_store_identities_are_accepted() {
    let max = "a".repeat(64);
    for id in ["12345", "gog_12345", max.as_str()] {
        let mut registry = DefinitionRegistry::new();
        registry
            .register(
                DefinitionSource::UserLocal,
                with_store_id("manual", id).as_bytes(),
            )
            .unwrap_or_else(|error| panic!("{error:?} refused local store id {id}"));
        assert!(registry.local("my_game").is_some());
    }
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, TWO_STORE_DOCUMENT.as_bytes())
        .expect("two local store variants are one valid document");
}

#[test]
fn local_key_cannot_shadow_built_in() {
    let mut registry = DefinitionRegistry::new();
    let result = registry.register(
        DefinitionSource::UserLocal,
        with_key("skyrim_se").as_bytes(),
    );
    assert_eq!(result.err(), Some(DefinitionError::DuplicateKey));
    assert!(registry.local("skyrim_se").is_none());
    assert_eq!(
        definition("skyrim_se").map(|definition| definition.key),
        Some("skyrim_se")
    );
}

#[test]
fn duplicate_store_identities_are_refused() {
    let duplicate = TWO_STORE_DOCUMENT.replace(
        "{\"kind\": \"gog\", \"id\": \"gog_12345\"}",
        "{\"kind\": \"steam\", \"id\": \"12345\"}",
    );
    expect_error(&duplicate, DefinitionError::DuplicateStore);
}

#[test]
fn duplicate_role_bindings_are_refused() {
    let duplicate = BASE_DOCUMENT.replace(
        "{\"role\": \"data\", \"path\": \"Data\"}",
        "{\"role\": \"data\", \"path\": \"Data\"}, {\"role\": \"data\", \"path\": \"Data\"}",
    );
    expect_error(&duplicate, DefinitionError::DuplicateRole);
}

#[test]
fn invalid_documents_are_refused() {
    let duplicate_field = format!(
        "{},\n  \"key\": \"other_game\"\n}}",
        BASE_DOCUMENT.trim_end_matches('}')
    );
    for document in [
        "{".to_owned(),
        "[]".to_owned(),
        "null".to_owned(),
        duplicate_field,
        BASE_DOCUMENT.replace("\"schema\": 1", "\"schema\": \"1\""),
        BASE_DOCUMENT.replace("\"target\": \"windows\"", "\"target\": 7"),
    ] {
        expect_error(&document, DefinitionError::InvalidDocument);
    }
}

/// Serde's derived struct visitor also accepts a positional sequence, so a
/// fully populated JSON array can imitate every record shape. Each one is still
/// not a definition document and must be refused as `InvalidDocument`.
#[test]
fn positional_arrays_are_not_definition_records() {
    let root = r#"[
      1, "my_game", "My Game", "bin/MyGame.exe", "Data", "windows",
      [["steam", "12345"]],
      [["data", "Data"]],
      [["game_root", "", [".dll"], [], []]],
      [["data", [], ["thumbs.db"], []]
    ]"#;
    for document in [
        root.to_owned(),
        BASE_DOCUMENT.replace(
            "{\"kind\": \"steam\", \"id\": \"12345\"}",
            "[\"steam\", \"12345\"]",
        ),
        BASE_DOCUMENT.replace(
            "{\"role\": \"data\", \"path\": \"Data\"}",
            "[\"data\", \"Data\"]",
        ),
        BASE_DOCUMENT.replace(
            "{\"role\": \"game_root\", \"destination\": \"\", \"extensions\": [\".dll\"]}",
            "[\"game_root\", \"\", [\".dll\"], [], []]",
        ),
        BASE_DOCUMENT.replace(
            "{\"role\": \"data\", \"filenames\": [\"thumbs.db\"]}",
            "[\"data\", [], [\"thumbs.db\"], []]",
        ),
    ] {
        expect_error(&document, DefinitionError::InvalidDocument);
    }

    // Duplicate-field detection is part of the same strict reader and stays in
    // force for both the document and its nested records.
    let duplicate_field = format!(
        "{},\n  \"key\": \"other_game\"\n}}",
        BASE_DOCUMENT.trim_end_matches('}')
    );
    let duplicate_store = BASE_DOCUMENT.replace(
        "{\"kind\": \"steam\", \"id\": \"12345\"}",
        "{\"kind\": \"steam\", \"kind\": \"steam\", \"id\": \"12345\"}",
    );
    for document in [duplicate_field, duplicate_store] {
        expect_error(&document, DefinitionError::InvalidDocument);
    }
}

#[test]
fn refused_document_leaves_registry_unchanged() {
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("the first definition is admitted");

    let refused = with_key("other_game").replace("\"bin/MyGame.exe\"", "\"run.sh\"");
    let error = registry
        .register(DefinitionSource::UserLocal, refused.as_bytes())
        .expect_err("a document with an embedded command is refused");
    assert_eq!(error, DefinitionError::EmbeddedCommand);

    assert!(registry.local("my_game").is_some());
    assert!(registry.local("other_game").is_none());
}
