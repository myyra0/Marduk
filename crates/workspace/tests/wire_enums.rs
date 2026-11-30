//! Keeps the Rust wire enums and the checked-in JSON fixture in lockstep.
//!
//! Rust has no reflection, so a new variant must be added to the arrays below
//! in the same change that adds it to the enum. The fixture is the second
//! source: `UPDATE_WIRE_ENUMS=1` rewrites it and the TypeScript test compares
//! the client mirrors against it.

use std::fs;
use std::path::PathBuf;

use marduk_storage::library::QuarantineReason;
use marduk_workspace::{
    Code, GameArchiveKind, GameCatalogAvailability, GameDeployKind, GameLaunchKind, GamePluginKind,
    GameSaveKind, GameSettingsKind, LimitKindDto, ReasonDto,
};
use serde_json::{Value, json};

const CODES: [Code; 40] = [
    Code::InvalidRequest,
    Code::InvalidName,
    Code::InvalidOrder,
    Code::MissingPrerequisite,
    Code::StalePlan,
    Code::MemberNotFound,
    Code::Busy,
    Code::UnknownImport,
    Code::ImportNotPrepared,
    Code::StageChanged,
    Code::StageUnavailable,
    Code::Storage,
    Code::UnsupportedCatalog,
    Code::InvalidContainer,
    Code::UnsupportedContainer,
    Code::DuplicateRawName,
    Code::UnsupportedEntry,
    Code::UnsafeName,
    Code::ConflictingNames,
    Code::LimitExceeded,
    Code::CorruptEntry,
    Code::MissingEntry,
    Code::InvalidPath,
    Code::UnsupportedInstaller,
    Code::MissingInput,
    Code::StaleDraft,
    Code::OptionUnavailable,
    Code::TargetCollision,
    Code::TargetUnavailable,
    Code::UnsupportedTarget,
    Code::ActiveDeployment,
    Code::RecoveryConflict,
    Code::UnknownOperation,
    Code::NoActiveDeployment,
    Code::LaunchFailed,
    Code::ToolFailed,
    Code::Io,
    Code::InvalidProfileFile,
    Code::ProfileLocked,
    Code::ProfileInUse,
];

const REASONS: [ReasonDto; 7] = [
    ReasonDto::MissingParent,
    ReasonDto::AmbiguousName,
    ReasonDto::OutsideBoundary,
    ReasonDto::ObjectKind,
    ReasonDto::Metadata,
    ReasonDto::Sharing,
    ReasonDto::Configuration,
];

const LIMIT_KINDS: [LimitKindDto; 8] = [
    LimitKindDto::ArchiveBytes,
    LimitKindDto::DirectoryBytes,
    LimitKindDto::Entries,
    LimitKindDto::FileBytes,
    LimitKindDto::TotalBytes,
    LimitKindDto::DecoderMemory,
    LimitKindDto::ImageBytes,
    LimitKindDto::PreviewBytes,
];

const QUARANTINE_REASONS: [QuarantineReason; 4] = [
    QuarantineReason::OwnershipMissing,
    QuarantineReason::StageChanged,
    QuarantineReason::StageUnavailable,
    QuarantineReason::Published,
];

const GAME_DEPLOY_KINDS: [GameDeployKind; 3] = [
    GameDeployKind::Files,
    GameDeployKind::Config,
    GameDeployKind::None,
];

const GAME_LAUNCH_KINDS: [GameLaunchKind; 3] = [
    GameLaunchKind::InRoot,
    GameLaunchKind::ExternalProgram,
    GameLaunchKind::None,
];

const GAME_PLUGIN_KINDS: [GamePluginKind; 3] = [
    GamePluginKind::PluginsTxt,
    GamePluginKind::ContentList,
    GamePluginKind::None,
];

const GAME_SETTINGS_KINDS: [GameSettingsKind; 3] = [
    GameSettingsKind::Ini,
    GameSettingsKind::ConfigFile,
    GameSettingsKind::None,
];

const GAME_SAVE_KINDS: [GameSaveKind; 3] = [
    GameSaveKind::Documents,
    GameSaveKind::GameRelative,
    GameSaveKind::None,
];

const GAME_ARCHIVE_KINDS: [GameArchiveKind; 4] = [
    GameArchiveKind::Bsa,
    GameArchiveKind::BsaBa2,
    GameArchiveKind::Ba2,
    GameArchiveKind::None,
];

const GAME_CATALOG_AVAILABILITIES: [GameCatalogAvailability; 1] =
    [GameCatalogAvailability::NotEvaluated];

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/transport/fixtures/wire-enums.json")
}

fn serde_token(value: impl serde::Serialize) -> Value {
    let serialized = serde_json::to_value(value).expect("enum serializes");
    serialized
        .as_str()
        .map(|token| Value::String(token.to_owned()))
        .expect("enum serializes to a string")
}

fn expected() -> Value {
    json!({
        "codes": CODES.iter().map(|code| code.as_str()).collect::<Vec<_>>(),
        "reasons": REASONS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "limitKinds": LIMIT_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "quarantineReasons": QUARANTINE_REASONS
            .into_iter()
            .map(|reason| reason.as_str())
            .collect::<Vec<_>>(),
        "gameDeployKinds": GAME_DEPLOY_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "gameLaunchKinds": GAME_LAUNCH_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "gamePluginKinds": GAME_PLUGIN_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "gameSettingsKinds": GAME_SETTINGS_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "gameSaveKinds": GAME_SAVE_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "gameArchiveKinds": GAME_ARCHIVE_KINDS.into_iter().map(serde_token).collect::<Vec<_>>(),
        "gameCatalogAvailabilities": GAME_CATALOG_AVAILABILITIES
            .into_iter()
            .map(serde_token)
            .collect::<Vec<_>>(),
    })
}

#[test]
fn wire_enums_match_fixture() {
    let path = fixture_path();
    let expected = expected();

    if std::env::var("UPDATE_WIRE_ENUMS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture directory");
        }
        let mut text = serde_json::to_string_pretty(&expected).expect("serialize fixture");
        text.push('\n');
        fs::write(&path, text).expect("write fixture");
        return;
    }

    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let actual: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    assert_eq!(
        actual, expected,
        "wire enum fixture drifted; rerun with UPDATE_WIRE_ENUMS=1"
    );
}
