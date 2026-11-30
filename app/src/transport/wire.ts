/**
 * Runtime mirrors of the frozen Rust client wire types.
 *
 * Every value crosses the boundary as JSON produced by `marduk-workspace`.
 * IDs and revisions stay decimal strings: parsing uses BigInt for range checks
 * only and always returns the original text, so values above `2^53` survive.
 * Unknown shapes are refused instead of being coerced.
 */

export const CODES = [
  'InvalidRequest',
  'InvalidName',
  'InvalidOrder',
  'MissingPrerequisite',
  'StalePlan',
  'MemberNotFound',
  'Busy',
  'UnknownImport',
  'ImportNotPrepared',
  'StageChanged',
  'StageUnavailable',
  'Storage',
  'UnsupportedCatalog',
  'InvalidContainer',
  'UnsupportedContainer',
  'DuplicateRawName',
  'UnsupportedEntry',
  'UnsafeName',
  'ConflictingNames',
  'LimitExceeded',
  'CorruptEntry',
  'MissingEntry',
  'InvalidPath',
  'UnsupportedInstaller',
  'MissingInput',
  'StaleDraft',
  'OptionUnavailable',
  'TargetCollision',
  'TargetUnavailable',
  'UnsupportedTarget',
  'ActiveDeployment',
  'RecoveryConflict',
  'UnknownOperation',
  'NoActiveDeployment',
  'LaunchFailed',
  'ToolFailed',
  'Io',
  'InvalidProfileFile',
  'ProfileLocked',
  'ProfileInUse',
] as const;

export type Code = (typeof CODES)[number];

export const LIMIT_KINDS = [
  'ArchiveBytes',
  'DirectoryBytes',
  'Entries',
  'FileBytes',
  'TotalBytes',
  'DecoderMemory',
  'ImageBytes',
  'PreviewBytes',
] as const;

export type LimitKind = (typeof LIMIT_KINDS)[number];

export const REASONS = [
  'MissingParent',
  'AmbiguousName',
  'OutsideBoundary',
  'ObjectKind',
  'Metadata',
  'Sharing',
  'Configuration',
] as const;

export type Reason = (typeof REASONS)[number];

export type Detail =
  | { index: number }
  | { first: number; second: number }
  | { kind: LimitKind }
  | { reason: Reason };

export type WireError = { code: Code; detail?: Detail; message?: string };
export type Blocker = WireError;

export type Envelope<T> = { ok: true; result: T } | { ok: false; error: WireError };

export type Id = string;
export type Revision = string;

/**
 * The only physical mode a client may request. Copy is not a mode, and a
 * Windows hardlink route does not exist, so neither token is representable
 * here or accepted by the parser.
 */
export const PHYSICAL_MODES = ['linux_hardlink'] as const;
export type PhysicalMode = (typeof PHYSICAL_MODES)[number];

/**
 * A plan's settings choice. `full` requires verified settings roots; the
 * workspace refusal is surfaced, never retried as `assets_only`.
 */
export const DEPLOY_SETTINGS = ['assets_only', 'full'] as const;
export type DeploySettings = (typeof DEPLOY_SETTINGS)[number];
/** The client requests the same vocabulary the wire accepts. */
export const CLIENT_DEPLOY_SETTINGS: typeof DEPLOY_SETTINGS = DEPLOY_SETTINGS;
export type ClientDeploySettings = (typeof CLIENT_DEPLOY_SETTINGS)[number];

/** The managed-launch route for the platform. */
export const MANAGED_MODES = ['linux_private_view', 'windows_usvfs'] as const;
export type ManagedMode = (typeof MANAGED_MODES)[number];

/** The supported mode matrix for this platform. */
export type ModeMatrix = {
  physical: PhysicalMode | null;
  managed: ManagedMode | null;
};

export function parseModeMatrix(value: unknown, field = 'modes'): ModeMatrix {
  const modes = record(value, field);
  const physical = modes.physical;
  const managed = modes.managed;
  return {
    physical:
      physical === null || physical === undefined
        ? null
        : oneOf(physical, PHYSICAL_MODES, `${field}.physical`),
    managed:
      managed === null || managed === undefined
        ? null
        : oneOf(managed, MANAGED_MODES, `${field}.managed`),
  };
}

/** One declared capability set from the built-in catalogue. */
export const GAME_DEPLOY_KINDS = ['files', 'config', 'none'] as const;
export type GameDeployKind = (typeof GAME_DEPLOY_KINDS)[number];

export const GAME_LAUNCH_KINDS = ['in_root', 'external_program', 'none'] as const;
export type GameLaunchKind = (typeof GAME_LAUNCH_KINDS)[number];

export const GAME_PLUGIN_KINDS = ['plugins_txt', 'content_list', 'none'] as const;
export type GamePluginKind = (typeof GAME_PLUGIN_KINDS)[number];

export const GAME_SETTINGS_KINDS = ['ini', 'config_file', 'none'] as const;
export type GameSettingsKind = (typeof GAME_SETTINGS_KINDS)[number];

export const GAME_SAVE_KINDS = ['documents', 'game_relative', 'none'] as const;
export type GameSaveKind = (typeof GAME_SAVE_KINDS)[number];

export const GAME_ARCHIVE_KINDS = ['bsa', 'bsa_ba2', 'ba2', 'none'] as const;
export type GameArchiveKind = (typeof GAME_ARCHIVE_KINDS)[number];

export const GAME_CATALOG_AVAILABILITIES = ['not_evaluated'] as const;
export type GameCatalogAvailability = (typeof GAME_CATALOG_AVAILABILITIES)[number];

export const GAME_CATALOG_SOURCES = ['builtin', 'user'] as const;
export type GameCatalogSource = (typeof GAME_CATALOG_SOURCES)[number];

/** Declared capabilities only; no installation, path or write authority. */
export type GameCapabilities = {
  key: string;
  displayName: string;
  source: GameCatalogSource;
  deploy: GameDeployKind;
  launch: GameLaunchKind;
  plugin: GamePluginKind;
  settings: GameSettingsKind;
  save: GameSaveKind;
  archive: GameArchiveKind;
  availability: GameCatalogAvailability;
};

/** One refused user catalogue file. Only the file name, never its directory. */
export type CatalogueIssue = { file: string; reason: string };

const GAME_CAPABILITY_FIELDS = [
  'key',
  'displayName',
  'source',
  'deploy',
  'launch',
  'plugin',
  'settings',
  'save',
  'archive',
  'availability',
] as const;

