/**
 * View model for the desktop client.
 *
 * These types are shaped for the screens, not for the transport. Commands live
 * behind `WorkspaceApi` so the demo implementation can be replaced by a client
 * of the typed backend without touching a component.
 */

import type {
  Availability,
  CatalogueIssue,
  GameCapabilities,
  PendingProfileTransfer,
} from '../transport/wire';

export type ThemeName = 'dark' | 'light' | 'catppuccin' | 'dracula' | 'nord';
export type AccentName = 'amber' | 'sage' | 'lavender' | 'coral' | 'blue';
export type Density = 'comfortable' | 'compact';

export type Settings = {
  theme: ThemeName;
  accent: AccentName;
  density: Density;
  interfaceScale: number;
  showPlay: boolean;
  showDeploymentState: boolean;
  compactButtons: boolean;
  showStatusBar: boolean;
  deploySettingsFiles: boolean;
  warnMissingMasters: boolean;
  restoreSettingsFiles: boolean;
  confirmRestore: boolean;
  retainOriginals: '7' | '30' | '90' | 'forever';
  clearArchiveAfterInstall: boolean;
  importNewModsDisabled: boolean;
  defaultInstallName: 'file-name' | 'mod-name';
  maxConcurrentDownloads: number;
  speedLimit: 'unlimited' | '10' | '25';
  nexusServer: 'automatic' | 'cdns' | 'ams';
  useNxm: boolean;
  maxExtractions: number;
  cpuThreads: 'all' | 'half' | 'one';
  lowPriorityExtractions: boolean;
};

export type Installation = {
  id: string;
  label: string;
  path: string;
  source: string;
  version: string;
  monogram: string;
  detected: boolean;
  gameKey?: string;
  targetAvailability?: Availability;
  /** The recorded binding token; absent when only a status projection exists. */
  revision?: string;
};

export type ModDefinition = {
  id: string;
  /** Catalog mod identity; `id` is the profile member identity. */
  modId: string;
  name: string;
  version: string;
  /** Category shown in the row; independent of the separator. */
  category: string;
  source: string;
  author: string;
  installedAt: string;
  size: string;
  notes: string;
  missingMaster: string | null;
  /** Paths the mod contributes, relative to Data. */
  files: string[];
};

export type ModEntry = {
  kind: 'mod';
  modId: string;
  enabled: boolean;
  /** Pinned rows such as Overwrite are not reorderable and have no priority. */
  pinned: boolean;
};

/** A separator is a list entry, not a folder: it hides every row below it. */
export type SeparatorEntry = {
  kind: 'separator';
  id: string;
  name: string;
  collapsed: boolean;
};

export type ProfileEntry = ModEntry | SeparatorEntry;

export type Profile = {
  id: string;
  name: string;
  entries: ProfileEntry[];
  deployedAt: string | null;
  /** Present only when the registered profile carries `group.toml`. */
  kind?: 'profile' | 'group';
};

export type ConflictFile = {
  path: string;
  winnerId: string;
  candidates: string[];
};

export type ModRow = {
  mod: ModDefinition;
  enabled: boolean;
  pinned: boolean;
  priority: number | null;
  wins: ConflictFile[];
  loses: ConflictFile[];
};

export type TableEntry =
  | { kind: 'separator'; id: string; name: string; collapsed: boolean; count: number }
  | { kind: 'mod'; row: ModRow };

export type Plugin = {
  id: string;
  name: string;
  enabled: boolean;
  origin: string;
  missingMaster: string | null;
  /** Implicit rows are shown but never reordered or toggled. */
  implicit: boolean;
  /** The live `plugins.txt` bit, or null when the live entry is unavailable. */
  liveEnabled: boolean | null;
};

export type Archive = {
  id: string;
  name: string;
  owner: string;
  size: string;
  enabled: boolean;
};

export type SaveGroup = {
  id: string;
  character: string;
  level: number;
  location: string;
  when: string;
  count: number;
};

export type Tool = {
  id: string;
  name: string;
  status: 'ready' | 'needs-python' | 'needs-resources';
  note: string;
  lastRun: string | null;
  bundled: boolean;
  executable: string;
};

export type DownloadStatus = 'downloading' | 'queued' | 'paused' | 'installed';

export type Download = {
  id: string;
  name: string;
  source: string;
  size: string;
  progress: number;
  status: DownloadStatus;
  speed: string | null;
  eta: string | null;
};

export type BrowseMod = {
  id: string;
  name: string;
  author: string;
  category: string;
  version: string;
  downloads: string;
  updated: string;
  summary: string;
  requirements: string;
  size: string;
};

