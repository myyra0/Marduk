// Generated from fixtures/wire.schema.json; do not edit by hand.
// Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.

export type AddLaunchTool = {
  executable: string;
  installationId: string;
  name: string;
};
export type ArchivePreview = {
  archive: Target;
  entries: ArchivePreviewEntry[];
  format: ArchivePreviewFormat;
  selected: ArchivePreviewEntry;
  totalBytes: number;
  version?: number | null;
};
export type ArchivePreviewEntry = {
  entry: string;
  len: number;
};
export type ArchivePreviewFormat = "bsa" | "ba2_general" | "ba2_texture" | "zip" | "seven_z" | "rar" | "tar" | "tar_gz" | "tar_bz2" | "tar_xz";
export type ArchiveView = {
  installationId: string;
  profileId: string;
  rows: GameArchiveRow[];
};
export type Availability = {
  available: boolean;
  blocker?: WireError | null;
};
export type AvailabilitySet = {
  deploy: Availability;
  import: Availability;
  restore: Availability;
  target: Availability;
};
export type CaptureView = {
  path: string;
  phase: string;
  retained?: string | null;
  role: FileTargetRole;
};
export type CatalogueIssue = {
  file: string;
  reason: string;
};
export type Code = "InvalidRequest" | "InvalidName" | "InvalidOrder" | "MissingPrerequisite" | "StalePlan" | "MemberNotFound" | "Busy" | "UnknownImport" | "ImportNotPrepared" | "StageChanged" | "StageUnavailable" | "Storage" | "UnsupportedCatalog" | "InvalidContainer" | "UnsupportedContainer" | "DuplicateRawName" | "UnsupportedEntry" | "UnsafeName" | "ConflictingNames" | "LimitExceeded" | "CorruptEntry" | "MissingEntry" | "InvalidPath" | "UnsupportedInstaller" | "MissingInput" | "StaleDraft" | "OptionUnavailable" | "TargetCollision" | "TargetUnavailable" | "UnsupportedTarget" | "ActiveDeployment" | "RecoveryConflict" | "UnknownOperation" | "NoActiveDeployment" | "LaunchFailed" | "ToolFailed" | "Io" | "InvalidProfileFile" | "ProfileLocked" | "ProfileInUse";
export type ConfigBindReview = {
  bytes: number;
  label: string;
  planId: string;
};
export type ConfigProjectCounts = {
  content: number;
  data: number;
  fallbackArchives: number;
  groundcover: number;
};
export type ConfigProjectReview = {
  counts: ConfigProjectCounts;
  planId: string;
};
export type ContentEditApplied = {
  items: ContentEditItem[];
  scope: FileIndexScope;
};
export type ContentEditDisposition = {
  kind: "would_edit";
} | {
  kind: "skipped";
  reason: ContentEditSkip;
};
export type ContentEditItem = {
  disposition: ContentEditDisposition;
  plugin: string;
};
export type ContentEditPreview = {
  items: ContentEditItem[];
  planId: string;
  scope: FileIndexScope;
};
export type ContentEditSkip = "unsupported_flag" | "content_owner" | "not_plugin" | "already_light" | "already_regular" | "unreadable_header" | "eligibility_unavailable" | "shared";
export type DeploymentInfo = {
  owner: string;
};
export type Detail = {
  index: number;
} | {
  first: number;
  second: number;
} | {
  kind: LimitKind;
} | {
  reason: Reason;
};
export type Direction = "forward" | "undo";
export type Discarded = {
  discarded: boolean;
};
export type ExternalLaunchReview = {
  argv: string[];
  cwd: string;
  encoding: string;
  planId: string;
};
export type FileBlacklistKind = "deployment" | "conflict_warning";
export type FileBlacklistMatch = "file" | "folder";
export type FileIndexRequest = {
  installationId: string;
  profileId: string;
};
export type FileIndexRow = {
  candidates: FileOrigin[];
  target: Target;
  warningSuppressed?: boolean;
  winner: FileOrigin;
};
export type FileIndexScope = {
  indexId: string;
  installationId: string;
  profileId: string;
  revision: string;
};
export type FileIndexView = {
  invalidRules?: InvalidFileRule[];
  loose: FileIndexRow[];
  packed: FileIndexRow[];
  requirements: FileRequirement[];
  scope: FileIndexScope;
};
export type FileMap = {
  files: FileMapRow[];
  revision: string;
};
export type FileMapExport = {
  path: string;
};
export type FileMapExportRequest = {
  outputDir?: string | null;
  scope: FileIndexScope;
};
export type FileMapRow = {
  target: Target;
  winner: FileOrigin;
};
export type FileMutation = {
  expectedSha256: string;
  kind: "replace";
  origin: ModFile;
  replacement: number[];
} | {
  excluded: boolean;
  kind: "set_exclusion";
  origin: ModFile;
} | {
  kind: "set_override";
  origin?: ModFile | null;
  target: Target;
} | {
  enabled: boolean;
  kind: "set_blacklist";
  matches: FileBlacklistMatch;
  rule: FileBlacklistKind;
  target: Target;
};
export type FileMutationApplied = {
  scope: FileIndexScope;
};
export type FileMutationApplyRequest = {
  installationId: string;
  planId: string;
};
export type FileMutationPreview = {
  changes: FileMutation[];
  planId: string;
  scope: FileIndexScope;
};
export type FileMutationPreviewRequest = {
  changes: FileMutation[];
  scope: FileIndexScope;
};
export type FileOrigin = {
  kind: "mod";
  memberId: string;
  modId: string;
  source: string;
} | {
  archive: Target;
  entry: string;
  kind: "archive";
  memberId: string;
  modId: string;
} | {
  kind: "captured_output";
  profileId: string;
  source: string;
};
export type FilePreview = {
  content: FilePreviewContent;
  generation: number;
  origin: FileOrigin;
  scope: FileIndexScope;
};
export type FilePreviewContent = {
  kind: "text";
  text: string;
} | {
  archive: ArchivePreview;
  kind: "archive";
} | {
  bytes: string;
  height: number;
  kind: "image";
  mime: string;
  width: number;
} | {
  kind: "unavailable";
  reason: FilePreviewReason;
};
export type FilePreviewReason = {
  reason: "unsupported_format";
} | {
  reason: "wrong_member";
} | {
  reason: "missing";
} | {
  reason: "corrupt";
} | {
  limit: number;
  observed: number;
  reason: "text_too_large";
} | {
  kind: LimitKind;
  reason: "limit_exceeded";
} | {
  height: number;
  reason: "image_too_large";
  width: number;
};
export type FilePreviewRequest = {
  generation: number;
  origin: FileOrigin;
  scope: FileIndexScope;
};
export type FileRequirement = {
  ownerModId: string;
  requiredModId: string;
  satisfied: boolean;
  warning: boolean;
};
export type FileTargetRole = "data" | "game_root" | "user_data" | "plugin_settings" | "game_ini";
export type GameArchiveKind = "bsa" | "bsa_ba2" | "none" | "ba2";
export type GameArchiveRow = {
  name: string;
  owner: string;
  reason: string;
  state: GameArchiveState;
};
export type GameArchiveState = "active" | "inactive" | "unknown";
export type GameCapabilities = {
  archive: GameArchiveKind;
  availability: GameCatalogAvailability;
  deploy: GameDeployKind;
  displayName: string;
  key: string;
  launch: GameLaunchKind;
  plugin: GamePluginKind;
  save: GameSaveKind;
  settings: GameSettingsKind;
  source: "builtin" | "user";
};
export type GameCatalogAvailability = "not_evaluated";
export type GameConfigStatus = {
  configLabel?: string | null;
  installationId?: string | null;
  profileId?: string | null;
  programLabel?: string | null;
};
export type GameDeployKind = "files" | "config" | "none";
export type GameLaunchKind = "in_root" | "external_program" | "none";
export type GamePluginKind = "plugins_txt" | "content_list" | "none";
export type GameSaveKind = "documents" | "game_relative" | "none";
export type GameSettingsKind = "ini" | "config_file" | "none";
export type GameStarted = {
  pid: number;
};
export type GroundcoverEditRequest = {
  at?: string | null;
  classified: boolean;
  names: string[];
  profileId: string;
};
export type GroundcoverPanel = {
  eligible: string[];
  selection: GroundcoverView;
};
export type GroundcoverView = {
  at?: string | null;
  plugins: string[];
  profileId: string;
};
export type GroupApplyRequest = {
  installationId: string;
  planId: string;
};
export type GroupChange = {
  kind: "create";
  members: string[];
  name: string;
} | {
  kind: "edit";
  profileId: string;
  spec?: GroupSpecView | null;
};
export type GroupCounts = {
  effectiveRows: number;
  excludedRows: number;
  missingOwners: number;
};
export type GroupEffectiveRow = {
  modId: string;
  name: string;
  owner: GroupRowOwner;
  ownerName: string;
  status: GroupRowStatus;
};
export type GroupFileWinner = {
  owner: GroupRowOwner;
  path: string;
  role: FileTargetRole;
};
export type GroupPreview = {
  counts: GroupCounts;
  planId: string;
  rows: GroupEffectiveRow[];
  spec: GroupSpecView;
  winners: GroupFileWinner[];
};
export type GroupPreviewRequest = {
  change: GroupChange;
  installationId: string;
};
export type GroupPublished = {
  groupAt: string;
  profile: ProfileHeader;
  spec: GroupSpecView;
};
export type GroupRowOwner = {
  memberId: string;
  profileId: string;
};
export type GroupRowStatus = "active" | "disabled" | "missing";
export type GroupSpecView = {
  exclusions: GroupRowOwner[];
  members: string[];
};
export type ImportTarget = {
  kind: "append";
  name: string;
} | {
  kind: "replace";
  memberId: string;
};
export type Installation = {
  id: string;
  label: string;
};
export type InstallationCandidate = {
  gameKey: string;
  label: string;
  selectionId: string;
};
export type InstallationIssue = {
  kind: ScanIssueKind;
  label: string;
};
export type InstallationScan = {
  candidates: InstallationCandidate[];
  issues: InstallationIssue[];
};
export type InstallerApply = {
  at: string;
  children: InstallerChildResult[];
  planId: string;
  profileId: string;
};
export type InstallerCardinality = "any" | "all" | "exactly_one" | "at_most_one" | "at_least_one";
export type InstallerChildOutcome = {
  importId: string;
  memberId: string;
  modId: string;
  revision: string;
  status: "complete";
} | {
  importId: string;
  memberId: string;
  modId: string;
  revision: string;
  status: "target_committed_source_pending";
} | {
  error: WireError;
  importId?: string | null;
  status: "failed";
} | {
  status: "unstarted";
};
export type InstallerChildResult = {
  index: number;
  outcome: InstallerChildOutcome;
  target: ImportTarget;
};
export type InstallerChildView = {
  files: string[];
  index: number;
  label: string;
};
export type InstallerClosed = {
  closed: boolean;
};
export type InstallerFormat = "fomod" | "bain" | "bundle" | "multi_mod";
export type InstallerGroup = {
  cardinality: InstallerCardinality;
  label: string;
  options: InstallerOption[];
};
export type InstallerOption = {
  enabled: boolean;
  id: InstallerOptionId;
  label: string;
  preview?: InstallerPreviewImage | null;
  required: boolean;
  selected: boolean;
  state: InstallerOptionState;
};
export type InstallerOptionId = {
  group: number;
  option: number;
  step: number;
};
export type InstallerOptionState = "required" | "recommended" | "optional" | "not_usable" | "could_be_usable";
export type InstallerPreview = {
  at: string;
  children: InstallerPreviewChild[];
  expectedRevision: string;
  planId: string;
  profileId: string;
  sessionId: string;
};
export type InstallerPreviewChild = {
  files: InstallerPreviewFile[];
  index: number;
  target: ImportTarget;
};
export type InstallerPreviewFile = {
  len: number;
  sha256: string;
  source: string;
  target: Target;
};
export type InstallerPreviewImage = {
  data: string;
  kind: "available";
  mediaType: string;
} | {
  kind: "unavailable";
  reason: InstallerPreviewReason;
};
export type InstallerPreviewReason = "missing" | "outside_stage" | "too_large" | "undecodable" | "hidden_option";
export type InstallerSession = {
  at: string;
  children: InstallerChildView[];
  draftId?: string | null;
  format: InstallerFormat;
  profileId: string;
  sessionId: string;
  steps: InstallerStep[];
  violations: InstallerViolation[];
};
export type InstallerStep = {
  groups: InstallerGroup[];
  label: string;
};
export type InstallerViolation = {
  kind: "module_dependency_unsatisfied";
} | {
  kind: "option_unavailable";
  option: InstallerOptionId;
} | {
  available: number;
  group: number;
  kind: "cardinality";
  rule: InstallerCardinality;
  selected: number;
  step: number;
} | {
  kind: "no_outputs";
};
export type InvalidFileRule = {
  origin: ModFile;
  target: Target;
};
export type Kind = "deploy" | "restore";
export type LaunchCleanup = {
  reason?: string | null;
  state: string;
};
export type LaunchDiscard = {
  discarded: boolean;
  launchId: string;
};
export type LaunchExecutable = {
  arguments?: string[];
  id?: string | null;
  kind: "game" | "tool";
  path: string;
};
export type LaunchIntent = {
  dataRoot: string;
  executable: LaunchExecutable;
  gameRoot: string;
  launchId: string;
  mode: string;
  outputDirectory: string;
  profileId: string;
  revision: string;
  settings: LaunchSetting[];
  workingDirectory: string;
};
export type LaunchProcess = {
  pid?: number | null;
  startedAt?: string | null;
  state: string;
};
export type LaunchRecord = {
  cleanup: LaunchCleanup;
  launch: LaunchProcess;
  launchId: string;
  outputDirectory: string;
};
export type LaunchSetting = {
  role: string;
  source: string;
  view: string;
};
export type LaunchTool = {
  bundled: boolean;
  executable: string;
  id: string;
  name: string;
};
export type LightFlagReviewRequest = {
  enabled: boolean;
  names: string[];
  scope: FileIndexScope;
};
export type LimitKind = "ArchiveBytes" | "DirectoryBytes" | "Entries" | "FileBytes" | "TotalBytes" | "DecoderMemory" | "ImageBytes" | "PreviewBytes";
export type ListedInstallation = {
  gameKey: string;
  id: string;
  label: string;
  revision: string;
  selected: boolean;
  settings: Availability;
  target: Availability;
};
export type Member = {
  displayName: string;
  enabled: boolean;
  id: string;
  modId: string;
};
export type ModFile = {
  memberId: string;
  modId: string;
  source: string;
};
export type ModeMatrix = {
  managed?: string | null;
  physical?: string | null;
};
export type Op = "setup" | "status" | "games" | "scan_installations" | "list_installations" | "select_installation" | "game_reconfigure_preview" | "game_reconfigure_apply" | "import_preview" | "import_apply" | "reinstall_preview" | "import_discard" | "order" | "list_profiles" | "profile_view" | "select_profile" | "create_profile" | "copy_profile" | "edit_profile" | "remove_profile" | "edit_modlist" | "group_preview" | "group_apply" | "profile_transfer_preview" | "profile_transfer_apply" | "plugin_view" | "plugin_edit" | "light_flags_preview" | "light_flags_apply" | "groundcover_view" | "groundcover_edit" | "archive_view" | "file_index" | "file_map_export" | "file_mutation_preview" | "file_mutation_apply" | "file_preview" | "deploy_preview" | "deploy_apply" | "restore" | "recover" | "operation" | "launch_preview" | "launch_apply" | "launch_status" | "launch_list" | "launch_cleanup" | "launch_discard" | "launch_tools" | "launch_tool_add" | "output_list" | "output_promote_preview" | "output_promote_apply" | "overwrite_list" | "overwrite_change_preview" | "overwrite_change_apply" | "tool_preview" | "tool_apply" | "local_wizard_preview" | "local_wizard_apply" | "open_folder" | "installer_open" | "installer_get" | "installer_update" | "installer_resume" | "installer_preview" | "installer_apply" | "installer_close" | "save_locations" | "save_entries" | "save_change_preview" | "save_change_apply" | "support_snapshot" | "support_export_preview" | "support_export_apply" | "support_exports" | "support_clear";
export type Opened = {
  opened: boolean;
};
export type Operation = {
  blocker?: WireError | null;
  captures?: CaptureView[];
  generationId?: string | null;
  id: string;
  kind: Kind;
  phase: string;
  retained: Retained[];
  retainedFiles?: RetainedFile[];
};
export type OutputEntry = {
  identity: string;
  launchId: string;
  len: number;
  path: string;
  profileId: string;
  role: FileTargetRole;
  sha256: string;
};
export type OutputPromoteTarget = {
  kind: "existing";
  memberId: string;
} | {
  kind: "new";
  name: string;
};
export type OverwriteAction = {
  kind: "move";
  target: OutputPromoteTarget;
} | {
  kind: "delete";
};
export type OverwriteApplied = {
  entries: OverwriteEntryOutcome[];
  memberId?: string | null;
};
export type OverwriteApplyRequest = {
  installationId: string;
  planId: string;
};
export type OverwriteEntryOutcome = {
  path: string;
  status: SaveCleanupStatus;
};
export type OverwriteListRequest = {
  installationId: string;
  profileId: string;
};
export type OverwritePreview = {
  action: OverwriteAction;
  files: OutputEntry[];
  planId: string;
};
export type OverwritePreviewRequest = {
  action: OverwriteAction;
  at: string;
  files: OutputEntry[];
  installationId: string;
  profileId: string;
};
export type OverwriteView = {
  at: string;
  files: OutputEntry[];
};
export type PendingProfileTransfer = {
  sourceMemberId: string;
  sourceProfileId: string;
  sourceRevision: string;
  targetMemberId: string;
  targetModId: string;
  targetProfileId: string;
};
export type PluginEntry = {
  enabled: boolean;
  implicit: boolean;
  name: string;
};
export type PluginLive = {
  absent: boolean;
  entries: PluginEntry[];
};
export type PluginView = {
  at: string;
  lightFlagEdits?: boolean | null;
  live: PluginLive;
  profile: PluginEntry[];
};
export type Prepared = {
  archiveSha256: string;
  expectedRevision: string;
  files: Target[];
  id: string;
  mapping: string;
  profileId: string;
};
export type Preview = {
  blockers: WireError[];
  files: PreviewFile[];
  id?: string | null;
  ignoredLiveEntries?: string[];
  ini?: PreviewSetting[];
  installationId: string;
  label: string;
  mode: string;
  overwriteFiles?: OutputEntry[];
  plugins?: PreviewSetting | null;
  profileId: string;
  revision: string;
  settings: string;
  userData?: PreviewSetting[];
};
export type PreviewFile = {
  candidates: string[];
  needsBackup: boolean;
  target: Target;
  winner: string;
};
export type PreviewSetting = {
  len: number;
  path: string;
  role: FileTargetRole;
  sha256: string;
};
export type ProfileHeader = {
  at: string;
  hidden: boolean;
  id: string;
  installationId: string;
  isDefault: boolean;
  kind?: ProfileKind | null;
  locked: boolean;
  name: string;
};
export type ProfileKind = "profile" | "group";
export type ProfileMoveMethod = "link" | "copy";
export type ProfileRow = {
  enabled?: boolean | null;
  kind: ProfileRowKind;
  locked?: boolean | null;
  memberId: string;
  modId?: string | null;
  name: string;
  notes?: string | null;
  properties?: Record<string, string> | null;
  url?: string | null;
};
export type ProfileRowKind = "mod" | "separator";
export type ProfileTransferApplyAction = {
  kind: "apply";
  planId: string;
  transfer: ProfileTransferScope;
} | {
  kind: "finish";
  pending: PendingProfileTransfer;
};
export type ProfileTransferApplyRequest = {
  action: ProfileTransferApplyAction;
  installationId: string;
};
export type ProfileTransferKind = {
  kind: "link";
} | {
  kind: "copy";
} | {
  kind: "move";
  method: ProfileMoveMethod;
};
export type ProfileTransferOutcome = {
  outcome: "complete";
  target: ProfileView;
} | {
  outcome: "target_committed_source_pending";
  pending: PendingProfileTransfer;
};
export type ProfileTransferPreview = {
  beforeMemberName?: string | null;
  installationId: string;
  planId: string;
  sourceModId: string;
  sourceProfileName: string;
  targetProfileName: string;
  transfer: ProfileTransferScope;
};
export type ProfileTransferPreviewRequest = {
  installationId: string;
  transfer: ProfileTransferScope;
};
export type ProfileTransferScope = {
  action: ProfileTransferKind;
  beforeMemberId?: string | null;
  sourceMemberId: string;
  sourceProfileId: string;
  targetProfileId: string;
};
export type ProfileView = {
  modlistAt: string;
  profile: ProfileHeader;
  rows: ProfileRow[];
};
export type Progress = {
  completed?: number | null;
  operationId: string;
  phase: string;
  sequence: string;
  total?: number | null;
};
export type QuarantinedLeftover = {
  id: string;
  reason: string;
};
export type Reason = "MissingParent" | "AmbiguousName" | "OutsideBoundary" | "ObjectKind" | "Metadata" | "Sharing" | "Configuration";
export type Reconciliation = {
  quarantined: QuarantinedLeftover[];
  quarantinedCount: number;
  reclaimed: string[];
};
export type ReconfigureDestination = {
  kind: "rebind";
  selectionId: string;
} | {
  kind: "relocate";
  selectionId: string;
} | {
  kind: "replace";
  selectionId: string;
};
export type ReconfigureKind = "rebind" | "relocate" | "replace";
export type ReconfigureManifest = {
  bytes: number;
  files: number;
  sha256: string;
};
export type ReconfigurePreview = {
  at: string;
  currentLabel: string;
  destinationLabel: string;
  gameKey: string;
  id: string;
  installationId: string;
  kind: ReconfigureKind;
  manifest?: ReconfigureManifest | null;
  sourceKept: boolean;
};
export type ReconfigureResult = {
  at: string;
  installationId: string;
  kind: ReconfigureKind;
  label: string;
  manifest?: ReconfigureManifest | null;
  sourceKept: boolean;
};
export type RemovedProfile = {
  removedProfileId: string;
  selectedProfileId: string;
};
export type RestoreResult = {
  operation: Operation;
  outcome: "operation";
} | {
  code: Code;
  outcome: "noActiveDeployment";
};
export type Retained = {
  direction: Direction;
  operationId: string;
  ordinal: number;
  slot: Slot;
};
export type RetainedFile = {
  direction: Direction;
  operationId: string;
  ordinal: number;
  path: string;
  role: FileTargetRole;
  slot: Slot;
};
export type SaveAvailability = "available" | "missing" | "unavailable";
export type SaveChange = {
  destination?: string | null;
  kind: SaveChangeKind;
  source: SaveEntryRef;
};
export type SaveChangeApplied = {
  entries: SaveChangeOutcome[];
  installationId: string;
  profileId: string;
};
export type SaveChangeApplyRequest = {
  installationId: string;
  planId: string;
};
export type SaveChangeKind = "copy" | "move" | "remove";
export type SaveChangeOutcome = {
  destination?: string | null;
  kind: SaveChangeKind;
  reason?: SaveCleanupReason | null;
  source: SaveEntryRef;
  status: SaveCleanupStatus;
};
export type SaveChangePreview = {
  changes: SaveChange[];
  installationId: string;
  planId: string;
  profileId: string;
};
export type SaveChangePreviewRequest = {
  changes: SaveChange[];
  scope: SaveScope;
};
export type SaveCleanupReason = "source_changed" | "cleanup_failed" | "target_unavailable";
export type SaveCleanupStatus = "applied" | "cleanup_pending";
export type SaveEntriesRequest = {
  location: string;
  scope: SaveScope;
};
export type SaveEntriesView = {
  availability: SaveAvailability;
  entries: SaveEntry[];
  location: string;
};
export type SaveEntry = {
  relative: string;
  revision: string;
};
export type SaveEntryRef = {
  location: string;
  relative: string;
  revision: string;
};
export type SaveLocation = {
  availability: SaveAvailability;
  id: string;
  kind: SaveLocationKind;
  path: string;
  revision: string;
};
export type SaveLocationKind = "native" | "prefix" | "manual" | "profile";
export type SaveLocationsView = {
  locations: SaveLocation[];
};
export type SaveScope = {
  installationId: string;
  manual?: string | null;
  nativeDocuments?: string | null;
  prefixDocuments?: string | null;
  profileId: string;
  store: SaveStore;
};
export type SaveStore = "steam" | "gog" | "epic" | "xbox" | "manual";
export type ScanIssueKind = "unreadable" | "invalid_metadata";
export type Selection = {
  label: string;
  selectionId: string;
};
export type Slot = "original" | "step" | "displaced" | "stage" | "alternate";
export type Snapshot = {
  id: string;
  members: Member[];
  revision: string;
};
export type SupportClearResult = {
  removed: number;
  retained: number;
};
export type SupportExportApplyRequest = {
  planId: string;
};
export type SupportExportHistory = {
  entries: SupportExportHistoryEntry[];
};
export type SupportExportHistoryEntry = {
  bytes: number;
  destination: string;
  planId: string;
  sha256: string;
  snapshotId: string;
  state: SupportExportState;
};
export type SupportExportPreview = {
  bytes: number;
  destination: string;
  planId: string;
  replaces: boolean;
  sha256: string;
  snapshotId: string;
};
export type SupportExportPreviewRequest = {
  destination: string;
  snapshotId: string;
};
export type SupportExportState = "reviewed" | "attempted" | "published" | "refused";
export type SupportExported = {
  bytes: number;
  destination: string;
  planId: string;
  sha256: string;
  snapshotId: string;
};
export type SupportFacts = {
  appVersion?: string | null;
  arch?: string | null;
  enabledMods: number;
  installations: number;
  mods: number;
  os?: string | null;
  pendingOperation: boolean;
  profiles: number;
  rootRole: string;
  unresolvedLaunches: number;
};
export type SupportLogTail = {
  omittedBytes: number;
  source: string;
  tailBytes: number;
  truncated: boolean;
};
export type SupportSnapshot = {
  bytes: number;
  facts: SupportFacts;
  log: SupportLogTail;
  redactions: number;
  snapshotId: string;
  text: string;
};
export type Target = {
  path: string;
  role: FileTargetRole;
};
export type UnresolvedLaunch = {
  cleanup: string;
  launch: string;
  launchId: string;
};
export type WireError = {
  code: Code;
  detail?: Detail | null;
  message?: string | null;
};
export type WorkspaceStatus = {
  activeGenerationId?: string | null;
  activeProfileId?: string | null;
  availability: AvailabilitySet;
  catalogueIssues: CatalogueIssue[];
  deployment?: DeploymentInfo | null;
  installation?: Installation | null;
  modes: ModeMatrix;
  pending?: Operation | null;
  pendingTransfers: PendingProfileTransfer[];
  profile?: Snapshot | null;
  profileError?: WireError | null;
  reconciliation: Reconciliation;
  unresolvedLaunches: UnresolvedLaunch[];
};
