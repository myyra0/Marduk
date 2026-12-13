// Generated from fixtures/wire.schema.json; do not edit by hand.
// Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.

import type {
  AddLaunchTool,
  ArchivePreview,
  ArchivePreviewEntry,
  ArchivePreviewFormat,
  ArchiveView,
  AvailabilitySet,
  CaptureView,
  CatalogueIssue,
  Code,
  ConfigBindReview,
  ConfigProjectCounts,
  ConfigProjectReview,
  ContentEditApplied,
  ContentEditDisposition,
  ContentEditItem,
  ContentEditPreview,
  ContentEditSkip,
  DeploymentInfo,
  Direction,
  Discarded,
  ExternalLaunchReview,
  FileBlacklistKind,
  FileBlacklistMatch,
  FileIndexRequest,
  FileIndexRow,
  FileIndexScope,
  FileIndexView,
  FileMap,
  FileMapExport,
  FileMapExportRequest,
  FileMapRow,
  FileMutation,
  FileMutationApplied,
  FileMutationApplyRequest,
  FileMutationPreview,
  FileMutationPreviewRequest,
  FileOrigin,
  FilePreview,
  FilePreviewContent,
  FilePreviewReason,
  FilePreviewRequest,
  FileRequirement,
  FileTargetRole,
  GameArchiveKind,
  GameArchiveRow,
  GameArchiveState,
  GameCapabilities,
  GameCatalogAvailability,
  GameConfigStatus,
  GameDeployKind,
  GameLaunchKind,
  GamePluginKind,
  GameSaveKind,
  GameSettingsKind,
  GameStarted,
  GroundcoverEditRequest,
  GroundcoverPanel,
  GroundcoverView,
  GroupApplyRequest,
  GroupChange,
  GroupCounts,
  GroupEffectiveRow,
  GroupFileWinner,
  GroupPreview,
  GroupPreviewRequest,
  GroupPublished,
  GroupRowOwner,
  GroupRowStatus,
  GroupSpecView,
  ImportTarget,
  Installation,
  InstallationCandidate,
  InstallationIssue,
  InstallationScan,
  InstallerApply,
  InstallerCardinality,
  InstallerChildOutcome,
  InstallerChildResult,
  InstallerChildView,
  InstallerClosed,
  InstallerFormat,
  InstallerGroup,
  InstallerOption,
  InstallerOptionId,
  InstallerOptionState,
  InstallerPreview,
  InstallerPreviewChild,
  InstallerPreviewFile,
  InstallerPreviewImage,
  InstallerPreviewReason,
  InstallerSession,
  InstallerStep,
  InstallerViolation,
  InvalidFileRule,
  Kind,
  LaunchCleanup,
  LaunchDiscard,
  LaunchExecutable,
  LaunchIntent,
  LaunchProcess,
  LaunchRecord,
  LaunchSetting,
  LaunchTool,
  LightFlagReviewRequest,
  LimitKind,
  ListedInstallation,
  Member,
  ModFile,
  ModeMatrix,
  Op,
  Opened,
  Operation,
  OutputEntry,
  OutputPromoteTarget,
  OverwriteAction,
  OverwriteApplied,
  OverwriteApplyRequest,
  OverwriteEntryOutcome,
  OverwriteListRequest,
  OverwritePreview,
  OverwritePreviewRequest,
  OverwriteView,
  PendingProfileTransfer,
  PluginEntry,
  PluginLive,
  PluginView,
  Prepared,
  Preview,
  PreviewFile,
  PreviewSetting,
  ProfileHeader,
  ProfileKind,
  ProfileMoveMethod,
  ProfileRow,
  ProfileRowKind,
  ProfileTransferApplyAction,
  ProfileTransferApplyRequest,
  ProfileTransferKind,
  ProfileTransferOutcome,
  ProfileTransferPreview,
  ProfileTransferPreviewRequest,
  ProfileTransferScope,
  ProfileView,
  Progress,
  QuarantinedLeftover,
  Reason,
  ReconfigureDestination,
  ReconfigureKind,
  ReconfigureManifest,
  ReconfigurePreview,
  ReconfigureResult,
  RemovedProfile,
  RestoreResult,
  Retained,
  RetainedFile,
  SaveAvailability,
  SaveChange,
  SaveChangeApplied,
  SaveChangeApplyRequest,
  SaveChangeKind,
  SaveChangeOutcome,
  SaveChangePreview,
  SaveChangePreviewRequest,
  SaveCleanupReason,
  SaveCleanupStatus,
  SaveEntriesRequest,
  SaveEntriesView,
  SaveEntry,
  SaveEntryRef,
  SaveLocation,
  SaveLocationKind,
  SaveLocationsView,
  SaveScope,
  SaveStore,
  ScanIssueKind,
  Slot,
  Snapshot,
  SupportClearResult,
  SupportExportApplyRequest,
  SupportExportHistory,
  SupportExportHistoryEntry,
  SupportExportPreview,
  SupportExportPreviewRequest,
  SupportExportState,
  SupportExported,
  SupportFacts,
  SupportLogTail,
  SupportSnapshot,
  Target,
  UnresolvedLaunch,
  WorkspaceStatus,
} from './wire.types';
import {
  CLEANUP_STATES,
  DEPLOY_SETTINGS,
  LAUNCH_STATES,
  MANAGED_MODES,
  NATIVE_ENCODINGS,
  NO_ACTIVE_DEPLOYMENT_CODES,
  PHASES,
  PHYSICAL_MODES,
  PREPARED_MAPPINGS,
  PREVIEW_ROLES,
  QUARANTINE_REASONS,
  SUPPORT_LOG_SOURCES,
  WireFormatError,
  bool,
  integer,
  list,
  oneOf,
  parseAvailability,
  parseDecimal,
  parseId,
  parsePreviewFileTarget,
  parseProfileError,
  parseProperties,
  parseReconciliation,
  parseRevision,
  parseSha256,
  parseTrue,
  parseWireError,
  record,
  text,
} from './wire.special';
import {
  ARCHIVE_PREVIEW_FORMATS,
  CODES,
  DIRECTIONS,
  FILE_BLACKLIST_KINDS,
  FILE_BLACKLIST_MATCHES,
  FILE_TARGET_ROLES,
  GAME_ARCHIVE_KINDS,
  GAME_CATALOG_AVAILABILITIES,
  GAME_DEPLOY_KINDS,
  GAME_LAUNCH_KINDS,
  GAME_PLUGIN_KINDS,
  GAME_SAVE_KINDS,
  GAME_SETTINGS_KINDS,
  GROUP_ROW_STATUSES,
  INSTALLER_CARDINALITIES,
  INSTALLER_FORMATS,
  INSTALLER_OPTION_STATES,
  INSTALLER_PREVIEW_REASONS,
  LIMIT_KINDS,
  OPERATION_KINDS,
  PROFILE_KINDS,
  PROFILE_MOVE_METHODS,
  PROFILE_ROW_KINDS,
  REASONS,
  RECONFIGURE_KINDS,
  RETAINED_SLOTS,
  SAVE_AVAILABILITIES,
  SAVE_CHANGE_KINDS,
  SAVE_CLEANUP_REASONS,
  SAVE_CLEANUP_STATUSES,
  SAVE_LOCATION_KINDS,
  SAVE_STORES,
  SCAN_ISSUE_KINDS,
  SUPPORT_EXPORT_STATES,
} from './wire.enums';

export function parseAddLaunchTool(value: unknown, field = 'addLaunchTool'): AddLaunchTool {
  const object = record(value, field);
  return {
    executable: text(object.executable, `${field}.executable`),
    installationId: text(object.installationId, `${field}.installationId`),
    name: text(object.name, `${field}.name`),
  };
}

export function parseArchivePreview(value: unknown, field = 'archivePreview'): ArchivePreview {
  const object = record(value, field);
  return {
    archive: parseTarget(object.archive, `${field}.archive`),
    entries: list(object.entries, `${field}.entries`).map((entry, index) => parseArchivePreviewEntry(entry, `${field}.entries[${index}]`)),
    format: parseArchivePreviewFormat(object.format, `${field}.format`),
    selected: parseArchivePreviewEntry(object.selected, `${field}.selected`),
    totalBytes: integer(object.totalBytes, `${field}.totalBytes`),
    ...(object.version === undefined ? {} : { version: integer(object.version, `${field}.version`, 4294967295) }),
  };
}

export function parseArchivePreviewEntry(value: unknown, field = 'archivePreviewEntry'): ArchivePreviewEntry {
  const object = record(value, field);
  return {
    entry: text(object.entry, `${field}.entry`),
    len: integer(object.len, `${field}.len`),
  };
}

export function parseArchivePreviewFormat(value: unknown, field = 'archivePreviewFormat'): ArchivePreviewFormat {
  return oneOf(value, ARCHIVE_PREVIEW_FORMATS, field);
}

