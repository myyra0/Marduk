//! Keeps the derived client schema and its checked-in fixture in lockstep.
//!
//! `app/src/transport/fixtures/wire.schema.json` is generated from the Rust
//! wire vocabulary: one `$defs` entry per DTO, sorted by type name.
//! `UPDATE_WIRE_SCHEMA=1` rewrites it; otherwise the test fails on any
//! difference. Rust has no reflection, so a new type must be added to the
//! list below in the same change that adds it to `wire.rs`.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use marduk_workspace as wire;
use marduk_workspace::Code;
use schemars::generate::SchemaSettings;
use schemars::{Schema, SchemaGenerator};
use serde_json::Value;

const META_SCHEMA: &str = "https://json-schema.org/draft/2020-12/schema";

macro_rules! wire_defs {
    ($generator:expr, $refs:expr, $($ty:ty),+ $(,)?) => {
        $(
            let _: Schema = $generator.subschema_for::<$ty>();
            $refs.push(stringify!($ty));
        )+
    };
}

fn root_schema() -> Value {
    let mut generator = SchemaSettings::draft2020_12().into_generator();
    let refs = schema_refs(&mut generator);
    assert_defs(&generator, &refs);
    let defs = generator.take_definitions(true);

    let mut root = serde_json::Map::new();
    root.insert("$schema".to_owned(), Value::String(META_SCHEMA.to_owned()));
    root.insert("$defs".to_owned(), Value::Object(defs));
    Value::Object(root)
}

/// Every public wire DTO except `Envelope` and `Request`, whose serialization is
/// hand-written and which no listed type embeds.
fn schema_refs(generator: &mut SchemaGenerator) -> Vec<&'static str> {
    let mut refs = Vec::new();
    wire_defs!(
        generator,
        refs,
        wire::Op,
        wire::Code,
        wire::Detail,
        wire::LimitKindDto,
        wire::ReasonDto,
        wire::WireError,
        wire::Member,
        wire::Snapshot,
        wire::Availability,
        wire::CatalogueIssue,
        wire::GameCapabilities,
        wire::GameDeployKind,
        wire::GameLaunchKind,
        wire::GamePluginKind,
        wire::GameSettingsKind,
        wire::GameSaveKind,
        wire::GameArchiveKind,
        wire::GameCatalogAvailability,
        wire::Installation,
        wire::InstallationCandidate,
        wire::ScanIssueKind,
        wire::InstallationIssue,
        wire::InstallationScan,
        wire::ListedInstallation,
        wire::ReconfigureKind,
        wire::ReconfigureManifest,
        wire::ReconfigurePreview,
        wire::ReconfigureResult,
        wire::Retained,
        wire::Direction,
        wire::Slot,
        wire::Kind,
        wire::Operation,
        wire::AvailabilitySet,
        wire::Reconciliation,
        wire::QuarantinedLeftover,
        wire::DeploymentInfo,
        wire::WorkspaceStatus,
        wire::ModeMatrix,
        wire::UnresolvedLaunch,
        wire::Target,
        wire::Role,
        wire::FileIndexRequest,
        wire::FileIndexScope,
        wire::ModFile,
        wire::FileOriginDto,
        wire::FileIndexRow,
        wire::FileRequirement,
        wire::InvalidFileRule,
        wire::FileIndexView,
        wire::FileMapExportRequest,
        wire::FileMapExport,
        wire::FileMapRow,
        wire::FileMap,
        wire::FileBlacklistKind,
        wire::FileBlacklistMatch,
        wire::FileMutation,
        wire::FileMutationPreviewRequest,
        wire::FileMutationPreview,
        wire::FileMutationApplyRequest,
        wire::FileMutationApplied,
        wire::FilePreviewRequest,
        wire::FilePreview,
        wire::PreviewContent,
        wire::PreviewUnavailable,
        wire::ArchivePreview,
        wire::ArchivePreviewEntry,
        wire::ArchivePreviewFormat,
        wire::ProfileKind,
        wire::ProfileHeader,
        wire::ProfileRowKind,
        wire::ProfileRow,
        wire::ProfileView,
        wire::GroupRowOwner,
        wire::GroupSpecView,
        wire::GroupChange,
        wire::GroupPreviewRequest,
        wire::GroupApplyRequest,
        wire::GroupRowStatus,
        wire::GroupEffectiveRow,
        wire::GroupCounts,
        wire::GroupFileWinner,
        wire::GroupPreview,
        wire::GroupPublished,
        wire::ProfileMoveMethod,
        wire::ProfileTransferKind,
        wire::ProfileTransferScope,
        wire::ProfileTransferPreviewRequest,
        wire::ProfileTransferPreview,
        wire::PendingProfileTransfer,
        wire::ProfileTransferApplyAction,
        wire::ProfileTransferApplyRequest,
        wire::ProfileTransferOutcome,
        wire::RemovedProfile,
        wire::Discarded,
        wire::Opened,
        wire::Prepared,
        wire::InstallerOptionId,
        wire::InstallerFormatDto,
        wire::InstallerCardinalityDto,
        wire::InstallerOptionStateDto,
        wire::InstallerPreviewUnavailable,
        wire::InstallerPreviewImage,
        wire::InstallerOptionView,
        wire::InstallerGroupView,
        wire::InstallerStepView,
        wire::InstallerChildView,
        wire::InstallerViolationView,
        wire::InstallerSession,
        wire::InstallerTarget,
        wire::InstallerPreviewFile,
        wire::InstallerPreviewChild,
        wire::InstallerPreview,
        wire::InstallerChildOutcomeView,
        wire::InstallerChildResult,
        wire::InstallerApply,
        wire::InstallerClosed,
        wire::PreviewFile,
        wire::Preview,
        wire::PreviewSetting,
        wire::PluginEntry,
        wire::PluginLive,
        wire::PluginView,
        wire::RetainedFile,
        wire::CaptureView,
        wire::RestoreResult,
        wire::Progress,
        wire::SaveStore,
        wire::SaveLocationKindDto,
        wire::SaveAvailabilityDto,
        wire::SaveScope,
        wire::SaveLocationDto,
        wire::SaveLocationsView,
        wire::SaveEntriesRequest,
        wire::SaveEntryDto,
        wire::SaveEntriesView,
        wire::SaveEntryRef,
        wire::SaveChangeKind,
        wire::SaveChange,
        wire::SaveChangePreviewRequest,
        wire::SaveChangePreview,
        wire::SaveChangeApplyRequest,
        wire::SaveCleanupStatus,
        wire::SaveCleanupReason,
        wire::SaveChangeOutcome,
        wire::SaveChangeApplied,
        wire::SupportFacts,
        wire::SupportLogTail,
        wire::SupportSnapshot,
        wire::SupportExportPreviewRequest,
        wire::SupportExportPreview,
        wire::SupportExportApplyRequest,
        wire::SupportExported,
        wire::SupportExportState,
        wire::SupportExportHistoryEntry,
        wire::SupportExportHistory,
        wire::SupportClearResult,
    );
    refs
}

