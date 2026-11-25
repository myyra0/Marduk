/**
 * Product-shell adapter over the typed desktop transport.
 *
 * Each call reads the authoritative workspace status, performs one approved
 * operation and re-reads status before returning the view model. Domains that
 * the workspace does not own yet stay empty; a mutation for one of them is a
 * visible refusal instead of an in-memory success.
 */

import { describeBlocker } from '../format';
import type { WorkspaceApi } from './api';
import type {
  DownloadStatus,
  Installation,
  ModDefinition,
  PendingRecovery,
  Profile,
  ProfileEntry,
  Settings,
  WorkspaceData,
} from './model';
import type { WorkspaceTransport } from '../transport/client';
import type {
  Envelope,
  HeaderPatch,
  ListedInstallation,
  ProfileHeader,
  ProfileView,
  WorkspaceStatus,
} from '../transport/wire';

const DEFAULT_SETTINGS: Settings = {
  theme: 'dark',
  accent: 'amber',
  density: 'comfortable',
  interfaceScale: 100,
  showPlay: true,
  showDeploymentState: true,
  compactButtons: false,
  showStatusBar: true,
  deploySettingsFiles: false,
  warnMissingMasters: true,
  deployMethod: 'hardlink',
  restoreSettingsFiles: false,
  confirmRestore: true,
  retainOriginals: '7',
  clearArchiveAfterInstall: false,
  importNewModsDisabled: false,
  defaultInstallName: 'mod-name',
  maxConcurrentDownloads: 4,
  speedLimit: 'unlimited',
  nexusServer: 'automatic',
  useNxm: false,
  maxExtractions: 2,
  cpuThreads: 'half',
  lowPriorityExtractions: false,
};

/** A typed refusal that carries the stable workspace code when there is one. */
export class WorkspaceRequestError extends Error {
  constructor(
    readonly code: string | null,
    message: string,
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
  );
}

function unsupported(domain: string): never {
  throw new WorkspaceRequestError(
    null,
    `${domain} are not part of this workspace yet; nothing was changed.`,
  );
}

export type ProjectionInput = {
  status: WorkspaceStatus;
  installations: ListedInstallation[];
  headers: ProfileHeader[];
  views: ReadonlyMap<string, ProfileView>;
  collapsed: ReadonlySet<string>;
  settings: Settings;
};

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
  };
}