export function parseGameCapabilities(value: unknown, field = 'game'): GameCapabilities {
  const game = record(value, field);
  for (const key of GAME_CAPABILITY_FIELDS) {
    if (!(key in game)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  if (Object.keys(game).length !== GAME_CAPABILITY_FIELDS.length) {
    throw new WireFormatError(`${field}: unexpected keys`);
  }
  return {
    key: text(game.key, `${field}.key`),
    displayName: text(game.displayName, `${field}.displayName`),
    source: oneOf(game.source, GAME_CATALOG_SOURCES, `${field}.source`),
    deploy: oneOf(game.deploy, GAME_DEPLOY_KINDS, `${field}.deploy`),
    launch: oneOf(game.launch, GAME_LAUNCH_KINDS, `${field}.launch`),
    plugin: oneOf(game.plugin, GAME_PLUGIN_KINDS, `${field}.plugin`),
    settings: oneOf(game.settings, GAME_SETTINGS_KINDS, `${field}.settings`),
    save: oneOf(game.save, GAME_SAVE_KINDS, `${field}.save`),
    archive: oneOf(game.archive, GAME_ARCHIVE_KINDS, `${field}.archive`),
    availability: oneOf(
      game.availability,
      GAME_CATALOG_AVAILABILITIES,
      `${field}.availability`,
    ),
  };
}

export function parseGameCatalog(value: unknown, field = 'games'): GameCapabilities[] {
  return list(value, field).map((entry, index) =>
    parseGameCapabilities(entry, `${field}[${index}]`),
  );
}

export function parseCatalogueIssues(value: unknown, field = 'catalogueIssues'): CatalogueIssue[] {
  return list(value, field).map((entry, index) => {
    const issue = record(entry, `${field}[${index}]`);
    return {
      file: text(issue.file, `${field}[${index}].file`),
      reason: text(issue.reason, `${field}[${index}].reason`),
    };
  });
}

export type Member = {
  id: Id;
  modId: Id;
  enabled: boolean;
  displayName: string;
};

/** Members are ordered low priority to high priority. */
export type Snapshot = { id: Id; revision: Revision; members: Member[] };

export type Availability = { available: true } | { available: false; blocker: Blocker };

export type Installation = { id: Id; label: string };

export type Phase =
  | 'preparing'
  | 'prepared'
  | 'applying'
  | 'rolling_back'
  | 'restoring'
  | 'completed'
  | 'rolled_back'
  | 'cancelled';

export const PHASES: readonly Phase[] = [
  'preparing',
  'prepared',
  'applying',
  'rolling_back',
  'restoring',
  'completed',
  'rolled_back',
  'cancelled',
];

export type Retained = {
  operationId: Id;
  ordinal: number;
  direction: 'forward' | 'undo';
  slot: 'original' | 'step' | 'displaced' | 'alternate' | 'stage';
};

export type Operation = {
  id: Id;
  kind: 'deploy' | 'restore';
  phase: Phase;
  generationId: Id | null;
  blocker: Blocker | null;
  retained: Retained[];
};

export type AvailabilitySet = {
  target: Availability;
  import: Availability;
  deploy: Availability;
  restore: Availability;
};

/** Stable reason tokens for a leftover import the catalog refused to reclaim. */
export const QUARANTINE_REASONS = [
  'ownership_missing',
  'stage_changed',
  'stage_unavailable',
  'published',
] as const;

export type QuarantineReason = (typeof QUARANTINE_REASONS)[number];

export type QuarantinedLeftover = { id: Id; reason: QuarantineReason };

/**
 * The one startup reconciliation. It is computed when the workspace opens, so
 * polling status does not repeat it.
 */
export type Reconciliation = {
  reclaimed: Id[];
  quarantined: QuarantinedLeftover[];
  quarantinedCount: number;
};

/**
 * The catalog root the installation's deployment marker records. Present
 * exactly when a marker exists, whether this catalog or another one wrote it.
 */
export type DeploymentInfo = { owner: string };

export type WorkspaceStatus = {
  installation: Installation | null;
  /** The selected profile, or `null` when unconfigured or unreadable. */
  profile: Snapshot | null;
  profileError: WireError | null;
  activeProfileId: Id | null;
  availability: AvailabilitySet;
  modes: ModeMatrix;
  pending: Operation | null;
  activeGenerationId: Id | null;
  /** Recorded launches that are not fully settled and block a reconfiguration. */
  unresolvedLaunches: UnresolvedLaunch[];
  deployment: DeploymentInfo | null;
  reconciliation: Reconciliation;
  /** User catalogue files the workspace refused at open; empty when clear. */
  catalogueIssues: CatalogueIssue[];
  /** Durable Move receipts whose target committed and source is still pending. */
  pendingTransfers: PendingProfileTransfer[];
};

/** One recorded launch a client may discard or clean up by id. */
export type UnresolvedLaunch = {
  launchId: Id;
  launch: LaunchState;
  cleanup: CleanupState;
};

export type Target = { role: 'data'; path: string };

export type Mapping = 'none' | 'data' | 'wrapper' | 'wrapper_data';

export type ImportTarget =
  | { kind: 'append'; name: string }
  | { kind: 'replace'; memberId: Id };

export type Discarded = { discarded: true };

/**
 * A folder the backend may open. Every variant names registered IDs only; no
 * path is representable here.
 */
export type OpenFolderTarget =
  | { kind: 'library' }
  | { kind: 'game'; installationId?: Id }
  | { kind: 'profile'; installationId?: Id; profileId: Id }
  | { kind: 'mod'; modId: Id }
  | { kind: 'settings'; installationId: Id; profileId: Id };

export type Opened = { opened: true };

export type Prepared = {
  id: Id;
  profileId: Id;
  expectedRevision: Revision;
  archiveSha256: string;
  files: Target[];
  mapping: Mapping;
};

export const INSTALLER_FORMATS = ['fomod', 'bain', 'bundle', 'multi_mod'] as const;
export type InstallerFormat = (typeof INSTALLER_FORMATS)[number];

export const INSTALLER_CARDINALITIES = [
  'any',
  'all',
  'exactly_one',
  'at_most_one',
  'at_least_one',
] as const;
export type InstallerCardinality = (typeof INSTALLER_CARDINALITIES)[number];

export const INSTALLER_OPTION_STATES = [
  'required',
  'recommended',
  'optional',
  'not_usable',
  'could_be_usable',
] as const;
export type InstallerOptionState = (typeof INSTALLER_OPTION_STATES)[number];

export const INSTALLER_PREVIEW_REASONS = [
  'missing',
  'outside_stage',
  'too_large',
  'undecodable',
  'hidden_option',
] as const;
export type InstallerPreviewReason = (typeof INSTALLER_PREVIEW_REASONS)[number];

/** Stable document ordinals, never a presentation row. */
export type InstallerOptionId = { step: number; group: number; option: number };

export type InstallerPreviewImage =
  | { kind: 'available'; mediaType: string; data: string }
  | { kind: 'unavailable'; reason: InstallerPreviewReason };

export type InstallerOption = {
  id: InstallerOptionId;
  label: string;
  state: InstallerOptionState;
  selected: boolean;
  enabled: boolean;
  required: boolean;
  preview?: InstallerPreviewImage;
};

export type InstallerGroup = {
  label: string;
  cardinality: InstallerCardinality;
  options: InstallerOption[];
};

export type InstallerStep = { label: string; groups: InstallerGroup[] };

export type InstallerChildView = { index: number; label: string; files: string[] };

export type InstallerViolation =
  | { kind: 'module_dependency_unsatisfied' }
  | { kind: 'option_unavailable'; option: InstallerOptionId }
  | {
      kind: 'cardinality';
      step: number;
      group: number;
      rule: InstallerCardinality;
      selected: number;
      available: number;
    }
  | { kind: 'no_outputs' };

export type InstallerSession = {
  sessionId: Id;
  /** `null` when the route has no durable saved draft (BAIN, bundle). */
  draftId: Id | null;
  profileId: Id;
  /** Opaque draft revision for update, preview and close. */
  at: Revision;
  format: InstallerFormat;
  steps: InstallerStep[];
  children: InstallerChildView[];
  violations: InstallerViolation[];
};

export type InstallerPreviewFile = {
  source: string;
  target: Target;
  sha256: string;
  len: number;
};

export type InstallerPreviewChild = {
  index: number;
  target: ImportTarget;
  files: InstallerPreviewFile[];
};

export type InstallerPreview = {
  planId: Id;
  sessionId: Id;
  profileId: Id;
  at: Revision;
  expectedRevision: Revision;
  children: InstallerPreviewChild[];
};

export type InstallerChildOutcome =
  | {
      status: 'complete';
      importId: Id;
      memberId: Id;
      modId: Id;
      revision: Revision;
    }
  | {
      status: 'target_committed_source_pending';
      importId: Id;
      memberId: Id;
      modId: Id;
      revision: Revision;
    }
  | { status: 'failed'; importId?: Id; error: WireError }
  | { status: 'unstarted' };

export type InstallerChildResult = {
  index: number;
  target: ImportTarget;
  outcome: InstallerChildOutcome;
};

export type InstallerApply = {
  planId: Id;
  profileId: Id;
  at: Revision;
  children: InstallerChildResult[];
};

export type InstallerClosed = { closed: true };

export type PreviewFile = {
  target: { role: 'data' | 'game_root'; path: string };
  winner: Id;
  candidates: Id[];
  needsBackup: boolean;
};

export const PREVIEW_ROLES = ['data', 'plugin_settings', 'game_ini'] as const;

export type PreviewRole = (typeof PREVIEW_ROLES)[number];

/** One settings role a `full` deployment plan writes. */
export type PreviewSetting = {
  role: PreviewRole;
  path: string;
  sha256: string;
  len: number;
};

export type Preview = {
  id: Id | null;
  profileId: Id;
  revision: Revision;
  installationId: Id;
  label: string;
  mode: PhysicalMode;
  settings: DeploySettings;
  files: PreviewFile[];
  /** The reviewed `plugins.txt` role for a `full` plan. */
  plugins?: PreviewSetting;
  /** Reviewed INI roles in deployment order. */
  ini?: PreviewSetting[];
  /** Live comments and implicit plugin lines a `full` plan drops. */
  ignoredLiveEntries?: string[];
  blockers: Blocker[];
};

/**
 * One plugin row from `plugin_view`. `implicit` rows are owned by the game or
 * an injected master list: they are shown but never sent to `plugin_edit`.
 */
export type PluginEntry = {
  name: string;
  enabled: boolean;
  implicit: boolean;
};

export type PluginLive = {
  absent: boolean;
  entries: PluginEntry[];
};

export type PluginView = {
  /** Lowercase SHA-256 of the exact `loadorder.txt` bytes. */
  at: Revision;
  profile: PluginEntry[];
  live: PluginLive;
};

/** One plugin row a `plugin_edit` request may carry. */
export type PluginEditEntry = { name: string; enabled: boolean };

export type RestoreResult =
  | { outcome: 'operation'; operation: Operation }
  | { outcome: 'noActiveDeployment'; code: 'NoActiveDeployment' };

/** Crash reconciliation result: the recorded operation, or nothing pending. */
export type Recover = Operation | null;

export type Selection = { selectionId: Id; label: string };

export const SCAN_ISSUE_KINDS = ['unreadable', 'invalid_metadata'] as const;

export type ScanIssueKind = (typeof SCAN_ISSUE_KINDS)[number];

/** One Steam installation a scan may select. The handle stays opaque. */
export type InstallationCandidate = {
  selectionId: Id;
  gameKey: string;
  label: string;
};

export type InstallationIssue = { label: string; kind: ScanIssueKind };

export type InstallationScan = {
  candidates: InstallationCandidate[];
  issues: InstallationIssue[];
};

/** One registration in the ordered list. `settings` is not write authority. */
export type ListedInstallation = {
  id: Id;
  gameKey: string;
  label: string;
  selected: boolean;
  target: Availability;
  settings: Availability;
  /** Opaque revision of the recorded binding; pass it as `at` to a review. */
  revision: Revision;
};

export const RECONFIGURE_KINDS = ['rebind', 'relocate', 'replace'] as const;
export type ReconfigureKind = (typeof RECONFIGURE_KINDS)[number];

/** The exact reviewed source tree a relocation copies. */
export type ReconfigureManifest = {
  files: number;
  bytes: number;
  sha256: string;
};

/**
 * A desktop review names an opaque picker handle, not a path.
 */
export type ReconfigureDestination =
  | { kind: 'rebind'; selectionId: Id }
  | { kind: 'relocate'; selectionId: Id }
  | { kind: 'replace'; selectionId: Id };

/** The reviewed installation change. Nothing is written before Apply. */
export type ReconfigurePreview = {
  id: Id;
  installationId: Id;
  /** The recorded binding revision this review was made against. */
  at: Revision;
  kind: ReconfigureKind;
  currentLabel: string;
  destinationLabel: string;
  gameKey: string;
  /** Present exactly for a relocation. */
  manifest?: ReconfigureManifest;
  sourceKept: boolean;
};

/** The record after publication, with the revision a later review must use. */
export type ReconfigureResult = {
  installationId: Id;
  at: Revision;
  kind: ReconfigureKind;
  label: string;
  manifest?: ReconfigureManifest;
  sourceKept: boolean;
};

/** A native folder choice; the renderer receives a one-use selection handle. */
export type FolderChoice = Selection;

export type ProfileHeader = {
  id: Id;
  installationId: Id;
  name: string;
  hidden: boolean;
  locked: boolean;
  isDefault: boolean;
  /** The profile document token required for header edits. */
  at: Revision;
  /** Present only when the registered profile carries `group.toml`. */
  kind?: 'profile' | 'group';
};

export const PROFILE_ROW_KINDS = ['mod', 'separator'] as const;

export type ProfileRowKind = (typeof PROFILE_ROW_KINDS)[number];

export type ProfileRow = {
  kind: ProfileRowKind;
  memberId: Id;
  modId?: Id;
  name: string;
  enabled?: boolean;
  notes?: string;
  url?: string;
  properties?: Record<string, string>;
  locked?: boolean;
};

export type ProfileView = {
  profile: ProfileHeader;
  /** The exact modlist token required for `edit_modlist`. */
  modlistAt: Revision;
  rows: ProfileRow[];
};

export type GroupRowOwner = { profileId: Id; memberId: Id };

export type GroupSpecView = { members: Id[]; exclusions: GroupRowOwner[] };

export type GroupChange =
  | { kind: 'create'; name: string; members: Id[] }
  | { kind: 'edit'; profileId: Id; spec?: GroupSpecView };

export type GroupPreviewRequest = { installationId: Id; change: GroupChange };
export type GroupApplyRequest = { installationId: Id; planId: Id };

export type GroupEffectiveRow = {
  owner: GroupRowOwner;
  ownerName: string;
  modId: Id;
  name: string;
  status: 'active' | 'disabled' | 'missing';
};

export type GroupPreview = {
  planId: Id;
  spec: GroupSpecView;
  rows: GroupEffectiveRow[];
  counts: { effectiveRows: number; excludedRows: number; missingOwners: number };
  winners: { role: PreviewRole; path: string; owner: GroupRowOwner }[];
};

export type GroupPublished = { profile: ProfileHeader; groupAt: Revision; spec: GroupSpecView };

export type ProfileTransferKind =
  | { kind: 'link' }
  | { kind: 'copy' }
  | { kind: 'move'; method: 'link' | 'copy' };

export type ProfileTransferScope = {
  sourceProfileId: Id;
  sourceMemberId: Id;
  targetProfileId: Id;
  action: ProfileTransferKind;
  beforeMemberId?: Id;
};

export type ProfileTransferPreviewRequest = { installationId: Id; transfer: ProfileTransferScope };

export type ProfileTransferPreview = ProfileTransferPreviewRequest & {
  planId: Id;
  sourceProfileName: string;
  targetProfileName: string;
  sourceModId: Id;
  beforeMemberName?: string;
};

export type PendingProfileTransfer = {
  sourceProfileId: Id;
  sourceMemberId: Id;
  sourceRevision: Revision;
  targetProfileId: Id;
  targetMemberId: Id;
  targetModId: Id;
};

export type ProfileTransferApplyRequest = {
  installationId: Id;
  action:
    | { kind: 'apply'; planId: Id; transfer: ProfileTransferScope }
    | { kind: 'finish'; pending: PendingProfileTransfer };
};

export type ProfileTransferOutcome =
  | { outcome: 'complete'; target: ProfileView }
  | { outcome: 'target_committed_source_pending'; pending: PendingProfileTransfer };

export type RemovedProfile = {
  removedProfileId: Id;
  selectedProfileId: Id;
};

export type HeaderPatch = { name?: string; hidden?: boolean; locked?: boolean };

export type RowPatch = {
  name?: string;
  enabled?: boolean;
  notes?: string;
  url?: string;
  properties?: Record<string, string>;
};

export type SeparatorPatch = { name?: string; locked?: boolean };

/** Tagged `edit_modlist` request. Field names match the Rust camelCase args. */
export type ModlistEdit =
  | { kind: 'set_member'; memberId: Id; patch: RowPatch }
  | { kind: 'set_enabled'; memberIds: Id[]; enabled: boolean }
  | { kind: 'remove'; memberIds: Id[] }
  | { kind: 'create_empty'; name: string }
  | { kind: 'add_separator'; name: string }
  | { kind: 'set_separator'; memberId: Id; patch: SeparatorPatch }
  | { kind: 'remove_separator'; memberId: Id }
  | { kind: 'reorder'; memberIds: Id[] };

/**
 * Ordered progress hint on the per-operation channel. It is keyed by operation
 * and monotonic sequence, and is never authoritative state.
 */
export type Progress = {
  operationId: Id;
  sequence: Id;
  phase: Phase;
};

export const LAUNCH_STATES = [
  'prepared',
  'running',
  'exited',
  'capture_failed',
  'failed',
] as const;

export type LaunchState = (typeof LAUNCH_STATES)[number];

export const CLEANUP_STATES = ['pending', 'complete', 'blocked'] as const;

export type CleanupState = (typeof CLEANUP_STATES)[number];

export type LaunchExecutable = {
  kind: 'game' | 'tool';
  id?: Id;
  path: string;
};

/** One settings role the reviewed view maps from a source into the view. */
export type LaunchSetting = { role: string; source: string; view: string };

/** The reviewed launch intent. No view exists and no process was started. */
export type LaunchIntent = {
  launchId: Id;
  mode: ManagedMode;
  executable: LaunchExecutable;
  workingDirectory: string;
  gameRoot: string;
  dataRoot: string;
  settings: LaunchSetting[];
  outputDirectory: string;
  profileId: Id;
  revision: Revision;
};

export type LaunchProcess = {
  state: LaunchState;
  pid?: number;
  startedAt?: string;
};

/** Cleanup is reported separately from the launch state. */
export type LaunchCleanup = {
  state: CleanupState;
  reason?: string;
};

export type LaunchRecord = {
  launchId: Id;
  launch: LaunchProcess;
  cleanup: LaunchCleanup;
  outputDirectory: string;
};

export type LaunchDiscard = { launchId: Id; discarded: boolean };

/**
 * Reviewed save roots are located by the caller; the client names the store
 * whose bundled relative roots apply. Roots locate inventory and never
 * authorize a write on their own.
 */
export const SAVE_STORES = ['steam', 'gog', 'epic', 'xbox', 'manual'] as const;
export type SaveStore = (typeof SAVE_STORES)[number];

export const SAVE_LOCATION_KINDS = ['native', 'prefix', 'manual', 'profile'] as const;
export type SaveLocationKind = (typeof SAVE_LOCATION_KINDS)[number];

export const SAVE_AVAILABILITIES = ['available', 'missing', 'unavailable'] as const;
export type SaveAvailability = (typeof SAVE_AVAILABILITIES)[number];

export type SaveScope = {
  installationId: Id;
  profileId: Id;
  store: SaveStore;
  nativeDocuments?: string;
  prefixDocuments?: string;
  /** The user's explicit folder. A read never creates it. */
  manual?: string;
};

export type SaveLocation = {
  /** Opaque location identity. Requests carry this, never `path`. */
  id: string;
  kind: SaveLocationKind;
  path: string;
  availability: SaveAvailability;
  /** Observed directory identity; a change makes a review stale. */
  revision: string;
};

export type SaveLocationsView = { locations: SaveLocation[] };

export type SaveEntriesRequest = { scope: SaveScope; location: string };

export type SaveEntry = {
  /** Exact file name relative to the location. */
  relative: string;
  /** Opaque observed token; a different value means the entry changed. */
  revision: string;
};

export type SaveEntriesView = {
  location: string;
  availability: SaveAvailability;
  entries: SaveEntry[];
};

/** One reviewed child identity inside the enclosing save scope. */
export type SaveEntryRef = {
  location: string;
  relative: string;
  revision: string;
};

export const SAVE_CHANGE_KINDS = ['copy', 'move', 'remove'] as const;
export type SaveChangeKind = (typeof SAVE_CHANGE_KINDS)[number];

/** Copy and Move require a destination location id; Remove refuses one. */
export type SaveChange = {
  kind: SaveChangeKind;
  source: SaveEntryRef;
  destination?: string;
};

export type SaveChangePreviewRequest = { scope: SaveScope; changes: SaveChange[] };

export type SaveChangePreview = {
  installationId: Id;
  profileId: Id;
  planId: Id;
  /** The normalized review, echoing each selected child and destination. */
  changes: SaveChange[];
};

export type SaveChangeApplyRequest = { installationId: Id; planId: Id };

export const SAVE_CLEANUP_STATUSES = ['applied', 'cleanup_pending'] as const;
export type SaveCleanupStatus = (typeof SAVE_CLEANUP_STATUSES)[number];

export const SAVE_CLEANUP_REASONS = [
  'source_changed',
  'cleanup_failed',
  'target_unavailable',
] as const;
export type SaveCleanupReason = (typeof SAVE_CLEANUP_REASONS)[number];

export type SaveChangeOutcome = {
  kind: SaveChangeKind;
  source: SaveEntryRef;
  destination?: string;
  status: SaveCleanupStatus;
  reason?: SaveCleanupReason;
};

export type SaveChangeApplied = {
  installationId: Id;
  profileId: Id;
  entries: SaveChangeOutcome[];
};

/** Allowlisted facts a local support snapshot may disclose. */
export type SupportFacts = {
  appVersion?: string;
  os?: string;
  arch?: string;
  /** The app-owned root role only; a resolved user path never crosses the wire. */
  rootRole: string;
  installations: number;
  profiles: number;
  mods: number;
  enabledMods: number;
  pendingOperation: boolean;
  unresolvedLaunches: number;
};

export const SUPPORT_LOG_SOURCES = ['session', 'none'] as const;
export type SupportLogSource = (typeof SUPPORT_LOG_SOURCES)[number];

/** The bounded active-session-log tail inside one snapshot. */
export type SupportLogTail = {
  source: SupportLogSource;
  tailBytes: number;
  omittedBytes: number;
  truncated: boolean;
};

/**
 * One immutable reviewed snapshot. `text` is the exact UTF-8 shown, copied
 * and exported; a refresh allocates a new `snapshotId` and never edits this
 * one.
 */
export type SupportSnapshot = {
  snapshotId: Id;
  text: string;
  bytes: number;
  facts: SupportFacts;
  log: SupportLogTail;
  redactions: number;
};

/** One export review bound to a stored snapshot and destination identity. */
export type SupportExportPreview = {
  planId: Id;
  snapshotId: Id;
  destination: string;
  bytes: number;
  sha256: string;
  /** A regular file was present and reviewed for replacement. */
  replaces: boolean;
};

export type SupportExported = {
  planId: Id;
  snapshotId: Id;
  destination: string;
  bytes: number;
  sha256: string;
};

export type GameConfigStatus = {
  installationId: Id | null;
  profileId: Id | null;
  configLabel: string | null;
  programLabel: string | null;
};

export type ConfigBindReview = { planId: Id; label: string; bytes: number };

type ConfigProjectCounts = {
  data: number;
  content: number;
  groundcover: number;
  fallbackArchives: number;
};

export type ConfigProjectReview = { planId: Id; counts: ConfigProjectCounts };

export type ExternalLaunchReview = {
  planId: Id;
  argv: string[];
  cwd: string;
  encoding: 'utf8' | 'unixHex' | 'windowsUtf16Hex';
};

export type GameStarted = { pid: number };

export type SupportExportState = 'reviewed' | 'attempted' | 'published' | 'refused';

export type SupportExportHistoryEntry = {
  planId: Id;
  snapshotId: Id;
  destination: string;
  bytes: number;
  sha256: string;
  state: SupportExportState;
};

/** The bounded in-memory history, newest first. Process death loses it. */
export type SupportExportHistory = {
  entries: SupportExportHistoryEntry[];
};

/** Counts from the explicit clear; the active log is never a candidate. */
export type SupportClearResult = {
  removed: number;
  retained: number;
};

export class WireFormatError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'WireFormatError';
  }
}

