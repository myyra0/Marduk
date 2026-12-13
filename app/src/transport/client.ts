/**
 * The desktop transport. One method per frozen Tauri command; every result is
 * validated by the wire mirrors before it reaches the UI.
 *
 * There is deliberately no generic invoke wrapper and no path or file argument
 * in this API. Selections are opaque IDs minted by the Rust process.
 */

import { Channel, invoke as tauriInvoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import {
  CLIENT_DEPLOY_SETTINGS,
  parseArchiveView,
  parseContentEditApplied,
  parseContentEditPreview,
  parseGroundcoverPanel,
  parseGroundcoverView,
  parseEnvelope,
  parseFileIndex,
  parseFileMapExport,
  parseFileMutationApplied,
  parseFileMutationPreview,
  parseFilePreview,
  parseFolderChoice,
  parseGameCatalog,
  parseGroupPreview,
  parseGroupPublished,
  parseId,
  parseInstallationScan,
  parseInstallerApply,
  parseInstallerClosed,
  parseInstallerPreview,
  parseInstallerSession,
  parseLaunchDiscard,
  parseLaunchIntent,
  parseLaunchRecord,
  parseListedInstallation,
  parseOperation,
  parseOverwriteApplied,
  parseOverwritePreview,
  parseOverwriteView,
  parseConfigBindReview,
  parseExternalLaunchReview,
  parseConfigProjectReview,
  parseGameStarted,
  parseGameConfigStatus,
  onlyNull,
  parseDiscarded,
  parseOpened,
  parsePluginView,
  parsePrepared,
  parsePreview,
  parseProfileHeader,
  parseProfileTransferOutcome,
  parseProfileTransferPreview,
  parseProfileView,
  parseProgress,
  parseReconfigurePreview,
  parseReconfigureResult,
  parseRecover,
  parseRemovedProfile,
  parseRestoreResult,
  parseSaveChangeApplied,
  parseSaveChangePreview,
  parseSaveEntriesView,
  parseSaveLocationsView,
  parseSelection,
  parseSupportClearResult,
  parseSupportDestination,
  parseSupportExported,
  parseSupportExportHistory,
  parseSupportExportPreview,
  parseSupportSnapshot,
  parseUnresolvedLaunches,
  parseSnapshot,
  parseWorkspaceStatus,
  WireFormatError,
  type ClientDeploySettings,
  type Envelope,
  type FileIndexScope,
  type ArchiveView,
  type ContentEditApplied,
  type ContentEditPreview,
  type GroundcoverEditRequest,
  type GroundcoverPanel,
  type GroundcoverView,
  type LightFlagReviewRequest,
  type FileIndexView,
  type FileMapExport,
  type FileMutation,
  type FileMutationApplied,
  type FileMutationPreview,
  type FilePreview,
  type FilePreviewRequest,
  type GameCapabilities,
  type GroupChange,
  type GroupPreview,
  type GroupPublished,
  type HeaderPatch,
  type Id,
  type InstallationScan,
  type InstallerApply,
  type InstallerClosed,
  type InstallerOptionId,
  type InstallerPreview,
  type InstallerSession,
  type ListedInstallation,
  type LaunchDiscard,
  type LaunchIntent,
  type LaunchRecord,
  type LaunchTool,
  type ModlistEdit,
  type Operation,
  type OpenFolderTarget,
  type ConfigBindReview,
  type ExternalLaunchReview,
  type ConfigProjectReview,
  type GameStarted,
  type GameConfigStatus,
  type Opened,
  type OverwriteApplied,
  type OverwriteApplyRequest,
  type OverwriteListRequest,
  type OverwritePreview,
  type OverwritePreviewRequest,
  type OverwriteView,
  type PhysicalMode,
  type Discarded,
  type ImportTarget,
  type PluginEditEntry,
  type PluginView,
  type Prepared,
  type Preview,
  type ProfileHeader,
  type ProfileTransferApplyRequest,
  type ProfileTransferOutcome,
  type ProfileTransferPreview,
  type ProfileTransferScope,
  type ProfileView,
  type Progress,
  type ReconfigureDestination,
  type ReconfigurePreview,
  type ReconfigureResult,
  type Recover,
  type RemovedProfile,
  type RestoreResult,
  type Revision,
  type SaveChange,
  type SaveChangeApplied,
  type SaveChangePreview,
  type SaveEntriesView,
  type SaveLocationsView,
  type SaveScope,
  type Selection,
  type Snapshot,
  type SupportClearResult,
  type SupportExported,
  type SupportExportHistory,
  type SupportExportPreview,
  type SupportSnapshot,
  type UnresolvedLaunch,
  type WorkspaceStatus,
} from './wire';
import { parseLaunchTool } from './wire.parsers';
import { integer, text } from './wire.special';

/** Exact command names accepted by the Rust handler. */
export const COMMANDS = [
  'pick_game_config',
  'pick_external_program',
  'pick_tool_executable',
  'game_config_status',
  'config_bind_preview',
  'config_bind_apply',
  'config_project_preview',
  'external_launch_preview',
  'game_play_apply',
  'pick_installation',
  'pick_archive',
  'archive_drop_next',
  'archive_drop_cancel',
  'archive_view',
  'light_flags_preview',
  'light_flags_apply',
  'groundcover_view',
  'groundcover_edit',
  'register_game',
  'status',
  'games',
  'scan_installations',
  'list_installations',
  'select_installation',
  'import_preview',
  'import_apply',
  'import_discard',
  'reinstall_preview',
  'order',
  'list_profiles',
  'profile_view',
  'select_profile',
  'create_profile',
  'copy_profile',
  'edit_profile',
  'remove_profile',
  'edit_modlist',
  'group_preview',
  'group_apply',
  'profile_transfer_preview',
  'profile_transfer_apply',
  'plugin_view',
  'plugin_edit',
  'open_folder',
  'deploy_preview',
  'deploy_apply',
  'restore',
  'recover',
  'operation',
  'launch_preview',
  'launch_apply',
  'launch_status',
  'launch_list',
  'overwrite_list',
  'overwrite_change_preview',
  'overwrite_change_apply',
  'launch_cleanup',
  'launch_discard',
  'launch_tools',
  'launch_tool_add',
  'tool_actions',
  're_pak_restore',
  'file_index',
  'file_map_export',
  'file_mutation_preview',
  'file_mutation_apply',
  'file_preview',
  'installer_open',
  'installer_get',
  'installer_update',
  'installer_resume',
  'installer_preview',
  'installer_apply',
  'installer_close',
  'save_locations',
  'save_entries',
  'save_change_preview',
  'save_change_apply',
  'game_reconfigure_preview',
  'game_reconfigure_apply',
  'pick_relocate_destination',
  'pick_support_export_destination',
  'support_snapshot',
  'support_export_preview',
  'support_export_apply',
  'support_exports',
  'support_clear',
] as const;

export type Command = (typeof COMMANDS)[number];
export type InvokeFn = (command: Command, args?: Record<string, unknown>) => Promise<unknown>;

export type TransportFaultKind = 'ipc' | 'invalid-response' | 'invalid-request';

/** A failure to obtain or decode a response; never a wire result. */
export class TransportFault extends Error {
  constructor(
    readonly kind: TransportFaultKind,
    message: string,
  ) {
    super(message);
    this.name = 'TransportFault';
  }
}

/** Progress is a hint keyed by operation and sequence, never a result. */
export type ProgressHandler = (progress: Progress) => void;

/**
 * Called when a progress message cannot be decoded, or the channel itself
 * fails. The caller must reload authoritative state, not retry the write.
 */
export type ProgressFaultHandler = () => void;

export type ArchiveDrop = { batchId: string; x: number; y: number };
type ArchiveImportTarget = ImportTarget | { kind: 'append'; name: string; beforeMemberId: Id };

export interface WorkspaceTransport {
  pickInstallation(gameKey?: string): Promise<Envelope<Selection | null>>;
  pickArchive(): Promise<Envelope<Selection | null>>;
  watchArchiveDrop?(listener: (drop: ArchiveDrop) => void): Promise<() => void>;
  nextDroppedArchive(batchId: string): Promise<Envelope<Selection | null>>;
  cancelArchiveDrop(batchId: string): Promise<Envelope<Discarded>>;
  archiveView(installationId: Id, profileId: Id): Promise<Envelope<ArchiveView>>;
  previewLightFlags(request: LightFlagReviewRequest): Promise<Envelope<ContentEditPreview>>;
  applyLightFlags(installationId: Id, planId: Id): Promise<Envelope<ContentEditApplied>>;
  groundcoverView(installationId: Id, profileId: Id): Promise<Envelope<GroundcoverPanel>>;
  editGroundcover(installationId: Id, request: GroundcoverEditRequest): Promise<Envelope<GroundcoverView>>;
  registerGame(selectionId: Id, gameKey?: string): Promise<Envelope<WorkspaceStatus>>;
  status(): Promise<Envelope<WorkspaceStatus>>;
  /** The declared catalogue; no selection, installation or path is involved. */
  games?(): Promise<Envelope<GameCapabilities[]>>;
  /** Read-only Steam scan scoped to the selected title. */
  scanInstallations(gameKey?: string): Promise<Envelope<InstallationScan>>;
  listInstallations(): Promise<Envelope<ListedInstallation[]>>;
  selectInstallation(installationId: Id): Promise<Envelope<WorkspaceStatus>>;
  importPreview(
    selectionId: Id,
    profileId: Id,
    atRevision: Revision,
    target: ArchiveImportTarget,
  ): Promise<Envelope<Prepared>>;
  reinstallPreview(
    selectionId: Id,
    profileId: Id,
    atRevision: Revision,
    memberId: Id,
  ): Promise<Envelope<Prepared>>;
  importApply(importId: Id): Promise<Envelope<Snapshot>>;
  importDiscard(importId: Id): Promise<Envelope<Discarded>>;
  order(atRevision: Revision, memberIds: readonly Id[]): Promise<Envelope<Snapshot>>;
  listProfiles(installationId: Id): Promise<Envelope<ProfileHeader[]>>;
  profileView(profileId: Id): Promise<Envelope<ProfileView>>;
  selectProfile(installationId: Id, profileId: Id): Promise<Envelope<ProfileView>>;
  createProfile(installationId: Id, name: string): Promise<Envelope<ProfileView>>;
  copyProfile(profileId: Id, name: string): Promise<Envelope<ProfileView>>;
  editProfile(
    profileId: Id,
    at: Revision,
    patch: HeaderPatch,
  ): Promise<Envelope<ProfileHeader>>;
  removeProfile(profileId: Id, at: Revision): Promise<Envelope<RemovedProfile>>;
  editModlist(
    profileId: Id,
    at: Revision,
    edit: ModlistEdit,
  ): Promise<Envelope<ProfileView>>;
  /** Review a group change; no document is written. */
  groupPreview?(installationId: Id, change: GroupChange): Promise<Envelope<GroupPreview>>;
  /** Publish only the reviewed group plan. */
  groupApply?(installationId: Id, planId: Id): Promise<Envelope<GroupPublished>>;
  profileTransferPreview?(
    installationId: Id,
    transfer: ProfileTransferScope,
  ): Promise<Envelope<ProfileTransferPreview>>;
  profileTransferApply?(
    installationId: Id,
    action: ProfileTransferApplyRequest['action'],
  ): Promise<Envelope<ProfileTransferOutcome>>;
  /** Read one reviewed inventory/requirements snapshot; refresh, never cache. */
  fileIndex?(installationId: Id, profileId: Id): Promise<Envelope<FileIndexView>>;
  /** Write a checked local file map; the destination is not renderer-supplied. */
  fileMapExport?(scope: FileIndexScope): Promise<Envelope<FileMapExport>>;
  /** Review exact file effects against the index handle; no bytes change yet. */
  fileMutationPreview?(
    scope: FileIndexScope,
    changes: readonly FileMutation[],
  ): Promise<Envelope<FileMutationPreview>>;
  /** Apply only the reviewed file plan by its opaque ID. */
  fileMutationApply?(
    installationId: Id,
    planId: Id,
  ): Promise<Envelope<FileMutationApplied>>;
  /** Read one bounded preview for an exact reviewed origin; no path. */
  filePreview?(request: FilePreviewRequest): Promise<Envelope<FilePreview>>;
  /** Read the profile plugin order and the live `plugins.txt` projection. */
  pluginView(installationId: Id, profileId: Id): Promise<Envelope<PluginView>>;
  /** Replace the complete non-implicit plugin set at the exact `at` token. */
  pluginEdit(
    installationId: Id,
    profileId: Id,
    at: Revision,
    entries: readonly PluginEditEntry[],
  ): Promise<Envelope<PluginView>>;
  /** Open one registered folder; the request carries IDs, never a path. */
  openFolder(target: OpenFolderTarget): Promise<Envelope<Opened>>;
  /** Physical review requires the installation's one supported mode. */
  deployPreview(
    atRevision: Revision,
    mode: PhysicalMode,
    settings: ClientDeploySettings,
  ): Promise<Envelope<Preview>>;
  deployApply(
    planId: Id,
    onProgress?: ProgressHandler,
    onProgressFault?: ProgressFaultHandler,
  ): Promise<Envelope<Operation>>;
  restore(
    installationId: Id,
    onProgress?: ProgressHandler,
    onProgressFault?: ProgressFaultHandler,
  ): Promise<Envelope<RestoreResult>>;
  recover(installationId: Id): Promise<Envelope<Recover>>;
  operation(operationId: Id): Promise<Envelope<Operation>>;
  /** Review the managed launch; no view is prepared and no process starts. */
  launchPreview(
    installationId: Id,
    atRevision: Revision,
    executable: 'game' | 'tool',
    executableId?: Id,
    arguments_?: readonly string[],
  ): Promise<Envelope<LaunchIntent>>;
  launchApply(launchId: Id): Promise<Envelope<LaunchRecord>>;
  launchStatus(launchId: Id): Promise<Envelope<LaunchRecord>>;
  /** Unresolved launches recorded for one installation, not the selection. */
  launchList(installationId: Id): Promise<Envelope<UnresolvedLaunch[]>>;
  launchCleanup(launchId: Id): Promise<Envelope<LaunchRecord>>;
  launchDiscard(launchId: Id): Promise<Envelope<LaunchDiscard>>;
  /** Bundled and persisted custom tools for one installation. */
  launchTools(installationId: Id): Promise<Envelope<LaunchTool[]>>;
  /** Persist one custom executable by its opaque picker handle. */
  addLaunchTool(
    installationId: Id,
    name: string,
    selectionId: Id,
  ): Promise<Envelope<LaunchTool>>;
  /** Tool actions the selected title declares. */
  toolActions(installationId: Id): Promise<Envelope<string[]>>;
  /** Restore stranded PAK hash patches for one installation. */
  rePakRestore(installationId: Id): Promise<Envelope<number>>;
  installerOpen(
    selectionId: Id,
    profileId: Id,
    at: Revision,
  ): Promise<Envelope<InstallerSession>>;
  installerGet(sessionId: Id): Promise<Envelope<InstallerSession>>;
  /** `desired` is the explicit state for the stable option ID. */
  installerUpdate(
    sessionId: Id,
    at: Revision,
    option: InstallerOptionId,
    desired: boolean,
  ): Promise<Envelope<InstallerSession>>;
  installerResume(
    profileId: Id,
    draftId: Id,
    selectionId?: Id,
  ): Promise<Envelope<InstallerSession>>;
  installerPreview(
    sessionId: Id,
    at: Revision,
    targets: readonly ImportTarget[],
  ): Promise<Envelope<InstallerPreview>>;
  installerApply(planId: Id): Promise<Envelope<InstallerApply>>;
  installerClose(sessionId: Id, at: Revision): Promise<Envelope<InstallerClosed>>;
  /** Reviewed save inventory and local Copy/Move/Remove. */
  saveLocations?(scope: SaveScope): Promise<Envelope<SaveLocationsView>>;
  saveEntries?(scope: SaveScope, location: string): Promise<Envelope<SaveEntriesView>>;
  saveChangePreview?(
    scope: SaveScope,
    changes: readonly SaveChange[],
  ): Promise<Envelope<SaveChangePreview>>;
  saveChangeApply?(installationId: Id, planId: Id): Promise<Envelope<SaveChangeApplied>>;
  overwriteList(request: OverwriteListRequest): Promise<Envelope<OverwriteView>>;
  overwriteChangePreview(request: OverwritePreviewRequest): Promise<Envelope<OverwritePreview>>;
  overwriteChangeApply(request: OverwriteApplyRequest): Promise<Envelope<OverwriteApplied>>;
  /** Local support seam; the Tauri command bindings are added with the UI wiring. */
  supportSnapshot?(): Promise<Envelope<SupportSnapshot>>;
  supportExportPreview?(
    snapshotId: Id,
    destination: string,
  ): Promise<Envelope<SupportExportPreview>>;
  supportExportApply?(planId: Id): Promise<Envelope<SupportExported>>;
  /** The bounded in-memory export history; takes no argument and reads no file. */
  supportExports?(): Promise<Envelope<SupportExportHistory>>;
  supportClear?(): Promise<Envelope<SupportClearResult>>;
  /** The one native destination picker; it binds nothing until a preview. */
  pickSupportExportDestination?(): Promise<Envelope<string | null>>;
  pickGameConfig?(): Promise<Envelope<Selection | null>>;
  pickExternalProgram?(): Promise<Envelope<Selection | null>>;
  /** One tool executable pick; it never replaces the remembered game program. */
  pickToolExecutable?(): Promise<Envelope<Selection | null>>;
  gameConfigStatus?(): Promise<Envelope<GameConfigStatus>>;
  configBindPreview?(installationId: Id, selectionId: Id): Promise<Envelope<ConfigBindReview>>;
  configBindApply?(planId: Id): Promise<Envelope<null>>;
  configProjectPreview?(installationId: Id, profileId: Id): Promise<Envelope<ConfigProjectReview>>;
  externalLaunchPreview?(
    installationId: Id,
    selectionId?: Id,
  ): Promise<Envelope<ExternalLaunchReview>>;
  /** One reviewed external Play: both reviews are rechecked before publication. */
  gamePlayApply?(projectPlanId: Id, launchPlanId: Id): Promise<Envelope<GameStarted>>;
  /**
   * Reconfiguration seam: review one exact destination and apply only the
   * reviewed plan.
   */
  reconfigurePreview?(
    installationId: Id,
    at: Revision,
    destination: ReconfigureDestination,
  ): Promise<Envelope<ReconfigurePreview>>;
  reconfigureApply?(installationId: Id, planId: Id): Promise<Envelope<ReconfigureResult>>;
  /** Native picker for an absent relocation destination; it binds nothing. */
  pickRelocateDestination?(): Promise<Envelope<Selection | null>>;
}

export type ChannelFactory = <T>() => Channel<T>;

function array(value: unknown, field: string): unknown[] {
  if (!Array.isArray(value)) {
    throw new WireFormatError(`${field}: expected array`);
  }
  return value;
}

const defaultChannel: ChannelFactory = <T>() => new Channel<T>();

/** Only deploy/restore carry a channel; reads and previews never do. */
function progressChannel(
  makeChannel: ChannelFactory,
  onProgress?: ProgressHandler,
  onFault?: ProgressFaultHandler,
): Channel<Progress> {
  const channel = makeChannel<Progress>();
  channel.onmessage = (raw: unknown) => {
    try {
      const progress = parseProgress(raw);
      onProgress?.(progress);
    } catch {
      onFault?.();
    }
  };
  return channel;
}

/**
 * Refuse a settings choice outside the client vocabulary, before any IPC call.
 * Both named choices are requestable; `full` is never converted to
 * `assets_only`.
 */
function requireClientSettings(settings: ClientDeploySettings): ClientDeploySettings {
  if (!(CLIENT_DEPLOY_SETTINGS as readonly string[]).includes(settings)) {
    throw new TransportFault(
      'invalid-request',
      'deploy_preview: unknown settings choice; request assets_only or full',
    );
  }
  return settings;
}

export function createTauriTransport(
  invoke: InvokeFn = tauriInvoke,
  makeChannel: ChannelFactory = defaultChannel,
): WorkspaceTransport {
  async function request<T>(
    command: Command,
    args: Record<string, unknown> | undefined,
    parseResult: (value: unknown, field: string) => T,
  ): Promise<Envelope<T>> {
    let raw: unknown;
    try {
      raw = args === undefined ? await invoke(command) : await invoke(command, args);
    } catch {
      throw new TransportFault('ipc', `${command}: request failed`);
    }
    try {
      return parseEnvelope(raw, parseResult);
    } catch {
      throw new TransportFault('invalid-response', `${command}: refused an invalid response`);
    }
  }

  return {
    pickInstallation: (gameKey) =>
      request(
        'pick_installation',
        gameKey === undefined ? undefined : { gameKey },
        parseSelection,
      ),
    pickArchive: () => request('pick_archive', undefined, parseSelection),
    watchArchiveDrop: invoke === tauriInvoke
      ? (listener) => listen<unknown>('archive-drop', ({ payload }) => {
          if (typeof payload !== 'object' || payload === null) return;
          const { batchId, x, y } = payload as Partial<ArchiveDrop>;
          if (typeof x !== 'number' || !Number.isFinite(x) ||
              typeof y !== 'number' || !Number.isFinite(y)) return;
          let id: string;
          try {
            id = parseId(batchId, 'batchId');
          } catch {
            return;
          }
          listener({ batchId: id, x, y });
        }, { target: 'main' })
      : undefined,
    nextDroppedArchive: (batchId) => request('archive_drop_next', { batchId }, parseSelection),
    cancelArchiveDrop: (batchId) => request('archive_drop_cancel', { batchId }, parseDiscarded),
    archiveView: (installationId, profileId) =>
      request('archive_view', { installationId, profileId }, parseArchiveView),
    previewLightFlags: (args) => request('light_flags_preview', { request: args }, parseContentEditPreview),
    applyLightFlags: (installationId, planId) =>
      request('light_flags_apply', { installationId, planId }, parseContentEditApplied),
    groundcoverView: (installationId, profileId) =>
      request('groundcover_view', { installationId, profileId }, parseGroundcoverPanel),
    editGroundcover: (installationId, args) =>
      request('groundcover_edit', { installationId, request: args }, parseGroundcoverView),
    registerGame: (selectionId, gameKey) =>
      request(
        'register_game',
        gameKey === undefined ? { selectionId } : { selectionId, gameKey },
        parseWorkspaceStatus,
      ),
    status: () => request('status', undefined, parseWorkspaceStatus),
    games: () => request('games', undefined, parseGameCatalog),
    scanInstallations: (gameKey) =>
      request(
        'scan_installations',
        gameKey === undefined ? undefined : { gameKey },
        parseInstallationScan,
      ),
    listInstallations: () =>
      request('list_installations', undefined, (value, field) =>
        array(value, field).map((entry, index) =>
          parseListedInstallation(entry, `${field}[${index}]`),
        ),
      ),
    selectInstallation: (installationId) =>
      request('select_installation', { installationId }, parseWorkspaceStatus),
    importPreview: (selectionId, profileId, atRevision, target) =>
      request('import_preview', { selectionId, profileId, atRevision, target }, parsePrepared),
    reinstallPreview: (selectionId, profileId, atRevision, memberId) =>
      request(
        'reinstall_preview',
        { selectionId, profileId, atRevision, memberId },
        parsePrepared,
      ),
    importApply: (importId) => request('import_apply', { importId }, parseSnapshot),
    importDiscard: (importId) =>
      request('import_discard', { importId }, parseDiscarded),
    order: (atRevision, memberIds) =>
      request('order', { atRevision, memberIds: [...memberIds] }, parseSnapshot),
    listProfiles: (installationId) =>
      request('list_profiles', { installationId }, (value, field) =>
        array(value, field).map((entry, index) =>
          parseProfileHeader(entry, `${field}[${index}]`),
        ),
      ),
    profileView: (profileId) => request('profile_view', { profileId }, parseProfileView),
    selectProfile: (installationId, profileId) =>
      request('select_profile', { installationId, profileId }, parseProfileView),
    createProfile: (installationId, name) =>
      request('create_profile', { installationId, name }, parseProfileView),
    copyProfile: (profileId, name) =>
      request('copy_profile', { profileId, name }, parseProfileView),
    editProfile: (profileId, at, patch) =>
      request('edit_profile', { profileId, at, patch }, parseProfileHeader),
    removeProfile: (profileId, at) =>
      request('remove_profile', { profileId, at }, parseRemovedProfile),
    editModlist: (profileId, at, edit) =>
      request('edit_modlist', { profileId, at, edit }, parseProfileView),
    groupPreview: (installationId, change) =>
      request('group_preview', { installationId, change }, parseGroupPreview),
    groupApply: (installationId, planId) =>
      request('group_apply', { installationId, planId }, parseGroupPublished),
    profileTransferPreview: (installationId, transfer) =>
      request(
        'profile_transfer_preview',
        { installationId, transfer },
        parseProfileTransferPreview,
      ),
    profileTransferApply: (installationId, action) =>
      request(
        'profile_transfer_apply',
        { installationId, action },
        parseProfileTransferOutcome,
      ),
    fileIndex: (installationId, profileId) =>
      request('file_index', { installationId, profileId }, parseFileIndex),
    fileMapExport: (scope) =>
      request('file_map_export', { scope }, parseFileMapExport),
    fileMutationPreview: (scope, changes) =>
      request(
        'file_mutation_preview',
        { scope, changes: [...changes] },
        parseFileMutationPreview,
      ),
    fileMutationApply: (installationId, planId) =>
      request(
        'file_mutation_apply',
        { installationId, planId },
        parseFileMutationApplied,
      ),
    filePreview: (preview) =>
      request(
        'file_preview',
        {
          scope: preview.scope,
          generation: preview.generation,
          origin: preview.origin,
        },
        parseFilePreview,
      ),
    pluginView: (installationId, profileId) =>
      request('plugin_view', { installationId, profileId }, parsePluginView),
    pluginEdit: (installationId, profileId, at, entries) =>
      request(
        'plugin_edit',
        { installationId, profileId, at, entries: [...entries] },
        parsePluginView,
      ),
    openFolder: (target) => request('open_folder', { ...target }, parseOpened),
    deployPreview: async (atRevision, mode, settings) =>
      request(
        'deploy_preview',
        { atRevision, mode, settings: requireClientSettings(settings) },
        parsePreview,
      ),
    deployApply: (planId, onProgress, onProgressFault) =>
      request(
        'deploy_apply',
        { planId, onProgress: progressChannel(makeChannel, onProgress, onProgressFault) },
        parseOperation,
      ),
    restore: (installationId, onProgress, onProgressFault) =>
      request(
        'restore',
        {
          installationId,
          onProgress: progressChannel(makeChannel, onProgress, onProgressFault),
        },
        parseRestoreResult,
      ),
    operation: (operationId) => request('operation', { operationId }, parseOperation),
    recover: (installationId) => request('recover', { installationId }, parseRecover),
    launchPreview: (installationId, atRevision, executable, executableId, arguments_) =>
      request(
        'launch_preview',
        {
          installationId,
          atRevision,
          executableKind: executable,
          executableId,
          ...(arguments_ === undefined || arguments_.length === 0
            ? {}
            : { arguments: [...arguments_] }),
        },
        parseLaunchIntent,
      ),
    launchApply: (launchId) => request('launch_apply', { launchId }, parseLaunchRecord),
    launchStatus: (launchId) => request('launch_status', { launchId }, parseLaunchRecord),
    launchList: (installationId) =>
      request('launch_list', { installationId }, parseUnresolvedLaunches),
    launchCleanup: (launchId) => request('launch_cleanup', { launchId }, parseLaunchRecord),
    launchDiscard: (launchId) => request('launch_discard', { launchId }, parseLaunchDiscard),
    launchTools: (installationId) =>
      request('launch_tools', { installationId }, (value, field) =>
        array(value, field).map((entry, index) =>
          parseLaunchTool(entry, `${field}[${index}]`),
        ),
      ),
    addLaunchTool: (installationId, name, selectionId) =>
      request(
        'launch_tool_add',
        { installationId, name, selectionId },
        parseLaunchTool,
      ),
    toolActions: (installationId) =>
      request('tool_actions', { installationId }, (value, field) =>
        array(value, field).map((entry, index) => text(entry, `${field}[${index}]`)),
      ),
    rePakRestore: (installationId) =>
      request('re_pak_restore', { installationId }, (value, field) =>
        integer(value, field),
      ),
    installerOpen: (selectionId, profileId, at) =>
      request(
        'installer_open',
        { selectionId, profileId, at },
        parseInstallerSession,
      ),
    installerGet: (sessionId) =>
      request('installer_get', { sessionId }, parseInstallerSession),
    installerUpdate: (sessionId, at, option, desired) =>
      request(
        'installer_update',
        { sessionId, at, option, desired },
        parseInstallerSession,
      ),
    installerResume: (profileId, draftId, selectionId) =>
      request(
        'installer_resume',
        { profileId, draftId, selectionId },
        parseInstallerSession,
      ),
    installerPreview: (sessionId, at, targets) =>
      request(
        'installer_preview',
        { sessionId, at, targets: [...targets] },
        parseInstallerPreview,
      ),
    installerApply: (planId) =>
      request('installer_apply', { planId }, parseInstallerApply),
    installerClose: (sessionId, at) =>
      request('installer_close', { sessionId, at }, parseInstallerClosed),
    saveLocations: (scope) =>
      request('save_locations', { scope }, parseSaveLocationsView),
    saveEntries: (scope, location) =>
      request('save_entries', { scope, location }, parseSaveEntriesView),
    saveChangePreview: (scope, changes) =>
      request(
        'save_change_preview',
        { scope, changes: [...changes] },
        parseSaveChangePreview,
      ),
    saveChangeApply: (installationId, planId) =>
      request(
        'save_change_apply',
        { installationId, planId },
        parseSaveChangeApplied,
      ),
    overwriteList: (args) => request('overwrite_list', { request: args }, parseOverwriteView),
    overwriteChangePreview: (args) =>
      request('overwrite_change_preview', { request: args }, parseOverwritePreview),
    overwriteChangeApply: (args) =>
      request('overwrite_change_apply', { request: args }, parseOverwriteApplied),
    reconfigurePreview: (installationId, at, destination) =>
      request(
        'game_reconfigure_preview',
        { installationId, at, destination },
        parseReconfigurePreview,
      ),
    reconfigureApply: (installationId, planId) =>
      request(
        'game_reconfigure_apply',
        { installationId, planId },
        parseReconfigureResult,
      ),
    supportSnapshot: () => request('support_snapshot', undefined, parseSupportSnapshot),
    supportExportPreview: (snapshotId, destination) =>
      request(
        'support_export_preview',
        { snapshotId, destination },
        parseSupportExportPreview,
      ),
    supportExportApply: (planId) =>
      request('support_export_apply', { planId }, parseSupportExported),
    supportExports: () => request('support_exports', undefined, parseSupportExportHistory),
    supportClear: () => request('support_clear', undefined, parseSupportClearResult),
    pickSupportExportDestination: () =>
      request(
        'pick_support_export_destination',
        undefined,
        parseSupportDestination,
      ),
    pickGameConfig: () => request('pick_game_config', undefined, parseSelection),
    pickExternalProgram: () => request('pick_external_program', undefined, parseSelection),
    pickToolExecutable: () => request('pick_tool_executable', undefined, parseSelection),
    gameConfigStatus: () => request('game_config_status', undefined, parseGameConfigStatus),
    configBindPreview: (installationId, selectionId) =>
      request(
        'config_bind_preview',
        { installationId, selectionId },
        parseConfigBindReview,
      ),
    configBindApply: (planId) => request('config_bind_apply', { planId }, onlyNull),
    configProjectPreview: (installationId, profileId) =>
      request(
        'config_project_preview',
        { installationId, profileId },
        parseConfigProjectReview,
      ),
    externalLaunchPreview: (installationId, selectionId) =>
      request(
        'external_launch_preview',
        selectionId === undefined ? { installationId } : { installationId, selectionId },
        parseExternalLaunchReview,
      ),
    gamePlayApply: (projectPlanId, launchPlanId) =>
      request('game_play_apply', { projectPlanId, launchPlanId }, parseGameStarted),
    pickRelocateDestination: () =>
      request('pick_relocate_destination', undefined, (value, field) =>
        value === null ? null : parseFolderChoice(value, field),
      ),
  };
}

export function isTransportFault(error: unknown): error is TransportFault {
  return error instanceof TransportFault;
}
