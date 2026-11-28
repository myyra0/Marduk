import type {
  ClientDeploySettings,
  FileIndexScope,
  FileIndexView,
  FileMapExport,
  FileMutation,
  FileMutationApplied,
  FileMutationPreview,
  GroupChange,
  GroupPreview,
  InstallerApply,
  InstallerClosed,
  InstallerOptionId,
  InstallerPreview,
  InstallerSession,
  ImportTarget,
  OpenFolderTarget,
  Operation,
  Preview,
  ProfileTransferApplyRequest,
  ProfileTransferOutcome,
  ProfileTransferPreview,
  ProfileTransferScope,
  SaveChange,
  SaveChangeApplied,
  SaveChangePreview,
  SaveEntriesView,
  SaveLocationsView,
  SaveScope,
} from '../transport/wire';
import type {
  DownloadStatus,
  Settings,
  WorkspaceData,
} from './model';

export type DeployReview = { preview: Preview; data: WorkspaceData };
export type DeployApplied = { operation: Operation; data: WorkspaceData };

/**
 * Every mutation the shell performs. Returned data is the authoritative state
 * after the change, so a real client can map this one-to-one onto the typed
 * backend (status, snapshot, preview) and the screens need no change.
 */
export interface WorkspaceApi {
  load(): Promise<WorkspaceData>;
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
  addMod(name: string, source?: 'archive'): Promise<WorkspaceData>;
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
  installDownload(id: string): Promise<WorkspaceData>;
  installCollection(id: string): Promise<WorkspaceData>;
  setDownloadStatus(id: string, status: DownloadStatus): Promise<WorkspaceData>;
  runTool(id: string): Promise<WorkspaceData>;
  setPluginEnabled(id: string, enabled: boolean): Promise<WorkspaceData>;
  reorderPlugins(orderedIds: string[]): Promise<WorkspaceData>;
  setArchiveEnabled(id: string, enabled: boolean): Promise<WorkspaceData>;
  keepCaptured(): Promise<WorkspaceData>;
  deleteCaptured(): Promise<WorkspaceData>;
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
};