/// Each listed type contributes exactly one `$defs` entry, and no two types
/// share a name (schemars would otherwise suffix the second with a number).
fn assert_defs(generator: &SchemaGenerator, refs: &[&'static str]) {
    let defs = generator.definitions();
    assert_eq!(
        defs.len(),
        refs.len(),
        "$defs entries must match the listed wire types"
    );

    let mut names = BTreeSet::new();
    for name in refs {
        let base = name
            .rsplit("::")
            .next()
            .expect("type path has a last segment");
        assert!(
            names.insert(base),
            "{base} appears twice in the wire schema list"
        );
    }
    let listed: Vec<&str> = names.into_iter().collect();
    let defined: Vec<&str> = defs.keys().map(String::as_str).collect();
    assert_eq!(defined, listed, "$defs names must be the listed types");
}

#[test]
fn wire_schema_matches_fixture() {
    let schema = root_schema();
    assert_invariants(&schema);

    let mut text = serde_json::to_string_pretty(&schema).expect("serialize schema");
    text.push('\n');

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/transport/fixtures/wire.schema.json");

    if std::env::var("UPDATE_WIRE_SCHEMA").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture directory");
        }
        fs::write(&path, text).expect("write schema fixture");
        return;
    }

    let checked_in = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert_eq!(
        checked_in, text,
        "wire schema drifted; rerun with UPDATE_WIRE_SCHEMA=1"
    );
}

