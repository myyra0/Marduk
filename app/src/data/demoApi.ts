/** In-memory WorkspaceApi over `demo.ts`, injected from `main.tsx` only. */
import type {
  Profile,
  ProfileEntry,
  SeparatorEntry,
  WorkspaceData,
} from './model';
import { activeProfile, modRows, resolvedConflicts } from './model';
import type { WorkspaceApi } from './api';
import { initialWorkspace } from './demo';
import type {
  ClientDeploySettings,
  GameCapabilities,
  OpenFolderTarget,
  Operation,
  OverwritePreview,
  Preview,
} from '../transport/wire';

/** Demo-only capability literals. The Rust catalogue fixture is authoritative. */
const DEMO_GAMES: readonly GameCapabilities[] = [
  {
    key: 'skyrim_se',
    displayName: 'Skyrim Special Edition',
    source: 'builtin',
    deploy: 'files',
    launch: 'in_root',
    plugin: 'plugins_txt',
    settings: 'ini',
    save: 'documents',
    archive: 'bsa',
    availability: 'not_evaluated',
  },
  {
    key: 'morrowind_openmw',
    displayName: 'Morrowind (OpenMW)',
    source: 'builtin',
    deploy: 'config',
    launch: 'external_program',
    plugin: 'content_list',
    settings: 'config_file',
    save: 'none',
    archive: 'bsa',
    availability: 'not_evaluated',
  },
];

const copy = (data: WorkspaceData): WorkspaceData => structuredClone(data);

const DEMO_REVISION =
  'dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd';

function now(): string {
  return 'just now';
}

function nextId(prefix: string, data: WorkspaceData): string {
  let n = 1;
  while (data.library.some((mod) => mod.id === `${prefix}-${n}`)) {
    n += 1;
  }
  return `${prefix}-${n}`;
}

function entryKey(entry: ProfileEntry): string {
  return entry.kind === 'mod' ? entry.modId : entry.id;
}

function insertEntry(profile: Profile, entry: ProfileEntry) {
  profile.entries.push(entry);
}

function nextProfileId(profiles: Profile[]): string {
  let n = 1;
  while (profiles.some((profile) => profile.id === `profile-${n}`)) {
    n += 1;
  }
  return `profile-${n}`;
}

function demoPreview(
  data: WorkspaceData,
  settings: ClientDeploySettings,
): Preview {
  const profile = activeProfile(data);
  const conflicts = new Map(
    resolvedConflicts(data).map((file) => [file.path, file]),
  );
  const files = modRows(data)
    .filter((row) => row.enabled)
    .flatMap((row) =>
      row.mod.files.map((path) => {
        const conflict = conflicts.get(path);
        return {
          target: { role: 'data' as const, path },
          winner: conflict?.winnerId ?? row.mod.id,
          candidates: conflict?.candidates ?? [row.mod.id],
          needsBackup: conflict !== undefined,
        };
      }),
    );
  return {
    id: 'demo-plan',
    profileId: profile?.id ?? '',
    revision: DEMO_REVISION,
    installationId: data.activeInstallationId,
    label:
      data.installations.find((entry) => entry.id === data.activeInstallationId)?.label ??
      'Demo installation',
    mode: 'linux_hardlink',
    settings,
    files,
    blockers: [],
  };
}

function completedDeploy(): Operation {
  return {
    id: 'demo-operation',
    kind: 'deploy',
    phase: 'completed',
    generationId: 'demo-generation',
    blocker: null,
    retained: [],
  };
}