export type Provider = {
  id: string;
  name: string;
  status: 'connected' | 'disconnected';
  detail: string;
  action: 'manage' | 'signin';
};

export type Collection = {
  id: string;
  name: string;
  author: string;
  mods: number;
  size: string;
  summary: string;
  description: string;
  installed: boolean;
};

export type CapturedFile = {
  path: string;
  writer: string;
  size: string;
  modified: string;
};

export type PendingRecovery = {
  operationId: string;
  kind: 'deploy' | 'restore';
  phase: string;
  progress: string;
  target: string;
  started: string;
  blocker: string;
};

export type DataEntry = {
  path: string;
  depth: number;
  kind: 'folder' | 'file' | 'archive';
  winner: string | null;
};

export type WorkspaceData = {
  library: ModDefinition[];
  conflicts: ConflictFile[];
  profiles: Profile[];
  activeProfileId: string;
  installations: Installation[];
  activeInstallationId: string;
  /** The one physical mode this installation offers, or null. */
  physicalMode: 'linux_hardlink' | null;
  /** The managed launch mode this platform offers, or null. */
  managedMode: 'linux_private_view' | 'windows_usvfs' | null;
  libraryPath: string;
  downloadsPath: string;
  cachePath: string;
  plugins: Plugin[];
  /** Why the plugin projection is unavailable, or null when it was read. */
  pluginError: string | null;
  archives: Archive[];
  saves: SaveGroup[];
  tools: Tool[];
  /** Tool actions the selected title declares; empty when none. */
  toolActions: string[];
  /** Why the tool list could not be read, or null when it was. */
  toolsError: string | null;
  downloads: Download[];
  browse: BrowseMod[];
  collections: Collection[];
  providers: Provider[];
  capturedFiles: CapturedFile[];
  dataEntries: DataEntry[];
  pendingRecovery: PendingRecovery | null;
  /** Recorded launches that block a configuration change; clear by id. */
  unresolvedLaunches: UnresolvedLaunch[];
  /** Refused user catalogue files, shown as a non-blocking warning. */
  catalogueIssues: CatalogueIssue[];
  /** Durable Move receipts whose target committed and source is still pending. */
  pendingTransfers: PendingProfileTransfer[];
  settings: Settings;
  lastDeployedAt: string | null;
};

/** One recorded launch a client may discard or clean up. */
export type UnresolvedLaunch = {
  launchId: string;
  launch: string;
  cleanup: string;
};

export type DeployPlan = {
  profileId: string;
  filesAdded: number;
  filesReplaced: number;
  originalsRetained: number;
  conflicts: Array<{ path: string; winnerId: string }>;
  blockers: string[];
  warnings: string[];
};

export function activeProfile(data: WorkspaceData): Profile | undefined {
  return data.profiles.find((profile) => profile.id === data.activeProfileId);
}

/**
 * The declared built-in catalogue entry for a registered installation's title
 * key. A user row is metadata only, even when it reuses a reviewed key.
 */
export function gameCapability(
  games: readonly GameCapabilities[] | null | undefined,
  gameKey: string | undefined,
): GameCapabilities | undefined {
  return gameKey === undefined
    ? undefined
    : games?.find((game) => game.source === 'builtin' && game.key === gameKey);
}

/** A recorded target blocker disables launching; an unknown target stays usable. */
export function installationTargetAvailable(installation: Installation | undefined): boolean {
  return installation?.targetAvailability?.available !== false;
}

export function deployedProfile(data: WorkspaceData): Profile | undefined {
  return data.profiles.find((profile) => profile.deployedAt !== null);
}

/** Resolve each file against the enabled order; the last enabled candidate wins. */
export function resolvedConflictsFor(data: WorkspaceData, profile: Profile | undefined): ConflictFile[] {
  if (profile === undefined) {
    return [];
  }
  const known = new Set(data.library.map((mod) => mod.id));
  const order = new Map<string, number>();
  let index = 0;
  for (const entry of profile.entries) {
    if (entry.kind === 'mod' && entry.enabled && known.has(entry.modId)) {
      order.set(entry.modId, index);
      index += 1;
    }
  }
  const files: ConflictFile[] = [];
  for (const file of data.conflicts) {
    const candidates = file.candidates.filter((id) => order.has(id));
    if (candidates.length < 2) {
      continue;
    }
    let winner = candidates[0];
    for (const candidate of candidates) {
      if (winner === undefined || (order.get(candidate) ?? 0) > (order.get(winner) ?? 0)) {
        winner = candidate;
      }
    }
    if (winner !== undefined) {
      files.push({ path: file.path, winnerId: winner, candidates });
    }
  }
  return files;
}