/// The checks the generated schema itself must satisfy for clients to trust it.
fn assert_invariants(schema: &Value) {
    assert_eq!(schema["$schema"], Value::String(META_SCHEMA.to_owned()));
    let defs = schema["$defs"].as_object().expect("$defs object");

    // `Detail` serializes untagged, so it must be an `anyOf` over its shapes.
    let detail = defs["Detail"].as_object().expect("Detail schema");
    assert_eq!(
        detail["anyOf"].as_array().map(Vec::len),
        Some(4),
        "Detail must be an anyOf over its four shapes"
    );

    // Optional fields that are skipped when absent must never be required.
    for (schema_name, field) in [
        ("WireError", "detail"),
        ("WireError", "message"),
        ("Availability", "blocker"),
        ("ReconfigurePreview", "manifest"),
        ("ReconfigureResult", "manifest"),
        ("ArchivePreview", "version"),
        ("Operation", "retainedFiles"),
        ("Operation", "captures"),
        ("WorkspaceStatus", "profileError"),
        ("ProfileHeader", "kind"),
        ("ProfileRow", "modId"),
        ("ProfileRow", "enabled"),
        ("ProfileRow", "notes"),
        ("ProfileRow", "url"),
        ("ProfileRow", "properties"),
        ("ProfileRow", "locked"),
        ("ProfileTransferScope", "beforeMemberId"),
        ("ProfileTransferPreview", "beforeMemberName"),
        ("InstallerOptionView", "preview"),
        ("Preview", "plugins"),
        ("Preview", "ini"),
        ("Preview", "ignoredLiveEntries"),
        ("CaptureView", "retained"),
        ("Progress", "completed"),
        ("Progress", "total"),
        ("SaveScope", "nativeDocuments"),
        ("SaveScope", "prefixDocuments"),
        ("SaveScope", "manual"),
        ("SaveChange", "destination"),
        ("SaveChangeOutcome", "destination"),
        ("SaveChangeOutcome", "reason"),
        ("SupportFacts", "appVersion"),
        ("SupportFacts", "os"),
        ("SupportFacts", "arch"),
    ] {
        assert_optional(defs, schema_name, field);
    }
    assert_optional_in_variant(defs, "GroupChange", "kind", "edit", "spec");
    assert_optional_in_variant(
        defs,
        "InstallerChildOutcomeView",
        "status",
        "failed",
        "importId",
    );

    // The code schema must spell every variant exactly as `Code::as_str` does.
    let code = defs["Code"].as_object().expect("Code schema");
    let tokens: Vec<&str> = code["enum"]
        .as_array()
        .expect("Code is a string enum")
        .iter()
        .map(|token| token.as_str().expect("code token is a string"))
        .collect();
    let expected: Vec<&str> = CODES.iter().map(|code| code.as_str()).collect();
    assert_eq!(tokens, expected, "Code schema enum must match Code::as_str");
}

fn assert_optional(defs: &serde_json::Map<String, Value>, schema_name: &str, field: &str) {
    let def = defs[schema_name]
        .as_object()
        .unwrap_or_else(|| panic!("{schema_name} schema"));
    assert_optional_in(def, schema_name, field);
}

/// The same check for a field inside one tagged-enum variant, selected by the
/// value of the variant's tag field.
fn assert_optional_in_variant(
    defs: &serde_json::Map<String, Value>,
    schema_name: &str,
    tag: &str,
    tag_value: &str,
    field: &str,
) {
    let branches = defs[schema_name]["oneOf"]
        .as_array()
        .unwrap_or_else(|| panic!("{schema_name} oneOf"));
    let branch = branches
        .iter()
        .find(|branch| {
            branch
                .get("properties")
                .and_then(|properties| properties.get(tag))
                .and_then(|value| value.get("const"))
                .and_then(Value::as_str)
                == Some(tag_value)
        })
        .unwrap_or_else(|| panic!("{schema_name} has no {tag}={tag_value} variant"))
        .as_object()
        .expect("variant schema");
    assert_optional_in(branch, schema_name, field);
}

fn assert_optional_in(def: &serde_json::Map<String, Value>, schema_name: &str, field: &str) {
    let properties = def["properties"]
        .as_object()
        .unwrap_or_else(|| panic!("{schema_name} properties"));
    assert!(
        properties.contains_key(field),
        "{schema_name}.{field} must be a property"
    );
    let required = def
        .get("required")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert!(
        !required.iter().any(|name| name == field),
        "{schema_name}.{field} is optional and must not be required"
    );
}

/// The full variant list, walked exhaustively so a new code cannot be forgotten.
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