/** In-memory implementation used until the native client is wired. */
export function createDemoApi(seed: WorkspaceData = initialWorkspace()): WorkspaceApi {
  let current = copy(seed);
  let overwritePreview: OverwritePreview | null = null;
  let nextOverwritePlan = 0;

  const snapshot = () => {
    const data = copy(current);
    if (data.overwrite !== null) {
      data.overwrite.files = data.activeInstallationId === seed.activeInstallationId
        ? data.overwrite.files.filter((file) => file.profileId === data.activeProfileId)
        : [];
    }
    return data;
  };

  const commit = (next: WorkspaceData) => {
    current = next;
    return snapshot();
  };

  return {
    async load() {
      return snapshot();
    },

    async games() {
      return DEMO_GAMES.map((entry) => ({ ...entry }));
    },

    async selectProfile(profileId) {
      const next = copy(current);
      if (next.profiles.some((profile) => profile.id === profileId)) {
        next.activeProfileId = profileId;
      }
      return commit(next);
    },

    async selectInstallation(installationId) {
      const next = copy(current);
      if (next.installations.some((installation) => installation.id === installationId)) {
        next.activeInstallationId = installationId;
      }
      return commit(next);
    },

    async updateMods(ids, patch) {
      const next = copy(current);
      for (const mod of next.library) {
        if (!ids.includes(mod.id)) {
          continue;
        }
        if (patch.category !== undefined) {
          mod.category = patch.category;
        }
        if (patch.name !== undefined) {
          mod.name = patch.name;
        }
        if (patch.notes !== undefined) {
          mod.notes = patch.notes;
        }
      }
      for (const profile of next.profiles) {
        if (profile.id !== next.activeProfileId) {
          continue;
        }
        for (const entry of profile.entries) {
          if (entry.kind === 'mod' && ids.includes(entry.modId) && patch.enabled !== undefined) {
            entry.enabled = patch.enabled;
          }
        }
      }
      return commit(next);
    },

    async reorderEntries(profileId, orderedEntryIds) {
      const next = copy(current);
      const profile = next.profiles.find((entry) => entry.id === profileId);
      if (profile === undefined) {
        return commit(next);
      }
      const byKey = new Map(profile.entries.map((entry) => [entryKey(entry), entry]));
      const reordered: ProfileEntry[] = [];
      for (const key of orderedEntryIds) {
        const entry = byKey.get(key);
        if (entry !== undefined) {
          reordered.push(entry);
          byKey.delete(key);
        }
      }
      for (const entry of profile.entries) {
        const key = entryKey(entry);
        if (byKey.has(key)) {
          reordered.push(entry);
          byKey.delete(key);
        }
      }
      profile.entries = reordered;
      return commit(next);
    },

    async createSeparator(name) {
      const next = copy(current);
      const profile = next.profiles.find((entry) => entry.id === next.activeProfileId);
      if (profile === undefined) {
        return commit(next);
      }
      const base = name?.trim() || 'New separator';
      const taken = new Set(
        profile.entries
          .filter((entry) => entry.kind === 'separator')
          .map((entry) => entry.name.toLowerCase()),
      );
      let label = base;
      let suffix = 2;
      while (taken.has(label.toLowerCase())) {
        label = `${base} ${suffix}`;
        suffix += 1;
      }
      let n = 1;
      while (profile.entries.some((entry) => entry.kind === 'separator' && entry.id === `sep-${n}`)) {
        n += 1;
      }
      insertEntry(profile, {
        kind: 'separator',
        id: `sep-${n}`,
        name: label,
        collapsed: false,
      });
      return commit(next);
    },

    async renameSeparator(separatorId, name) {
      const next = copy(current);
      const trimmed = name.trim();
      if (trimmed === '') {
        return commit(next);
      }
      const profile = next.profiles.find((entry) => entry.id === next.activeProfileId);
      const separator = profile?.entries.find(
        (entry): entry is SeparatorEntry =>
          entry.kind === 'separator' && entry.id === separatorId,
      );
      if (separator !== undefined) {
        separator.name = trimmed;
      }
      return commit(next);
    },

    async removeSeparator(separatorId) {
      const next = copy(current);
      for (const profile of next.profiles) {
        profile.entries = profile.entries.filter(
          (entry) => !(entry.kind === 'separator' && entry.id === separatorId),
        );
      }
      return commit(next);
    },

    async setSeparatorCollapsed(separatorId, collapsed) {
      const next = copy(current);
      const profile = next.profiles.find((entry) => entry.id === next.activeProfileId);
      const separator = profile?.entries.find(
        (entry): entry is SeparatorEntry =>
          entry.kind === 'separator' && entry.id === separatorId,
      );
      if (separator !== undefined) {
        separator.collapsed = collapsed;
      }
      return commit(next);
    },

    async removeMods(ids) {
      const next = copy(current);
      next.library = next.library.filter((mod) => !ids.includes(mod.id));
      for (const profile of next.profiles) {
        profile.entries = profile.entries.filter(
          (entry) => !(entry.kind === 'mod' && ids.includes(entry.modId)),
        );
      }
      return commit(next);
    },

    async createProfile(name, cloneFrom) {
      const next = copy(current);
      const source = next.profiles.find((profile) => profile.id === cloneFrom);
      const id = nextProfileId(next.profiles);
      next.profiles.push({
        id,
        name: name.trim(),
        deployedAt: null,
        entries:
          source === undefined
            ? []
            : source.entries.map((entry) => ({ ...entry })),
      });
      next.activeProfileId = id;
      return commit(next);
    },

    async deleteProfile(profileId) {
      const next = copy(current);
      if (next.profiles.length <= 1) {
        return commit(next);
      }
      if (next.profiles.find((profile) => profile.id === profileId)?.deployedAt != null) {
        return commit(next);
      }
      next.profiles = next.profiles.filter((profile) => profile.id !== profileId);
      if (next.activeProfileId === profileId) {
        next.activeProfileId = next.profiles[0]?.id ?? '';
      }
      return commit(next);
    },

    async reviewDeploy(settings = 'assets_only') {
      const next = copy(current);
      return { preview: demoPreview(next, settings), data: commit(next) };
    },

    async applyDeploy(planId) {
      const next = copy(current);
      if (planId !== 'demo-plan') {
        throw new Error('Review the deployment before applying it.');
      }
      const profile = activeProfile(next);
      if (profile === undefined) {
        throw new Error('No active profile to deploy.');
      }
      for (const entry of next.profiles) {
        entry.deployedAt = entry.id === profile.id ? now() : null;
      }
      next.lastDeployedAt = now();
      next.pendingRecovery = null;
      return { operation: completedDeploy(), data: commit(next) };
    },

    async deploy(profileId) {
      const next = copy(current);
      for (const profile of next.profiles) {
        profile.deployedAt = profile.id === profileId ? now() : null;
      }
      next.activeProfileId = profileId;
      next.lastDeployedAt = now();
      next.pendingRecovery = null;
      return commit(next);
    },

    async recover() {
      const next = copy(current);
      next.pendingRecovery = null;
      return commit(next);
    },

    async launch() {
      return commit(copy(current));
    },

    async openFolder(_target: OpenFolderTarget) {
      // The in-memory demo has no catalog or platform opener.
    },

    async restore() {
      const next = copy(current);
      for (const profile of next.profiles) {
        profile.deployedAt = null;
      }
      next.lastDeployedAt = null;
      return commit(next);
    },

    async saveSettings(settings) {
      const next = copy(current);
      next.settings = { ...settings };
      return commit(next);
    },

    async addMod(name, source) {
      const next = copy(current);
      const id = nextId('imported', next);
      const startsEnabled = !current.settings.importNewModsDisabled;
      next.library.push({
        id,
        modId: id,
        name: name.trim(),
        version: '1.0',
        category: 'Uncategorized',
        source: source === 'archive' ? 'Imported archive' : 'Created in Marduk',
        author: 'Unknown',
        installedAt: now(),
        size: '—',
        notes: 'No notes for this mod.',
        missingMaster: null,
        files: [],
      });
      const profile = next.profiles.find((entry) => entry.id === next.activeProfileId);
      if (profile !== undefined) {
        insertEntry(profile, { kind: 'mod', modId: id, enabled: startsEnabled, pinned: false });
      }
      return commit(next);
    },

    async installDownload(id) {
      const next = copy(current);
      const download = next.downloads.find((entry) => entry.id === id);
      if (download === undefined) {
        return commit(next);
      }
      download.status = 'installed';
      download.progress = 100;
      download.speed = null;
      download.eta = null;
      const modName = download.name.replace(/\s+\d+(\.\d+)*(\s+SE)?$/i, '').trim();
      const existing = next.library.find((mod) => mod.name === modName);
      const startsEnabled = !current.settings.importNewModsDisabled;
      if (existing === undefined) {
        const modId = nextId('imported', next);
        next.library.push({
          id: modId,
          modId,
          name: modName,
          version: '1.0',
            category: 'Uncategorized',
          source: download.source,
          author: 'Unknown',
          installedAt: now(),
          size: download.size,
          notes: 'No notes for this mod.',
          missingMaster: null,
          files: [],
        });
        const profile = next.profiles.find((entry) => entry.id === next.activeProfileId);
        if (profile !== undefined) {
          insertEntry(profile, {
            kind: 'mod',
            modId,
            enabled: startsEnabled,
            pinned: false,
          });
        }
      }
      return commit(next);
    },

    async installCollection(id) {
      const next = copy(current);
      const collection = next.collections.find((entry) => entry.id === id);
      if (collection === undefined) {
        return commit(next);
      }
      collection.installed = true;
      next.downloads.unshift({
        id: `collection-${collection.id}`,
        name: `${collection.name} collection`,
        source: 'Nexus Collections',
        size: collection.size,
        progress: 0,
        status: 'queued',
        speed: null,
        eta: null,
      });
      return commit(next);
    },

    async setDownloadStatus(id, status) {
      const next = copy(current);
      const download = next.downloads.find((entry) => entry.id === id);
      if (download !== undefined) {
        download.status = status;
        if (status === 'downloading') {
          download.speed = '1.4 MB/s';
          download.eta = '12s left';
        } else if (status === 'paused' || status === 'queued') {
          download.speed = null;
          download.eta = null;
        }
      }
      return commit(next);
    },

    async runTool(id) {
      const next = copy(current);
      const tool = next.tools.find((entry) => entry.id === id);
      if (tool !== undefined) {
        tool.lastRun = tool.id === 'loot' ? '3 plugins sorted' : '18 records processed';
      }
      return commit(next);
    },

    async pickToolExecutable() {
      return { selectionId: 'demo-tool', label: 'Custom tool.exe' };
    },

    async addTool(_installationId, _selectionId, name) {
      const next = copy(current);
      next.tools.push({
        id: nextId('tool', next),
        name,
        status: 'ready',
        note: 'Custom executable',
        lastRun: null,
        bundled: false,
        executable: '',
      });
      return commit(next);
    },

    async rePakRestore(_installationId) {
      return commit(copy(current));
    },

    async setPluginEnabled(id, enabled) {
      const next = copy(current);
      const plugin = next.plugins.find((entry) => entry.id === id);
      if (plugin !== undefined) {
        plugin.enabled = enabled;
      }
      return commit(next);
    },

    async reorderPlugins(orderedIds) {
      const next = copy(current);
      const byId = new Map(next.plugins.map((plugin) => [plugin.id, plugin]));
      const reordered = orderedIds
        .map((id) => byId.get(id))
        .filter((plugin): plugin is typeof next.plugins[number] => plugin !== undefined);
      const seen = new Set(orderedIds);
      for (const plugin of next.plugins) {
        if (!seen.has(plugin.id)) {
          reordered.push(plugin);
        }
      }
      next.plugins = reordered;
      return commit(next);
    },

    async setArchiveEnabled(id, enabled) {
      const next = copy(current);
      const archive = next.archives.find((entry) => entry.id === id);
      if (archive !== undefined) {
        archive.enabled = enabled;
      }
      return commit(next);
    },

    async previewOverwrite({ installationId, profileId, files, action }) {
      if (installationId !== current.activeInstallationId || profileId !== current.activeProfileId
          || files.length === 0 || files.some((file) => file.profileId !== profileId)) {
        throw new Error('The Overwrite selection changed.');
      }
      overwritePreview = { planId: String(++nextOverwritePlan), files, action };
      return overwritePreview;
    },

    async applyOverwrite({ installationId, planId }) {
      const review = overwritePreview;
      overwritePreview = null;
      if (review?.planId !== planId || installationId !== current.activeInstallationId
          || review.files.some((file) => file.profileId !== current.activeProfileId)) {
        throw new Error('The Overwrite review expired.');
      }
      const next = copy(current);
      const profile = activeProfile(next);
      if (profile === undefined || next.overwrite === null) {
        throw new Error('No active profile.');
      }
      const paths = review.files.map((file) => file.path);
      let memberId: string | null = null;
      if (review.action.kind === 'move') {
        const target = review.action.target;
        if (target.kind === 'new') {
          memberId = nextId('captured', next);
          next.library.push({
            id: memberId, modId: memberId, name: target.name, files: paths,
            version: '', category: 'Generated', source: 'Overwrite', author: '',
            installedAt: now(), size: '', notes: '', missingMaster: null,
          });
          insertEntry(profile, { kind: 'mod', modId: memberId, enabled: false, pinned: false });
        } else {
          memberId = target.memberId;
          const mod = next.library.find((entry) => entry.id === memberId);
          if (mod === undefined || paths.some((path) =>
            mod.files.some((existing) => existing.toLowerCase() === path.toLowerCase()))) {
            throw new Error('The destination already has a reviewed file or is unavailable.');
          }
          mod.files.push(...paths);
        }
      }
      next.overwrite.files = next.overwrite.files.filter(
        (file) => file.profileId !== profile.id || !paths.includes(file.path),
      );
      commit(next);
      return { memberId, entries: paths.map((path) => ({ path, status: 'applied' as const })) };
    },

    async addInstallation(label, path) {
      const next = copy(current);
      const id = `installation-${next.installations.length + 1}`;
      next.installations.push({
        id,
        label,
        path,
        source: 'Added manually',
        version: '—',
        monogram: label.slice(0, 2).toUpperCase(),
        detected: false,
      });
      next.activeInstallationId = id;
      return commit(next);
    },

    async finishSetup(installationId, profileName) {
      const next = copy(current);
      next.activeInstallationId = installationId;
      const existing = next.profiles.find((profile) => profile.name === profileName.trim());
      if (existing !== undefined) {
        next.activeProfileId = existing.id;
      } else {
        const id = nextProfileId(next.profiles);
        next.profiles.push({
          id,
          name: profileName.trim(),
          deployedAt: null,
          entries: [],
        });
        next.activeProfileId = id;
      }
      return commit(next);
    },
  };
}
