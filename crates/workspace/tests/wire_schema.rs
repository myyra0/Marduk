//! Keeps the derived client schema and its checked-in fixture in lockstep.
//!
//! `app/src/transport/fixtures/wire.schema.json` is generated from the Rust
//! wire vocabulary: one `$defs` entry per DTO, sorted by type name.
//! `UPDATE_WIRE_SCHEMA=1` rewrites it; otherwise the test fails on any
//! difference. Rust has no reflection, so a new type must be added to the
//! list below in the same change that adds it to the Rust wire vocabulary
//! (`wire.rs`, `launch.rs`, …).

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use marduk_workspace as wire;
use marduk_workspace::{Code, Kind, Operation, WireError};
use schemars::generate::SchemaSettings;
use schemars::{Schema, SchemaGenerator};
use serde_json::Value;

macro_rules! wire_defs {
    ($generator:expr, $refs:expr, $($ty:ty),+ $(,)?) => {
        $(
            let _: Schema = $generator.subschema_for::<$ty>();
            $refs.push(stringify!($ty));
        )+
    };
}

fn draft_settings() -> SchemaSettings {
    SchemaSettings::draft2020_12()
}

fn draft_meta_schema() -> String {
    draft_settings()
        .meta_schema
        .expect("the draft setting names its meta-schema")
        .into_owned()
}

fn root_schema() -> Value {
    let mut generator = draft_settings().into_generator();
    let refs = schema_refs(&mut generator);
    assert_defs(&generator, &refs);
    let defs = generator.take_definitions(true);

    let mut root = serde_json::Map::new();
    root.insert("$schema".to_owned(), Value::String(draft_meta_schema()));
    root.insert("$defs".to_owned(), Value::Object(defs));
    Value::Object(root)
}

/// The wire DTOs the client parses, except:
///
/// - `Envelope` and `Request`, whose serialization is hand-written and which no
///   listed type embeds;
/// - the output types in `outputs.rs`: `OutputEntry`, `OutputView`,
///   `OutputPromoteTarget`, `OutputConflictChoice`, `OutputPromotionFile`,
///   `OutputPromotionPreview`, `OutputPromoted` (7);
/// - the digest-bound `ContentEditTarget`, `ContentEdit` and
///   `ContentEditPreviewRequest`, which are internal to workspace callers.
///
/// `tools.rs` (4 DTOs) and `wizards.rs` (5 DTOs) cross `dispatch` but are not
/// client-parsed yet and have no `JsonSchema` derive.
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
        wire::LaunchExecutable,
        wire::LaunchSetting,
        wire::LaunchIntent,
        wire::LaunchProcess,
        wire::LaunchCleanup,
        wire::LaunchRecord,
        wire::LaunchDiscard,
        wire::OverwriteListRequest,
        wire::OverwriteView,
        wire::OverwritePreviewRequest,
        wire::OverwritePreview,
        wire::OverwriteApplyRequest,
        wire::OverwriteApplied,
        wire::OverwriteAction,
        wire::OverwriteEntryOutcome,
        wire::OutputEntry,
        wire::OutputPromoteTarget,
        wire::LaunchTool,
        wire::AddLaunchTool,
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
        marduk_workspace::LightFlagReviewRequest,
        marduk_workspace::ContentEditSkip,
        marduk_workspace::ContentEditDisposition,
        marduk_workspace::ContentEditItem,
        marduk_workspace::ContentEditPreview,
        marduk_workspace::ContentEditApplied,
        marduk_workspace::GroundcoverView,
        marduk_workspace::GroundcoverEditRequest,
        marduk_workspace::GroundcoverPanel,
        wire::ArchiveView,
        wire::GameArchiveRow,
        wire::GameArchiveState,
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
        wire::SelectionDto,
        wire::ReconfigureDestinationDto,
        wire::GameConfigStatusDto,
        wire::ConfigBindReviewDto,
        wire::ConfigProjectCountsDto,
        wire::ConfigProjectReviewDto,
        wire::ExternalLaunchReviewDto,
        wire::GameStartedDto,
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
    let defs = schema["$defs"].as_object().expect("$defs object");

    // `Detail` serializes untagged, so it must be an `anyOf` over its shapes.
    let detail = defs["Detail"].as_object().expect("Detail schema");
    assert_eq!(
        detail["anyOf"].as_array().map(Vec::len),
        Some(4),
        "Detail must be an anyOf over its four shapes"
    );

    // Fields that clients may omit must not be listed as required. This checks
    // the schema's optionality only; the serialization test below spot-checks
    // that one Option and one Vec skip attribute are live, not all 36.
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
        ("Preview", "userData"),
        ("LaunchExecutable", "arguments"),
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

    // Each token must deserialize into `Code` and print itself back unchanged;
    // that walks the enum through serde without a second hand-written list.
    let code = defs["Code"].as_object().expect("Code schema");
    assert_eq!(code["type"], Value::String("string".to_owned()));
    for token in code["enum"].as_array().expect("Code is a string enum") {
        let token = token.as_str().expect("code token is a string");
        let parsed: Code = serde_json::from_value(Value::String(token.to_owned()))
            .unwrap_or_else(|error| panic!("{token} does not deserialize into Code: {error}"));
        assert_eq!(
            parsed.as_str(),
            token,
            "the schema token {token} must equal Code::as_str"
        );
    }
}

/// The serde skip attributes must really omit the field, not only leave it out
/// of `required`: one `Option` and one `Vec` witness with empty values.
#[test]
fn skipped_optional_fields_are_omitted_on_the_wire() {
    let error = WireError {
        code: Code::Busy,
        detail: None,
        message: None,
    };
    let error = serde_json::to_value(error).expect("WireError serializes");
    assert!(
        error.get("detail").is_none(),
        "WireError.detail must be omitted when None"
    );
    assert!(
        error.get("message").is_none(),
        "WireError.message must be omitted when None"
    );

    let operation = Operation {
        id: "op".to_owned(),
        kind: Kind::Deploy,
        phase: "idle".to_owned(),
        generation_id: None,
        blocker: None,
        retained: Vec::new(),
        retained_files: Vec::new(),
        captures: Vec::new(),
    };
    let operation = serde_json::to_value(operation).expect("Operation serializes");
    assert!(
        operation.get("retainedFiles").is_none(),
        "Operation.retainedFiles must be omitted when empty"
    );
    assert!(
        operation.get("captures").is_none(),
        "Operation.captures must be omitted when empty"
    );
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
