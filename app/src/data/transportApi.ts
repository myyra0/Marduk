/**
 * Product-shell adapter over the typed desktop transport.
 *
 * Installation, profile and member projection lives here. Status, import,
 * deploy, restore, recovery and managed launch are delegated to the one
 * transport session so the shell and the harness share the same invalidation
 * and reconciliation rules.
 */

import { describeBlocker } from '../format';
import type { DeployApplied, DeployReview, ReconfigureApplied, TransportWorkspaceApi } from './api';
import { loadDesktopPreferences, saveDesktopPreferences } from './desktopPreferences';
import type {
  DownloadStatus,
  Installation,
  ModDefinition,
  PendingRecovery,
  Plugin,
  Profile,
  ProfileEntry,
  Settings,
  Tool,
  WorkspaceData,
} from './model';
import {
  conflictsFrom,
  createTransportSession,
  pendingRecoveryFrom,
  type SessionFailure,
  type SessionResult,
  type SessionState,
} from './transportSession';
import type { WorkspaceTransport } from '../transport/client';
import type {
  Envelope,
  FileIndexScope,
  FileMutation,
  GameCapabilities,
  GroupChange,
  HeaderPatch,
  LaunchTool,
  ListedInstallation,
  OpenFolderTarget,
  PluginView,
  Preview,
  ProfileHeader,
  ProfileTransferApplyRequest,
  ProfileTransferScope,
  ProfileView,
  ReconfigureDestination,
  SaveChange,
  SaveScope,
  SupportClearResult,
  SupportExported,
  SupportExportHistory,
  SupportExportPreview,
  SupportSnapshot,
  ManagedMode,
  PhysicalMode,
  WorkspaceStatus,
} from '../transport/wire';

/** A typed refusal that carries the stable workspace code when there is one. */
export class WorkspaceRequestError extends Error {
  constructor(
    readonly code: string | null,
    message: string,
    readonly backendMessage?: string,
  ) {
    super(message);
    this.name = 'WorkspaceRequestError';
  }
}

function resultOf<T>(envelope: Envelope<T>, action: string): T {
  if (envelope.ok) {
    return envelope.result;
  }
  throw new WorkspaceRequestError(
    envelope.error.code,
    `${action}: ${describeBlocker(envelope.error)}`,
    envelope.error.message ?? undefined,
  );
}

export function describeSessionFailure(failure: SessionFailure): string {
  switch (failure.kind) {
    case 'unavailable':
      return failure.blocker === null
        ? failure.detail
        : `${failure.detail}: ${describeBlocker(failure.blocker)}`;
    case 'cancelled':
      return `${failure.selection} selection was cancelled`;
    case 'invalidated':
      return failure.code === null
        ? 'the reviewed state changed; review again'
        : `${failure.code}; review again`;
    case 'rejected':
      return describeBlocker(failure.error);
    case 'busy':
      return 'another operation is already pending';
    case 'invalid-request':
      return failure.detail;
    case 'fault':
      return failure.message;
  }
}

function unwrapSession<T>(result: SessionResult<T>, action: string): T {
  if (result.ok) {
    return result.value;
  }
  const failure = result.failure;
  const code =
    failure.kind === 'unavailable'
      ? (failure.blocker?.code ?? null)
      : failure.kind === 'invalidated'
        ? failure.code
        : failure.kind === 'rejected'
          ? failure.error.code
          : failure.kind === 'busy'
            ? 'Busy'
            : null;
  throw new WorkspaceRequestError(
    code,
    `${action}: ${describeSessionFailure(failure)}`,
  );
}

function unsupported(domain: string): never {
  throw new WorkspaceRequestError(
    null,
    `${domain} are not part of this workspace yet; nothing was changed.`,
  );
}

const CONTENT_LIST_PLUGIN_MESSAGE =
  'This title uses a content-list plugin format; plugin rows are unavailable in this window.';

export type ProjectionInput = {
  status: WorkspaceStatus;
  installations: ListedInstallation[];
  headers: ProfileHeader[];
  views: ReadonlyMap<string, ProfileView>;
  pluginView: PluginView | null;
  pluginError: string | null;
  contentEditing?: WorkspaceData['contentEditing'];
  tools: Tool[];
  toolActions: string[];
  toolsError: string | null;
  overwrite: WorkspaceData['overwrite'];
  overwriteError: string | null;
  collapsed: ReadonlySet<string>;
  settings: Settings;
  preview: Preview | null;
  recoveryMessage: string | null;
};

type Mapping = {
  status: WorkspaceStatus;
  installations: ListedInstallation[];
  headers: ProfileHeader[];
  views: Map<string, ProfileView>;
  pluginView: PluginView | null;
  pluginError: string | null;
  contentEditing?: WorkspaceData['contentEditing'];
  tools: Tool[];
  toolActions: string[];
  toolsError: string | null;
  overwrite: WorkspaceData['overwrite'];
  overwriteError: string | null;
};

function toolFrom(tool: LaunchTool): Tool {
  return {
    id: tool.id,
    name: tool.name,
    status: 'ready',
    note: tool.bundled ? 'Bundled with the game' : 'Custom executable',
    lastRun: null,
    bundled: tool.bundled,
    executable: tool.executable,
  };
}

function monogram(label: string): string {
  return label.trim().slice(0, 1).toUpperCase() || '?';
}