const MAX_WIRE_ID = 9223372036854775807n;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function record(value: unknown, field: string): Record<string, unknown> {
  if (!isRecord(value)) {
    throw new WireFormatError(`${field}: expected object`);
  }
  return value;
}

function text(value: unknown, field: string): string {
  if (typeof value !== 'string') {
    throw new WireFormatError(`${field}: expected string`);
  }
  return value;
}

function bool(value: unknown, field: string): boolean {
  if (typeof value !== 'boolean') {
    throw new WireFormatError(`${field}: expected boolean`);
  }
  return value;
}

function list(value: unknown, field: string): unknown[] {
  if (!Array.isArray(value)) {
    throw new WireFormatError(`${field}: expected array`);
  }
  return value;
}

function integer(value: unknown, field: string, max = Number.MAX_SAFE_INTEGER): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 0 || value > max) {
    throw new WireFormatError(`${field}: expected nonnegative integer`);
  }
  return value;
}

function oneOf<T extends string>(value: unknown, allowed: readonly T[], field: string): T {
  if (typeof value !== 'string' || !(allowed as readonly string[]).includes(value)) {
    throw new WireFormatError(`${field}: unknown value`);
  }
  return value as T;
}

/** Canonical nonnegative decimal string, at most `i64::MAX`. */
export function parseDecimal(value: unknown, field: string, allowZero: boolean): string {
  const raw = text(value, field);
  if (raw.length === 0 || !/^[0-9]+$/.test(raw)) {
    throw new WireFormatError(`${field}: expected canonical decimal string`);
  }
  if (raw.length > 1 && raw.startsWith('0')) {
    throw new WireFormatError(`${field}: leading zero`);
  }
  const parsed = BigInt(raw);
  if (parsed > MAX_WIRE_ID) {
    throw new WireFormatError(`${field}: out of range`);
  }
  if (!allowZero && parsed === 0n) {
    throw new WireFormatError(`${field}: must be positive`);
  }
  return raw;
}

export function parseId(value: unknown, field = 'id'): Id {
  return parseDecimal(value, field, false);
}

/** The profile-scoped token: exactly 64 lowercase hex characters. */
export function parseRevision(value: unknown, field = 'revision'): Revision {
  const raw = text(value, field);
  if (!/^[0-9a-f]{64}$/.test(raw)) {
    throw new WireFormatError(`${field}: expected a 64-character hex token`);
  }
  return raw;
}

export function parseCode(value: unknown, field = 'code'): Code {
  return oneOf(value, CODES, field);
}

export function parseDetail(value: unknown, field = 'detail'): Detail {
  const detail = record(value, field);
  const keys = Object.keys(detail);

  if ('index' in detail) {
    if (keys.length !== 1) throw new WireFormatError(`${field}: unexpected keys`);
    return { index: integer(detail.index, `${field}.index`) };
  }
  if ('first' in detail || 'second' in detail) {
    if (keys.length !== 2 || !('first' in detail) || !('second' in detail)) {
      throw new WireFormatError(`${field}: incomplete pair`);
    }
    return {
      first: integer(detail.first, `${field}.first`),
      second: integer(detail.second, `${field}.second`),
    };
  }
  if ('kind' in detail) {
    if (keys.length !== 1) throw new WireFormatError(`${field}: unexpected keys`);
    return { kind: oneOf(detail.kind, LIMIT_KINDS, `${field}.kind`) };
  }
  if ('reason' in detail) {
    if (keys.length !== 1) throw new WireFormatError(`${field}: unexpected keys`);
    return { reason: oneOf(detail.reason, REASONS, `${field}.reason`) };
  }
  throw new WireFormatError(`${field}: unknown shape`);
}

export function parseWireError(value: unknown, field = 'error'): WireError {
  const error = record(value, field);
  const code = parseCode(error.code, `${field}.code`);
  const message =
    error.message === undefined ? undefined : text(error.message, `${field}.message`);
  const base: WireError = message === undefined ? { code } : { code, message };
  if (error.detail === undefined) {
    return base;
  }
  return { ...base, detail: parseDetail(error.detail, `${field}.detail`) };
}

export function parseEnvelope<T>(
  value: unknown,
  parseResult: (value: unknown, field: string) => T,
): Envelope<T> {
  const envelope = record(value, 'envelope');
  const keys = Object.keys(envelope);

  if (envelope.ok === true) {
    if (keys.length !== 2 || !('result' in envelope) || 'error' in envelope) {
      throw new WireFormatError('envelope: unexpected success shape');
    }
    return { ok: true, result: parseResult(envelope.result, 'result') };
  }
  if (envelope.ok === false) {
    if (keys.length !== 2 || !('error' in envelope) || 'result' in envelope) {
      throw new WireFormatError('envelope: unexpected failure shape');
    }
    return { ok: false, error: parseWireError(envelope.error) };
  }
  throw new WireFormatError('envelope: missing ok flag');
}

export function parseMember(value: unknown, field = 'member'): Member {
  const member = record(value, field);
  return {
    id: parseId(member.id, `${field}.id`),
    modId: parseId(member.modId, `${field}.modId`),
    enabled: bool(member.enabled, `${field}.enabled`),
    displayName: text(member.displayName, `${field}.displayName`),
  };
}

export function parseSnapshot(value: unknown, field = 'snapshot'): Snapshot {
  const snapshot = record(value, field);
  return {
    id: parseId(snapshot.id, `${field}.id`),
    revision: parseRevision(snapshot.revision, `${field}.revision`),
    members: list(snapshot.members, `${field}.members`).map((member, index) =>
      parseMember(member, `${field}.members[${index}]`),
    ),
  };
}

export function parseAvailability(value: unknown, field = 'availability'): Availability {
  const availability = record(value, field);
  const available = bool(availability.available, `${field}.available`);
  if (available) {
    if (availability.blocker !== undefined) {
      throw new WireFormatError(`${field}: available result carries a blocker`);
    }
    return { available: true };
  }
  return { available: false, blocker: parseWireError(availability.blocker, `${field}.blocker`) };
}