export function resolvedConflicts(data: WorkspaceData): ConflictFile[] {
  return resolvedConflictsFor(data, activeProfile(data));
}

function rowFor(
  mod: ModDefinition,
  entry: ModEntry,
  priority: number | null,
  conflicts: ConflictFile[],
): ModRow {
  return {
    mod,
    enabled: entry.enabled,
    pinned: entry.pinned,
    priority,
    wins: conflicts.filter((file) => file.winnerId === mod.id),
    loses: conflicts.filter(
      (file) => file.winnerId !== mod.id && file.candidates.includes(mod.id),
    ),
  };
}

export function modRows(data: WorkspaceData): ModRow[] {
  const profile = activeProfile(data);
  const byId = new Map(data.library.map((mod) => [mod.id, mod]));
  const conflicts = resolvedConflictsFor(data, profile);
  const rows: ModRow[] = [];
  let priority = 0;

  for (const entry of profile?.entries ?? []) {
    if (entry.kind !== 'mod') {
      continue;
    }
    const mod = byId.get(entry.modId);
    if (mod === undefined) {
      continue;
    }
    if (!entry.pinned) {
      priority += 1;
    }
    rows.push(rowFor(mod, entry, entry.pinned ? null : priority, conflicts));
  }

  return rows;
}

/** Separators with the mods that belong to them, in table order. */
export function tableEntries(data: WorkspaceData): TableEntry[] {
  const profile = activeProfile(data);
  const byId = new Map(data.library.map((mod) => [mod.id, mod]));
  const conflicts = resolvedConflictsFor(data, profile);
  const entries: TableEntry[] = [];
  let priority = 0;

  for (const entry of profile?.entries ?? []) {
    if (entry.kind === 'separator') {
      entries.push({
        kind: 'separator',
        id: entry.id,
        name: entry.name,
        collapsed: entry.collapsed,
        count: 0,
      });
      continue;
    }
    const mod = byId.get(entry.modId);
    if (mod === undefined) {
      continue;
    }
    if (!entry.pinned) {
      priority += 1;
    }
    entries.push({
      kind: 'mod',
      row: rowFor(mod, entry, entry.pinned ? null : priority, conflicts),
    });
  }

  for (let index = 0; index < entries.length; index += 1) {
    const entry = entries[index];
    if (entry?.kind !== 'separator') {
      continue;
    }
    let count = 0;
    for (let next = index + 1; next < entries.length; next += 1) {
      const candidate = entries[next];
      if (candidate?.kind !== 'mod') {
        break;
      }
      count += 1;
    }
    entry.count = count;
  }

  return entries;
}

export function modMatchesQuery(row: ModRow, query: string): boolean {
  const needle = query.trim().toLowerCase();
  return (
    needle === '' ||
    `${row.mod.name} ${row.mod.category} ${row.mod.author}`.toLowerCase().includes(needle)
  );
}

export function modLabel(data: WorkspaceData, id: string): string {
  return data.library.find((mod) => mod.id === id)?.name ?? id;
}

export function profileModCount(profile: Profile): number {
  return profile.entries.filter((entry) => entry.kind === 'mod').length;
}

export function pendingDownloadCount(downloads: Download[]): number {
  return downloads.filter((download) => download.status !== 'installed').length;
}

export function deployPlan(data: WorkspaceData): DeployPlan {
  const profile = activeProfile(data);
  const rows = modRows(data);
  const conflicts = resolvedConflicts(data)
    .filter((file) => file.candidates.length > 1)
    .map((file) => ({ path: file.path, winnerId: file.winnerId }));
  const missingMasters = rows
    .filter((row) => row.enabled && row.mod.missingMaster !== null)
    .map((row) => `${row.mod.name} needs ${row.mod.missingMaster ?? 'a master'}`);

  return {
    profileId: profile?.id ?? '',
    filesAdded: rows
      .filter((row) => row.enabled)
      .reduce((count, row) => count + row.mod.files.length, 0),
    filesReplaced: conflicts.length,
    originalsRetained: conflicts.length,
    conflicts,
    blockers: [],
    warnings: missingMasters,
  };
}

export function downloadSummary(downloads: Download[]): string {
  const count = (status: DownloadStatus) =>
    downloads.filter((download) => download.status === status).length;
  return [
    `${count('downloading')} active`,
    `${count('queued')} queued`,
    `${count('paused')} paused`,
    `${count('installed')} completed`,
  ].join(', ');
}
