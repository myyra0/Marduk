import type {
  ArchiveView,
  ContentEditApplied,
  ContentEditPreview,
  GroundcoverEditRequest,
  GroundcoverPanel,
  GroundcoverView,
  ClientDeploySettings,
  FileIndexScope,
  FileIndexView,
  FileMapExport,
  FileMutation,
  FileMutationApplied,
  FileMutationPreview,
  GameCapabilities,
  GroupChange,
  GroupPreview,
  InstallationScan,
  OverwriteApplied,
  OverwriteApplyRequest,
  OverwritePreview,
  OverwritePreviewRequest,
  InstallerApply,
  InstallerClosed,
  InstallerOptionId,
  InstallerPreview,
  InstallerSession,
  ImportTarget,
  LaunchDiscard,
  LaunchRecord,
  OpenFolderTarget,
  ConfigBindReview,
  ExternalLaunchReview,
  ConfigProjectReview,
  GameStarted,
  GameConfigStatus,
  Operation,
  Prepared,
  Preview,
  ProfileTransferApplyRequest,
  ProfileTransferOutcome,
  ProfileTransferPreview,
  ProfileTransferScope,
  ReconfigureDestination,
  ReconfigurePreview,
  ReconfigureResult,
  SaveChange,
  SaveChangeApplied,
  SaveChangePreview,
  SaveEntriesView,
  SaveLocationsView,
  SaveScope,
  Selection,
  SupportClearResult,
  SupportExported,
  SupportExportHistory,
  SupportExportPreview,
  SupportSnapshot,
  UnresolvedLaunch,
} from '../transport/wire';
import type { ArchiveDrop } from '../transport/client';
import type {
  DownloadStatus,
  Settings,
  WorkspaceData,
} from './model';

export type DeployReview = { preview: Preview; data: WorkspaceData };
export type DeployApplied = { operation: Operation; data: WorkspaceData };
/** The published record and the authoritative workspace after it. */
export type ReconfigureApplied = { result: ReconfigureResult; data: WorkspaceData };

/**
 * Every mutation the shell performs. Returned data is the authoritative state
 * after the change, so a real client can map this one-to-one onto the typed
 * backend (status, snapshot, preview) and the screens need no change.
 */