export function parseOperation(value: unknown, field = 'operation'): Operation {
  const operation = record(value, field);
  for (const key of ['generationId', 'blocker']) {
    if (!(key in operation)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  const generationId = operation.generationId;
  const blocker = operation.blocker;
  return {
    id: parseId(operation.id, `${field}.id`),
    kind: oneOf(operation.kind, ['deploy', 'restore'] as const, `${field}.kind`),
    phase: oneOf(operation.phase, PHASES, `${field}.phase`),
    generationId:
      generationId === null || generationId === undefined
        ? null
        : parseId(generationId, `${field}.generationId`),
    blocker:
      blocker === null || blocker === undefined
        ? null
        : parseWireError(blocker, `${field}.blocker`),
    retained: list(operation.retained, `${field}.retained`).map((entry, index) => {
      const retainedField = `${field}.retained[${index}]`;
      const retained = record(entry, retainedField);
      return {
        operationId: parseId(retained.operationId, `${retainedField}.operationId`),
        ordinal: integer(retained.ordinal, `${retainedField}.ordinal`, 4_294_967_295),
        direction: oneOf(
          retained.direction,
          ['forward', 'undo'] as const,
          `${retainedField}.direction`,
        ),
        slot: oneOf(
          retained.slot,
          ['original', 'step', 'displaced', 'alternate', 'stage'] as const,
          `${retainedField}.slot`,
        ),
      };
    }),
  };
}

export function parseReconciliation(value: unknown, field = 'reconciliation'): Reconciliation {
  const reconciliation = record(value, field);
  const quarantined = list(
    reconciliation.quarantined,
    `${field}.quarantined`,
  ).map((entry, index) => {
    const entryField = `${field}.quarantined[${index}]`;
    const leftover = record(entry, entryField);
    return {
      id: parseId(leftover.id, `${entryField}.id`),
      reason: oneOf(leftover.reason, QUARANTINE_REASONS, `${entryField}.reason`),
    };
  });
  const quarantinedCount = integer(
    reconciliation.quarantinedCount,
    `${field}.quarantinedCount`,
  );
  if (quarantinedCount !== quarantined.length) {
    throw new WireFormatError(`${field}.quarantinedCount: does not match quarantined`);
  }
  return {
    reclaimed: list(reconciliation.reclaimed, `${field}.reclaimed`).map((id, index) =>
      parseId(id, `${field}.reclaimed[${index}]`),
    ),
    quarantined,
    quarantinedCount,
  };
}

export function parseUnresolvedLaunch(
  value: unknown,
  field = 'unresolvedLaunch',
): UnresolvedLaunch {
  const launch = record(value, field);
  return {
    launchId: parseId(launch.launchId, `${field}.launchId`),
    launch: oneOf(launch.launch, LAUNCH_STATES, `${field}.launch`),
    cleanup: oneOf(launch.cleanup, CLEANUP_STATES, `${field}.cleanup`),
  };
}

export function parseUnresolvedLaunches(
  value: unknown,
  field = 'unresolvedLaunches',
): UnresolvedLaunch[] {
  return list(value, field).map((entry, index) =>
    parseUnresolvedLaunch(entry, `${field}[${index}]`),
  );
}

export function parseWorkspaceStatus(value: unknown, field = 'status'): WorkspaceStatus {
  const status = record(value, field);
  for (const key of [
    'installation',
    'profile',
    'activeProfileId',
    'modes',
    'pending',
    'activeGenerationId',
    'unresolvedLaunches',
    'deployment',
    'reconciliation',
    'pendingTransfers',
  ]) {
    if (!(key in status)) {
      throw new WireFormatError(`${field}.${key}: missing`);
    }
  }
  const installation = status.installation;
  const pending = status.pending;
  const activeGenerationId = status.activeGenerationId;
  const deployment = status.deployment;
  const availability = record(status.availability, `${field}.availability`);
  const installed =
    installation === null || installation === undefined
      ? null
      : record(installation, `${field}.installation`);

  return {
    installation:
      installed === null
        ? null
        : {
            id: parseId(installed.id, `${field}.installation.id`),
            label: text(installed.label, `${field}.installation.label`),
          },
    profile:
      status.profile === null || status.profile === undefined
        ? null
        : parseSnapshot(status.profile, `${field}.profile`),
    profileError:
      status.profileError === null || status.profileError === undefined
        ? null
        : parseWireError(record(status.profileError, `${field}.profileError`)),
    activeProfileId:
      status.activeProfileId === null || status.activeProfileId === undefined
        ? null
        : parseId(status.activeProfileId, `${field}.activeProfileId`),
    availability: {
      target: parseAvailability(availability.target, `${field}.availability.target`),
      import: parseAvailability(availability.import, `${field}.availability.import`),
      deploy: parseAvailability(availability.deploy, `${field}.availability.deploy`),
      restore: parseAvailability(availability.restore, `${field}.availability.restore`),
    },
    modes: parseModeMatrix(status.modes, `${field}.modes`),
    pending:
      pending === null || pending === undefined
        ? null
        : parseOperation(pending, `${field}.pending`),
    activeGenerationId:
      activeGenerationId === null || activeGenerationId === undefined
        ? null
        : parseId(activeGenerationId, `${field}.activeGenerationId`),
    unresolvedLaunches: list(
      status.unresolvedLaunches,
      `${field}.unresolvedLaunches`,
    ).map((entry, index) =>
      parseUnresolvedLaunch(entry, `${field}.unresolvedLaunches[${index}]`),
    ),
    deployment:
      deployment === null || deployment === undefined
        ? null
        : {
            owner: text(
              record(deployment, `${field}.deployment`).owner,
              `${field}.deployment.owner`,
            ),
          },
    reconciliation: parseReconciliation(status.reconciliation, `${field}.reconciliation`),
    catalogueIssues:
      status.catalogueIssues === null || status.catalogueIssues === undefined
        ? []
        : parseCatalogueIssues(status.catalogueIssues, `${field}.catalogueIssues`),
    pendingTransfers: list(status.pendingTransfers, `${field}.pendingTransfers`).map(
      (entry, index) =>
        parsePendingProfileTransfer(entry, `${field}.pendingTransfers[${index}]`),
    ),
  };
}

export function parseTarget(value: unknown, field = 'target'): Target {
  const target = record(value, field);
  return {
    role: oneOf(target.role, ['data'] as const, `${field}.role`),
    path: text(target.path, `${field}.path`),
  };
}

export function parseDiscarded(value: unknown, field = 'discarded'): Discarded {
  const discarded = record(value, field);
  if (discarded.discarded !== true) {
    throw new WireFormatError(`${field}.discarded: expected true`);
  }
  return { discarded: true };
}

export function parseOpened(value: unknown, field = 'opened'): Opened {
  const opened = record(value, field);
  if (opened.opened !== true) {
    throw new WireFormatError(`${field}.opened: expected true`);
  }
  return { opened: true };
}

export function parsePrepared(value: unknown, field = 'prepared'): Prepared {
  const prepared = record(value, field);
  const sha = text(prepared.archiveSha256, `${field}.archiveSha256`);
  if (!/^[0-9a-f]{64}$/.test(sha)) {
    throw new WireFormatError(`${field}.archiveSha256: expected lowercase hex`);
  }
  return {
    id: parseId(prepared.id, `${field}.id`),
    profileId: parseId(prepared.profileId, `${field}.profileId`),
    expectedRevision: parseRevision(prepared.expectedRevision, `${field}.expectedRevision`),
    archiveSha256: sha,
    files: list(prepared.files, `${field}.files`).map((target, index) =>
      parseTarget(target, `${field}.files[${index}]`),
    ),
    mapping: oneOf(
      prepared.mapping,
      ['none', 'data', 'wrapper', 'wrapper_data'] as const,
      `${field}.mapping`,
    ),
  };
}

export function parseInstallerOptionId(value: unknown, field = 'option'): InstallerOptionId {
  const option = record(value, field);
  return {
    step: integer(option.step, `${field}.step`, 65_535),
    group: integer(option.group, `${field}.group`, 65_535),
    option: integer(option.option, `${field}.option`, 65_535),
  };
}

export function parseImportTarget(value: unknown, field = 'target'): ImportTarget {
  const target = record(value, field);
  switch (target.kind) {
    case 'append':
      return { kind: 'append', name: text(target.name, `${field}.name`) };
    case 'replace':
      return { kind: 'replace', memberId: parseId(target.memberId, `${field}.memberId`) };
    default:
      throw new WireFormatError(`${field}.kind: unknown target`);
  }
}

function parseInstallerPreviewImage(value: unknown, field: string): InstallerPreviewImage {
  const image = record(value, field);
  switch (image.kind) {
    case 'available':
      return {
        kind: 'available',
        mediaType: text(image.mediaType, `${field}.mediaType`),
        data: text(image.data, `${field}.data`),
      };
    case 'unavailable':
      return {
        kind: 'unavailable',
        reason: oneOf(image.reason, INSTALLER_PREVIEW_REASONS, `${field}.reason`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown preview`);
  }
}

function parseInstallerViolation(value: unknown, field: string): InstallerViolation {
  const violation = record(value, field);
  switch (violation.kind) {
    case 'module_dependency_unsatisfied':
      return { kind: 'module_dependency_unsatisfied' };
    case 'option_unavailable':
      return {
        kind: 'option_unavailable',
        option: parseInstallerOptionId(violation.option, `${field}.option`),
      };
    case 'cardinality':
      return {
        kind: 'cardinality',
        step: integer(violation.step, `${field}.step`, 65_535),
        group: integer(violation.group, `${field}.group`, 65_535),
        rule: oneOf(violation.rule, INSTALLER_CARDINALITIES, `${field}.rule`),
        selected: integer(violation.selected, `${field}.selected`),
        available: integer(violation.available, `${field}.available`),
      };
    case 'no_outputs':
      return { kind: 'no_outputs' };
    default:
      throw new WireFormatError(`${field}.kind: unknown violation`);
  }
}

export function parseInstallerSession(value: unknown, field = 'installer'): InstallerSession {
  const session = record(value, field);
  const draftId = session.draftId;
  return {
    sessionId: parseId(session.sessionId, `${field}.sessionId`),
    draftId:
      draftId === null || draftId === undefined
        ? null
        : parseId(draftId, `${field}.draftId`),
    profileId: parseId(session.profileId, `${field}.profileId`),
    at: parseDecimal(session.at, `${field}.at`, false),
    format: oneOf(session.format, INSTALLER_FORMATS, `${field}.format`),
    steps: list(session.steps, `${field}.steps`).map((entry, stepIndex) => {
      const stepField = `${field}.steps[${stepIndex}]`;
      const step = record(entry, stepField);
      return {
        label: text(step.label, `${stepField}.label`),
        groups: list(step.groups, `${stepField}.groups`).map((groupEntry, groupIndex) => {
          const groupField = `${stepField}.groups[${groupIndex}]`;
          const group = record(groupEntry, groupField);
          return {
            label: text(group.label, `${groupField}.label`),
            cardinality: oneOf(
              group.cardinality,
              INSTALLER_CARDINALITIES,
              `${groupField}.cardinality`,
            ),
            options: list(group.options, `${groupField}.options`).map(
              (optionEntry, optionIndex) => {
                const optionField = `${groupField}.options[${optionIndex}]`;
                const option = record(optionEntry, optionField);
                return {
                  id: parseInstallerOptionId(option.id, `${optionField}.id`),
                  label: text(option.label, `${optionField}.label`),
                  state: oneOf(
                    option.state,
                    INSTALLER_OPTION_STATES,
                    `${optionField}.state`,
                  ),
                  selected: bool(option.selected, `${optionField}.selected`),
                  enabled: bool(option.enabled, `${optionField}.enabled`),
                  required: bool(option.required, `${optionField}.required`),
                  ...(option.preview === undefined || option.preview === null
                    ? {}
                    : {
                        preview: parseInstallerPreviewImage(
                          option.preview,
                          `${optionField}.preview`,
                        ),
                      }),
                };
              },
            ),
          };
        }),
      };
    }),
    children: list(session.children, `${field}.children`).map((entry, index) => {
      const childField = `${field}.children[${index}]`;
      const child = record(entry, childField);
      return {
        index: integer(child.index, `${childField}.index`),
        label: text(child.label, `${childField}.label`),
        files: list(child.files, `${childField}.files`).map((file, fileIndex) =>
          text(file, `${childField}.files[${fileIndex}]`),
        ),
      };
    }),
    violations: list(session.violations, `${field}.violations`).map((entry, index) =>
      parseInstallerViolation(entry, `${field}.violations[${index}]`),
    ),
  };
}

export function parseInstallerPreview(value: unknown, field = 'installerPreview'): InstallerPreview {
  const preview = record(value, field);
  return {
    planId: parseId(preview.planId, `${field}.planId`),
    sessionId: parseId(preview.sessionId, `${field}.sessionId`),
    profileId: parseId(preview.profileId, `${field}.profileId`),
    at: parseDecimal(preview.at, `${field}.at`, false),
    expectedRevision: parseRevision(preview.expectedRevision, `${field}.expectedRevision`),
    children: list(preview.children, `${field}.children`).map((entry, index) => {
      const childField = `${field}.children[${index}]`;
      const child = record(entry, childField);
      return {
        index: integer(child.index, `${childField}.index`),
        target: parseImportTarget(child.target, `${childField}.target`),
        files: list(child.files, `${childField}.files`).map((fileEntry, fileIndex) => {
          const fileField = `${childField}.files[${fileIndex}]`;
          const file = record(fileEntry, fileField);
          const sha = text(file.sha256, `${fileField}.sha256`);
          if (!/^[0-9a-f]{64}$/.test(sha)) {
            throw new WireFormatError(`${fileField}.sha256: expected lowercase hex`);
          }
          return {
            source: text(file.source, `${fileField}.source`),
            target: parseTarget(file.target, `${fileField}.target`),
            sha256: sha,
            len: integer(file.len, `${fileField}.len`),
          };
        }),
      };
    }),
  };
}

function parseInstallerChildOutcome(
  value: unknown,
  field: string,
): InstallerChildOutcome {
  const outcome = record(value, field);
  switch (outcome.status) {
    case 'complete':
    case 'target_committed_source_pending':
      return {
        status: outcome.status,
        importId: parseId(outcome.importId, `${field}.importId`),
        memberId: parseId(outcome.memberId, `${field}.memberId`),
        modId: parseId(outcome.modId, `${field}.modId`),
        revision: parseRevision(outcome.revision, `${field}.revision`),
      };
    case 'failed':
      return {
        status: 'failed',
        ...(outcome.importId === null || outcome.importId === undefined
          ? {}
          : { importId: parseId(outcome.importId, `${field}.importId`) }),
        error: parseWireError(outcome.error, `${field}.error`),
      };
    case 'unstarted':
      return { status: 'unstarted' };
    default:
      throw new WireFormatError(`${field}.status: unknown child outcome`);
  }
}

export function parseInstallerApply(value: unknown, field = 'installerApply'): InstallerApply {
  const apply = record(value, field);
  return {
    planId: parseId(apply.planId, `${field}.planId`),
    profileId: parseId(apply.profileId, `${field}.profileId`),
    at: parseDecimal(apply.at, `${field}.at`, false),
    children: list(apply.children, `${field}.children`).map((entry, index) => {
      const childField = `${field}.children[${index}]`;
      const child = record(entry, childField);
      return {
        index: integer(child.index, `${childField}.index`),
        target: parseImportTarget(child.target, `${childField}.target`),
        outcome: parseInstallerChildOutcome(child.outcome, `${childField}.outcome`),
      };
    }),
  };
}

export function parseInstallerClosed(value: unknown, field = 'installerClosed'): InstallerClosed {
  const closed = record(value, field);
  if (closed.closed !== true) {
    throw new WireFormatError(`${field}.closed: expected true`);
  }
  return { closed: true };
}

function parsePreviewSetting(value: unknown, field: string): PreviewSetting {
  const setting = record(value, field);
  const sha = text(setting.sha256, `${field}.sha256`);
  if (!/^[0-9a-f]{64}$/.test(sha)) {
    throw new WireFormatError(`${field}.sha256: expected lowercase hex`);
  }
  return {
    role: oneOf(setting.role, PREVIEW_ROLES, `${field}.role`),
    path: text(setting.path, `${field}.path`),
    sha256: sha,
    len: integer(setting.len, `${field}.len`),
  };
}

export function parsePreview(value: unknown, field = 'preview'): Preview {
  const preview = record(value, field);
  if (!('id' in preview)) {
    throw new WireFormatError(`${field}.id: missing`);
  }
  const id = preview.id;
  const plugins = preview.plugins;
  const ini = preview.ini;
  const ignoredLiveEntries = preview.ignoredLiveEntries;
  return {
    id: id === null || id === undefined ? null : parseId(id, `${field}.id`),
    profileId: parseId(preview.profileId, `${field}.profileId`),
    revision: parseRevision(preview.revision, `${field}.revision`),
    installationId: parseId(preview.installationId, `${field}.installationId`),
    label: text(preview.label, `${field}.label`),
    mode: oneOf(preview.mode, PHYSICAL_MODES, `${field}.mode`),
    settings: oneOf(preview.settings, DEPLOY_SETTINGS, `${field}.settings`),
    files: list(preview.files, `${field}.files`).map((entry, index) => {
      const fileField = `${field}.files[${index}]`;
      const file = record(entry, fileField);
      const targetField = `${fileField}.target`;
      const target = record(file.target, targetField);
      return {
        target: {
          role: oneOf(target.role, ['data', 'game_root'] as const, `${targetField}.role`),
          path: text(target.path, `${targetField}.path`),
        },
        winner: parseId(file.winner, `${fileField}.winner`),
        candidates: list(file.candidates, `${fileField}.candidates`).map((candidate, candidateIndex) =>
          parseId(candidate, `${fileField}.candidates[${candidateIndex}]`),
        ),
        needsBackup: bool(file.needsBackup, `${fileField}.needsBackup`),
      };
    }),
    ...(plugins === null || plugins === undefined
      ? {}
      : { plugins: parsePreviewSetting(plugins, `${field}.plugins`) }),
    ...(ini === null || ini === undefined
      ? {}
      : {
          ini: list(ini, `${field}.ini`).map((setting, index) =>
            parsePreviewSetting(setting, `${field}.ini[${index}]`),
          ),
        }),
    ...(ignoredLiveEntries === null || ignoredLiveEntries === undefined
      ? {}
      : {
          ignoredLiveEntries: list(ignoredLiveEntries, `${field}.ignoredLiveEntries`).map(
            (entry, index) => text(entry, `${field}.ignoredLiveEntries[${index}]`),
          ),
        }),
    blockers: list(preview.blockers, `${field}.blockers`).map((blocker, index) =>
      parseWireError(blocker, `${field}.blockers[${index}]`),
    ),
  };
}

function parsePluginEntry(value: unknown, field: string): PluginEntry {
  const entry = record(value, field);
  return {
    name: text(entry.name, `${field}.name`),
    enabled: bool(entry.enabled, `${field}.enabled`),
    implicit: bool(entry.implicit, `${field}.implicit`),
  };
}

export function parsePluginView(value: unknown, field = 'pluginView'): PluginView {
  const view = record(value, field);
  const live = record(view.live, `${field}.live`);
  return {
    at: parseRevision(view.at, `${field}.at`),
    profile: list(view.profile, `${field}.profile`).map((entry, index) =>
      parsePluginEntry(entry, `${field}.profile[${index}]`),
    ),
    live: {
      absent: bool(live.absent, `${field}.live.absent`),
      entries: list(live.entries, `${field}.live.entries`).map((entry, index) =>
        parsePluginEntry(entry, `${field}.live.entries[${index}]`),
      ),
    },
  };
}

export function parseRestoreResult(value: unknown, field = 'restore'): RestoreResult {
  const restore = record(value, field);
  const outcome = text(restore.outcome, `${field}.outcome`);
  if (outcome === 'operation') {
    return { outcome, operation: parseOperation(restore.operation, `${field}.operation`) };
  }
  if (outcome === 'noActiveDeployment') {
    if (restore.code !== 'NoActiveDeployment') {
      throw new WireFormatError(`${field}.code: expected NoActiveDeployment`);
    }
    return { outcome, code: 'NoActiveDeployment' };
  }
  throw new WireFormatError(`${field}.outcome: unknown value`);
}

export function parseRecover(value: unknown, field = 'recover'): Recover {
  if (value === null) {
    return null;
  }
  return parseOperation(value, field);
}

export function parseLaunchExecutable(
  value: unknown,
  field = 'executable',
): LaunchExecutable {
  const executable = record(value, field);
  const id = executable.id;
  return {
    kind: oneOf(executable.kind, ['game', 'tool'] as const, `${field}.kind`),
    ...(id === undefined || id === null
      ? {}
      : { id: parseId(id, `${field}.id`) }),
    path: text(executable.path, `${field}.path`),
  };
}

export function parseLaunchIntent(value: unknown, field = 'launch'): LaunchIntent {
  const launch = record(value, field);
  return {
    launchId: parseId(launch.launchId, `${field}.launchId`),
    mode: oneOf(launch.mode, MANAGED_MODES, `${field}.mode`),
    executable: parseLaunchExecutable(launch.executable, `${field}.executable`),
    workingDirectory: text(launch.workingDirectory, `${field}.workingDirectory`),
    gameRoot: text(launch.gameRoot, `${field}.gameRoot`),
    dataRoot: text(launch.dataRoot, `${field}.dataRoot`),
    settings: list(launch.settings, `${field}.settings`).map((entry, index) => {
      const settingField = `${field}.settings[${index}]`;
      const setting = record(entry, settingField);
      return {
        role: text(setting.role, `${settingField}.role`),
        source: text(setting.source, `${settingField}.source`),
        view: text(setting.view, `${settingField}.view`),
      };
    }),
    outputDirectory: text(launch.outputDirectory, `${field}.outputDirectory`),
    profileId: parseId(launch.profileId, `${field}.profileId`),
    revision: parseRevision(launch.revision, `${field}.revision`),
  };
}

function parseLaunchProcess(value: unknown, field: string): LaunchProcess {
  const process = record(value, field);
  const pid = process.pid;
  const startedAt = process.startedAt;
  return {
    state: oneOf(process.state, LAUNCH_STATES, `${field}.state`),
    ...(pid === undefined || pid === null
      ? {}
      : { pid: integer(pid, `${field}.pid`, 4_294_967_295) }),
    ...(startedAt === undefined || startedAt === null
      ? {}
      : { startedAt: text(startedAt, `${field}.startedAt`) }),
  };
}

function parseLaunchCleanup(value: unknown, field: string): LaunchCleanup {
  const cleanup = record(value, field);
  const reason = cleanup.reason;
  return {
    state: oneOf(cleanup.state, CLEANUP_STATES, `${field}.state`),
    ...(reason === undefined || reason === null
      ? {}
      : { reason: text(reason, `${field}.reason`) }),
  };
}

export function parseLaunchRecord(value: unknown, field = 'launch'): LaunchRecord {
  const recordValue = record(value, field);
  return {
    launchId: parseId(recordValue.launchId, `${field}.launchId`),
    launch: parseLaunchProcess(recordValue.launch, `${field}.launch`),
    cleanup: parseLaunchCleanup(recordValue.cleanup, `${field}.cleanup`),
    outputDirectory: text(recordValue.outputDirectory, `${field}.outputDirectory`),
  };
}

export function parseLaunchDiscard(value: unknown, field = 'discard'): LaunchDiscard {
  const discard = record(value, field);
  return {
    launchId: parseId(discard.launchId, `${field}.launchId`),
    discarded: bool(discard.discarded, `${field}.discarded`),
  };
}

export function parseSaveScope(value: unknown, field = 'scope'): SaveScope {
  const scope = record(value, field);
  return {
    installationId: parseId(scope.installationId, `${field}.installationId`),
    profileId: parseId(scope.profileId, `${field}.profileId`),
    store: oneOf(scope.store, SAVE_STORES, `${field}.store`),
    ...(scope.nativeDocuments === undefined || scope.nativeDocuments === null
      ? {}
      : { nativeDocuments: text(scope.nativeDocuments, `${field}.nativeDocuments`) }),
    ...(scope.prefixDocuments === undefined || scope.prefixDocuments === null
      ? {}
      : { prefixDocuments: text(scope.prefixDocuments, `${field}.prefixDocuments`) }),
    ...(scope.manual === undefined || scope.manual === null
      ? {}
      : { manual: text(scope.manual, `${field}.manual`) }),
  };
}

export function parseSaveLocation(value: unknown, field = 'location'): SaveLocation {
  const location = record(value, field);
  return {
    id: text(location.id, `${field}.id`),
    kind: oneOf(location.kind, SAVE_LOCATION_KINDS, `${field}.kind`),
    path: text(location.path, `${field}.path`),
    availability: oneOf(location.availability, SAVE_AVAILABILITIES, `${field}.availability`),
    revision: text(location.revision, `${field}.revision`),
  };
}

export function parseSaveLocationsView(
  value: unknown,
  field = 'saveLocations',
): SaveLocationsView {
  const view = record(value, field);
  return {
    locations: list(view.locations, `${field}.locations`).map((entry, index) =>
      parseSaveLocation(entry, `${field}.locations[${index}]`),
    ),
  };
}

export function parseSaveEntry(value: unknown, field = 'entry'): SaveEntry {
  const entry = record(value, field);
  return {
    relative: text(entry.relative, `${field}.relative`),
    revision: text(entry.revision, `${field}.revision`),
  };
}

export function parseSaveEntriesView(
  value: unknown,
  field = 'saveEntries',
): SaveEntriesView {
  const view = record(value, field);
  return {
    location: text(view.location, `${field}.location`),
    availability: oneOf(view.availability, SAVE_AVAILABILITIES, `${field}.availability`),
    entries: list(view.entries, `${field}.entries`).map((entry, index) =>
      parseSaveEntry(entry, `${field}.entries[${index}]`),
    ),
  };
}

export function parseSaveEntryRef(value: unknown, field = 'source'): SaveEntryRef {
  const source = record(value, field);
  return {
    location: text(source.location, `${field}.location`),
    relative: text(source.relative, `${field}.relative`),
    revision: text(source.revision, `${field}.revision`),
  };
}

export function parseSaveChange(value: unknown, field = 'change'): SaveChange {
  const change = record(value, field);
  return {
    kind: oneOf(change.kind, SAVE_CHANGE_KINDS, `${field}.kind`),
    source: parseSaveEntryRef(change.source, `${field}.source`),
    ...(change.destination === undefined || change.destination === null
      ? {}
      : { destination: text(change.destination, `${field}.destination`) }),
  };
}

export function parseSaveChangePreview(
  value: unknown,
  field = 'saveChangePreview',
): SaveChangePreview {
  const preview = record(value, field);
  return {
    installationId: parseId(preview.installationId, `${field}.installationId`),
    profileId: parseId(preview.profileId, `${field}.profileId`),
    planId: parseId(preview.planId, `${field}.planId`),
    changes: list(preview.changes, `${field}.changes`).map((entry, index) =>
      parseSaveChange(entry, `${field}.changes[${index}]`),
    ),
  };
}

export function parseSaveChangeOutcome(
  value: unknown,
  field = 'outcome',
): SaveChangeOutcome {
  const outcome = record(value, field);
  return {
    kind: oneOf(outcome.kind, SAVE_CHANGE_KINDS, `${field}.kind`),
    source: parseSaveEntryRef(outcome.source, `${field}.source`),
    ...(outcome.destination === undefined || outcome.destination === null
      ? {}
      : { destination: text(outcome.destination, `${field}.destination`) }),
    status: oneOf(outcome.status, SAVE_CLEANUP_STATUSES, `${field}.status`),
    ...(outcome.reason === undefined || outcome.reason === null
      ? {}
      : { reason: oneOf(outcome.reason, SAVE_CLEANUP_REASONS, `${field}.reason`) }),
  };
}

export function parseSaveChangeApplied(
  value: unknown,
  field = 'saveChangeApplied',
): SaveChangeApplied {
  const applied = record(value, field);
  return {
    installationId: parseId(applied.installationId, `${field}.installationId`),
    profileId: parseId(applied.profileId, `${field}.profileId`),
    entries: list(applied.entries, `${field}.entries`).map((entry, index) =>
      parseSaveChangeOutcome(entry, `${field}.entries[${index}]`),
    ),
  };
}

export function parseProgress(value: unknown, field = 'progress'): Progress {
  const progress = record(value, field);
  return {
    operationId: parseId(progress.operationId, `${field}.operationId`),
    sequence: parseId(progress.sequence, `${field}.sequence`),
    phase: oneOf(progress.phase, PHASES, `${field}.phase`),
  };
}

export function parseSelection(value: unknown, field = 'selection'): Selection | null {
  if (value === null) {
    return null;
  }
  const selection = record(value, field);
  return {
    selectionId: parseId(selection.selectionId, `${field}.selectionId`),
    label: text(selection.label, `${field}.label`),
  };
}

function optionalText(value: unknown, field: string): string | undefined {
  return value === undefined || value === null ? undefined : text(value, field);
}

function optionalId(value: unknown, field: string): Id | undefined {
  return value === undefined || value === null ? undefined : parseId(value, field);
}

function optionalBoolean(value: unknown, field: string): boolean | undefined {
  return value === undefined || value === null ? undefined : bool(value, field);
}

export function parseInstallationCandidate(
  value: unknown,
  field = 'candidate',
): InstallationCandidate {
  const candidate = record(value, field);
  return {
    selectionId: parseId(candidate.selectionId, `${field}.selectionId`),
    gameKey: text(candidate.gameKey, `${field}.gameKey`),
    label: text(candidate.label, `${field}.label`),
  };
}

export function parseInstallationScan(value: unknown, field = 'scan'): InstallationScan {
  const scan = record(value, field);
  return {
    candidates: list(scan.candidates, `${field}.candidates`).map((candidate, index) =>
      parseInstallationCandidate(candidate, `${field}.candidates[${index}]`),
    ),
    issues: list(scan.issues, `${field}.issues`).map((entry, index) => {
      const issueField = `${field}.issues[${index}]`;
      const issue = record(entry, issueField);
      return {
        label: text(issue.label, `${issueField}.label`),
        kind: oneOf(issue.kind, SCAN_ISSUE_KINDS, `${issueField}.kind`),
      };
    }),
  };
}

export function parseListedInstallation(
  value: unknown,
  field = 'installation',
): ListedInstallation {
  const installation = record(value, field);
  return {
    id: parseId(installation.id, `${field}.id`),
    gameKey: text(installation.gameKey, `${field}.gameKey`),
    label: text(installation.label, `${field}.label`),
    selected: bool(installation.selected, `${field}.selected`),
    target: parseAvailability(installation.target, `${field}.target`),
    settings: parseAvailability(installation.settings, `${field}.settings`),
    revision: parseRevision(installation.revision, `${field}.revision`),
  };
}

export function parseReconfigureManifest(
  value: unknown,
  field = 'manifest',
): ReconfigureManifest {
  const manifest = record(value, field);
  const sha = text(manifest.sha256, `${field}.sha256`);
  if (!/^[0-9a-f]{64}$/.test(sha)) {
    throw new WireFormatError(`${field}.sha256: expected lowercase hex`);
  }
  return {
    files: integer(manifest.files, `${field}.files`),
    bytes: integer(manifest.bytes, `${field}.bytes`),
    sha256: sha,
  };
}

function optionalManifest(
  value: unknown,
  field: string,
): ReconfigureManifest | undefined {
  return value === undefined || value === null ? undefined : parseReconfigureManifest(value, field);
}

export function parseReconfigurePreview(
  value: unknown,
  field = 'reconfigure',
): ReconfigurePreview {
  const preview = record(value, field);
  return {
    id: parseId(preview.id, `${field}.id`),
    installationId: parseId(preview.installationId, `${field}.installationId`),
    at: parseRevision(preview.at, `${field}.at`),
    kind: oneOf(preview.kind, RECONFIGURE_KINDS, `${field}.kind`),
    currentLabel: text(preview.currentLabel, `${field}.currentLabel`),
    destinationLabel: text(preview.destinationLabel, `${field}.destinationLabel`),
    gameKey: text(preview.gameKey, `${field}.gameKey`),
    ...(preview.manifest === undefined || preview.manifest === null
      ? {}
      : { manifest: optionalManifest(preview.manifest, `${field}.manifest`) }),
    sourceKept: bool(preview.sourceKept, `${field}.sourceKept`),
  };
}

export function parseReconfigureResult(
  value: unknown,
  field = 'reconfigure',
): ReconfigureResult {
  const result = record(value, field);
  return {
    installationId: parseId(result.installationId, `${field}.installationId`),
    at: parseRevision(result.at, `${field}.at`),
    kind: oneOf(result.kind, RECONFIGURE_KINDS, `${field}.kind`),
    label: text(result.label, `${field}.label`),
    ...(result.manifest === undefined || result.manifest === null
      ? {}
      : { manifest: optionalManifest(result.manifest, `${field}.manifest`) }),
    sourceKept: bool(result.sourceKept, `${field}.sourceKept`),
  };
}

export function parseFolderChoice(value: unknown, field = 'folder'): FolderChoice {
  const selection = parseSelection(value, field);
  if (selection === null) {
    throw new WireFormatError(`${field}: expected a selection`);
  }
  return selection;
}

export function parseProfileHeader(value: unknown, field = 'profile'): ProfileHeader {
  const profile = record(value, field);
  const kind =
    profile.kind === undefined || profile.kind === null
      ? undefined
      : oneOf(profile.kind, ['profile', 'group'] as const, `${field}.kind`);
  return {
    id: parseId(profile.id, `${field}.id`),
    installationId: parseId(profile.installationId, `${field}.installationId`),
    name: text(profile.name, `${field}.name`),
    hidden: bool(profile.hidden, `${field}.hidden`),
    locked: bool(profile.locked, `${field}.locked`),
    isDefault: bool(profile.isDefault, `${field}.isDefault`),
    at: parseRevision(profile.at, `${field}.at`),
    ...(kind === undefined ? {} : { kind }),
  };
}

export function parseProfileRow(value: unknown, field = 'row'): ProfileRow {
  const row = record(value, field);
  const modId = optionalId(row.modId, `${field}.modId`);
  const enabled = optionalBoolean(row.enabled, `${field}.enabled`);
  const notes = optionalText(row.notes, `${field}.notes`);
  const url = optionalText(row.url, `${field}.url`);
  const locked = optionalBoolean(row.locked, `${field}.locked`);
  return {
    kind: oneOf(row.kind, PROFILE_ROW_KINDS, `${field}.kind`),
    memberId: parseId(row.memberId, `${field}.memberId`),
    ...(modId === undefined ? {} : { modId }),
    name: text(row.name, `${field}.name`),
    ...(enabled === undefined ? {} : { enabled }),
    ...(notes === undefined ? {} : { notes }),
    ...(url === undefined ? {} : { url }),
    ...(row.properties === undefined || row.properties === null
      ? {}
      : { properties: parseProperties(row.properties, `${field}.properties`) }),
    ...(locked === undefined ? {} : { locked }),
  };
}

function parseProperties(value: unknown, field: string): Record<string, string> {
  const properties = record(value, field);
  const parsed: Record<string, string> = {};
  for (const [key, entry] of Object.entries(properties)) {
    parsed[key] = text(entry, `${field}.${key}`);
  }
  return parsed;
}

export function parseProfileView(value: unknown, field = 'profileView'): ProfileView {
  const view = record(value, field);
  return {
    profile: parseProfileHeader(view.profile, `${field}.profile`),
    modlistAt: parseRevision(view.modlistAt, `${field}.modlistAt`),
    rows: list(view.rows, `${field}.rows`).map((row, index) =>
      parseProfileRow(row, `${field}.rows[${index}]`),
    ),
  };
}

export function parseGroupRowOwner(value: unknown, field = 'owner'): GroupRowOwner {
  const owner = record(value, field);
  return {
    profileId: parseId(owner.profileId, `${field}.profileId`),
    memberId: parseId(owner.memberId, `${field}.memberId`),
  };
}

export function parseGroupSpecView(value: unknown, field = 'spec'): GroupSpecView {
  const spec = record(value, field);
  return {
    members: list(spec.members, `${field}.members`).map((member, index) =>
      parseId(member, `${field}.members[${index}]`),
    ),
    exclusions: list(spec.exclusions, `${field}.exclusions`).map((owner, index) =>
      parseGroupRowOwner(owner, `${field}.exclusions[${index}]`),
    ),
  };
}

export function parseGroupPreview(value: unknown, field = 'groupPreview'): GroupPreview {
  const preview = record(value, field);
  const rows = list(preview.rows, `${field}.rows`).map((entry, index) => {
    const rowField = `${field}.rows[${index}]`;
    const row = record(entry, rowField);
    return {
      owner: parseGroupRowOwner(row.owner, `${rowField}.owner`),
      ownerName: text(row.ownerName, `${rowField}.ownerName`),
      modId: parseId(row.modId, `${rowField}.modId`),
      name: text(row.name, `${rowField}.name`),
      status: oneOf(
        row.status,
        ['active', 'disabled', 'missing'] as const,
        `${rowField}.status`,
      ),
    } satisfies GroupEffectiveRow;
  });
  const counts = record(preview.counts, `${field}.counts`);
  return {
    planId: parseId(preview.planId, `${field}.planId`),
    spec: parseGroupSpecView(preview.spec, `${field}.spec`),
    rows,
    counts: {
      effectiveRows: integer(counts.effectiveRows, `${field}.counts.effectiveRows`),
      excludedRows: integer(counts.excludedRows, `${field}.counts.excludedRows`),
      missingOwners: integer(counts.missingOwners, `${field}.counts.missingOwners`),
    },
    winners: list(preview.winners, `${field}.winners`).map((entry, index) => {
      const winnerField = `${field}.winners[${index}]`;
      const winner = record(entry, winnerField);
      return {
        role: oneOf(winner.role, PREVIEW_ROLES, `${winnerField}.role`),
        path: text(winner.path, `${winnerField}.path`),
        owner: parseGroupRowOwner(winner.owner, `${winnerField}.owner`),
      };
    }),
  };
}

export function parseGroupPublished(value: unknown, field = 'group'): GroupPublished {
  const group = record(value, field);
  return {
    profile: parseProfileHeader(group.profile, `${field}.profile`),
    groupAt: parseRevision(group.groupAt, `${field}.groupAt`),
    spec: parseGroupSpecView(group.spec, `${field}.spec`),
  };
}

export function parseProfileTransferScope(
  value: unknown,
  field = 'transfer',
): ProfileTransferScope {
  const transfer = record(value, field);
  const beforeMemberId = optionalId(transfer.beforeMemberId, `${field}.beforeMemberId`);
  const action = record(transfer.action, `${field}.action`);
  let parsedAction: ProfileTransferKind;
  switch (action.kind) {
    case 'link':
      parsedAction = { kind: 'link' };
      break;
    case 'copy':
      parsedAction = { kind: 'copy' };
      break;
    case 'move':
      parsedAction = {
        kind: 'move',
        method: oneOf(action.method, ['link', 'copy'] as const, `${field}.action.method`),
      };
      break;
    default:
      throw new WireFormatError(`${field}.action.kind: unknown transfer kind`);
  }
  return {
    sourceProfileId: parseId(transfer.sourceProfileId, `${field}.sourceProfileId`),
    sourceMemberId: parseId(transfer.sourceMemberId, `${field}.sourceMemberId`),
    targetProfileId: parseId(transfer.targetProfileId, `${field}.targetProfileId`),
    action: parsedAction,
    ...(beforeMemberId === undefined ? {} : { beforeMemberId }),
  };
}

export function parseProfileTransferPreview(
  value: unknown,
  field = 'transferPreview',
): ProfileTransferPreview {
  const preview = record(value, field);
  const beforeMemberName = optionalText(preview.beforeMemberName, `${field}.beforeMemberName`);
  return {
    installationId: parseId(preview.installationId, `${field}.installationId`),
    planId: parseId(preview.planId, `${field}.planId`),
    transfer: parseProfileTransferScope(preview.transfer, `${field}.transfer`),
    sourceProfileName: text(preview.sourceProfileName, `${field}.sourceProfileName`),
    targetProfileName: text(preview.targetProfileName, `${field}.targetProfileName`),
    sourceModId: parseId(preview.sourceModId, `${field}.sourceModId`),
    ...(beforeMemberName === undefined ? {} : { beforeMemberName }),
  };
}

export function parsePendingProfileTransfer(
  value: unknown,
  field = 'pending',
): PendingProfileTransfer {
  const pending = record(value, field);
  return {
    sourceProfileId: parseId(pending.sourceProfileId, `${field}.sourceProfileId`),
    sourceMemberId: parseId(pending.sourceMemberId, `${field}.sourceMemberId`),
    sourceRevision: parseRevision(pending.sourceRevision, `${field}.sourceRevision`),
    targetProfileId: parseId(pending.targetProfileId, `${field}.targetProfileId`),
    targetMemberId: parseId(pending.targetMemberId, `${field}.targetMemberId`),
    targetModId: parseId(pending.targetModId, `${field}.targetModId`),
  };
}

export function parseProfileTransferOutcome(
  value: unknown,
  field = 'transferOutcome',
): ProfileTransferOutcome {
  const outcome = record(value, field);
  switch (outcome.outcome) {
    case 'complete':
      return {
        outcome: 'complete',
        target: parseProfileView(outcome.target, `${field}.target`),
      };
    case 'target_committed_source_pending':
      return {
        outcome: 'target_committed_source_pending',
        pending: parsePendingProfileTransfer(outcome.pending, `${field}.pending`),
      };
    default:
      throw new WireFormatError(`${field}.outcome: unknown transfer outcome`);
  }
}

export function parseRemovedProfile(value: unknown, field = 'removedProfile'): RemovedProfile {
  const removed = record(value, field);
  return {
    removedProfileId: parseId(removed.removedProfileId, `${field}.removedProfileId`),
    selectedProfileId: parseId(removed.selectedProfileId, `${field}.selectedProfileId`),
  };
}

/** File-index targets can address every reviewed root, not only `data`. */
export const FILE_TARGET_ROLES = ['data', 'plugin_settings', 'game_ini'] as const;
export type FileTargetRole = (typeof FILE_TARGET_ROLES)[number];
export type FileTarget = { role: FileTargetRole; path: string };

export function parseFileTarget(value: unknown, field = 'target'): FileTarget {
  const target = record(value, field);
  return {
    role: oneOf(target.role, FILE_TARGET_ROLES, `${field}.role`),
    path: text(target.path, `${field}.path`),
  };
}

export type ModFile = { memberId: Id; modId: Id; source: string };

function parseModFile(value: unknown, field: string): ModFile {
  const file = record(value, field);
  return {
    memberId: parseId(file.memberId, `${field}.memberId`),
    modId: parseId(file.modId, `${field}.modId`),
    source: text(file.source, `${field}.source`),
  };
}

export type ModFileOrigin = ModFile & { kind: 'mod' };
export type ArchiveFileOrigin = {
  kind: 'archive';
  memberId: Id;
  modId: Id;
  archive: FileTarget;
  entry: string;
};
export type CapturedFileOrigin = {
  kind: 'captured_output';
  profileId: Id;
  source: string;
};
export type FileOrigin = ModFileOrigin | ArchiveFileOrigin | CapturedFileOrigin;

export function parseFileOrigin(value: unknown, field = 'origin'): FileOrigin {
  const origin = record(value, field);
  switch (origin.kind) {
    case 'mod':
      return { kind: 'mod', ...parseModFile(origin, field) };
    case 'archive':
      return {
        kind: 'archive',
        memberId: parseId(origin.memberId, `${field}.memberId`),
        modId: parseId(origin.modId, `${field}.modId`),
        archive: parseFileTarget(origin.archive, `${field}.archive`),
        entry: text(origin.entry, `${field}.entry`),
      };
    case 'captured_output':
      return {
        kind: 'captured_output',
        profileId: parseId(origin.profileId, `${field}.profileId`),
        source: text(origin.source, `${field}.source`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown file origin`);
  }
}

export type FileIndexScope = {
  installationId: Id;
  profileId: Id;
  revision: Revision;
  /** Opaque handle for the reviewed inventory and requirements snapshot. */
  indexId: string;
};

export function parseFileIndexScope(value: unknown, field = 'scope'): FileIndexScope {
  const scope = record(value, field);
  return {
    installationId: parseId(scope.installationId, `${field}.installationId`),
    profileId: parseId(scope.profileId, `${field}.profileId`),
    revision: parseRevision(scope.revision, `${field}.revision`),
    indexId: text(scope.indexId, `${field}.indexId`),
  };
}

export type FileIndexRow = {
  target: FileTarget;
  candidates: FileOrigin[];
  winner: FileOrigin;
  warningSuppressed: boolean;
};

export type FileRequirement = {
  ownerModId: Id;
  requiredModId: Id;
  satisfied: boolean;
  warning: boolean;
};

export type InvalidFileRule = { target: FileTarget; origin: ModFile };

export type FileIndexView = {
  scope: FileIndexScope;
  loose: FileIndexRow[];
  packed: FileIndexRow[];
  requirements: FileRequirement[];
  invalidRules: InvalidFileRule[];
};

/** One bounded read-only preview of an origin from the reviewed inventory. */
export type FilePreviewRequest = {
  scope: FileIndexScope;
  /** Monotonic per `scope.indexId`; a replay is refused before any read. */
  generation: number;
  origin: FileOrigin;
};

/**
 * The image route's normalized payload: base64 PNG bytes and their decoded
 * dimensions. No filesystem path ever crosses this boundary.
 */
export type ImagePreview = {
  kind: 'image';
  mime: string;
  width: number;
  height: number;
  /** Base64 of the encoded PNG named by `mime`. */
  bytes: string;
};

export type ImagePreviewReason =
  | { reason: 'unsupported_format' }
  | { reason: 'wrong_member' }
  | { reason: 'missing' }
  | { reason: 'corrupt' }
  | { reason: 'image_too_large'; width: number; height: number }
  | { reason: 'limit_exceeded'; kind: LimitKind };

export type ImagePreviewContent = ImagePreview | { kind: 'unavailable'; reason: ImagePreviewReason };

export const ARCHIVE_PREVIEW_FORMATS = [
  'bsa',
  'ba2_general',
  'ba2_texture',
  'zip',
  'seven_z',
  'tar',
  'tar_gz',
  'tar_bz2',
  'tar_xz',
] as const;

export type ArchivePreviewFormat = (typeof ARCHIVE_PREVIEW_FORMATS)[number];

export type ArchivePreviewEntry = { entry: string; len: number };

/** Bounded metadata for one admitted archive; no member payload crosses it. */
export type ArchivePreview = {
  archive: Target;
  format: ArchivePreviewFormat;
  version?: number;
  entries: ArchivePreviewEntry[];
  totalBytes: number;
  selected: ArchivePreviewEntry;
};

/** A non-image preview reason carries the same typed refusals plus text size. */
export type FilePreviewReason =
  | ImagePreviewReason
  | { reason: 'text_too_large'; limit: number; observed: number };

export type FilePreviewContent =
  | ImagePreview
  | { kind: 'text'; text: string }
  | { kind: 'archive'; archive: ArchivePreview }
  | { kind: 'unavailable'; reason: FilePreviewReason };

/** One bounded read-only preview of an origin from the reviewed inventory. */
export type FilePreview = {
  scope: FileIndexScope;
  generation: number;
  origin: FileOrigin;
  content: FilePreviewContent;
};

function parsePreviewReason(value: unknown, field: string): FilePreviewReason {
  const reason = record(value, field);
  switch (reason.reason) {
    case 'unsupported_format':
    case 'wrong_member':
    case 'missing':
    case 'corrupt':
      return { reason: reason.reason };
    case 'image_too_large':
      return {
        reason: 'image_too_large',
        width: integer(reason.width, `${field}.width`, 0xffff_ffff),
        height: integer(reason.height, `${field}.height`, 0xffff_ffff),
      };
    case 'limit_exceeded':
      return {
        reason: 'limit_exceeded',
        kind: oneOf(reason.kind, LIMIT_KINDS, `${field}.kind`),
      };
    case 'text_too_large':
      return {
        reason: 'text_too_large',
        limit: integer(reason.limit, `${field}.limit`),
        observed: integer(reason.observed, `${field}.observed`),
      };
    default:
      throw new WireFormatError(`${field}.reason: unknown preview reason`);
  }
}

function parseArchivePreview(value: unknown, field: string): ArchivePreview {
  const archive = record(value, field);
  const version =
    archive.version === undefined
      ? undefined
      : integer(archive.version, `${field}.version`, 0xffff_ffff);
  return {
    archive: parseTarget(archive.archive, `${field}.archive`),
    format: oneOf(archive.format, ARCHIVE_PREVIEW_FORMATS, `${field}.format`),
    ...(version === undefined ? {} : { version }),
    entries: list(archive.entries, `${field}.entries`).map((entry, index) =>
      parseArchivePreviewEntry(entry, `${field}.entries[${index}]`),
    ),
    totalBytes: integer(archive.totalBytes, `${field}.totalBytes`),
    selected: parseArchivePreviewEntry(archive.selected, `${field}.selected`),
  };
}

function parseArchivePreviewEntry(value: unknown, field: string): ArchivePreviewEntry {
  const entry = record(value, field);
  return { entry: text(entry.entry, `${field}.entry`), len: integer(entry.len, `${field}.len`) };
}

export function parseFilePreview(value: unknown, field = 'filePreview'): FilePreview {
  const preview = record(value, field);
  const content = record(preview.content, `${field}.content`);
  let parsed: FilePreviewContent;
  switch (content.kind) {
    case 'image':
      parsed = {
        kind: 'image',
        mime: text(content.mime, `${field}.content.mime`),
        width: integer(content.width, `${field}.content.width`, 0xffff_ffff),
        height: integer(content.height, `${field}.content.height`, 0xffff_ffff),
        bytes: text(content.bytes, `${field}.content.bytes`),
      };
      break;
    case 'text':
      parsed = { kind: 'text', text: text(content.text, `${field}.content.text`) };
      break;
    case 'archive':
      parsed = {
        kind: 'archive',
        archive: parseArchivePreview(content.archive, `${field}.content.archive`),
      };
      break;
    case 'unavailable':
      parsed = {
        kind: 'unavailable',
        reason: parsePreviewReason(content.reason, `${field}.content.reason`),
      };
      break;
    default:
      throw new WireFormatError(`${field}.content.kind: unknown preview content`);
  }
  return {
    scope: parseFileIndexScope(preview.scope, `${field}.scope`),
    generation: integer(preview.generation, `${field}.generation`),
    origin: parseFileOrigin(preview.origin, `${field}.origin`),
    content: parsed,
  };
}

function optionalList(value: unknown, field: string): unknown[] {
  return value === undefined || value === null ? [] : list(value, field);
}

export function parseFileIndex(value: unknown, field = 'fileIndex'): FileIndexView {
  const index = record(value, field);
  return {
    scope: parseFileIndexScope(index.scope, `${field}.scope`),
    loose: list(index.loose, `${field}.loose`).map((entry, row) =>
      parseFileIndexRow(entry, `${field}.loose[${row}]`),
    ),
    packed: list(index.packed, `${field}.packed`).map((entry, row) =>
      parseFileIndexRow(entry, `${field}.packed[${row}]`),
    ),
    requirements: list(index.requirements, `${field}.requirements`).map((entry, row) => {
      const requirementField = `${field}.requirements[${row}]`;
      const requirement = record(entry, requirementField);
      return {
        ownerModId: parseId(requirement.ownerModId, `${requirementField}.ownerModId`),
        requiredModId: parseId(requirement.requiredModId, `${requirementField}.requiredModId`),
        satisfied: bool(requirement.satisfied, `${requirementField}.satisfied`),
        warning: bool(requirement.warning, `${requirementField}.warning`),
      };
    }),
    invalidRules: optionalList(index.invalidRules, `${field}.invalidRules`).map(
      (entry, row) => {
        const ruleField = `${field}.invalidRules[${row}]`;
        const rule = record(entry, ruleField);
        return {
          target: parseFileTarget(rule.target, `${ruleField}.target`),
          origin: parseModFile(rule.origin, `${ruleField}.origin`),
        };
      },
    ),
  };
}

function parseFileIndexRow(value: unknown, field: string): FileIndexRow {
  const row = record(value, field);
  return {
    target: parseFileTarget(row.target, `${field}.target`),
    candidates: list(row.candidates, `${field}.candidates`).map((entry, index) =>
      parseFileOrigin(entry, `${field}.candidates[${index}]`),
    ),
    winner: parseFileOrigin(row.winner, `${field}.winner`),
    warningSuppressed:
      row.warningSuppressed === undefined
        ? false
        : bool(row.warningSuppressed, `${field}.warningSuppressed`),
  };
}

export const FILE_BLACKLIST_KINDS = ['deployment', 'conflict_warning'] as const;
export type FileBlacklistKind = (typeof FILE_BLACKLIST_KINDS)[number];

export const FILE_BLACKLIST_MATCHES = ['file', 'folder'] as const;
export type FileBlacklistMatch = (typeof FILE_BLACKLIST_MATCHES)[number];

export type FileMutation =
  | {
      kind: 'replace';
      origin: ModFile;
      expectedSha256: string;
      replacement: number[];
    }
  | { kind: 'set_exclusion'; origin: ModFile; excluded: boolean }
  | { kind: 'set_override'; target: FileTarget; origin: ModFile | null }
  | {
      kind: 'set_blacklist';
      target: FileTarget;
      rule: FileBlacklistKind;
      matches: FileBlacklistMatch;
      enabled: boolean;
    };

export function parseFileMutation(value: unknown, field = 'change'): FileMutation {
  const change = record(value, field);
  switch (change.kind) {
    case 'replace':
      return {
        kind: 'replace',
        origin: parseModFile(change.origin, `${field}.origin`),
        expectedSha256: text(change.expectedSha256, `${field}.expectedSha256`),
        replacement: list(change.replacement, `${field}.replacement`).map((byte, index) =>
          integer(byte, `${field}.replacement[${index}]`, 255),
        ),
      };
    case 'set_exclusion':
      return {
        kind: 'set_exclusion',
        origin: parseModFile(change.origin, `${field}.origin`),
        excluded: bool(change.excluded, `${field}.excluded`),
      };
    case 'set_override':
      return {
        kind: 'set_override',
        target: parseFileTarget(change.target, `${field}.target`),
        origin:
          change.origin === null || change.origin === undefined
            ? null
            : parseModFile(change.origin, `${field}.origin`),
      };
    case 'set_blacklist':
      return {
        kind: 'set_blacklist',
        target: parseFileTarget(change.target, `${field}.target`),
        rule: oneOf(change.rule, FILE_BLACKLIST_KINDS, `${field}.rule`),
        matches: oneOf(change.matches, FILE_BLACKLIST_MATCHES, `${field}.matches`),
        enabled: bool(change.enabled, `${field}.enabled`),
      };
    default:
      throw new WireFormatError(`${field}.kind: unknown file change`);
  }
}

export type FileMutationPreview = {
  scope: FileIndexScope;
  planId: Id;
  changes: FileMutation[];
};

export function parseFileMutationPreview(
  value: unknown,
  field = 'fileMutationPreview',
): FileMutationPreview {
  const preview = record(value, field);
  return {
    scope: parseFileIndexScope(preview.scope, `${field}.scope`),
    planId: parseId(preview.planId, `${field}.planId`),
    changes: list(preview.changes, `${field}.changes`).map((entry, index) =>
      parseFileMutation(entry, `${field}.changes[${index}]`),
    ),
  };
}

export type FileMutationApplied = { scope: FileIndexScope };

export function parseFileMutationApplied(
  value: unknown,
  field = 'fileMutationApplied',
): FileMutationApplied {
  const applied = record(value, field);
  return { scope: parseFileIndexScope(applied.scope, `${field}.scope`) };
}

export type FileMapExport = { path: string };

export function parseFileMapExport(value: unknown, field = 'fileMapExport'): FileMapExport {
  const exported = record(value, field);
  return { path: text(exported.path, `${field}.path`) };
}

export function parseSupportFacts(value: unknown, field = 'facts'): SupportFacts {
  const facts = record(value, field);
  return {
    ...(facts.appVersion === undefined || facts.appVersion === null
      ? {}
      : { appVersion: text(facts.appVersion, `${field}.appVersion`) }),
    ...(facts.os === undefined || facts.os === null
      ? {}
      : { os: text(facts.os, `${field}.os`) }),
    ...(facts.arch === undefined || facts.arch === null
      ? {}
      : { arch: text(facts.arch, `${field}.arch`) }),
    rootRole: text(facts.rootRole, `${field}.rootRole`),
    installations: integer(facts.installations, `${field}.installations`),
    profiles: integer(facts.profiles, `${field}.profiles`),
    mods: integer(facts.mods, `${field}.mods`),
    enabledMods: integer(facts.enabledMods, `${field}.enabledMods`),
    pendingOperation: bool(facts.pendingOperation, `${field}.pendingOperation`),
    unresolvedLaunches: integer(facts.unresolvedLaunches, `${field}.unresolvedLaunches`),
  };
}

export function parseSupportLogTail(value: unknown, field = 'log'): SupportLogTail {
  const log = record(value, field);
  return {
    source: oneOf(log.source, SUPPORT_LOG_SOURCES, `${field}.source`),
    tailBytes: integer(log.tailBytes, `${field}.tailBytes`),
    omittedBytes: integer(log.omittedBytes, `${field}.omittedBytes`),
    truncated: bool(log.truncated, `${field}.truncated`),
  };
}

export function parseSupportSnapshot(value: unknown, field = 'snapshot'): SupportSnapshot {
  const snapshot = record(value, field);
  return {
    snapshotId: parseId(snapshot.snapshotId, `${field}.snapshotId`),
    text: text(snapshot.text, `${field}.text`),
    bytes: integer(snapshot.bytes, `${field}.bytes`),
    facts: parseSupportFacts(snapshot.facts, `${field}.facts`),
    log: parseSupportLogTail(snapshot.log, `${field}.log`),
    redactions: integer(snapshot.redactions, `${field}.redactions`),
  };
}

function supportSha(value: unknown, field: string): string {
  const sha = text(value, field);
  if (!/^[0-9a-f]{64}$/.test(sha)) {
    throw new WireFormatError(`${field}: expected lowercase hex`);
  }
  return sha;
}

export function parseSupportExportPreview(
  value: unknown,
  field = 'exportPreview',
): SupportExportPreview {
  const preview = record(value, field);
  return {
    planId: parseId(preview.planId, `${field}.planId`),
    snapshotId: parseId(preview.snapshotId, `${field}.snapshotId`),
    destination: text(preview.destination, `${field}.destination`),
    bytes: integer(preview.bytes, `${field}.bytes`),
    sha256: supportSha(preview.sha256, `${field}.sha256`),
    replaces: bool(preview.replaces, `${field}.replaces`),
  };
}

export function parseSupportExported(value: unknown, field = 'exported'): SupportExported {
  const exported = record(value, field);
  return {
    planId: parseId(exported.planId, `${field}.planId`),
    snapshotId: parseId(exported.snapshotId, `${field}.snapshotId`),
    destination: text(exported.destination, `${field}.destination`),
    bytes: integer(exported.bytes, `${field}.bytes`),
    sha256: supportSha(exported.sha256, `${field}.sha256`),
  };
}

export function parseSupportExportHistory(
  value: unknown,
  field = 'exportHistory',
): SupportExportHistory {
  const history = record(value, field);
  return {
    entries: list(history.entries, `${field}.entries`).map((entry, index) =>
      parseSupportExportHistoryEntry(entry, `${field}.entries[${index}]`),
    ),
  };
}

export function parseSupportExportHistoryEntry(
  value: unknown,
  field = 'exportHistoryEntry',
): SupportExportHistoryEntry {
  const entry = record(value, field);
  return {
    planId: parseId(entry.planId, `${field}.planId`),
    snapshotId: parseId(entry.snapshotId, `${field}.snapshotId`),
    destination: text(entry.destination, `${field}.destination`),
    bytes: integer(entry.bytes, `${field}.bytes`),
    sha256: supportSha(entry.sha256, `${field}.sha256`),
    state: oneOf(
      entry.state,
      ['reviewed', 'attempted', 'published', 'refused'] as const,
      `${field}.state`,
    ),
  };
}

export function parseSupportClearResult(
  value: unknown,
  field = 'clearResult',
): SupportClearResult {
  const result = record(value, field);
  return {
    removed: integer(result.removed, `${field}.removed`),
    retained: integer(result.retained, `${field}.retained`),
  };
}

/** A native picker's absolute destination, or `null` when it was cancelled. */
export function parseSupportDestination(
  value: unknown,
  field = 'destination',
): string | null {
  return value === null ? null : text(value, field);
}

function optionalWireId(value: unknown, field: string): Id | null {
  return value === null || value === undefined ? null : parseId(value, field);
}

function optionalWireText(value: unknown, field: string): string | null {
  return value === null || value === undefined ? null : text(value, field);
}

export function onlyNull(value: unknown, field: string): null {
  if (value !== null) {
    throw new WireFormatError(`${field}: expected null`);
  }
  return null;
}

export function parseGameConfigStatus(value: unknown, field = 'gameConfigStatus'): GameConfigStatus {
  const status = record(value, field);
  return {
    installationId: optionalWireId(status.installationId, `${field}.installationId`),
    profileId: optionalWireId(status.profileId, `${field}.profileId`),
    configLabel: optionalWireText(status.configLabel, `${field}.configLabel`),
    programLabel: optionalWireText(status.programLabel, `${field}.programLabel`),
  };
}

export function parseConfigBindReview(
  value: unknown,
  field = 'configBindReview',
): ConfigBindReview {
  const review = record(value, field);
  return {
    planId: parseId(review.planId, `${field}.planId`),
    label: text(review.label, `${field}.label`),
    bytes: integer(review.bytes, `${field}.bytes`),
  };
}

function parseConfigProjectCounts(value: unknown, field: string): ConfigProjectCounts {
  const counts = record(value, field);
  return {
    data: integer(counts.data, `${field}.data`),
    content: integer(counts.content, `${field}.content`),
    groundcover: integer(counts.groundcover, `${field}.groundcover`),
    fallbackArchives: integer(counts.fallbackArchives, `${field}.fallbackArchives`),
  };
}

export function parseConfigProjectReview(
  value: unknown,
  field = 'configProjectReview',
): ConfigProjectReview {
  const review = record(value, field);
  return {
    planId: parseId(review.planId, `${field}.planId`),
    counts: parseConfigProjectCounts(review.counts, `${field}.counts`),
  };
}

const NATIVE_ENCODINGS = ['utf8', 'unixHex', 'windowsUtf16Hex'] as const;

export function parseExternalLaunchReview(
  value: unknown,
  field = 'externalLaunchReview',
): ExternalLaunchReview {
  const review = record(value, field);
  return {
    planId: parseId(review.planId, `${field}.planId`),
    argv: list(review.argv, `${field}.argv`).map((entry, index) =>
      text(entry, `${field}.argv[${index}]`),
    ),
    cwd: text(review.cwd, `${field}.cwd`),
    encoding: oneOf(review.encoding, NATIVE_ENCODINGS, `${field}.encoding`),
  };
}

export function parseGameStarted(value: unknown, field = 'gameStarted'): GameStarted {
  const started = record(value, field);
  return {
    pid: integer(started.pid, `${field}.pid`, 4_294_967_295),
  };
}
