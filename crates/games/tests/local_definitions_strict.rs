use marduk_games::titles::title;
use marduk_games::{DefinitionError, DefinitionRegistry, DefinitionSource};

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

fn with_field(field: &str, value: &str) -> String {
    BASE_DOCUMENT.replace(
        match field {
            "id" => "\"id\": \"my_game\"",
            "folder" => "\"folder\": \"MyGame\"",
            "exe" => "\"exe\": \"bin/MyGame.exe\"",
            "data" => "\"data\": \"Data\"",
            _ => unreachable!(),
        },
        &format!("\"{field}\": {}", quoted(value)),
    )
}

#[test]
fn native_executable_without_extension_is_accepted() {
    let document = with_field("exe", "bin/mygame");
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, document.as_bytes())
        .unwrap_or_else(|error| panic!("{error:?} refused a native executable"));
    assert!(registry.local("my_game").is_some());
}

#[test]
fn malformed_path_components_are_refused() {
    for value in ["NUL", "Data ", "Data/COM1", "Data//x", "./Data"] {
        expect_error(&with_field("data", value), DefinitionError::InvalidPath);
        expect_error(&with_field("exe", value), DefinitionError::InvalidPath);
    }
    for value in ["My/Game", "NUL", "..", "."] {
        expect_error(&with_field("folder", value), DefinitionError::InvalidPath);
    }
}

#[test]
fn absolute_and_parent_paths_are_refused() {
    for value in [
        r"/abs/Data",
        r"C:\Games\Data",
        r"\\server\share",
        r"\Data",
        "..",
        "../Data",
        "Data/../x",
        r"Data\..\x",
    ] {
        expect_error(&with_field("data", value), DefinitionError::InvalidPath);
        expect_error(&with_field("exe", value), DefinitionError::InvalidPath);
    }
}

#[test]
fn valid_relative_paths_are_accepted() {
    for value in ["Data", "Data/Sub"] {
        let mut registry = DefinitionRegistry::new();
        registry
            .register(
                DefinitionSource::UserLocal,
                with_field("data", value).as_bytes(),
            )
            .unwrap_or_else(|error| panic!("{error:?} refused valid relative path {value}"));
        assert!(registry.local("my_game").is_some());
    }
}

#[test]
fn invalid_ids_and_built_in_shadowing_are_refused() {
    for id in ["", "AUX", "bad/id", "bad id", "..", "."] {
        expect_error(&with_field("id", id), DefinitionError::InvalidKey);
    }
    for builtin in ["skyrim_se", "SKYRIM_SE"] {
        expect_error(&with_field("id", builtin), DefinitionError::DuplicateKey);
    }
    assert_eq!(title("skyrim_se").map(|title| title.key()), Ok("skyrim_se"));
}

#[test]
fn invalid_documents_and_positional_arrays_are_refused() {
    let duplicate_field = format!(
        "{},\n  \"id\": \"other_game\"\n}}",
        BASE_DOCUMENT.trim_end_matches('}')
    );
    let null_optional = BASE_DOCUMENT.replace("\"exe\": \"bin/MyGame.exe\"", "\"exe\": null");
    let oversized = format!(
        "{{\n  \"id\": \"my_game\",\n  \"name\": \"{}\",\n  \"behaviour\": \"plain_files\",\n  \"folder\": \"MyGame\",\n  \"exe\": \"bin/MyGame.exe\"\n}}",
        "x".repeat(65 * 1024)
    );
    let positional = r#"["my_game","My Game","plain_files","MyGame","bin/MyGame.exe"]"#;
    for document in [
        "{".to_owned(),
        "[]".to_owned(),
        "null".to_owned(),
        positional.to_owned(),
        duplicate_field,
        null_optional,
        oversized,
    ] {
        expect_error(&document, DefinitionError::InvalidDocument);
    }
}

#[test]
fn refused_document_leaves_registry_unchanged() {
    let mut registry = DefinitionRegistry::new();
    registry
        .register(DefinitionSource::UserLocal, BASE_DOCUMENT.as_bytes())
        .expect("the first definition is admitted");

    let refused = with_field("id", "other_game").replace("\"bin/MyGame.exe\"", "\"../bad.exe\"");
    let error = registry
        .register(DefinitionSource::UserLocal, refused.as_bytes())
        .expect_err("a document with an invalid exe path is refused");
    assert_eq!(error, DefinitionError::InvalidPath);

    assert!(registry.local("my_game").is_some());
    assert!(registry.local("other_game").is_none());
}