function installationFromStatus(status: WorkspaceStatus): Installation | null {
  const installation = status.installation;
  if (installation === null) {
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

function pendingRecoveryFrom(status: WorkspaceStatus): PendingRecovery | null {
  const pending = status.pending;
  if (pending === null) {
    return null;
  }
  return {
    operationId: pending.id,
    kind: pending.kind,
    phase: pending.phase,
    progress:
      pending.retained.length === 0
        ? pending.phase
        : `${pending.retained.length} retained ${
            pending.retained.length === 1 ? 'entry' : 'entries'
          }`,
    target: status.installation?.label ?? '',
    started: '',
    blocker: pending.blocker === null ? '' : describeBlocker(pending.blocker),
  };
}

function projectedSettings(settings: Settings, status: WorkspaceStatus): Settings {
  // Only the assessed physical mode is offered. Copy is never a substitute.
  return status.modes.physical === 'linux_hardlink'
    ? { ...settings, deployMethod: 'hardlink' }
    : settings;
}

/** Project one authoritative read into the product shell's view model. */
export function projectWorkspace(input: ProjectionInput): WorkspaceData {
  const { status, headers, views, collapsed, settings } = input;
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
        status.activeGenerationId !== null &&
        status.activeProfileId === header.id
          ? status.activeGenerationId
          : null,
    };
  });

  const selectedProfile = status.profile;
  if (
    selectedProfile !== null &&
    !profiles.some((profile) => profile.id === selectedProfile.id)
  ) {
    profiles.push({
      id: selectedProfile.id,
      name: selectedProfile.id,
      entries: entriesFromSnapshot(status),
      deployedAt:
        status.activeGenerationId !== null &&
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
    // Conflicts are produced by a deployment review, not by status.
    conflicts: [],
    profiles,
    activeProfileId,
    installations,
    activeInstallationId,
    // Library, download and cache roots are not renderer-visible values.
    libraryPath: '',
    downloadsPath: '',
    cachePath: '',
    plugins: [],
    archives: [],
    saves: [],
    tools: [],
    downloads: [],
    browse: [],
    collections: [],
    providers: [],
    capturedFiles: [],
    dataEntries: [],
    pendingRecovery: pendingRecoveryFrom(status),
    settings: projectedSettings(settings, status),
    lastDeployedAt: status.activeGenerationId,
  };
}

export function createTransportApi(transport: WorkspaceTransport): WorkspaceApi {
  let settings: Settings = { ...DEFAULT_SETTINGS };
  let collapsed = new Set<string>();
  let lastSnapshot: ProjectionInput | null = null;
  let last: WorkspaceData | null = null;

  function project(input: ProjectionInput): WorkspaceData {
    lastSnapshot = input;
    last = projectWorkspace(input);
    return last;
  }

  async function readSnapshot(): Promise<ProjectionInput> {
    const status = resultOf(await transport.status(), 'status');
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
    if (status.profile !== null) {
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

    return { status, installations, headers, views, collapsed, settings };
  }

  async function load(): Promise<WorkspaceData> {
    return project(await readSnapshot());
  }

  async function currentProfileView(): Promise<{
    status: WorkspaceStatus;
    view: ProfileView;
  }> {
    const status = resultOf(await transport.status(), 'status');
    const profile = status.profile;
    if (profile === null) {
      throw new WorkspaceRequestError(
        status.profileError?.code ?? 'TargetUnavailable',
        status.profileError === null
          ? 'No readable profile is selected.'
          : `No readable profile is selected: ${describeBlocker(status.profileError)}`,
      );
    }
    const view = resultOf(
      await transport.profileView(profile.id),
      'read profile',
    );
    return { status, view };
  }

  return {
    load,

    async selectInstallation(installationId) {
      resultOf(
        await transport.selectInstallation(installationId),
        'select installation',
      );
      return load();
    },

    async selectProfile(profileId) {
      const status = resultOf(await transport.status(), 'status');
      const installation = status.installation;
      if (installation === null) {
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
      const { status, view } = await currentProfileView();
      if (status.profile === null) {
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
      const status = resultOf(await transport.status(), 'status');
      if (status.profile === null) {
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
      resultOf(
        await transport.order(status.profile.revision, orderedEntryIds),
        'reorder',
      );
      return load();
    },

    async createSeparator(name) {
      const { status, view } = await currentProfileView();
      if (status.profile === null) {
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
      const { status, view } = await currentProfileView();
      if (status.profile === null) {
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
      const { status, view } = await currentProfileView();
      if (status.profile === null) {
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
      if (lastSnapshot === null) {
        return load();
      }
      return project({ ...lastSnapshot, collapsed });
    },

    async removeMods(ids) {
      const { status, view } = await currentProfileView();
      if (status.profile === null) {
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
      const status = resultOf(await transport.status(), 'status');
      const installation = status.installation;
      if (installation === null) {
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

    async deploy(profileId) {
      let status = resultOf(await transport.status(), 'status');
      if (status.profile === null) {
        throw new WorkspaceRequestError(
          status.profileError?.code ?? 'TargetUnavailable',
          'No readable profile is selected.',
        );
      }
      if (status.profile.id !== profileId) {
        const installation = status.installation;
        if (installation === null) {
          throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
        }
        resultOf(
          await transport.selectProfile(installation.id, profileId),
          'select profile',
        );
        status = resultOf(await transport.status(), 'status');
        if (status.profile === null) {
          throw new WorkspaceRequestError(
            status.profileError?.code ?? 'TargetUnavailable',
            'No readable profile is selected.',
          );
        }
      }
      const physical = status.modes.physical;
      if (physical === null) {
        throw new WorkspaceRequestError(
          'UnsupportedTarget',
          'No physical deployment mode is available on this platform.',
        );
      }
      const availability = status.availability.deploy;
      if (!availability.available) {
        throw new WorkspaceRequestError(
          availability.blocker.code,
          `deploy: ${describeBlocker(availability.blocker)}`,
        );
      }
      if (status.pending !== null) {
        throw new WorkspaceRequestError('Busy', 'An operation is already pending.');
      }
      const preview = resultOf(
        await transport.deployPreview(status.profile.revision, physical, 'assets_only'),
        'deploy preview',
      );
      if (preview.id === null) {
        throw new WorkspaceRequestError(
          'InvalidRequest',
          'The deployment review issued no plan; nothing was written.',
        );
      }
      if (preview.blockers.length > 0) {
        const first = preview.blockers[0];
        throw new WorkspaceRequestError(
          first?.code ?? 'Busy',
          `deploy: ${preview.blockers.map(describeBlocker).join('; ')}`,
        );
      }
      const operation = resultOf(
        await transport.deployApply(preview.id),
        'deploy apply',
      );
      if (operation.blocker !== null) {
        throw new WorkspaceRequestError(
          operation.blocker.code,
          `deploy: ${describeBlocker(operation.blocker)}`,
        );
      }
      if (operation.phase === 'cancelled' || operation.phase === 'rolled_back') {
        throw new WorkspaceRequestError(
          null,
          `Deployment ${operation.phase}; the previous state was restored.`,
        );
      }
      return load();
    },

    async restore() {
      const status = resultOf(await transport.status(), 'status');
      const installation = status.installation;
      if (installation === null) {
        throw new WorkspaceRequestError('TargetUnavailable', 'No installation is bound.');
      }
      const availability = status.availability.restore;
      if (!availability.available) {
        throw new WorkspaceRequestError(
          availability.blocker.code,
          `restore: ${describeBlocker(availability.blocker)}`,
        );
      }
      if (status.pending !== null) {
        throw new WorkspaceRequestError('Busy', 'An operation is already pending.');
      }
      const restored = resultOf(
        await transport.restore(installation.id),
        'restore',
      );
      if (restored.outcome === 'operation' && restored.operation.blocker !== null) {
        throw new WorkspaceRequestError(
          restored.operation.blocker.code,
          `restore: ${describeBlocker(restored.operation.blocker)}`,
        );
      }
      return load();
    },

    async saveSettings(next) {
      settings = { ...next };
      if (lastSnapshot === null) {
        return load();
      }
      return project({ ...lastSnapshot, settings });
    },

    async addMod(name, _archiveName) {
      const status = resultOf(await transport.status(), 'status');
      if (status.profile === null) {
        throw new WorkspaceRequestError(
          status.profileError?.code ?? 'TargetUnavailable',
          'No readable profile is selected.',
        );
      }
      const availability = status.availability.import;
      if (!availability.available) {
        throw new WorkspaceRequestError(
          availability.blocker.code,
          `import: ${describeBlocker(availability.blocker)}`,
        );
      }
      const trimmed = name.trim();
      if (trimmed === '') {
        throw new WorkspaceRequestError('InvalidName', 'A mod name is required.');
      }
      const picked = resultOf(await transport.pickZip(), 'pick archive');
      if (picked === null) {
        throw new WorkspaceRequestError(null, 'Archive selection was cancelled.');
      }
      const prepared = resultOf(
        await transport.importPreview(
          picked.selectionId,
          status.profile.id,
          status.profile.revision,
          { kind: 'append', name: trimmed },
        ),
        'import preview',
      );
      resultOf(await transport.importApply(prepared.id), 'import apply');
      return load();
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

    async runTool(_id) {
      return unsupported('Tools');
    },

    async setPluginEnabled(_id, _enabled) {
      return unsupported('Plugins');
    },

    async reorderPlugins(_orderedIds) {
      return unsupported('Plugins');
    },

    async setArchiveEnabled(_id, _enabled) {
      return unsupported('Archives');
    },

    async keepCaptured() {
      return unsupported('Captured files');
    },

    async deleteCaptured() {
      return unsupported('Captured files');
    },

    async addInstallation(_label, _path) {
      const picked = resultOf(
        await transport.pickInstallation(),
        'pick installation',
      );
      if (picked === null) {
        throw new WorkspaceRequestError(null, 'Installation selection was cancelled.');
      }
      resultOf(await transport.setup(picked.selectionId), 'setup');
      return load();
    },

    async finishSetup(installationId, profileName) {
      let snapshot = await readSnapshot();
      if (snapshot.status.installation?.id !== installationId) {
        resultOf(
          await transport.selectInstallation(installationId),
          'select installation',
        );
        snapshot = await readSnapshot();
      }
      const headers = snapshot.headers;
      const selectedId = snapshot.status.profile?.id;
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
      return load();
    },
  };
}