export interface WorkspaceApi {
  load(): Promise<WorkspaceData>;
  /** The declared built-in catalogue; no installation is required. */
  games(): Promise<GameCapabilities[]>;
  selectInstallation(installationId: string): Promise<WorkspaceData>;
  selectProfile(profileId: string): Promise<WorkspaceData>;
  updateMods(
    ids: string[],
    patch: { enabled?: boolean; category?: string; name?: string; notes?: string },
  ): Promise<WorkspaceData>;
  reorderEntries(profileId: string, orderedEntryIds: string[]): Promise<WorkspaceData>;
  createSeparator(name?: string): Promise<WorkspaceData>;
  renameSeparator(separatorId: string, name: string): Promise<WorkspaceData>;
  removeSeparator(separatorId: string): Promise<WorkspaceData>;
  setSeparatorCollapsed(separatorId: string, collapsed: boolean): Promise<WorkspaceData>;
  removeMods(ids: string[]): Promise<WorkspaceData>;
  createProfile(name: string, cloneFrom?: string): Promise<WorkspaceData>;
  deleteProfile(profileId: string): Promise<WorkspaceData>;
  groupPreview?(change: GroupChange): Promise<GroupPreview>;
  groupApply?(planId: string): Promise<WorkspaceData>;
  profileTransferPreview?(transfer: ProfileTransferScope): Promise<ProfileTransferPreview>;
  profileTransferApply?(
    action: ProfileTransferApplyRequest['action'],
  ): Promise<ProfileTransferOutcome>;
  fileIndex?(installationId: string, profileId: string): Promise<FileIndexView>;
  fileMapExport?(scope: FileIndexScope): Promise<FileMapExport>;
  fileMutationPreview?(
    scope: FileIndexScope,
    changes: readonly FileMutation[],
  ): Promise<FileMutationPreview>;
  fileMutationApply?(installationId: string, planId: string): Promise<FileMutationApplied>;
  reviewDeploy(settings?: ClientDeploySettings): Promise<DeployReview>;
  applyDeploy(planId: string): Promise<DeployApplied>;
  deploy(profileId: string): Promise<WorkspaceData>;
  restore(): Promise<WorkspaceData>;
  recover(): Promise<WorkspaceData>;
  launch(): Promise<WorkspaceData>;
  openFolder(target: OpenFolderTarget): Promise<void>;
  saveSettings(settings: Settings): Promise<WorkspaceData>;
  addMod(name: string): Promise<WorkspaceData>;
  previewArchive?(name: string, selectionId?: string, beforeMemberId?: string): Promise<Prepared | null>;
  applyArchive?(importId: string): Promise<WorkspaceData>;
  discardArchive?(importId: string): Promise<void>;
  watchArchiveDrop?(listener: (drop: ArchiveDrop) => void): Promise<() => void>;
  nextDroppedArchive?(batchId: string): Promise<Selection | null>;
  cancelArchiveDrop?(batchId: string): Promise<void>;
  archiveView?(installationId: string, profileId: string): Promise<ArchiveView>;
  previewLightFlags?(installationId: string, profileId: string, names: string[], enabled: boolean): Promise<ContentEditPreview>;
  applyLightFlags?(installationId: string, planId: string): Promise<ContentEditApplied>;
  groundcoverView?(installationId: string, profileId: string): Promise<GroundcoverPanel>;
  editGroundcover?(installationId: string, request: GroundcoverEditRequest): Promise<GroundcoverView>;
  installerOpen?(selectionId: string, profileId: string, at: string): Promise<InstallerSession>;
  installerGet?(sessionId: string): Promise<InstallerSession>;
  installerUpdate?(
    sessionId: string,
    at: string,
    option: InstallerOptionId,
    desired: boolean,
  ): Promise<InstallerSession>;
  installerResume?(profileId: string, draftId: string, selectionId?: string): Promise<InstallerSession>;
  installerPreview?(
    sessionId: string,
    at: string,
    targets: readonly ImportTarget[],
  ): Promise<InstallerPreview>;
  installerApply?(planId: string): Promise<InstallerApply>;
  installerClose?(sessionId: string, at: string): Promise<InstallerClosed>;
  saveLocations?(scope: SaveScope): Promise<SaveLocationsView>;
  saveEntries?(scope: SaveScope, location: string): Promise<SaveEntriesView>;
  saveChangePreview?(scope: SaveScope, changes: readonly SaveChange[]): Promise<SaveChangePreview>;
  saveChangeApply?(installationId: string, planId: string): Promise<SaveChangeApplied>;
  /** Local support diagnostics; remote sharing has no route here. */
  supportSnapshot?(): Promise<SupportSnapshot>;
  supportExportPreview?(
    snapshotId: string,
    destination: string,
  ): Promise<SupportExportPreview>;
  supportExportApply?(planId: string): Promise<SupportExported>;
  /** The bounded in-memory export history; no filesystem read. */
  supportExports?(): Promise<SupportExportHistory>;
  supportClear?(): Promise<SupportClearResult>;
  /** The one explicit export destination picker; it writes nothing. */
  pickSupportExportDestination?(): Promise<string | null>;
  pickGameConfig?(): Promise<Selection | null>;
  pickExternalProgram?(): Promise<Selection | null>;
  pickToolExecutable?(): Promise<Selection | null>;
  gameConfigStatus?(): Promise<GameConfigStatus>;
  configBindPreview?(installationId: string, selectionId: string): Promise<ConfigBindReview>;
  configBindApply?(planId: string): Promise<null>;
  configProjectPreview?(installationId: string, profileId: string): Promise<ConfigProjectReview>;
  externalLaunchPreview?(
    installationId: string,
    selectionId?: string,
  ): Promise<ExternalLaunchReview>;
  /** One reviewed external Play: publish the config, then start the game. */
  gamePlayApply?(projectPlanId: string, launchPlanId: string): Promise<GameStarted>;
  /** Discover Steam candidates for the selected catalogue title. */
  scanInstallations?(gameKey: string): Promise<InstallationScan>;
  /** Choose an existing installation for the selected title; the handle stays opaque. */
  pickInstallation?(gameKey?: string): Promise<Selection | null>;
  /** Register the reviewed folder handle for its title. */
  registerInstallation?(selectionId: string, gameKey: string): Promise<WorkspaceData>;
  /** Choose an absent relocation destination; returns a one-use handle or null. */
  pickRelocateDestination?(): Promise<Selection | null>;
  /** Discard one recorded launch by its typed id. */
  launchDiscard?(launchId: string): Promise<LaunchDiscard>;
  /** The unresolved launches recorded for one installation. */
  launchList?(installationId: string): Promise<UnresolvedLaunch[]>;
  /** Run the safe cleanup for one recorded launch by its typed id. */
  launchCleanup?(launchId: string): Promise<LaunchRecord>;
  /** Review a rebind or relocation; no bytes move before Apply. */
  reconfigurePreview?(
    installationId: string,
    at: string,
    destination: ReconfigureDestination,
  ): Promise<ReconfigurePreview>;
  /** Apply only the reviewed plan id and reload the published record. */
  reconfigureApply?(
    installationId: string,
    planId: string,
  ): Promise<ReconfigureApplied>;
  installDownload(id: string): Promise<WorkspaceData>;
  installCollection(id: string): Promise<WorkspaceData>;
  setDownloadStatus(id: string, status: DownloadStatus): Promise<WorkspaceData>;
  runTool(id: string): Promise<WorkspaceData>;
  /** Persist a custom executable by its opaque picker handle. */
  addTool?(
    installationId: string,
    selectionId: string,
    name: string,
  ): Promise<WorkspaceData>;
  /** Restore stranded PAK hash patches for the selected installation. */
  rePakRestore?(installationId: string): Promise<WorkspaceData>;
  setPluginEnabled(id: string, enabled: boolean): Promise<WorkspaceData>;
  reorderPlugins(orderedIds: string[]): Promise<WorkspaceData>;
  previewOverwrite(request: OverwritePreviewRequest): Promise<OverwritePreview>;
  applyOverwrite(request: OverwriteApplyRequest): Promise<OverwriteApplied>;
  addInstallation(label: string, path: string): Promise<WorkspaceData>;
  finishSetup(installationId: string, profileName: string): Promise<WorkspaceData>;
}