function installationFromListed(listed: ListedInstallation): Installation {
  return {
    id: listed.id,
    label: listed.label,
    // The renderer never receives a filesystem path; the native picker and
    // backend own it.
    path: '',
    source: listed.gameKey,
    version: '',
    monogram: monogram(listed.label),
    detected: listed.target.available,
    gameKey: listed.gameKey,
    targetAvailability: listed.target,
    revision: listed.revision,
  };
}

function installationFromStatus(status: WorkspaceStatus): Installation | null {
  const installation = status.installation;
  if (installation == null) {
    return null;
  }
  return {
    id: installation.id,
    label: installation.label,
    path: '',
    source: '',
    version: '',
    monogram: monogram(installation.label),
    detected: false,
  };
}

function entriesFromView(view: ProfileView, collapsed: ReadonlySet<string>): ProfileEntry[] {
  return view.rows.map((row) =>
    row.kind === 'mod'
      ? {
          kind: 'mod',
          modId: row.memberId,
          enabled: row.enabled ?? false,
          pinned: false,
        }
      : {
          kind: 'separator',
          id: row.memberId,
          name: row.name,
          collapsed: collapsed.has(row.memberId),
        },
  );
}

function entriesFromSnapshot(status: WorkspaceStatus): ProfileEntry[] {
  return (status.profile?.members ?? []).map((member) => ({
    kind: 'mod',
    modId: member.id,
    enabled: member.enabled,
    pinned: false,
  }));
}

function libraryFromView(view: ProfileView | undefined): ModDefinition[] {
  if (view === undefined) {
    return [];
  }
  return view.rows
    .filter((row) => row.kind === 'mod')
    .map((row) => ({
      id: row.memberId,
      modId: row.modId ?? row.memberId,
      name: row.name || row.memberId,
      version: '',
      // The category menu is presentation-only and has no workspace field yet.
      category: '—',
      source: '',
      author: '',
      installedAt: '',
      size: '',
      notes: row.notes ?? '',
      missingMaster: null,
      files: [],
    }));
}

function libraryFromSnapshot(status: WorkspaceStatus): ModDefinition[] {
  return (status.profile?.members ?? []).map((member) => ({
    id: member.id,
    modId: member.modId,
    name: member.displayName || member.id,
    version: '',
    category: '—',
    source: '',
    author: '',
    installedAt: '',
    size: '',
    notes: '',
    missingMaster: null,
    files: [],
  }));
}

function pluginsFrom(view: PluginView | null): Plugin[] {
  if (view === null) {
    return [];
  }
  const live = new Map(
    view.live.entries.map((entry) => [entry.name.toLowerCase(), entry.enabled]),
  );
  return view.profile.map((entry) => ({
    id: entry.name,
    name: entry.name,
    enabled: entry.enabled,
    origin: entry.implicit ? 'Implicit' : '',
    missingMaster: null,
    implicit: entry.implicit,
    // A missing live file or entry is unknown, never a fabricated "off".
    liveEnabled: view.live.absent ? null : (live.get(entry.name.toLowerCase()) ?? null),
  }));
}

function recoveryFrom(
  status: WorkspaceStatus,
  message: string | null,
): PendingRecovery | null {
  const pending = pendingRecoveryFrom(status);
  if (pending !== null && message !== null) {
    return { ...pending, blocker: message };
  }
  return pending;
}

/** Project one authoritative read into the product shell's view model. */
export function projectWorkspace(input: ProjectionInput): WorkspaceData {
  const {
    status,
    headers,
    views,
    pluginView,
    pluginError,
    contentEditing,
    tools,
    toolActions,
    toolsError,
    overwrite,
    overwriteError,
    collapsed,
    settings,
    preview,
    recoveryMessage,
  } = input;
  const selectedId =
    status.profile?.id ?? headers.find((header) => header.isDefault)?.id ?? headers[0]?.id;
  const selectedView = selectedId === undefined ? undefined : views.get(selectedId);

  const installations = input.installations.map(installationFromListed);
  if (installations.length === 0) {
    const fallback = installationFromStatus(status);
    if (fallback !== null) {
      installations.push(fallback);
    }
  }
  const activeInstallationId =
    status.installation?.id ??
    input.installations.find((entry) => entry.selected)?.id ??
    installations[0]?.id ??
    '';

  const profiles: Profile[] = headers.map((header) => {
    const view = views.get(header.id);
    const entries =
      view !== undefined
        ? entriesFromView(view, collapsed)
        : header.id === status.profile?.id
          ? entriesFromSnapshot(status)
          : [];
    return {
      id: header.id,
      name: header.name,
      entries,
      deployedAt:
        status.activeGenerationId != null &&
        status.activeProfileId === header.id
          ? status.activeGenerationId
          : null,
      ...(header.kind == null ? {} : { kind: header.kind }),
    };
  });

  const selectedProfile = status.profile;
  if (
    selectedProfile != null &&
    !profiles.some((profile) => profile.id === selectedProfile.id)
  ) {
    profiles.push({
      id: selectedProfile.id,
      name: selectedProfile.id,
      entries: entriesFromSnapshot(status),
      deployedAt:
        status.activeGenerationId != null &&
        status.activeProfileId === selectedProfile.id
          ? status.activeGenerationId
          : null,
    });
  }

  const activeProfileId =
    selectedId !== undefined && profiles.some((profile) => profile.id === selectedId)
      ? selectedId
      : (profiles[0]?.id ?? '');

  return {
    library:
      selectedView !== undefined
        ? libraryFromView(selectedView)
        : libraryFromSnapshot(status),
    conflicts: conflictsFrom(preview),
    profiles,
    activeProfileId,
    installations,
    activeInstallationId,
    physicalMode: (status.modes.physical ?? null) as PhysicalMode | null,
    managedMode: (status.modes.managed ?? null) as ManagedMode | null,
    // Library, download and cache roots are not renderer-visible values.
    libraryPath: '',
    downloadsPath: '',
    cachePath: '',
    plugins: pluginsFrom(pluginView),
    pluginError,
    contentEditing,
    saves: [],
    tools,
    toolActions,
    toolsError,
    downloads: [],
    browse: [],
    collections: [],
    providers: [],
    overwrite,
    overwriteError,
    dataEntries: [],
    pendingRecovery: recoveryFrom(status, recoveryMessage),
    unresolvedLaunches: status.unresolvedLaunches,
    catalogueIssues: status.catalogueIssues,
    pendingTransfers: status.pendingTransfers,
    settings,
    lastDeployedAt: status.activeGenerationId ?? null,
  };
}