export function parseArchiveView(value: unknown, field = 'archiveView'): ArchiveView {
  const object = record(value, field);
  return {
    installationId: parseId(object.installationId, `${field}.installationId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
    rows: list(object.rows, `${field}.rows`).map((entry, index) => parseGameArchiveRow(entry, `${field}.rows[${index}]`)),
  };
}

export function parseAvailabilitySet(value: unknown, field = 'availabilitySet'): AvailabilitySet {
  const object = record(value, field);
  return {
    deploy: parseAvailability(object.deploy, `${field}.deploy`),
    import: parseAvailability(object.import, `${field}.import`),
    restore: parseAvailability(object.restore, `${field}.restore`),
    target: parseAvailability(object.target, `${field}.target`),
  };
}

export function parseCaptureView(value: unknown, field = 'captureView'): CaptureView {
  const object = record(value, field);
  return {
    path: text(object.path, `${field}.path`),
    phase: text(object.phase, `${field}.phase`),
    ...(object.retained == null ? {} : { retained: text(object.retained, `${field}.retained`) }),
    role: parseFileTargetRole(object.role, `${field}.role`),
  };
}

export function parseCatalogueIssue(value: unknown, field = 'catalogueIssue'): CatalogueIssue {
  const object = record(value, field);
  return {
    file: text(object.file, `${field}.file`),
    reason: text(object.reason, `${field}.reason`),
  };
}

export function parseCode(value: unknown, field = 'code'): Code {
  return oneOf(value, CODES, field);
}

export function parseConfigBindReview(value: unknown, field = 'configBindReview'): ConfigBindReview {
  const object = record(value, field);
  return {
    bytes: integer(object.bytes, `${field}.bytes`),
    label: text(object.label, `${field}.label`),
    planId: parseId(object.planId, `${field}.planId`),
  };
}

export function parseConfigProjectCounts(value: unknown, field = 'configProjectCounts'): ConfigProjectCounts {
  const object = record(value, field);
  return {
    content: integer(object.content, `${field}.content`),
    data: integer(object.data, `${field}.data`),
    fallbackArchives: integer(object.fallbackArchives, `${field}.fallbackArchives`),
    groundcover: integer(object.groundcover, `${field}.groundcover`),
  };
}

export function parseConfigProjectReview(value: unknown, field = 'configProjectReview'): ConfigProjectReview {
  const object = record(value, field);
  return {
    counts: parseConfigProjectCounts(object.counts, `${field}.counts`),
    planId: parseId(object.planId, `${field}.planId`),
  };
}

export function parseContentEditApplied(value: unknown, field = 'contentEditApplied'): ContentEditApplied {
  const object = record(value, field);
  return {
    items: list(object.items, `${field}.items`).map((entry, index) => parseContentEditItem(entry, `${field}.items[${index}]`)),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseContentEditDisposition(value: unknown, field = 'contentEditDisposition'): ContentEditDisposition {
  const object = record(value, field);
  switch (object.kind) {
    case "would_edit":
      return {
        kind: "would_edit",
      };
    case "skipped":
      return {
        kind: "skipped",
        reason: parseContentEditSkip(object.reason, `${field}.reason`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseContentEditItem(value: unknown, field = 'contentEditItem'): ContentEditItem {
  const object = record(value, field);
  return {
    disposition: parseContentEditDisposition(object.disposition, `${field}.disposition`),
    plugin: text(object.plugin, `${field}.plugin`),
  };
}

export function parseContentEditPreview(value: unknown, field = 'contentEditPreview'): ContentEditPreview {
  const object = record(value, field);
  return {
    items: list(object.items, `${field}.items`).map((entry, index) => parseContentEditItem(entry, `${field}.items[${index}]`)),
    planId: parseId(object.planId, `${field}.planId`),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseContentEditSkip(value: unknown, field = 'contentEditSkip'): ContentEditSkip {
  return oneOf(value, ["unsupported_flag", "content_owner", "not_plugin", "already_light", "already_regular", "unreadable_header", "eligibility_unavailable", "shared"] as const, field);
}

export function parseDeploymentInfo(value: unknown, field = 'deploymentInfo'): DeploymentInfo {
  const object = record(value, field);
  return {
    owner: text(object.owner, `${field}.owner`),
  };
}

export function parseDirection(value: unknown, field = 'direction'): Direction {
  return oneOf(value, DIRECTIONS, field);
}

export function parseDiscarded(value: unknown, field = 'discarded'): Discarded {
  const object = record(value, field);
  return {
    discarded: parseTrue(object.discarded, `${field}.discarded`),
  };
}

export function parseExternalLaunchReview(value: unknown, field = 'externalLaunchReview'): ExternalLaunchReview {
  const object = record(value, field);
  return {
    argv: list(object.argv, `${field}.argv`).map((entry, index) => text(entry, `${field}.argv[${index}]`)),
    cwd: text(object.cwd, `${field}.cwd`),
    encoding: oneOf(object.encoding, NATIVE_ENCODINGS, `${field}.encoding`),
    planId: parseId(object.planId, `${field}.planId`),
  };
}

export function parseFileBlacklistKind(value: unknown, field = 'fileBlacklistKind'): FileBlacklistKind {
  return oneOf(value, FILE_BLACKLIST_KINDS, field);
}

export function parseFileBlacklistMatch(value: unknown, field = 'fileBlacklistMatch'): FileBlacklistMatch {
  return oneOf(value, FILE_BLACKLIST_MATCHES, field);
}

export function parseFileIndexRequest(value: unknown, field = 'fileIndexRequest'): FileIndexRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    profileId: text(object.profileId, `${field}.profileId`),
  };
}

export function parseFileIndexRow(value: unknown, field = 'fileIndexRow'): FileIndexRow {
  const object = record(value, field);
  return {
    candidates: list(object.candidates, `${field}.candidates`).map((entry, index) => parseFileOrigin(entry, `${field}.candidates[${index}]`)),
    target: parseTarget(object.target, `${field}.target`),
    warningSuppressed: object.warningSuppressed === undefined ? false : bool(object.warningSuppressed, `${field}.warningSuppressed`),
    winner: parseFileOrigin(object.winner, `${field}.winner`),
  };
}

export function parseFileIndexScope(value: unknown, field = 'scope'): FileIndexScope {
  const object = record(value, field);
  return {
    indexId: text(object.indexId, `${field}.indexId`),
    installationId: parseId(object.installationId, `${field}.installationId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
    revision: parseRevision(object.revision, `${field}.revision`),
  };
}

export function parseFileIndexView(value: unknown, field = 'fileIndex'): FileIndexView {
  const object = record(value, field);
  return {
    invalidRules: object.invalidRules == null ? [] : list(object.invalidRules, `${field}.invalidRules`).map((entry, index) => parseInvalidFileRule(entry, `${field}.invalidRules[${index}]`)),
    loose: list(object.loose, `${field}.loose`).map((entry, index) => parseFileIndexRow(entry, `${field}.loose[${index}]`)),
    packed: list(object.packed, `${field}.packed`).map((entry, index) => parseFileIndexRow(entry, `${field}.packed[${index}]`)),
    requirements: list(object.requirements, `${field}.requirements`).map((entry, index) => parseFileRequirement(entry, `${field}.requirements[${index}]`)),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFileMap(value: unknown, field = 'fileMap'): FileMap {
  const object = record(value, field);
  return {
    files: list(object.files, `${field}.files`).map((entry, index) => parseFileMapRow(entry, `${field}.files[${index}]`)),
    revision: text(object.revision, `${field}.revision`),
  };
}

export function parseFileMapExport(value: unknown, field = 'fileMapExport'): FileMapExport {
  const object = record(value, field);
  return {
    path: text(object.path, `${field}.path`),
  };
}

export function parseFileMapExportRequest(value: unknown, field = 'fileMapExportRequest'): FileMapExportRequest {
  const object = record(value, field);
  return {
    ...(object.outputDir == null ? {} : { outputDir: text(object.outputDir, `${field}.outputDir`) }),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFileMapRow(value: unknown, field = 'fileMapRow'): FileMapRow {
  const object = record(value, field);
  return {
    target: parseTarget(object.target, `${field}.target`),
    winner: parseFileOrigin(object.winner, `${field}.winner`),
  };
}

export function parseFileMutation(value: unknown, field = 'change'): FileMutation {
  const object = record(value, field);
  switch (object.kind) {
    case "replace":
      return {
        kind: "replace",
        expectedSha256: text(object.expectedSha256, `${field}.expectedSha256`),
        origin: parseModFile(object.origin, `${field}.origin`),
        replacement: list(object.replacement, `${field}.replacement`).map((entry, index) => integer(entry, `${field}.replacement[${index}]`, 255)),
      };
    case "set_exclusion":
      return {
        kind: "set_exclusion",
        excluded: bool(object.excluded, `${field}.excluded`),
        origin: parseModFile(object.origin, `${field}.origin`),
      };
    case "set_override":
      return {
        kind: "set_override",
        origin: object.origin == null ? null : parseModFile(object.origin, `${field}.origin`),
        target: parseTarget(object.target, `${field}.target`),
      };
    case "set_blacklist":
      return {
        kind: "set_blacklist",
        enabled: bool(object.enabled, `${field}.enabled`),
        matches: parseFileBlacklistMatch(object.matches, `${field}.matches`),
        rule: parseFileBlacklistKind(object.rule, `${field}.rule`),
        target: parseTarget(object.target, `${field}.target`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseFileMutationApplied(value: unknown, field = 'fileMutationApplied'): FileMutationApplied {
  const object = record(value, field);
  return {
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFileMutationApplyRequest(value: unknown, field = 'fileMutationApplyRequest'): FileMutationApplyRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    planId: text(object.planId, `${field}.planId`),
  };
}

export function parseFileMutationPreview(value: unknown, field = 'fileMutationPreview'): FileMutationPreview {
  const object = record(value, field);
  return {
    changes: list(object.changes, `${field}.changes`).map((entry, index) => parseFileMutation(entry, `${field}.changes[${index}]`)),
    planId: parseId(object.planId, `${field}.planId`),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFileMutationPreviewRequest(value: unknown, field = 'fileMutationPreviewRequest'): FileMutationPreviewRequest {
  const object = record(value, field);
  return {
    changes: list(object.changes, `${field}.changes`).map((entry, index) => parseFileMutation(entry, `${field}.changes[${index}]`)),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFileOrigin(value: unknown, field = 'origin'): FileOrigin {
  const object = record(value, field);
  switch (object.kind) {
    case "mod":
      return {
        kind: "mod",
        memberId: parseId(object.memberId, `${field}.memberId`),
        modId: parseId(object.modId, `${field}.modId`),
        source: text(object.source, `${field}.source`),
      };
    case "archive":
      return {
        kind: "archive",
        archive: parseTarget(object.archive, `${field}.archive`),
        entry: text(object.entry, `${field}.entry`),
        memberId: parseId(object.memberId, `${field}.memberId`),
        modId: parseId(object.modId, `${field}.modId`),
      };
    case "captured_output":
      return {
        kind: "captured_output",
        profileId: parseId(object.profileId, `${field}.profileId`),
        source: text(object.source, `${field}.source`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseFilePreview(value: unknown, field = 'filePreview'): FilePreview {
  const object = record(value, field);
  return {
    content: parseFilePreviewContent(object.content, `${field}.content`),
    generation: integer(object.generation, `${field}.generation`),
    origin: parseFileOrigin(object.origin, `${field}.origin`),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFilePreviewContent(value: unknown, field = 'filePreviewContent'): FilePreviewContent {
  const object = record(value, field);
  switch (object.kind) {
    case "text":
      return {
        kind: "text",
        text: text(object.text, `${field}.text`),
      };
    case "archive":
      return {
        kind: "archive",
        archive: parseArchivePreview(object.archive, `${field}.archive`),
      };
    case "image":
      return {
        kind: "image",
        bytes: text(object.bytes, `${field}.bytes`),
        height: integer(object.height, `${field}.height`, 4294967295),
        mime: text(object.mime, `${field}.mime`),
        width: integer(object.width, `${field}.width`, 4294967295),
      };
    case "unavailable":
      return {
        kind: "unavailable",
        reason: parseFilePreviewReason(object.reason, `${field}.reason`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseFilePreviewReason(value: unknown, field = 'filePreviewReason'): FilePreviewReason {
  const object = record(value, field);
  switch (object.reason) {
    case "unsupported_format":
      return {
        reason: "unsupported_format",
      };
    case "wrong_member":
      return {
        reason: "wrong_member",
      };
    case "missing":
      return {
        reason: "missing",
      };
    case "corrupt":
      return {
        reason: "corrupt",
      };
    case "text_too_large":
      return {
        reason: "text_too_large",
        limit: integer(object.limit, `${field}.limit`),
        observed: integer(object.observed, `${field}.observed`),
      };
    case "limit_exceeded":
      return {
        reason: "limit_exceeded",
        kind: parseLimitKind(object.kind, `${field}.kind`),
      };
    case "image_too_large":
      return {
        reason: "image_too_large",
        height: integer(object.height, `${field}.height`, 4294967295),
        width: integer(object.width, `${field}.width`, 4294967295),
      };
    default:
      throw new WireFormatError(`${field}.reason: unknown value`);
  }
}

export function parseFilePreviewRequest(value: unknown, field = 'filePreviewRequest'): FilePreviewRequest {
  const object = record(value, field);
  return {
    generation: integer(object.generation, `${field}.generation`),
    origin: parseFileOrigin(object.origin, `${field}.origin`),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseFileRequirement(value: unknown, field = 'fileRequirement'): FileRequirement {
  const object = record(value, field);
  return {
    ownerModId: parseId(object.ownerModId, `${field}.ownerModId`),
    requiredModId: parseId(object.requiredModId, `${field}.requiredModId`),
    satisfied: bool(object.satisfied, `${field}.satisfied`),
    warning: bool(object.warning, `${field}.warning`),
  };
}

export function parseFileTargetRole(value: unknown, field = 'fileTargetRole'): FileTargetRole {
  return oneOf(value, FILE_TARGET_ROLES, field);
}

export function parseGameArchiveKind(value: unknown, field = 'gameArchiveKind'): GameArchiveKind {
  return oneOf(value, GAME_ARCHIVE_KINDS, field);
}

export function parseGameArchiveRow(value: unknown, field = 'gameArchiveRow'): GameArchiveRow {
  const object = record(value, field);
  return {
    name: text(object.name, `${field}.name`),
    owner: text(object.owner, `${field}.owner`),
    reason: text(object.reason, `${field}.reason`),
    state: parseGameArchiveState(object.state, `${field}.state`),
  };
}

export function parseGameArchiveState(value: unknown, field = 'gameArchiveState'): GameArchiveState {
  return oneOf(value, ["active", "inactive", "unknown"] as const, field);
}

export function parseGameCapabilities(value: unknown, field = 'game'): GameCapabilities {
  const object = record(value, field);
  for (const key of ["archive", "availability", "deploy", "displayName", "key", "launch", "plugin", "save", "settings", "source"]) {
    if (!(key in object)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  if (Object.keys(object).length !== 10) {
    throw new WireFormatError(`${field}: unexpected keys`);
  }
  return {
    archive: parseGameArchiveKind(object.archive, `${field}.archive`),
    availability: parseGameCatalogAvailability(object.availability, `${field}.availability`),
    deploy: parseGameDeployKind(object.deploy, `${field}.deploy`),
    displayName: text(object.displayName, `${field}.displayName`),
    key: text(object.key, `${field}.key`),
    launch: parseGameLaunchKind(object.launch, `${field}.launch`),
    plugin: parseGamePluginKind(object.plugin, `${field}.plugin`),
    save: parseGameSaveKind(object.save, `${field}.save`),
    settings: parseGameSettingsKind(object.settings, `${field}.settings`),
    source: oneOf(object.source, ["builtin", "user"] as const, `${field}.source`),
  };
}

export function parseGameCatalogAvailability(value: unknown, field = 'gameCatalogAvailability'): GameCatalogAvailability {
  return oneOf(value, GAME_CATALOG_AVAILABILITIES, field);
}

export function parseGameConfigStatus(value: unknown, field = 'gameConfigStatus'): GameConfigStatus {
  const object = record(value, field);
  return {
    configLabel: object.configLabel == null ? null : text(object.configLabel, `${field}.configLabel`),
    installationId: object.installationId == null ? null : parseId(object.installationId, `${field}.installationId`),
    profileId: object.profileId == null ? null : parseId(object.profileId, `${field}.profileId`),
    programLabel: object.programLabel == null ? null : text(object.programLabel, `${field}.programLabel`),
  };
}

export function parseGameDeployKind(value: unknown, field = 'gameDeployKind'): GameDeployKind {
  return oneOf(value, GAME_DEPLOY_KINDS, field);
}

export function parseGameLaunchKind(value: unknown, field = 'gameLaunchKind'): GameLaunchKind {
  return oneOf(value, GAME_LAUNCH_KINDS, field);
}

export function parseGamePluginKind(value: unknown, field = 'gamePluginKind'): GamePluginKind {
  return oneOf(value, GAME_PLUGIN_KINDS, field);
}

export function parseGameSaveKind(value: unknown, field = 'gameSaveKind'): GameSaveKind {
  return oneOf(value, GAME_SAVE_KINDS, field);
}

export function parseGameSettingsKind(value: unknown, field = 'gameSettingsKind'): GameSettingsKind {
  return oneOf(value, GAME_SETTINGS_KINDS, field);
}

export function parseGameStarted(value: unknown, field = 'gameStarted'): GameStarted {
  const object = record(value, field);
  return {
    pid: integer(object.pid, `${field}.pid`, 4294967295),
  };
}

export function parseGroundcoverEditRequest(value: unknown, field = 'groundcoverEditRequest'): GroundcoverEditRequest {
  const object = record(value, field);
  return {
    at: object.at == null ? null : text(object.at, `${field}.at`),
    classified: bool(object.classified, `${field}.classified`),
    names: list(object.names, `${field}.names`).map((entry, index) => text(entry, `${field}.names[${index}]`)),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parseGroundcoverPanel(value: unknown, field = 'groundcoverPanel'): GroundcoverPanel {
  const object = record(value, field);
  return {
    eligible: list(object.eligible, `${field}.eligible`).map((entry, index) => text(entry, `${field}.eligible[${index}]`)),
    selection: parseGroundcoverView(object.selection, `${field}.selection`),
  };
}

export function parseGroundcoverView(value: unknown, field = 'groundcoverView'): GroundcoverView {
  const object = record(value, field);
  return {
    at: object.at == null ? null : text(object.at, `${field}.at`),
    plugins: list(object.plugins, `${field}.plugins`).map((entry, index) => text(entry, `${field}.plugins[${index}]`)),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parseGroupApplyRequest(value: unknown, field = 'groupApplyRequest'): GroupApplyRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    planId: text(object.planId, `${field}.planId`),
  };
}

export function parseGroupChange(value: unknown, field = 'groupChange'): GroupChange {
  const object = record(value, field);
  switch (object.kind) {
    case "create":
      return {
        kind: "create",
        members: list(object.members, `${field}.members`).map((entry, index) => text(entry, `${field}.members[${index}]`)),
        name: text(object.name, `${field}.name`),
      };
    case "edit":
      return {
        kind: "edit",
        profileId: text(object.profileId, `${field}.profileId`),
        ...(object.spec == null ? {} : { spec: parseGroupSpecView(object.spec, `${field}.spec`) }),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseGroupCounts(value: unknown, field = 'groupCounts'): GroupCounts {
  const object = record(value, field);
  return {
    effectiveRows: integer(object.effectiveRows, `${field}.effectiveRows`),
    excludedRows: integer(object.excludedRows, `${field}.excludedRows`),
    missingOwners: integer(object.missingOwners, `${field}.missingOwners`),
  };
}

export function parseGroupEffectiveRow(value: unknown, field = 'groupEffectiveRow'): GroupEffectiveRow {
  const object = record(value, field);
  return {
    modId: parseId(object.modId, `${field}.modId`),
    name: text(object.name, `${field}.name`),
    owner: parseGroupRowOwner(object.owner, `${field}.owner`),
    ownerName: text(object.ownerName, `${field}.ownerName`),
    status: parseGroupRowStatus(object.status, `${field}.status`),
  };
}

export function parseGroupFileWinner(value: unknown, field = 'groupFileWinner'): GroupFileWinner {
  const object = record(value, field);
  return {
    owner: parseGroupRowOwner(object.owner, `${field}.owner`),
    path: text(object.path, `${field}.path`),
    role: parseFileTargetRole(object.role, `${field}.role`),
  };
}

export function parseGroupPreview(value: unknown, field = 'groupPreview'): GroupPreview {
  const object = record(value, field);
  return {
    counts: parseGroupCounts(object.counts, `${field}.counts`),
    planId: parseId(object.planId, `${field}.planId`),
    rows: list(object.rows, `${field}.rows`).map((entry, index) => parseGroupEffectiveRow(entry, `${field}.rows[${index}]`)),
    spec: parseGroupSpecView(object.spec, `${field}.spec`),
    winners: list(object.winners, `${field}.winners`).map((entry, index) => parseGroupFileWinner(entry, `${field}.winners[${index}]`)),
  };
}

export function parseGroupPreviewRequest(value: unknown, field = 'groupPreviewRequest'): GroupPreviewRequest {
  const object = record(value, field);
  return {
    change: parseGroupChange(object.change, `${field}.change`),
    installationId: text(object.installationId, `${field}.installationId`),
  };
}

export function parseGroupPublished(value: unknown, field = 'group'): GroupPublished {
  const object = record(value, field);
  return {
    groupAt: parseRevision(object.groupAt, `${field}.groupAt`),
    profile: parseProfileHeader(object.profile, `${field}.profile`),
    spec: parseGroupSpecView(object.spec, `${field}.spec`),
  };
}

export function parseGroupRowOwner(value: unknown, field = 'owner'): GroupRowOwner {
  const object = record(value, field);
  return {
    memberId: parseId(object.memberId, `${field}.memberId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parseGroupRowStatus(value: unknown, field = 'groupRowStatus'): GroupRowStatus {
  return oneOf(value, GROUP_ROW_STATUSES, field);
}

export function parseGroupSpecView(value: unknown, field = 'spec'): GroupSpecView {
  const object = record(value, field);
  return {
    exclusions: list(object.exclusions, `${field}.exclusions`).map((entry, index) => parseGroupRowOwner(entry, `${field}.exclusions[${index}]`)),
    members: list(object.members, `${field}.members`).map((entry, index) => parseId(entry, `${field}.members[${index}]`)),
  };
}

export function parseImportTarget(value: unknown, field = 'target'): ImportTarget {
  const object = record(value, field);
  switch (object.kind) {
    case "append":
      return {
        kind: "append",
        name: text(object.name, `${field}.name`),
      };
    case "replace":
      return {
        kind: "replace",
        memberId: parseId(object.memberId, `${field}.memberId`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseInstallation(value: unknown, field = 'installation'): Installation {
  const object = record(value, field);
  return {
    id: parseId(object.id, `${field}.id`),
    label: text(object.label, `${field}.label`),
  };
}

export function parseInstallationCandidate(value: unknown, field = 'candidate'): InstallationCandidate {
  const object = record(value, field);
  return {
    gameKey: text(object.gameKey, `${field}.gameKey`),
    label: text(object.label, `${field}.label`),
    selectionId: parseId(object.selectionId, `${field}.selectionId`),
  };
}

export function parseInstallationIssue(value: unknown, field = 'installationIssue'): InstallationIssue {
  const object = record(value, field);
  return {
    kind: parseScanIssueKind(object.kind, `${field}.kind`),
    label: text(object.label, `${field}.label`),
  };
}

export function parseInstallationScan(value: unknown, field = 'scan'): InstallationScan {
  const object = record(value, field);
  return {
    candidates: list(object.candidates, `${field}.candidates`).map((entry, index) => parseInstallationCandidate(entry, `${field}.candidates[${index}]`)),
    issues: list(object.issues, `${field}.issues`).map((entry, index) => parseInstallationIssue(entry, `${field}.issues[${index}]`)),
  };
}

export function parseInstallerApply(value: unknown, field = 'installerApply'): InstallerApply {
  const object = record(value, field);
  return {
    at: parseDecimal(object.at, `${field}.at`, false),
    children: list(object.children, `${field}.children`).map((entry, index) => parseInstallerChildResult(entry, `${field}.children[${index}]`)),
    planId: parseId(object.planId, `${field}.planId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parseInstallerCardinality(value: unknown, field = 'installerCardinality'): InstallerCardinality {
  return oneOf(value, INSTALLER_CARDINALITIES, field);
}

export function parseInstallerChildOutcome(value: unknown, field = 'installerChildOutcome'): InstallerChildOutcome {
  const object = record(value, field);
  switch (object.status) {
    case "complete":
      return {
        status: "complete",
        importId: parseId(object.importId, `${field}.importId`),
        memberId: parseId(object.memberId, `${field}.memberId`),
        modId: parseId(object.modId, `${field}.modId`),
        revision: parseRevision(object.revision, `${field}.revision`),
      };
    case "target_committed_source_pending":
      return {
        status: "target_committed_source_pending",
        importId: parseId(object.importId, `${field}.importId`),
        memberId: parseId(object.memberId, `${field}.memberId`),
        modId: parseId(object.modId, `${field}.modId`),
        revision: parseRevision(object.revision, `${field}.revision`),
      };
    case "failed":
      return {
        status: "failed",
        error: parseWireError(object.error, `${field}.error`),
        ...(object.importId == null ? {} : { importId: parseId(object.importId, `${field}.importId`) }),
      };
    case "unstarted":
      return {
        status: "unstarted",
      };
    default:
      throw new WireFormatError(`${field}.status: unknown value`);
  }
}

export function parseInstallerChildResult(value: unknown, field = 'installerChildResult'): InstallerChildResult {
  const object = record(value, field);
  return {
    index: integer(object.index, `${field}.index`),
    outcome: parseInstallerChildOutcome(object.outcome, `${field}.outcome`),
    target: parseImportTarget(object.target, `${field}.target`),
  };
}

export function parseInstallerChildView(value: unknown, field = 'installerChildView'): InstallerChildView {
  const object = record(value, field);
  return {
    files: list(object.files, `${field}.files`).map((entry, index) => text(entry, `${field}.files[${index}]`)),
    index: integer(object.index, `${field}.index`),
    label: text(object.label, `${field}.label`),
  };
}

export function parseInstallerClosed(value: unknown, field = 'installerClosed'): InstallerClosed {
  const object = record(value, field);
  return {
    closed: parseTrue(object.closed, `${field}.closed`),
  };
}

export function parseInstallerFormat(value: unknown, field = 'installerFormat'): InstallerFormat {
  return oneOf(value, INSTALLER_FORMATS, field);
}

export function parseInstallerGroup(value: unknown, field = 'installerGroup'): InstallerGroup {
  const object = record(value, field);
  return {
    cardinality: parseInstallerCardinality(object.cardinality, `${field}.cardinality`),
    label: text(object.label, `${field}.label`),
    options: list(object.options, `${field}.options`).map((entry, index) => parseInstallerOption(entry, `${field}.options[${index}]`)),
  };
}

export function parseInstallerOption(value: unknown, field = 'installerOption'): InstallerOption {
  const object = record(value, field);
  return {
    enabled: bool(object.enabled, `${field}.enabled`),
    id: parseInstallerOptionId(object.id, `${field}.id`),
    label: text(object.label, `${field}.label`),
    ...(object.preview == null ? {} : { preview: parseInstallerPreviewImage(object.preview, `${field}.preview`) }),
    required: bool(object.required, `${field}.required`),
    selected: bool(object.selected, `${field}.selected`),
    state: parseInstallerOptionState(object.state, `${field}.state`),
  };
}

export function parseInstallerOptionId(value: unknown, field = 'option'): InstallerOptionId {
  const object = record(value, field);
  return {
    group: integer(object.group, `${field}.group`, 65535),
    option: integer(object.option, `${field}.option`, 65535),
    step: integer(object.step, `${field}.step`, 65535),
  };
}

export function parseInstallerOptionState(value: unknown, field = 'installerOptionState'): InstallerOptionState {
  return oneOf(value, INSTALLER_OPTION_STATES, field);
}

export function parseInstallerPreview(value: unknown, field = 'installerPreview'): InstallerPreview {
  const object = record(value, field);
  return {
    at: parseDecimal(object.at, `${field}.at`, false),
    children: list(object.children, `${field}.children`).map((entry, index) => parseInstallerPreviewChild(entry, `${field}.children[${index}]`)),
    expectedRevision: parseRevision(object.expectedRevision, `${field}.expectedRevision`),
    planId: parseId(object.planId, `${field}.planId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
    sessionId: parseId(object.sessionId, `${field}.sessionId`),
  };
}

export function parseInstallerPreviewChild(value: unknown, field = 'installerPreviewChild'): InstallerPreviewChild {
  const object = record(value, field);
  return {
    files: list(object.files, `${field}.files`).map((entry, index) => parseInstallerPreviewFile(entry, `${field}.files[${index}]`)),
    index: integer(object.index, `${field}.index`),
    target: parseImportTarget(object.target, `${field}.target`),
  };
}

export function parseInstallerPreviewFile(value: unknown, field = 'installerPreviewFile'): InstallerPreviewFile {
  const object = record(value, field);
  return {
    len: integer(object.len, `${field}.len`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
    source: text(object.source, `${field}.source`),
    target: parsePreviewFileTarget(object.target, `${field}.target`),
  };
}

export function parseInstallerPreviewImage(value: unknown, field = 'installerPreviewImage'): InstallerPreviewImage {
  const object = record(value, field);
  switch (object.kind) {
    case "available":
      return {
        kind: "available",
        data: text(object.data, `${field}.data`),
        mediaType: text(object.mediaType, `${field}.mediaType`),
      };
    case "unavailable":
      return {
        kind: "unavailable",
        reason: parseInstallerPreviewReason(object.reason, `${field}.reason`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseInstallerPreviewReason(value: unknown, field = 'installerPreviewReason'): InstallerPreviewReason {
  return oneOf(value, INSTALLER_PREVIEW_REASONS, field);
}

export function parseInstallerSession(value: unknown, field = 'installer'): InstallerSession {
  const object = record(value, field);
  return {
    at: parseDecimal(object.at, `${field}.at`, false),
    children: list(object.children, `${field}.children`).map((entry, index) => parseInstallerChildView(entry, `${field}.children[${index}]`)),
    draftId: object.draftId == null ? null : parseId(object.draftId, `${field}.draftId`),
    format: parseInstallerFormat(object.format, `${field}.format`),
    profileId: parseId(object.profileId, `${field}.profileId`),
    sessionId: parseId(object.sessionId, `${field}.sessionId`),
    steps: list(object.steps, `${field}.steps`).map((entry, index) => parseInstallerStep(entry, `${field}.steps[${index}]`)),
    violations: list(object.violations, `${field}.violations`).map((entry, index) => parseInstallerViolation(entry, `${field}.violations[${index}]`)),
  };
}

export function parseInstallerStep(value: unknown, field = 'installerStep'): InstallerStep {
  const object = record(value, field);
  return {
    groups: list(object.groups, `${field}.groups`).map((entry, index) => parseInstallerGroup(entry, `${field}.groups[${index}]`)),
    label: text(object.label, `${field}.label`),
  };
}

export function parseInstallerViolation(value: unknown, field = 'installerViolation'): InstallerViolation {
  const object = record(value, field);
  switch (object.kind) {
    case "module_dependency_unsatisfied":
      return {
        kind: "module_dependency_unsatisfied",
      };
    case "option_unavailable":
      return {
        kind: "option_unavailable",
        option: parseInstallerOptionId(object.option, `${field}.option`),
      };
    case "cardinality":
      return {
        kind: "cardinality",
        available: integer(object.available, `${field}.available`),
        group: integer(object.group, `${field}.group`, 65535),
        rule: parseInstallerCardinality(object.rule, `${field}.rule`),
        selected: integer(object.selected, `${field}.selected`),
        step: integer(object.step, `${field}.step`, 65535),
      };
    case "no_outputs":
      return {
        kind: "no_outputs",
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseInvalidFileRule(value: unknown, field = 'invalidFileRule'): InvalidFileRule {
  const object = record(value, field);
  return {
    origin: parseModFile(object.origin, `${field}.origin`),
    target: parseTarget(object.target, `${field}.target`),
  };
}

export function parseKind(value: unknown, field = 'kind'): Kind {
  return oneOf(value, OPERATION_KINDS, field);
}

export function parseLaunchCleanup(value: unknown, field = 'launchCleanup'): LaunchCleanup {
  const object = record(value, field);
  return {
    ...(object.reason == null ? {} : { reason: text(object.reason, `${field}.reason`) }),
    state: oneOf(object.state, CLEANUP_STATES, `${field}.state`),
  };
}

export function parseLaunchDiscard(value: unknown, field = 'discard'): LaunchDiscard {
  const object = record(value, field);
  return {
    discarded: bool(object.discarded, `${field}.discarded`),
    launchId: parseId(object.launchId, `${field}.launchId`),
  };
}

export function parseLaunchExecutable(value: unknown, field = 'executable'): LaunchExecutable {
  const object = record(value, field);
  return {
    ...(object.arguments == null ? {} : { arguments: list(object.arguments, `${field}.arguments`).map((entry, index) => text(entry, `${field}.arguments[${index}]`)) }),
    ...(object.id == null ? {} : { id: parseId(object.id, `${field}.id`) }),
    kind: oneOf(object.kind, ["game", "tool"] as const, `${field}.kind`),
    path: text(object.path, `${field}.path`),
  };
}

export function parseLaunchIntent(value: unknown, field = 'launch'): LaunchIntent {
  const object = record(value, field);
  return {
    dataRoot: text(object.dataRoot, `${field}.dataRoot`),
    executable: parseLaunchExecutable(object.executable, `${field}.executable`),
    gameRoot: text(object.gameRoot, `${field}.gameRoot`),
    launchId: parseId(object.launchId, `${field}.launchId`),
    mode: oneOf(object.mode, MANAGED_MODES, `${field}.mode`),
    outputDirectory: text(object.outputDirectory, `${field}.outputDirectory`),
    profileId: parseId(object.profileId, `${field}.profileId`),
    revision: parseRevision(object.revision, `${field}.revision`),
    settings: list(object.settings, `${field}.settings`).map((entry, index) => parseLaunchSetting(entry, `${field}.settings[${index}]`)),
    workingDirectory: text(object.workingDirectory, `${field}.workingDirectory`),
  };
}

export function parseLaunchProcess(value: unknown, field = 'launchProcess'): LaunchProcess {
  const object = record(value, field);
  return {
    ...(object.pid == null ? {} : { pid: integer(object.pid, `${field}.pid`, 4294967295) }),
    ...(object.startedAt == null ? {} : { startedAt: text(object.startedAt, `${field}.startedAt`) }),
    state: oneOf(object.state, LAUNCH_STATES, `${field}.state`),
  };
}

export function parseLaunchRecord(value: unknown, field = 'launch'): LaunchRecord {
  const object = record(value, field);
  return {
    cleanup: parseLaunchCleanup(object.cleanup, `${field}.cleanup`),
    launch: parseLaunchProcess(object.launch, `${field}.launch`),
    launchId: parseId(object.launchId, `${field}.launchId`),
    outputDirectory: text(object.outputDirectory, `${field}.outputDirectory`),
  };
}

export function parseLaunchSetting(value: unknown, field = 'launchSetting'): LaunchSetting {
  const object = record(value, field);
  return {
    role: text(object.role, `${field}.role`),
    source: text(object.source, `${field}.source`),
    view: text(object.view, `${field}.view`),
  };
}

export function parseLaunchTool(value: unknown, field = 'launchTool'): LaunchTool {
  const object = record(value, field);
  return {
    bundled: bool(object.bundled, `${field}.bundled`),
    executable: text(object.executable, `${field}.executable`),
    id: text(object.id, `${field}.id`),
    name: text(object.name, `${field}.name`),
  };
}

export function parseLightFlagReviewRequest(value: unknown, field = 'lightFlagReviewRequest'): LightFlagReviewRequest {
  const object = record(value, field);
  return {
    enabled: bool(object.enabled, `${field}.enabled`),
    names: list(object.names, `${field}.names`).map((entry, index) => text(entry, `${field}.names[${index}]`)),
    scope: parseFileIndexScope(object.scope, `${field}.scope`),
  };
}

export function parseLimitKind(value: unknown, field = 'limitKind'): LimitKind {
  return oneOf(value, LIMIT_KINDS, field);
}

export function parseListedInstallation(value: unknown, field = 'installation'): ListedInstallation {
  const object = record(value, field);
  return {
    gameKey: text(object.gameKey, `${field}.gameKey`),
    id: parseId(object.id, `${field}.id`),
    label: text(object.label, `${field}.label`),
    revision: parseRevision(object.revision, `${field}.revision`),
    selected: bool(object.selected, `${field}.selected`),
    settings: parseAvailability(object.settings, `${field}.settings`),
    target: parseAvailability(object.target, `${field}.target`),
  };
}

export function parseMember(value: unknown, field = 'member'): Member {
  const object = record(value, field);
  return {
    displayName: text(object.displayName, `${field}.displayName`),
    enabled: bool(object.enabled, `${field}.enabled`),
    id: parseId(object.id, `${field}.id`),
    modId: parseId(object.modId, `${field}.modId`),
  };
}

export function parseModFile(value: unknown, field = 'modFile'): ModFile {
  const object = record(value, field);
  return {
    memberId: parseId(object.memberId, `${field}.memberId`),
    modId: parseId(object.modId, `${field}.modId`),
    source: text(object.source, `${field}.source`),
  };
}

export function parseModeMatrix(value: unknown, field = 'modes'): ModeMatrix {
  const object = record(value, field);
  return {
    managed: object.managed == null ? null : oneOf(object.managed, MANAGED_MODES, `${field}.managed`),
    physical: object.physical == null ? null : oneOf(object.physical, PHYSICAL_MODES, `${field}.physical`),
  };
}

export function parseOp(value: unknown, field = 'op'): Op {
  return oneOf(value, ["setup", "status", "games", "scan_installations", "list_installations", "select_installation", "game_reconfigure_preview", "game_reconfigure_apply", "import_preview", "import_apply", "reinstall_preview", "import_discard", "order", "list_profiles", "profile_view", "select_profile", "create_profile", "copy_profile", "edit_profile", "remove_profile", "edit_modlist", "group_preview", "group_apply", "profile_transfer_preview", "profile_transfer_apply", "plugin_view", "plugin_edit", "light_flags_preview", "light_flags_apply", "groundcover_view", "groundcover_edit", "archive_view", "file_index", "file_map_export", "file_mutation_preview", "file_mutation_apply", "file_preview", "deploy_preview", "deploy_apply", "restore", "recover", "operation", "launch_preview", "launch_apply", "launch_status", "launch_list", "launch_cleanup", "launch_discard", "launch_tools", "launch_tool_add", "output_list", "output_promote_preview", "output_promote_apply", "overwrite_list", "overwrite_change_preview", "overwrite_change_apply", "tool_preview", "tool_apply", "local_wizard_preview", "local_wizard_apply", "open_folder", "installer_open", "installer_get", "installer_update", "installer_resume", "installer_preview", "installer_apply", "installer_close", "save_locations", "save_entries", "save_change_preview", "save_change_apply", "support_snapshot", "support_export_preview", "support_export_apply", "support_exports", "support_clear"] as const, field);
}

export function parseOpened(value: unknown, field = 'opened'): Opened {
  const object = record(value, field);
  return {
    opened: parseTrue(object.opened, `${field}.opened`),
  };
}

export function parseOperation(value: unknown, field = 'operation'): Operation {
  const object = record(value, field);
  for (const key of ["blocker", "generationId"]) {
    if (!(key in object)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  return {
    blocker: object.blocker == null ? null : parseWireError(object.blocker, `${field}.blocker`),
    ...(object.captures == null ? {} : { captures: list(object.captures, `${field}.captures`).map((entry, index) => parseCaptureView(entry, `${field}.captures[${index}]`)) }),
    generationId: object.generationId == null ? null : parseId(object.generationId, `${field}.generationId`),
    id: parseId(object.id, `${field}.id`),
    kind: parseKind(object.kind, `${field}.kind`),
    phase: oneOf(object.phase, PHASES, `${field}.phase`),
    retained: list(object.retained, `${field}.retained`).map((entry, index) => parseRetained(entry, `${field}.retained[${index}]`)),
    ...(object.retainedFiles == null ? {} : { retainedFiles: list(object.retainedFiles, `${field}.retainedFiles`).map((entry, index) => parseRetainedFile(entry, `${field}.retainedFiles[${index}]`)) }),
  };
}

export function parseOutputEntry(value: unknown, field = 'outputEntry'): OutputEntry {
  const object = record(value, field);
  return {
    identity: text(object.identity, `${field}.identity`),
    launchId: parseId(object.launchId, `${field}.launchId`),
    len: integer(object.len, `${field}.len`),
    path: text(object.path, `${field}.path`),
    profileId: parseId(object.profileId, `${field}.profileId`),
    role: parseFileTargetRole(object.role, `${field}.role`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
  };
}

export function parseOutputPromoteTarget(value: unknown, field = 'outputPromoteTarget'): OutputPromoteTarget {
  const object = record(value, field);
  switch (object.kind) {
    case "existing":
      return {
        kind: "existing",
        memberId: text(object.memberId, `${field}.memberId`),
      };
    case "new":
      return {
        kind: "new",
        name: text(object.name, `${field}.name`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseOverwriteAction(value: unknown, field = 'overwriteAction'): OverwriteAction {
  const object = record(value, field);
  switch (object.kind) {
    case "move":
      return {
        kind: "move",
        target: parseOutputPromoteTarget(object.target, `${field}.target`),
      };
    case "delete":
      return {
        kind: "delete",
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseOverwriteApplied(value: unknown, field = 'overwriteApplied'): OverwriteApplied {
  const object = record(value, field);
  return {
    entries: list(object.entries, `${field}.entries`).map((entry, index) => parseOverwriteEntryOutcome(entry, `${field}.entries[${index}]`)),
    ...(object.memberId == null ? {} : { memberId: text(object.memberId, `${field}.memberId`) }),
  };
}

export function parseOverwriteApplyRequest(value: unknown, field = 'overwriteApplyRequest'): OverwriteApplyRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    planId: text(object.planId, `${field}.planId`),
  };
}

export function parseOverwriteEntryOutcome(value: unknown, field = 'overwriteEntryOutcome'): OverwriteEntryOutcome {
  const object = record(value, field);
  return {
    path: text(object.path, `${field}.path`),
    status: parseSaveCleanupStatus(object.status, `${field}.status`),
  };
}

export function parseOverwriteListRequest(value: unknown, field = 'overwriteListRequest'): OverwriteListRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    profileId: text(object.profileId, `${field}.profileId`),
  };
}

export function parseOverwritePreview(value: unknown, field = 'overwritePreview'): OverwritePreview {
  const object = record(value, field);
  return {
    action: parseOverwriteAction(object.action, `${field}.action`),
    files: list(object.files, `${field}.files`).map((entry, index) => parseOutputEntry(entry, `${field}.files[${index}]`)),
    planId: parseId(object.planId, `${field}.planId`),
  };
}

export function parseOverwritePreviewRequest(value: unknown, field = 'overwritePreviewRequest'): OverwritePreviewRequest {
  const object = record(value, field);
  return {
    action: parseOverwriteAction(object.action, `${field}.action`),
    at: text(object.at, `${field}.at`),
    files: list(object.files, `${field}.files`).map((entry, index) => parseOutputEntry(entry, `${field}.files[${index}]`)),
    installationId: text(object.installationId, `${field}.installationId`),
    profileId: text(object.profileId, `${field}.profileId`),
  };
}

export function parseOverwriteView(value: unknown, field = 'overwriteView'): OverwriteView {
  const object = record(value, field);
  return {
    at: parseRevision(object.at, `${field}.at`),
    files: list(object.files, `${field}.files`).map((entry, index) => parseOutputEntry(entry, `${field}.files[${index}]`)),
  };
}

export function parsePendingProfileTransfer(value: unknown, field = 'pending'): PendingProfileTransfer {
  const object = record(value, field);
  return {
    sourceMemberId: parseId(object.sourceMemberId, `${field}.sourceMemberId`),
    sourceProfileId: parseId(object.sourceProfileId, `${field}.sourceProfileId`),
    sourceRevision: parseRevision(object.sourceRevision, `${field}.sourceRevision`),
    targetMemberId: parseId(object.targetMemberId, `${field}.targetMemberId`),
    targetModId: parseId(object.targetModId, `${field}.targetModId`),
    targetProfileId: parseId(object.targetProfileId, `${field}.targetProfileId`),
  };
}

export function parsePluginEntry(value: unknown, field = 'pluginEntry'): PluginEntry {
  const object = record(value, field);
  return {
    enabled: bool(object.enabled, `${field}.enabled`),
    implicit: bool(object.implicit, `${field}.implicit`),
    name: text(object.name, `${field}.name`),
  };
}

export function parsePluginLive(value: unknown, field = 'pluginLive'): PluginLive {
  const object = record(value, field);
  return {
    absent: bool(object.absent, `${field}.absent`),
    entries: list(object.entries, `${field}.entries`).map((entry, index) => parsePluginEntry(entry, `${field}.entries[${index}]`)),
  };
}

export function parsePluginView(value: unknown, field = 'pluginView'): PluginView {
  const object = record(value, field);
  return {
    at: parseRevision(object.at, `${field}.at`),
    ...(object.lightFlagEdits == null ? {} : { lightFlagEdits: bool(object.lightFlagEdits, `${field}.lightFlagEdits`) }),
    live: parsePluginLive(object.live, `${field}.live`),
    profile: list(object.profile, `${field}.profile`).map((entry, index) => parsePluginEntry(entry, `${field}.profile[${index}]`)),
  };
}

export function parsePrepared(value: unknown, field = 'prepared'): Prepared {
  const object = record(value, field);
  return {
    archiveSha256: parseSha256(object.archiveSha256, `${field}.archiveSha256`),
    expectedRevision: parseRevision(object.expectedRevision, `${field}.expectedRevision`),
    files: list(object.files, `${field}.files`).map((entry, index) => parsePreviewFileTarget(entry, `${field}.files[${index}]`)),
    id: parseId(object.id, `${field}.id`),
    mapping: oneOf(object.mapping, PREPARED_MAPPINGS, `${field}.mapping`),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parsePreview(value: unknown, field = 'preview'): Preview {
  const object = record(value, field);
  for (const key of ["id"]) {
    if (!(key in object)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  return {
    blockers: list(object.blockers, `${field}.blockers`).map((entry, index) => parseWireError(entry, `${field}.blockers[${index}]`)),
    files: list(object.files, `${field}.files`).map((entry, index) => parsePreviewFile(entry, `${field}.files[${index}]`)),
    id: object.id == null ? null : parseId(object.id, `${field}.id`),
    ...(object.ignoredLiveEntries == null ? {} : { ignoredLiveEntries: list(object.ignoredLiveEntries, `${field}.ignoredLiveEntries`).map((entry, index) => text(entry, `${field}.ignoredLiveEntries[${index}]`)) }),
    ...(object.ini == null ? {} : { ini: list(object.ini, `${field}.ini`).map((entry, index) => parsePreviewSetting(entry, `${field}.ini[${index}]`)) }),
    installationId: parseId(object.installationId, `${field}.installationId`),
    label: text(object.label, `${field}.label`),
    mode: oneOf(object.mode, PHYSICAL_MODES, `${field}.mode`),
    ...(object.overwriteFiles == null ? {} : { overwriteFiles: list(object.overwriteFiles, `${field}.overwriteFiles`).map((entry, index) => parseOutputEntry(entry, `${field}.overwriteFiles[${index}]`)) }),
    ...(object.plugins == null ? {} : { plugins: parsePreviewSetting(object.plugins, `${field}.plugins`) }),
    profileId: parseId(object.profileId, `${field}.profileId`),
    revision: parseRevision(object.revision, `${field}.revision`),
    settings: oneOf(object.settings, DEPLOY_SETTINGS, `${field}.settings`),
    ...(object.userData == null ? {} : { userData: list(object.userData, `${field}.userData`).map((entry, index) => parsePreviewSetting(entry, `${field}.userData[${index}]`)) }),
  };
}

export function parsePreviewFile(value: unknown, field = 'previewFile'): PreviewFile {
  const object = record(value, field);
  return {
    candidates: list(object.candidates, `${field}.candidates`).map((entry, index) => parseId(entry, `${field}.candidates[${index}]`)),
    needsBackup: bool(object.needsBackup, `${field}.needsBackup`),
    target: parsePreviewFileTarget(object.target, `${field}.target`),
    winner: parseId(object.winner, `${field}.winner`),
  };
}

export function parsePreviewSetting(value: unknown, field = 'previewSetting'): PreviewSetting {
  const object = record(value, field);
  return {
    len: integer(object.len, `${field}.len`),
    path: text(object.path, `${field}.path`),
    role: oneOf(object.role, PREVIEW_ROLES, `${field}.role`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
  };
}

export function parseProfileHeader(value: unknown, field = 'profile'): ProfileHeader {
  const object = record(value, field);
  return {
    at: parseRevision(object.at, `${field}.at`),
    hidden: bool(object.hidden, `${field}.hidden`),
    id: parseId(object.id, `${field}.id`),
    installationId: parseId(object.installationId, `${field}.installationId`),
    isDefault: bool(object.isDefault, `${field}.isDefault`),
    ...(object.kind == null ? {} : { kind: parseProfileKind(object.kind, `${field}.kind`) }),
    locked: bool(object.locked, `${field}.locked`),
    name: text(object.name, `${field}.name`),
  };
}

export function parseProfileKind(value: unknown, field = 'profileKind'): ProfileKind {
  return oneOf(value, PROFILE_KINDS, field);
}

export function parseProfileMoveMethod(value: unknown, field = 'profileMoveMethod'): ProfileMoveMethod {
  return oneOf(value, PROFILE_MOVE_METHODS, field);
}

export function parseProfileRow(value: unknown, field = 'row'): ProfileRow {
  const object = record(value, field);
  return {
    ...(object.enabled == null ? {} : { enabled: bool(object.enabled, `${field}.enabled`) }),
    kind: parseProfileRowKind(object.kind, `${field}.kind`),
    ...(object.locked == null ? {} : { locked: bool(object.locked, `${field}.locked`) }),
    memberId: parseId(object.memberId, `${field}.memberId`),
    ...(object.modId == null ? {} : { modId: parseId(object.modId, `${field}.modId`) }),
    name: text(object.name, `${field}.name`),
    ...(object.notes == null ? {} : { notes: text(object.notes, `${field}.notes`) }),
    ...(object.properties == null ? {} : { properties: parseProperties(object.properties, `${field}.properties`) }),
    ...(object.url == null ? {} : { url: text(object.url, `${field}.url`) }),
  };
}

export function parseProfileRowKind(value: unknown, field = 'profileRowKind'): ProfileRowKind {
  return oneOf(value, PROFILE_ROW_KINDS, field);
}

export function parseProfileTransferApplyAction(value: unknown, field = 'profileTransferApplyAction'): ProfileTransferApplyAction {
  const object = record(value, field);
  switch (object.kind) {
    case "apply":
      return {
        kind: "apply",
        planId: parseId(object.planId, `${field}.planId`),
        transfer: parseProfileTransferScope(object.transfer, `${field}.transfer`),
      };
    case "finish":
      return {
        kind: "finish",
        pending: parsePendingProfileTransfer(object.pending, `${field}.pending`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseProfileTransferApplyRequest(value: unknown, field = 'profileTransferApplyRequest'): ProfileTransferApplyRequest {
  const object = record(value, field);
  return {
    action: parseProfileTransferApplyAction(object.action, `${field}.action`),
    installationId: text(object.installationId, `${field}.installationId`),
  };
}

export function parseProfileTransferKind(value: unknown, field = 'profileTransferKind'): ProfileTransferKind {
  const object = record(value, field);
  switch (object.kind) {
    case "link":
      return {
        kind: "link",
      };
    case "copy":
      return {
        kind: "copy",
      };
    case "move":
      return {
        kind: "move",
        method: parseProfileMoveMethod(object.method, `${field}.method`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseProfileTransferOutcome(value: unknown, field = 'transferOutcome'): ProfileTransferOutcome {
  const object = record(value, field);
  switch (object.outcome) {
    case "complete":
      return {
        outcome: "complete",
        target: parseProfileView(object.target, `${field}.target`),
      };
    case "target_committed_source_pending":
      return {
        outcome: "target_committed_source_pending",
        pending: parsePendingProfileTransfer(object.pending, `${field}.pending`),
      };
    default:
      throw new WireFormatError(`${field}.outcome: unknown value`);
  }
}

export function parseProfileTransferPreview(value: unknown, field = 'transferPreview'): ProfileTransferPreview {
  const object = record(value, field);
  return {
    ...(object.beforeMemberName == null ? {} : { beforeMemberName: text(object.beforeMemberName, `${field}.beforeMemberName`) }),
    installationId: parseId(object.installationId, `${field}.installationId`),
    planId: parseId(object.planId, `${field}.planId`),
    sourceModId: parseId(object.sourceModId, `${field}.sourceModId`),
    sourceProfileName: text(object.sourceProfileName, `${field}.sourceProfileName`),
    targetProfileName: text(object.targetProfileName, `${field}.targetProfileName`),
    transfer: parseProfileTransferScope(object.transfer, `${field}.transfer`),
  };
}

export function parseProfileTransferPreviewRequest(value: unknown, field = 'profileTransferPreviewRequest'): ProfileTransferPreviewRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    transfer: parseProfileTransferScope(object.transfer, `${field}.transfer`),
  };
}

export function parseProfileTransferScope(value: unknown, field = 'transfer'): ProfileTransferScope {
  const object = record(value, field);
  return {
    action: parseProfileTransferKind(object.action, `${field}.action`),
    ...(object.beforeMemberId == null ? {} : { beforeMemberId: parseId(object.beforeMemberId, `${field}.beforeMemberId`) }),
    sourceMemberId: parseId(object.sourceMemberId, `${field}.sourceMemberId`),
    sourceProfileId: parseId(object.sourceProfileId, `${field}.sourceProfileId`),
    targetProfileId: parseId(object.targetProfileId, `${field}.targetProfileId`),
  };
}

export function parseProfileView(value: unknown, field = 'profileView'): ProfileView {
  const object = record(value, field);
  return {
    modlistAt: parseRevision(object.modlistAt, `${field}.modlistAt`),
    profile: parseProfileHeader(object.profile, `${field}.profile`),
    rows: list(object.rows, `${field}.rows`).map((entry, index) => parseProfileRow(entry, `${field}.rows[${index}]`)),
  };
}

export function parseProgress(value: unknown, field = 'progress'): Progress {
  const object = record(value, field);
  return {
    ...(object.completed == null ? {} : { completed: integer(object.completed, `${field}.completed`) }),
    operationId: parseId(object.operationId, `${field}.operationId`),
    phase: oneOf(object.phase, PHASES, `${field}.phase`),
    sequence: parseId(object.sequence, `${field}.sequence`),
    ...(object.total == null ? {} : { total: integer(object.total, `${field}.total`) }),
  };
}

export function parseQuarantinedLeftover(value: unknown, field = 'quarantinedLeftover'): QuarantinedLeftover {
  const object = record(value, field);
  return {
    id: parseId(object.id, `${field}.id`),
    reason: oneOf(object.reason, QUARANTINE_REASONS, `${field}.reason`),
  };
}

export function parseReason(value: unknown, field = 'reason'): Reason {
  return oneOf(value, REASONS, field);
}

export function parseReconfigureDestination(value: unknown, field = 'reconfigureDestination'): ReconfigureDestination {
  const object = record(value, field);
  switch (object.kind) {
    case "rebind":
      return {
        kind: "rebind",
        selectionId: text(object.selectionId, `${field}.selectionId`),
      };
    case "relocate":
      return {
        kind: "relocate",
        selectionId: text(object.selectionId, `${field}.selectionId`),
      };
    case "replace":
      return {
        kind: "replace",
        selectionId: text(object.selectionId, `${field}.selectionId`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown value`);
  }
}

export function parseReconfigureKind(value: unknown, field = 'reconfigureKind'): ReconfigureKind {
  return oneOf(value, RECONFIGURE_KINDS, field);
}

export function parseReconfigureManifest(value: unknown, field = 'manifest'): ReconfigureManifest {
  const object = record(value, field);
  return {
    bytes: integer(object.bytes, `${field}.bytes`),
    files: integer(object.files, `${field}.files`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
  };
}

export function parseReconfigurePreview(value: unknown, field = 'reconfigure'): ReconfigurePreview {
  const object = record(value, field);
  return {
    at: parseRevision(object.at, `${field}.at`),
    currentLabel: text(object.currentLabel, `${field}.currentLabel`),
    destinationLabel: text(object.destinationLabel, `${field}.destinationLabel`),
    gameKey: text(object.gameKey, `${field}.gameKey`),
    id: parseId(object.id, `${field}.id`),
    installationId: parseId(object.installationId, `${field}.installationId`),
    kind: parseReconfigureKind(object.kind, `${field}.kind`),
    ...(object.manifest == null ? {} : { manifest: parseReconfigureManifest(object.manifest, `${field}.manifest`) }),
    sourceKept: bool(object.sourceKept, `${field}.sourceKept`),
  };
}

export function parseReconfigureResult(value: unknown, field = 'reconfigure'): ReconfigureResult {
  const object = record(value, field);
  return {
    at: parseRevision(object.at, `${field}.at`),
    installationId: parseId(object.installationId, `${field}.installationId`),
    kind: parseReconfigureKind(object.kind, `${field}.kind`),
    label: text(object.label, `${field}.label`),
    ...(object.manifest == null ? {} : { manifest: parseReconfigureManifest(object.manifest, `${field}.manifest`) }),
    sourceKept: bool(object.sourceKept, `${field}.sourceKept`),
  };
}

export function parseRemovedProfile(value: unknown, field = 'removedProfile'): RemovedProfile {
  const object = record(value, field);
  return {
    removedProfileId: parseId(object.removedProfileId, `${field}.removedProfileId`),
    selectedProfileId: parseId(object.selectedProfileId, `${field}.selectedProfileId`),
  };
}

export function parseRestoreResult(value: unknown, field = 'restore'): RestoreResult {
  const object = record(value, field);
  switch (object.outcome) {
    case "operation":
      return {
        outcome: "operation",
        operation: parseOperation(object.operation, `${field}.operation`),
      };
    case "noActiveDeployment":
      return {
        outcome: "noActiveDeployment",
        code: oneOf(object.code, NO_ACTIVE_DEPLOYMENT_CODES, `${field}.code`),
      };
    default:
      throw new WireFormatError(`${field}.outcome: unknown value`);
  }
}

export function parseRetained(value: unknown, field = 'retained'): Retained {
  const object = record(value, field);
  return {
    direction: parseDirection(object.direction, `${field}.direction`),
    operationId: parseId(object.operationId, `${field}.operationId`),
    ordinal: integer(object.ordinal, `${field}.ordinal`, 4294967295),
    slot: parseSlot(object.slot, `${field}.slot`),
  };
}

export function parseRetainedFile(value: unknown, field = 'retainedFile'): RetainedFile {
  const object = record(value, field);
  return {
    direction: parseDirection(object.direction, `${field}.direction`),
    operationId: parseId(object.operationId, `${field}.operationId`),
    ordinal: integer(object.ordinal, `${field}.ordinal`, 4294967295),
    path: text(object.path, `${field}.path`),
    role: parseFileTargetRole(object.role, `${field}.role`),
    slot: parseSlot(object.slot, `${field}.slot`),
  };
}

export function parseSaveAvailability(value: unknown, field = 'saveAvailability'): SaveAvailability {
  return oneOf(value, SAVE_AVAILABILITIES, field);
}

export function parseSaveChange(value: unknown, field = 'change'): SaveChange {
  const object = record(value, field);
  return {
    ...(object.destination == null ? {} : { destination: text(object.destination, `${field}.destination`) }),
    kind: parseSaveChangeKind(object.kind, `${field}.kind`),
    source: parseSaveEntryRef(object.source, `${field}.source`),
  };
}

export function parseSaveChangeApplied(value: unknown, field = 'saveChangeApplied'): SaveChangeApplied {
  const object = record(value, field);
  return {
    entries: list(object.entries, `${field}.entries`).map((entry, index) => parseSaveChangeOutcome(entry, `${field}.entries[${index}]`)),
    installationId: parseId(object.installationId, `${field}.installationId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parseSaveChangeApplyRequest(value: unknown, field = 'saveChangeApplyRequest'): SaveChangeApplyRequest {
  const object = record(value, field);
  return {
    installationId: text(object.installationId, `${field}.installationId`),
    planId: text(object.planId, `${field}.planId`),
  };
}

export function parseSaveChangeKind(value: unknown, field = 'saveChangeKind'): SaveChangeKind {
  return oneOf(value, SAVE_CHANGE_KINDS, field);
}

export function parseSaveChangeOutcome(value: unknown, field = 'outcome'): SaveChangeOutcome {
  const object = record(value, field);
  return {
    ...(object.destination == null ? {} : { destination: text(object.destination, `${field}.destination`) }),
    kind: parseSaveChangeKind(object.kind, `${field}.kind`),
    ...(object.reason == null ? {} : { reason: parseSaveCleanupReason(object.reason, `${field}.reason`) }),
    source: parseSaveEntryRef(object.source, `${field}.source`),
    status: parseSaveCleanupStatus(object.status, `${field}.status`),
  };
}

export function parseSaveChangePreview(value: unknown, field = 'saveChangePreview'): SaveChangePreview {
  const object = record(value, field);
  return {
    changes: list(object.changes, `${field}.changes`).map((entry, index) => parseSaveChange(entry, `${field}.changes[${index}]`)),
    installationId: parseId(object.installationId, `${field}.installationId`),
    planId: parseId(object.planId, `${field}.planId`),
    profileId: parseId(object.profileId, `${field}.profileId`),
  };
}

export function parseSaveChangePreviewRequest(value: unknown, field = 'saveChangePreviewRequest'): SaveChangePreviewRequest {
  const object = record(value, field);
  return {
    changes: list(object.changes, `${field}.changes`).map((entry, index) => parseSaveChange(entry, `${field}.changes[${index}]`)),
    scope: parseSaveScope(object.scope, `${field}.scope`),
  };
}

export function parseSaveCleanupReason(value: unknown, field = 'saveCleanupReason'): SaveCleanupReason {
  return oneOf(value, SAVE_CLEANUP_REASONS, field);
}

export function parseSaveCleanupStatus(value: unknown, field = 'saveCleanupStatus'): SaveCleanupStatus {
  return oneOf(value, SAVE_CLEANUP_STATUSES, field);
}

export function parseSaveEntriesRequest(value: unknown, field = 'saveEntriesRequest'): SaveEntriesRequest {
  const object = record(value, field);
  return {
    location: text(object.location, `${field}.location`),
    scope: parseSaveScope(object.scope, `${field}.scope`),
  };
}

export function parseSaveEntriesView(value: unknown, field = 'saveEntries'): SaveEntriesView {
  const object = record(value, field);
  return {
    availability: parseSaveAvailability(object.availability, `${field}.availability`),
    entries: list(object.entries, `${field}.entries`).map((entry, index) => parseSaveEntry(entry, `${field}.entries[${index}]`)),
    location: text(object.location, `${field}.location`),
  };
}

export function parseSaveEntry(value: unknown, field = 'entry'): SaveEntry {
  const object = record(value, field);
  return {
    relative: text(object.relative, `${field}.relative`),
    revision: text(object.revision, `${field}.revision`),
  };
}

export function parseSaveEntryRef(value: unknown, field = 'source'): SaveEntryRef {
  const object = record(value, field);
  return {
    location: text(object.location, `${field}.location`),
    relative: text(object.relative, `${field}.relative`),
    revision: text(object.revision, `${field}.revision`),
  };
}

export function parseSaveLocation(value: unknown, field = 'location'): SaveLocation {
  const object = record(value, field);
  return {
    availability: parseSaveAvailability(object.availability, `${field}.availability`),
    id: text(object.id, `${field}.id`),
    kind: parseSaveLocationKind(object.kind, `${field}.kind`),
    path: text(object.path, `${field}.path`),
    revision: text(object.revision, `${field}.revision`),
  };
}

export function parseSaveLocationKind(value: unknown, field = 'saveLocationKind'): SaveLocationKind {
  return oneOf(value, SAVE_LOCATION_KINDS, field);
}

export function parseSaveLocationsView(value: unknown, field = 'saveLocations'): SaveLocationsView {
  const object = record(value, field);
  return {
    locations: list(object.locations, `${field}.locations`).map((entry, index) => parseSaveLocation(entry, `${field}.locations[${index}]`)),
  };
}

export function parseSaveScope(value: unknown, field = 'scope'): SaveScope {
  const object = record(value, field);
  return {
    installationId: parseId(object.installationId, `${field}.installationId`),
    ...(object.manual == null ? {} : { manual: text(object.manual, `${field}.manual`) }),
    ...(object.nativeDocuments == null ? {} : { nativeDocuments: text(object.nativeDocuments, `${field}.nativeDocuments`) }),
    ...(object.prefixDocuments == null ? {} : { prefixDocuments: text(object.prefixDocuments, `${field}.prefixDocuments`) }),
    profileId: parseId(object.profileId, `${field}.profileId`),
    store: parseSaveStore(object.store, `${field}.store`),
  };
}

export function parseSaveStore(value: unknown, field = 'saveStore'): SaveStore {
  return oneOf(value, SAVE_STORES, field);
}

export function parseScanIssueKind(value: unknown, field = 'scanIssueKind'): ScanIssueKind {
  return oneOf(value, SCAN_ISSUE_KINDS, field);
}

export function parseSlot(value: unknown, field = 'slot'): Slot {
  return oneOf(value, RETAINED_SLOTS, field);
}

export function parseSnapshot(value: unknown, field = 'snapshot'): Snapshot {
  const object = record(value, field);
  return {
    id: parseId(object.id, `${field}.id`),
    members: list(object.members, `${field}.members`).map((entry, index) => parseMember(entry, `${field}.members[${index}]`)),
    revision: parseRevision(object.revision, `${field}.revision`),
  };
}

export function parseSupportClearResult(value: unknown, field = 'clearResult'): SupportClearResult {
  const object = record(value, field);
  return {
    removed: integer(object.removed, `${field}.removed`),
    retained: integer(object.retained, `${field}.retained`),
  };
}

export function parseSupportExportApplyRequest(value: unknown, field = 'supportExportApplyRequest'): SupportExportApplyRequest {
  const object = record(value, field);
  return {
    planId: text(object.planId, `${field}.planId`),
  };
}

export function parseSupportExportHistory(value: unknown, field = 'exportHistory'): SupportExportHistory {
  const object = record(value, field);
  return {
    entries: list(object.entries, `${field}.entries`).map((entry, index) => parseSupportExportHistoryEntry(entry, `${field}.entries[${index}]`)),
  };
}

export function parseSupportExportHistoryEntry(value: unknown, field = 'exportHistoryEntry'): SupportExportHistoryEntry {
  const object = record(value, field);
  return {
    bytes: integer(object.bytes, `${field}.bytes`),
    destination: text(object.destination, `${field}.destination`),
    planId: parseId(object.planId, `${field}.planId`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
    snapshotId: parseId(object.snapshotId, `${field}.snapshotId`),
    state: parseSupportExportState(object.state, `${field}.state`),
  };
}

export function parseSupportExportPreview(value: unknown, field = 'exportPreview'): SupportExportPreview {
  const object = record(value, field);
  return {
    bytes: integer(object.bytes, `${field}.bytes`),
    destination: text(object.destination, `${field}.destination`),
    planId: parseId(object.planId, `${field}.planId`),
    replaces: bool(object.replaces, `${field}.replaces`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
    snapshotId: parseId(object.snapshotId, `${field}.snapshotId`),
  };
}

export function parseSupportExportPreviewRequest(value: unknown, field = 'supportExportPreviewRequest'): SupportExportPreviewRequest {
  const object = record(value, field);
  return {
    destination: text(object.destination, `${field}.destination`),
    snapshotId: text(object.snapshotId, `${field}.snapshotId`),
  };
}

export function parseSupportExportState(value: unknown, field = 'supportExportState'): SupportExportState {
  return oneOf(value, SUPPORT_EXPORT_STATES, field);
}

export function parseSupportExported(value: unknown, field = 'exported'): SupportExported {
  const object = record(value, field);
  return {
    bytes: integer(object.bytes, `${field}.bytes`),
    destination: text(object.destination, `${field}.destination`),
    planId: parseId(object.planId, `${field}.planId`),
    sha256: parseSha256(object.sha256, `${field}.sha256`),
    snapshotId: parseId(object.snapshotId, `${field}.snapshotId`),
  };
}

export function parseSupportFacts(value: unknown, field = 'facts'): SupportFacts {
  const object = record(value, field);
  return {
    ...(object.appVersion == null ? {} : { appVersion: text(object.appVersion, `${field}.appVersion`) }),
    ...(object.arch == null ? {} : { arch: text(object.arch, `${field}.arch`) }),
    enabledMods: integer(object.enabledMods, `${field}.enabledMods`),
    installations: integer(object.installations, `${field}.installations`),
    mods: integer(object.mods, `${field}.mods`),
    ...(object.os == null ? {} : { os: text(object.os, `${field}.os`) }),
    pendingOperation: bool(object.pendingOperation, `${field}.pendingOperation`),
    profiles: integer(object.profiles, `${field}.profiles`),
    rootRole: text(object.rootRole, `${field}.rootRole`),
    unresolvedLaunches: integer(object.unresolvedLaunches, `${field}.unresolvedLaunches`),
  };
}

export function parseSupportLogTail(value: unknown, field = 'log'): SupportLogTail {
  const object = record(value, field);
  return {
    omittedBytes: integer(object.omittedBytes, `${field}.omittedBytes`),
    source: oneOf(object.source, SUPPORT_LOG_SOURCES, `${field}.source`),
    tailBytes: integer(object.tailBytes, `${field}.tailBytes`),
    truncated: bool(object.truncated, `${field}.truncated`),
  };
}

export function parseSupportSnapshot(value: unknown, field = 'snapshot'): SupportSnapshot {
  const object = record(value, field);
  return {
    bytes: integer(object.bytes, `${field}.bytes`),
    facts: parseSupportFacts(object.facts, `${field}.facts`),
    log: parseSupportLogTail(object.log, `${field}.log`),
    redactions: integer(object.redactions, `${field}.redactions`),
    snapshotId: parseId(object.snapshotId, `${field}.snapshotId`),
    text: text(object.text, `${field}.text`),
  };
}

export function parseTarget(value: unknown, field = 'target'): Target {
  const object = record(value, field);
  return {
    path: text(object.path, `${field}.path`),
    role: parseFileTargetRole(object.role, `${field}.role`),
  };
}

export function parseUnresolvedLaunch(value: unknown, field = 'unresolvedLaunch'): UnresolvedLaunch {
  const object = record(value, field);
  return {
    cleanup: oneOf(object.cleanup, CLEANUP_STATES, `${field}.cleanup`),
    launch: oneOf(object.launch, LAUNCH_STATES, `${field}.launch`),
    launchId: parseId(object.launchId, `${field}.launchId`),
  };
}

export function parseWorkspaceStatus(value: unknown, field = 'status'): WorkspaceStatus {
  const object = record(value, field);
  for (const key of ["activeGenerationId", "activeProfileId", "deployment", "installation", "pending", "profile"]) {
    if (!(key in object)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  return {
    activeGenerationId: object.activeGenerationId == null ? null : parseId(object.activeGenerationId, `${field}.activeGenerationId`),
    activeProfileId: object.activeProfileId == null ? null : parseId(object.activeProfileId, `${field}.activeProfileId`),
    availability: parseAvailabilitySet(object.availability, `${field}.availability`),
    catalogueIssues: object.catalogueIssues == null ? [] : list(object.catalogueIssues, `${field}.catalogueIssues`).map((entry, index) => parseCatalogueIssue(entry, `${field}.catalogueIssues[${index}]`)),
    deployment: object.deployment == null ? null : parseDeploymentInfo(object.deployment, `${field}.deployment`),
    installation: object.installation == null ? null : parseInstallation(object.installation, `${field}.installation`),
    modes: parseModeMatrix(object.modes, `${field}.modes`),
    pending: object.pending == null ? null : parseOperation(object.pending, `${field}.pending`),
    pendingTransfers: list(object.pendingTransfers, `${field}.pendingTransfers`).map((entry, index) => parsePendingProfileTransfer(entry, `${field}.pendingTransfers[${index}]`)),
    profile: object.profile == null ? null : parseSnapshot(object.profile, `${field}.profile`),
    profileError: object.profileError == null ? null : parseProfileError(object.profileError, `${field}.profileError`),
    reconciliation: parseReconciliation(object.reconciliation, `${field}.reconciliation`),
    unresolvedLaunches: list(object.unresolvedLaunches, `${field}.unresolvedLaunches`).map((entry, index) => parseUnresolvedLaunch(entry, `${field}.unresolvedLaunches[${index}]`)),
  };
}

export function parseRecover(value: unknown, field = 'recover'): Operation | null {
  if (value === null) {
    return null;
  }
  return parseOperation(value, field);
}

export function parseGameCatalog(value: unknown, field = 'games'): GameCapabilities[] {
  return list(value, field).map((entry, index) =>
    parseGameCapabilities(entry, `${field}[${index}]`),
  );
}

export function parseCatalogueIssues(value: unknown, field = 'catalogueIssues'): CatalogueIssue[] {
  return list(value, field).map((entry, index) =>
    parseCatalogueIssue(entry, `${field}[${index}]`),
  );
}

export function parseUnresolvedLaunches(value: unknown, field = 'unresolvedLaunches'): UnresolvedLaunch[] {
  return list(value, field).map((entry, index) =>
    parseUnresolvedLaunch(entry, `${field}[${index}]`),
  );
}
export {
  parseAvailability,
  parseDecimal,
  parseDetail,
  parseEnvelope,
  parseFolderChoice,
  parseId,
  parseReconciliation,
  parseRevision,
  parseSelection,
  parseSupportDestination,
  parseWireError,
} from './wire.special';