/** The transport adapter always provides the installer methods it exposes. */
export type TransportWorkspaceApi = WorkspaceApi & {
  installerOpen: NonNullable<WorkspaceApi['installerOpen']>;
  installerGet: NonNullable<WorkspaceApi['installerGet']>;
  installerUpdate: NonNullable<WorkspaceApi['installerUpdate']>;
  installerResume: NonNullable<WorkspaceApi['installerResume']>;
  installerPreview: NonNullable<WorkspaceApi['installerPreview']>;
  installerApply: NonNullable<WorkspaceApi['installerApply']>;
  installerClose: NonNullable<WorkspaceApi['installerClose']>;
  saveLocations: NonNullable<WorkspaceApi['saveLocations']>;
  saveEntries: NonNullable<WorkspaceApi['saveEntries']>;
  saveChangePreview: NonNullable<WorkspaceApi['saveChangePreview']>;
  saveChangeApply: NonNullable<WorkspaceApi['saveChangeApply']>;
  supportSnapshot: NonNullable<WorkspaceApi['supportSnapshot']>;
  supportExportPreview: NonNullable<WorkspaceApi['supportExportPreview']>;
  supportExportApply: NonNullable<WorkspaceApi['supportExportApply']>;
  supportExports: NonNullable<WorkspaceApi['supportExports']>;
  supportClear: NonNullable<WorkspaceApi['supportClear']>;
  pickSupportExportDestination: NonNullable<WorkspaceApi['pickSupportExportDestination']>;
  scanInstallations: NonNullable<WorkspaceApi['scanInstallations']>;
  pickInstallation: NonNullable<WorkspaceApi['pickInstallation']>;
  registerInstallation: NonNullable<WorkspaceApi['registerInstallation']>;
  pickRelocateDestination: NonNullable<WorkspaceApi['pickRelocateDestination']>;
  launchDiscard: NonNullable<WorkspaceApi['launchDiscard']>;
  launchList: NonNullable<WorkspaceApi['launchList']>;
  launchCleanup: NonNullable<WorkspaceApi['launchCleanup']>;
  reconfigurePreview: NonNullable<WorkspaceApi['reconfigurePreview']>;
  reconfigureApply: NonNullable<WorkspaceApi['reconfigureApply']>;
};