export function createTransportApi(transport: WorkspaceTransport): TransportWorkspaceApi {
  const session = createTransportSession(transport);
  let settings = loadDesktopPreferences();
  let collapsed = new Set<string>();
  let recoveryAttempted: string | null = null;
  let recoveryMessage: string | null = null;
  let lastMapping: Mapping | null = null;
  let lastPreview: Preview | null = null;

  function render(
    mapping: Mapping,
    preview: Preview | null,
    message: string | null = recoveryMessage,
  ): WorkspaceData {
    lastMapping = mapping;
    lastPreview = preview;
    return projectWorkspace({
      ...mapping,
      collapsed,
      settings,
      preview,
      recoveryMessage: message,
    });
  }

  async function readMapping(status: WorkspaceStatus): Promise<Mapping> {
    const installations = resultOf(
      await transport.listInstallations(),
      'list installations',
    );
    const installationId =
      status.installation?.id ?? installations.find((entry) => entry.selected)?.id;
    const headers =
      installationId === undefined
        ? []
        : resultOf(await transport.listProfiles(installationId), 'list profiles');

    const ids = new Set<string>();
    if (status.profile != null) {
      ids.add(status.profile.id);
    }
    for (const header of headers) {
      ids.add(header.id);
    }
    const views = new Map<string, ProfileView>();
    // Status stays usable when one profile document is unreadable; the
    // selected profile falls back to its status snapshot and any edit retries
    // the guaranteed read before writing.
    const results = await Promise.allSettled(
      [...ids].map(async (profileId) => ({
        profileId,
        view: await transport.profileView(profileId),
      })),
    );
    for (const result of results) {
      if (result.status === 'fulfilled' && result.value.view.ok) {
        views.set(result.value.profileId, result.value.view.result);
      }
    }
    // Plugin rows are an additional projection: an unavailable settings route
    // or a failed read degrades to no rows and a visible reason instead of
    // failing the workspace. Only a plugins.txt title has a plugin_view route;
    // a declared content-list pane must say so instead of calling it.
    let pluginView: PluginView | null = null;
    let pluginError: string | null = null;
    const selectedProfileId = status.profile?.id;
    const listed = installations.find((entry) => entry.id === installationId);
    let pluginKind: string | null = null;
    const readGames = transport.games;
    if (listed !== undefined && readGames !== undefined) {
      try {
        const catalogue = await readGames();
        if (catalogue.ok) {
          pluginKind = catalogue.result.find((game) => game.key === listed.gameKey)?.plugin ?? null;
        }
      } catch {
        pluginKind = null;
      }
    }
    if (installationId !== undefined && selectedProfileId !== undefined) {
      if (pluginKind === 'plugins_txt') {
        try {
          const outcome = await transport.pluginView(installationId, selectedProfileId);
          if (outcome.ok) {
            pluginView = outcome.result;
          } else {
            pluginError = describeBlocker(outcome.error);
          }
        } catch (error) {
          pluginError =
            error instanceof Error && error.message.length > 0
              ? error.message
              : 'The plugin view could not be read.';
        }
      } else if (pluginKind === 'content_list') {
        pluginError = CONTENT_LIST_PLUGIN_MESSAGE;
      } else {
        pluginError = 'The plugin format could not be read; plugin rows are unavailable.';
      }
    } else {
      // With no selected profile the plugin tab must say why it is empty, not
      // claim the profile simply has no rows.
      pluginError =
        status.profileError == null
          ? 'No readable profile is selected.'
          : describeBlocker(status.profileError);
    }
    // Tool discovery and the title's declared tool actions are per
    // installation. A failed read leaves the panel empty with a visible
    // reason; it never invents tool entries or actions.
    let tools: Tool[] = [];
    let toolActions: string[] = [];
    let toolsError: string | null = null;
    if (installationId !== undefined) {
      try {
        tools = resultOf(
          await transport.launchTools(installationId),
          'list tools',
        ).map(toolFrom);
      } catch (error) {
        toolsError =
          error instanceof Error && error.message.length > 0
            ? error.message
            : 'Tools could not be read.';
      }
      try {
        toolActions = resultOf(
          await transport.toolActions(installationId),
          'list tool actions',
        );
      } catch {
        toolActions = [];
      }
    }
    let overwrite: WorkspaceData['overwrite'] = null;
    let overwriteError: string | null = null;
    if (installationId !== undefined && selectedProfileId !== undefined) {
      try {
        overwrite = resultOf(await transport.overwriteList({
          installationId, profileId: selectedProfileId,
        }), 'read Overwrite');
      } catch (error) {
        overwriteError = error instanceof Error ? error.message : 'Overwrite could not be read.';
      }
    }
    return {
      status,
      installations,
      headers,
      views,
      pluginView,
      pluginError,
      contentEditing: pluginView?.lightFlagEdits === true ? 'esl'
        : pluginKind === 'content_list' ? 'groundcover' : undefined,
      tools,
      toolActions,
      toolsError,
      overwrite,
      overwriteError,
    };
  }

  async function renderState(state: SessionState): Promise<WorkspaceData> {
    return render(await readMapping(state.status), state.preview);
  }

  async function load(): Promise<WorkspaceData> {
    let state = unwrapSession(await session.status(), 'status');
    const pendingId = state.status.pending?.id ?? null;
    if (pendingId === null) {
      recoveryMessage = null;
    } else if (
      state.status.installation !== null &&
      pendingId !== recoveryAttempted
    ) {
      recoveryAttempted = pendingId;
      const outcome = await session.recover();
      if (outcome.ok) {
        recoveryMessage =
          outcome.value.recovered?.blocker === undefined ||
          outcome.value.recovered?.blocker === null
            ? null
            : describeBlocker(outcome.value.recovered.blocker);
      } else {
        recoveryMessage = describeSessionFailure(outcome.failure);
      }
      state = unwrapSession(await session.status(), 'status');
      if (state.status.pending === null) {
        recoveryMessage = null;
      }
    }
    return renderState(state);
  }

  async function currentView(): Promise<{
    status: WorkspaceStatus;
    view: ProfileView;
  }> {
    const status = unwrapSession(await session.status(), 'status').status;
    const profile = status.profile;
    if (profile == null) {
      throw new WorkspaceRequestError(
        status.profileError?.code ?? 'TargetUnavailable',
        status.profileError == null
          ? 'No readable profile is selected.'
          : `No readable profile is selected: ${describeBlocker(status.profileError)}`,
      );
    }
    const view = resultOf(await transport.profileView(profile.id), 'read profile');
    return { status, view };
  }

  async function currentPlugins(): Promise<{
    installationId: string;
    profileId: string;
    view: PluginView;
  }> {
    const status = unwrapSession(await session.status(), 'status').status;
    if (status.installation == null || status.profile == null) {
      throw new WorkspaceRequestError(
        status.profileError?.code ?? 'TargetUnavailable',
        'No readable installation and profile are selected.',
      );
    }
    const view = resultOf(
      await transport.pluginView(status.installation.id, status.profile.id),
      'read plugins',
    );
    return {
      installationId: status.installation.id,
      profileId: status.profile.id,
      view,
    };
  }

  return {
    load,

    async games(): Promise<GameCapabilities[]> {
      const catalog = transport.games;
      if (catalog === undefined) {
        return unsupported('The game catalogue');
      }
      return resultOf(await catalog(), 'read game catalogue');
    },

    async selectInstallation(installationId) {
      resultOf(
        await transport.selectInstallation(installationId),
        'select installation',
      );
      return load();
    },

    async selectProfile(profileId) {
      const status = unwrapSession(await session.status(), 'status').status;
      const installation = status.installation;
      if (installation == null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      resultOf(
        await transport.selectProfile(installation.id, profileId),
        'select profile',
      );
      return load();
    },

    async updateMods(ids, patch) {
      if (patch.category !== undefined) {
        throw new WorkspaceRequestError(
          null,
          'Mod categories are not stored by the workspace yet; nothing was changed.',
        );
      }
      if (patch.enabled === undefined && patch.name === undefined && patch.notes === undefined) {
        return load();
      }
      const { status, view } = await currentView();
      if (status.profile == null) {
        return load();
      }
      const profileId = status.profile.id;
      let at = view.modlistAt;
      const rowPatch: { name?: string; notes?: string } = {};
      if (patch.name !== undefined) rowPatch.name = patch.name;
      if (patch.notes !== undefined) rowPatch.notes = patch.notes;

      if (Object.keys(rowPatch).length > 0) {
        for (const memberId of ids) {
          const next = resultOf(
            await transport.editModlist(profileId, at, {
              kind: 'set_member',
              memberId,
              patch: rowPatch,
            }),
            'edit mod',
          );
          at = next.modlistAt;
        }
      }
      if (patch.enabled !== undefined) {
        resultOf(
          await transport.editModlist(profileId, at, {
            kind: 'set_enabled',
            memberIds: ids,
            enabled: patch.enabled,
          }),
          'edit mod',
        );
      }
      return load();
    },

    async reorderEntries(profileId, orderedEntryIds) {
      const status = unwrapSession(await session.status(), 'status').status;
      if (status.profile == null) {
        throw new WorkspaceRequestError(
          status.profileError?.code ?? 'TargetUnavailable',
          'No readable profile is selected.',
        );
      }
      if (status.profile.id !== profileId) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          'Reorder only applies to the selected profile; select it first.',
        );
      }
      const next = unwrapSession(
        await session.reorderMembers(status.profile.revision, orderedEntryIds),
        'reorder',
      );
      return renderState(next);
    },

    async createSeparator(name) {
      const { status, view } = await currentView();
      if (status.profile == null) {
        return load();
      }
      resultOf(
        await transport.editModlist(status.profile.id, view.modlistAt, {
          kind: 'add_separator',
          name: name?.trim() || 'New separator',
        }),
        'create separator',
      );
      return load();
    },

    async renameSeparator(separatorId, name) {
      const { status, view } = await currentView();
      if (status.profile == null) {
        return load();
      }
      resultOf(
        await transport.editModlist(status.profile.id, view.modlistAt, {
          kind: 'set_separator',
          memberId: separatorId,
          patch: { name },
        }),
        'rename separator',
      );
      return load();
    },

    async removeSeparator(separatorId) {
      const { status, view } = await currentView();
      if (status.profile == null) {
        return load();
      }
      resultOf(
        await transport.editModlist(status.profile.id, view.modlistAt, {
          kind: 'remove_separator',
          memberId: separatorId,
        }),
        'remove separator',
      );
      return load();
    },

    async setSeparatorCollapsed(separatorId, isCollapsed) {
      const next = new Set(collapsed);
      if (isCollapsed) {
        next.add(separatorId);
      } else {
        next.delete(separatorId);
      }
      collapsed = next;
      if (lastMapping === null) {
        return load();
      }
      return render(lastMapping, lastPreview);
    },

    async removeMods(ids) {
      const { status, view } = await currentView();
      if (status.profile == null) {
        return load();
      }
      resultOf(
        await transport.editModlist(status.profile.id, view.modlistAt, {
          kind: 'remove',
          memberIds: ids,
        }),
        'remove mods',
      );
      return load();
    },

    async createProfile(name, cloneFrom) {
      const status = unwrapSession(await session.status(), 'status').status;
      const installation = status.installation;
      if (installation == null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      if (cloneFrom === undefined) {
        resultOf(
          await transport.createProfile(installation.id, name),
          'create profile',
        );
      } else {
        resultOf(await transport.copyProfile(cloneFrom, name), 'copy profile');
      }
      return load();
    },

    async deleteProfile(profileId) {
      const view = resultOf(
        await transport.profileView(profileId),
        'read profile',
      );
      resultOf(
        await transport.removeProfile(profileId, view.profile.at),
        'remove profile',
      );
      return load();
    },

    async groupPreview(change: GroupChange) {
      const preview = transport.groupPreview;
      if (preview === undefined) {
        return unsupported('Profile groups');
      }
      const status = unwrapSession(await session.status(), 'status').status;
      if (status.installation == null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      return resultOf(
        await preview(status.installation.id, change),
        'preview group',
      );
    },

    async groupApply(planId) {
      const apply = transport.groupApply;
      if (apply === undefined) {
        return unsupported('Profile groups');
      }
      const status = unwrapSession(await session.status(), 'status').status;
      if (status.installation == null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      resultOf(
        await apply(status.installation.id, planId),
        'apply group',
      );
      return load();
    },

    async profileTransferPreview(transfer: ProfileTransferScope) {
      const preview = transport.profileTransferPreview;
      if (preview === undefined) {
        return unsupported('Profile transfers');
      }
      const status = unwrapSession(await session.status(), 'status').status;
      if (status.installation == null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      return resultOf(
        await preview(status.installation.id, transfer),
        'preview transfer',
      );
    },

    async profileTransferApply(action: ProfileTransferApplyRequest['action']) {
      const apply = transport.profileTransferApply;
      if (apply === undefined) {
        return unsupported('Profile transfers');
      }
      const status = unwrapSession(await session.status(), 'status').status;
      if (status.installation == null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      return resultOf(
        await apply(status.installation.id, action),
        'apply transfer',
      );
    },

    async fileIndex(installationId, profileId) {
      const read = transport.fileIndex;
      if (read === undefined) {
        return unsupported('The file index');
      }
      return resultOf(await read(installationId, profileId), 'read file index');
    },

    async fileMapExport(scope: FileIndexScope) {
      const exportMap = transport.fileMapExport;
      if (exportMap === undefined) {
        return unsupported('File-map export');
      }
      return resultOf(await exportMap(scope), 'export file map');
    },

    async fileMutationPreview(scope: FileIndexScope, changes: readonly FileMutation[]) {
      const preview = transport.fileMutationPreview;
      if (preview === undefined) {
        return unsupported('File changes');
      }
      return resultOf(
        await preview(scope, changes),
        'review file changes',
      );
    },

    async fileMutationApply(installationId: string, planId: string) {
      const apply = transport.fileMutationApply;
      if (apply === undefined) {
        return unsupported('File changes');
      }
      return resultOf(
        await apply(installationId, planId),
        'apply file changes',
      );
    },

    async saveLocations(scope: SaveScope) {
      const read = transport.saveLocations;
      if (read === undefined) {
        return unsupported('Local save inspection');
      }
      return resultOf(await read(scope), 'read save locations');
    },

    async saveEntries(scope: SaveScope, location: string) {
      const read = transport.saveEntries;
      if (read === undefined) {
        return unsupported('Local save entries');
      }
      return resultOf(await read(scope, location), 'read save entries');
    },

    async saveChangePreview(scope: SaveScope, changes: readonly SaveChange[]) {
      const preview = transport.saveChangePreview;
      if (preview === undefined) {
        return unsupported('Local save actions');
      }
      return resultOf(await preview(scope, changes), 'review save change');
    },

    async saveChangeApply(installationId: string, planId: string) {
      const apply = transport.saveChangeApply;
      if (apply === undefined) {
        return unsupported('Local save actions');
      }
      return resultOf(await apply(installationId, planId), 'apply save change');
    },

    async supportSnapshot(): Promise<SupportSnapshot> {
      const read = transport.supportSnapshot;
      if (read === undefined) {
        return unsupported('Local support diagnostics');
      }
      return resultOf(await read(), 'create support snapshot');
    },

    async supportExportPreview(
      snapshotId: string,
      destination: string,
    ): Promise<SupportExportPreview> {
      const preview = transport.supportExportPreview;
      if (preview === undefined) {
        return unsupported('Support export');
      }
      return resultOf(await preview(snapshotId, destination), 'review support export');
    },

    async supportExportApply(planId: string): Promise<SupportExported> {
      const apply = transport.supportExportApply;
      if (apply === undefined) {
        return unsupported('Support export');
      }
      return resultOf(await apply(planId), 'apply support export');
    },

    async supportExports(): Promise<SupportExportHistory> {
      const read = transport.supportExports;
      if (read === undefined) {
        return unsupported('Local support diagnostics');
      }
      return resultOf(await read(), 'read support export history');
    },

    async supportClear(): Promise<SupportClearResult> {
      const clear = transport.supportClear;
      if (clear === undefined) {
        return unsupported('Support log clearing');
      }
      return resultOf(await clear(), 'clear old logs');
    },

    async pickSupportExportDestination(): Promise<string | null> {
      const pick = transport.pickSupportExportDestination;
      if (pick === undefined) {
        return unsupported('Support export destination selection');
      }
      return resultOf(await pick(), 'choose export destination');
    },

    async pickGameConfig() {
      const pick = transport.pickGameConfig;
      if (pick === undefined) {
        return unsupported('Game config selection');
      }
      return resultOf(await pick(), 'pick the config file');
    },

    async pickExternalProgram() {
      const pick = transport.pickExternalProgram;
      if (pick === undefined) {
        return unsupported('Game program selection');
      }
      return resultOf(await pick(), 'pick the game program');
    },

    async pickToolExecutable() {
      const pick = transport.pickToolExecutable;
      if (pick === undefined) {
        return unsupported('Tool executable selection');
      }
      return resultOf(await pick(), 'pick a tool executable');
    },

    async gameConfigStatus() {
      const read = transport.gameConfigStatus;
      if (read === undefined) {
        return unsupported('Game config status');
      }
      return resultOf(await read(), 'read game config status');
    },

    async configBindPreview(installationId: string, selectionId: string) {
      const preview = transport.configBindPreview;
      if (preview === undefined) {
        return unsupported('Game config binding');
      }
      return resultOf(
        await preview(installationId, selectionId),
        'review config binding',
      );
    },

    async configBindApply(planId: string) {
      const apply = transport.configBindApply;
      if (apply === undefined) {
        return unsupported('Game config binding');
      }
      return resultOf(await apply(planId), 'bind the config file');
    },

    async configProjectPreview(installationId: string, profileId: string) {
      const preview = transport.configProjectPreview;
      if (preview === undefined) {
        return unsupported('Game config projection');
      }
      return resultOf(
        await preview(installationId, profileId),
        'review profile config',
      );
    },

    async externalLaunchPreview(installationId: string, selectionId?: string) {
      const preview = transport.externalLaunchPreview;
      if (preview === undefined) {
        return unsupported('External launch');
      }
      return resultOf(
        await preview(installationId, selectionId),
        'review external launch',
      );
    },

    async gamePlayApply(projectPlanId: string, launchPlanId: string) {
      const apply = transport.gamePlayApply;
      if (apply === undefined) {
        return unsupported('External launch');
      }
      return resultOf(await apply(projectPlanId, launchPlanId), 'start the game');
    },

    async pickInstallation(gameKey?: string) {
      return resultOf(await transport.pickInstallation(gameKey), 'pick installation');
    },

    async scanInstallations(gameKey) {
      return resultOf(await transport.scanInstallations(gameKey), 'scan for game installations');
    },

    async registerInstallation(selectionId, gameKey) {
      resultOf(await transport.registerGame(selectionId, gameKey), 'register installation');
      return load();
    },

    async pickRelocateDestination() {
      const pick = transport.pickRelocateDestination;
      if (pick === undefined) {
        return unsupported('New location selection');
      }
      return resultOf(await pick(), 'pick new location');
    },

    async launchDiscard(launchId: string) {
      return unwrapSession(await session.launchDiscard(launchId), 'discard launch');
    },

    async launchList(installationId: string) {
      return unwrapSession(await session.launchList(installationId), 'list launches');
    },

    async launchCleanup(launchId: string) {
      return unwrapSession(await session.launchCleanup(launchId), 'cleanup launch');
    },

    async reconfigurePreview(
      installationId: string,
      at: string,
      destination: ReconfigureDestination,
    ) {
      const preview = transport.reconfigurePreview;
      if (preview === undefined) {
        return unsupported('Installation reconfiguration');
      }
      return resultOf(
        await preview(installationId, at, destination),
        'review location change',
      );
    },

    async reconfigureApply(installationId: string, planId: string) {
      const apply = transport.reconfigureApply;
      if (apply === undefined) {
        return unsupported('Installation reconfiguration');
      }
      const result = resultOf(
        await apply(installationId, planId),
        'change location',
      );
      return { result, data: await load() } satisfies ReconfigureApplied;
    },

    async reviewDeploy(settings = 'assets_only') {
      const reviewed = unwrapSession(
        await session.reviewDeploy(settings),
        'review deployment',
      );
      if (reviewed.preview === null || reviewed.preview.id === null) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          'The deployment review issued no plan.',
        );
      }
      if (reviewed.preview.settings !== settings) {
        // The backend returned a different plan than requested; drop it so a
        // later apply cannot reach a plan this client refused.
        session.discardDeploy();
        throw new WorkspaceRequestError(
          'InvalidRequest',
          `The deployment review returned ${reviewed.preview.settings} settings for a ${settings} request; nothing was written.`,
        );
      }
      return {
        preview: reviewed.preview,
        data: await renderState(reviewed),
      } satisfies DeployReview;
    },

    async applyDeploy(planId) {
      const applied = unwrapSession(
        await session.applyDeploy(planId),
        'apply deployment',
      );
      const data =
        applied.state === null ? await load() : await renderState(applied.state);
      return { operation: applied.operation, data } satisfies DeployApplied;
    },

    async deploy(profileId) {
      let status = unwrapSession(await session.status(), 'status').status;
      if (status.profile == null) {
        throw new WorkspaceRequestError(
          status.profileError?.code ?? 'TargetUnavailable',
          'No readable profile is selected.',
        );
      }
      if (status.profile.id !== profileId) {
        const installation = status.installation;
        if (installation == null) {
          throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
        }
        resultOf(
          await transport.selectProfile(installation.id, profileId),
          'select profile',
        );
        status = unwrapSession(await session.status(), 'status').status;
      }
      const reviewed = unwrapSession(
        await session.reviewDeploy(),
        'review deployment',
      );
      if (reviewed.preview?.id === null || reviewed.preview?.id === undefined) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          'The deployment review issued no plan; nothing was written.',
        );
      }
      const applied = unwrapSession(
        await session.applyDeploy(reviewed.preview.id),
        'apply deployment',
      );
      if (applied.operation.blocker != null) {
        throw new WorkspaceRequestError(
          applied.operation.blocker.code,
          `deploy: ${describeBlocker(applied.operation.blocker)}`,
        );
      }
      return applied.state === null ? load() : renderState(applied.state);
    },

    async restore() {
      const restored = unwrapSession(await session.restore(), 'restore');
      if (
        restored.restore.outcome === 'operation' &&
        restored.restore.operation.blocker != null
      ) {
        throw new WorkspaceRequestError(
          restored.restore.operation.blocker.code,
          `restore: ${describeBlocker(restored.restore.operation.blocker)}`,
        );
      }
      return restored.state === null ? load() : renderState(restored.state);
    },

    async recover() {
      const outcome = await session.recover();
      if (outcome.ok) {
        const recovered = outcome.value.recovered;
        recoveryMessage =
          recovered == null || recovered.blocker == null
            ? null
            : describeBlocker(recovered.blocker);
      } else {
        recoveryMessage = describeSessionFailure(outcome.failure);
      }
      const state = unwrapSession(await session.status(), 'status');
      recoveryAttempted = state.status.pending?.id ?? null;
      return renderState(state);
    },

    async launch() {
      const launched = unwrapSession(await session.launch(), 'launch');
      return launched.state === null ? load() : renderState(launched.state);
    },

    async openFolder(target: OpenFolderTarget) {
      resultOf(await transport.openFolder(target), 'open folder');
    },

    async saveSettings(next) {
      settings = saveDesktopPreferences(next);
      if (lastMapping === null) {
        return load();
      }
      return render(lastMapping, lastPreview);
    },

    async addMod(name) {
      const trimmed = name.trim();
      if (trimmed === '') {
        throw new WorkspaceRequestError('InvalidName', 'A mod name is required.');
      }
      const { status, view } = await currentView();
      if (status.profile == null) {
        return load();
      }
      resultOf(
        await transport.editModlist(status.profile.id, view.modlistAt, {
          kind: 'create_empty',
          name: trimmed,
        }),
        'create empty mod',
      );
      return load();
    },

    async previewArchive(name, selectionId, beforeMemberId) {
      const review = await session.previewArchive(name, selectionId, beforeMemberId);
      if (!review.ok && review.failure.kind === 'cancelled') {
        return null;
      }
      return unwrapSession(review, 'review archive');
    },

    async applyArchive(importId) {
      return renderState(unwrapSession(await session.applyArchive(importId), 'import archive'));
    },

    async discardArchive(importId) {
      unwrapSession(await session.discardArchive(importId), 'discard archive review');
    },

    watchArchiveDrop: transport.watchArchiveDrop,

    async nextDroppedArchive(batchId) {
      return resultOf(await transport.nextDroppedArchive(batchId), 'open dropped archive');
    },

    async cancelArchiveDrop(batchId) {
      resultOf(await transport.cancelArchiveDrop(batchId), 'cancel archive drop');
    },

    async installerOpen(selectionId, profileId, at) {
      return resultOf(
        await transport.installerOpen(selectionId, profileId, at),
        'installer open',
      );
    },

    async installerGet(sessionId) {
      return resultOf(await transport.installerGet(sessionId), 'installer get');
    },

    async installerUpdate(sessionId, at, option, desired) {
      return resultOf(
        await transport.installerUpdate(sessionId, at, option, desired),
        'installer update',
      );
    },

    async installerResume(profileId, draftId, selectionId) {
      return resultOf(
        await transport.installerResume(profileId, draftId, selectionId),
        'installer resume',
      );
    },

    async installerPreview(sessionId, at, targets) {
      return resultOf(
        await transport.installerPreview(sessionId, at, targets),
        'installer preview',
      );
    },

    async installerApply(planId) {
      return resultOf(await transport.installerApply(planId), 'installer apply');
    },

    async installerClose(sessionId, at) {
      return resultOf(
        await transport.installerClose(sessionId, at),
        'installer close',
      );
    },

    async installDownload(_id) {
      return unsupported('Downloads');
    },

    async installCollection(_id) {
      return unsupported('Collections');
    },

    async setDownloadStatus(_id, _status: DownloadStatus) {
      return unsupported('Downloads');
    },

    async runTool(id) {
      const status = unwrapSession(await session.status(), 'status').status;
      if (status.installation == null) {
        throw new WorkspaceRequestError(
          'TargetUnavailable',
          'No installation is selected.',
        );
      }
      if (status.profile == null) {
        throw new WorkspaceRequestError(
          status.profileError?.code ?? 'TargetUnavailable',
          status.profileError == null
            ? 'No readable profile is selected.'
            : `No readable profile is selected: ${describeBlocker(status.profileError)}`,
        );
      }
      const intent = resultOf(
        await transport.launchPreview(
          status.installation.id,
          status.profile.revision,
          'tool',
          id,
        ),
        'review tool',
      );
      resultOf(await transport.launchApply(intent.launchId), 'run tool');
      return load();
    },

    async addTool(installationId, selectionId, name) {
      resultOf(
        await transport.addLaunchTool(installationId, name, selectionId),
        'add tool',
      );
      return load();
    },

    async rePakRestore(installationId) {
      resultOf(
        await transport.rePakRestore(installationId),
        'restore PAK backups',
      );
      return load();
    },

    async setPluginEnabled(id, enabled) {
      const { installationId, profileId, view } = await currentPlugins();
      const row = view.profile.find((entry) => entry.name === id);
      if (row === undefined) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          `${id} is not in the selected profile's plugin order.`,
        );
      }
      if (row.implicit) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          `${id} is an implicit plugin and cannot be toggled.`,
        );
      }
      // The backend needs the complete non-implicit set at the exact order
      // token; only this row changes.
      const entries = view.profile
        .filter((entry) => !entry.implicit)
        .map((entry) => ({
          name: entry.name,
          enabled: entry.name === id ? enabled : entry.enabled,
        }));
      resultOf(
        await transport.pluginEdit(installationId, profileId, view.at, entries),
        'edit plugin',
      );
      return load();
    },

    async reorderPlugins(orderedIds) {
      const { installationId, profileId, view } = await currentPlugins();
      const managed = view.profile.filter((entry) => !entry.implicit);
      const byName = new Map(managed.map((entry) => [entry.name, entry]));
      const requested = [...new Set(orderedIds)].filter((name) => byName.has(name));
      if (requested.length === 0) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          'The plugin order names only implicit rows; at least one managed plugin is required.',
        );
      }
      for (const entry of managed) {
        if (!requested.includes(entry.name)) {
          requested.push(entry.name);
        }
      }
      const entries = requested.map((name) => ({
        name,
        enabled: byName.get(name)?.enabled ?? false,
      }));
      resultOf(
        await transport.pluginEdit(installationId, profileId, view.at, entries),
        'reorder plugins',
      );
      return load();
    },

    async archiveView(installationId, profileId) {
      return resultOf(await transport.archiveView(installationId, profileId), 'read game archives');
    },
    async previewLightFlags(installationId, profileId, names, enabled) {
      const readIndex = transport.fileIndex;
      if (readIndex === undefined) return unsupported('Plugin sources');
      const { scope } = resultOf(await readIndex(installationId, profileId), 'read plugin sources');
      return resultOf(await transport.previewLightFlags({ scope, names, enabled }), 'review plugin flags');
    },
    async applyLightFlags(installationId, planId) {
      return resultOf(await transport.applyLightFlags(installationId, planId), 'apply plugin flags');
    },
    async groundcoverView(installationId, profileId) {
      return resultOf(await transport.groundcoverView(installationId, profileId), 'read groundcover');
    },
    async editGroundcover(installationId, request) {
      return resultOf(await transport.editGroundcover(installationId, request), 'edit groundcover');
    },

    async previewOverwrite(request) {
      return resultOf(await transport.overwriteChangePreview(request), 'review Overwrite change');
    },

    async applyOverwrite(request) {
      return resultOf(await transport.overwriteChangeApply(request), 'apply Overwrite change');
    },

    async addInstallation(_label, _path) {
      const bound = unwrapSession(await session.bindInstallation(), 'bind installation');
      return renderState(bound);
    },

    async finishSetup(installationId, profileName) {
      let state = unwrapSession(await session.status(), 'status');
      if (state.status.installation?.id !== installationId) {
        resultOf(
          await transport.selectInstallation(installationId),
          'select installation',
        );
        state = unwrapSession(await session.status(), 'status');
      }
      let mapping = await readMapping(state.status);
      const headers = mapping.headers;
      const selectedId = state.status.profile?.id;
      const target =
        headers.find((header) => header.id === selectedId) ??
        headers.find((header) => header.isDefault) ??
        headers[0];
      const name = profileName.trim();

      if (target === undefined) {
        if (name !== '') {
          resultOf(
            await transport.createProfile(installationId, name),
            'create profile',
          );
        }
      } else {
        if (name !== '' && target.name !== name) {
          const patch: HeaderPatch = { name };
          resultOf(
            await transport.editProfile(target.id, target.at, patch),
            'rename profile',
          );
        }
        resultOf(
          await transport.selectProfile(installationId, target.id),
          'select profile',
        );
      }
      state = unwrapSession(await session.status(), 'status');
      mapping = await readMapping(state.status);
      return render(mapping, state.preview);
    },
  };
}
