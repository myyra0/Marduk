/**
 * Transport-backed workspace session for the desktop client.
 *
 * The session keeps three things between calls: the last authoritative status,
 * the reviewed deployment plan and the prepared import. All three are dropped
 * as soon as status proves them stale, so a screen can never apply a plan or an
 * import from an older revision. Nothing here fabricates state: every field in
 * the projection is either a backend value or an empty value the view model
 * requires.
 */

import { describeBlocker } from '../format';
import { DEFAULT_SETTINGS } from './desktopPreferences';
import {
  isTransportFault,
  type ProgressFaultHandler,
  type ProgressHandler,
  type WorkspaceTransport,
} from '../transport/client';
import type {
  Availability,
  ClientDeploySettings,
  Code,
  Envelope,
  Id,
  LaunchDiscard,
  LaunchRecord,
  Operation,
  PhysicalMode,
  Prepared,
  Preview,
  Recover,
  RestoreResult,
  Revision,
  UnresolvedLaunch,
  WireError,
  WorkspaceStatus,
} from '../transport/wire';
import type {
  ConflictFile,
  Installation,
  ModDefinition,
  PendingRecovery,
  Profile,
  ProfileEntry,
  WorkspaceData,
} from './model';

/** Deployment and import refusals that make the held plan or import dead. */
export const INVALIDATING_CODES = [
  'StalePlan',
  'StageChanged',
  'UnknownImport',
  'ImportNotPrepared',
] as const;

export type InvalidatingCode = (typeof INVALIDATING_CODES)[number];

export type SessionCapability = 'import' | 'deploy' | 'restore' | 'recover' | 'launch';

/** The plan or import that was held and has now been discarded. */
export type SessionState = {
  status: WorkspaceStatus;
  data: WorkspaceData;
  preview: Preview | null;
  prepared: Prepared | null;
};

/**
 * A typed outcome a caller can branch on. `invalidated` always carries the
 * refreshed state so the caller can render the new revision and review again;
 * `unavailable` never sent the command.
 */
export type SessionFailure =
  | {
      kind: 'unavailable';
      capability: SessionCapability;
      blocker: WireError | null;
      detail: string;
    }
  | { kind: 'cancelled'; selection: 'installation' | 'archive' }
  | { kind: 'invalidated'; code: Code | null; error: WireError | null; state: SessionState }
  | { kind: 'rejected'; error: WireError; state: SessionState | null }
  | { kind: 'busy'; operation: Operation | null; state: SessionState }
  | { kind: 'invalid-request'; detail: string; state: SessionState | null }
  | { kind: 'fault'; message: string; state: SessionState | null };

export type SessionResult<T> = { ok: true; value: T } | { ok: false; failure: SessionFailure };

export type DeployOutcome = { operation: Operation; state: SessionState | null };
export type RestoreOutcome = { restore: RestoreResult; state: SessionState | null };
export type RecoverOutcome = { recovered: Recover; state: SessionState | null };
export type LaunchOutcome = { record: LaunchRecord; state: SessionState | null };

export type TransportLaunch = { kind: 'game' | 'tool'; id?: Id };

export type TransportSessionOptions = {
  /** Executable `launch()` requests; the game is the default. */
  launchExecutable?: TransportLaunch;
  /** A progress channel fault means reload status; it never retries the write. */
  onProgressFault?: ProgressFaultHandler;
};

export interface TransportSession {
  status(): Promise<SessionResult<SessionState>>;
  bindInstallation(): Promise<SessionResult<SessionState>>;
  previewArchive(name: string, selectionId?: string, beforeMemberId?: string): Promise<SessionResult<Prepared>>;
  applyArchive(importId: string): Promise<SessionResult<SessionState>>;
  discardArchive(importId: string): Promise<SessionResult<void>>;
  reorderMembers(
    atRevision: Revision,
    memberIds: readonly Id[],
  ): Promise<SessionResult<SessionState>>;
  reviewDeploy(settings?: ClientDeploySettings): Promise<SessionResult<SessionState>>;
  /** Drop a held deployment plan without writing anything. */
  discardDeploy(): void;
  applyDeploy(planId: Id, onProgress?: ProgressHandler): Promise<SessionResult<DeployOutcome>>;
  restore(onProgress?: ProgressHandler): Promise<SessionResult<RestoreOutcome>>;
  recover(): Promise<SessionResult<RecoverOutcome>>;
  launch(): Promise<SessionResult<LaunchOutcome>>;
  operation(operationId: Id): Promise<SessionResult<Operation>>;
  launchStatus(launchId: Id): Promise<SessionResult<LaunchRecord>>;
  launchList(installationId: Id): Promise<SessionResult<UnresolvedLaunch[]>>;
  launchCleanup(launchId: Id): Promise<SessionResult<LaunchRecord>>;
  launchDiscard(launchId: Id): Promise<SessionResult<LaunchDiscard>>;
}

function libraryFrom(status: WorkspaceStatus): ModDefinition[] {
  return (status.profile?.members ?? []).map((member) => ({
    id: member.id,
    modId: member.modId,
    name: member.displayName,
    version: '',
    category: '',
    source: '',
    author: '',
    installedAt: '',
    size: '',
    notes: '',
    missingMaster: null,
    files: [],
  }));
}

function profileFrom(status: WorkspaceStatus): Profile | null {
  if (status.profile == null) {
    return null;
  }
  const entries: ProfileEntry[] = status.profile.members.map((member) => ({
    kind: 'mod',
    modId: member.id,
    enabled: member.enabled,
    pinned: false,
  }));
  const deployed =
    status.activeGenerationId != null &&
    status.activeProfileId != null &&
    status.profile.id === status.activeProfileId;
  return {
    id: status.profile.id,
    // The wire snapshot carries no profile name; its stable ID is the only label.
    name: status.profile.id,
    entries,
    // Only the recorded active profile is labelled deployed; a selected B is
    // not the profile A's generation was built from.
    deployedAt: deployed ? (status.activeGenerationId ?? null) : null,
  };
}

function installationFrom(status: WorkspaceStatus): Installation | null {
  if (status.installation == null) {
    return null;
  }
  return {
    id: status.installation.id,
    label: status.installation.label,
    path: '',
    source: '',
    version: '',
    monogram: '',
    detected: false,
  };
}

export function pendingRecoveryFrom(status: WorkspaceStatus): PendingRecovery | null {
  const pending = status.pending;
  if (pending == null) {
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
    blocker: pending.blocker == null ? '' : describeBlocker(pending.blocker),
  };
}

export function conflictsFrom(preview: Preview | null | undefined): ConflictFile[] {
  if (preview === null || preview === undefined) {
    return [];
  }
  // A preview lists every target; only competing candidates are conflicts.
  return preview.files
    .filter((file) => file.candidates.length > 1)
    .map((file) => ({
      path: file.target.path,
      winnerId: file.winner,
      candidates: [...file.candidates],
    }));
}

/**
 * Project one authoritative status into the view model.
 *
 * Only fields the backend actually sends are populated. Library rows carry no
 * author, version, category, files or conflict claims; conflicts exist only
 * when a deployment preview is supplied.
 */
export function toDisplayState(
  status: WorkspaceStatus,
  preview?: Preview | null,
): WorkspaceData {
  const installation = installationFrom(status);
  const profile = profileFrom(status);
  return {
    library: libraryFrom(status),
    conflicts: conflictsFrom(preview),
    profiles: profile === null ? [] : [profile],
    activeProfileId: status.profile?.id ?? '',
    installations: installation === null ? [] : [installation],
    activeInstallationId: installation?.id ?? '',
    physicalMode: (status.modes.physical ?? null) as PhysicalMode | null,
    managedMode: (status.modes.managed ?? null) as WorkspaceData['managedMode'],
    libraryPath: '',
    downloadsPath: '',
    cachePath: '',
    plugins: [],
    pluginError: null,
    saves: [],
    tools: [],
    toolActions: [],
    toolsError: null,
    downloads: [],
    browse: [],
    collections: [],
    providers: [],
    overwrite: null,
    overwriteError: null,
    dataEntries: [],
    pendingRecovery: pendingRecoveryFrom(status),
    unresolvedLaunches: status.unresolvedLaunches,
    catalogueIssues: status.catalogueIssues,
    pendingTransfers: status.pendingTransfers,
    settings: DEFAULT_SETTINGS,
    lastDeployedAt: status.activeGenerationId ?? null,
  };
}

type Call<T> =
  | { ok: true; value: T }
  | { ok: false; error: WireError }
  | { ok: false; fault: string };

function messageOf(error: unknown): string {
  if (isTransportFault(error) || error instanceof Error) {
    return error.message.length > 0 ? error.message : 'The transport failed.';
  }
  return 'The transport failed.';
}

async function call<T>(run: () => Promise<Envelope<T>>): Promise<Call<T>> {
  try {
    const envelope = await run();
    if (envelope.ok) {
      return { ok: true, value: envelope.result };
    }
    return { ok: false, error: envelope.error };
  } catch (error) {
    return { ok: false, fault: messageOf(error) };
  }
}

function isInvalidating(code: Code): code is InvalidatingCode {
  return (INVALIDATING_CODES as readonly string[]).includes(code);
}

function unavailable<T>(
  capability: SessionCapability,
  blocker: WireError | null,
  detail: string,
): SessionResult<T> {
  return { ok: false, failure: { kind: 'unavailable', capability, blocker, detail } };
}

export function createTransportSession(
  transport: WorkspaceTransport,
  options: TransportSessionOptions = {},
): TransportSession {
  let current: WorkspaceStatus | null = null;
  let preview: Preview | null = null;
  let prepared: Prepared | null = null;
  const launchExecutable: TransportLaunch = options.launchExecutable ?? { kind: 'game' };

  function visibleState(): SessionState | null {
    if (current === null) {
      return null;
    }
    return {
      status: current,
      data: toDisplayState(current, preview),
      preview,
      prepared,
    };
  }

  function liveState(): SessionState {
    const state = visibleState();
    if (state === null) {
      throw new Error('session has no authoritative status');
    }
    return state;
  }

  function acceptStatus(next: WorkspaceStatus): void {
    current = next;
    if (next.profile == null) {
      preview = null;
      prepared = null;
      return;
    }
    if (preview !== null && !previewIsCurrent(next)) {
      preview = null;
    }
    if (
      prepared !== null &&
      (prepared.profileId !== next.profile.id ||
        prepared.expectedRevision !== next.profile.revision)
    ) {
      prepared = null;
    }
  }

  function previewIsCurrent(status: WorkspaceStatus): boolean {
    return (
      preview !== null &&
      status.profile != null &&
      preview.profileId === status.profile.id &&
      preview.revision === status.profile.revision &&
      preview.installationId === status.installation?.id
    );
  }

  function discardFor(code: InvalidatingCode): void {
    prepared = null;
    if (code === 'StalePlan') {
      preview = null;
    }
  }

  function readFailure<T>(
    outcome: { ok: false; error: WireError } | { ok: false; fault: string },
  ): SessionResult<T> {
    if ('fault' in outcome) {
      return {
        ok: false,
        failure: { kind: 'fault', message: outcome.fault, state: visibleState() },
      };
    }
    return {
      ok: false,
      failure: { kind: 'rejected', error: outcome.error, state: visibleState() },
    };
  }

  async function commandFailure<T>(
    outcome: { ok: false; error: WireError } | { ok: false; fault: string },
  ): Promise<SessionResult<T>> {
    if ('fault' in outcome) {
      return {
        ok: false,
        failure: { kind: 'fault', message: outcome.fault, state: visibleState() },
      };
    }
    if (isInvalidating(outcome.error.code)) {
      discardFor(outcome.error.code);
      const refreshed = await refreshStatus();
      const state = refreshed.ok ? refreshed.value : visibleState();
      if (state === null) {
        return {
          ok: false,
          failure: { kind: 'rejected', error: outcome.error, state: null },
        };
      }
      return {
        ok: false,
        failure: {
          kind: 'invalidated',
          code: outcome.error.code,
          error: outcome.error,
          state,
        },
      };
    }
    const refreshed = await refreshStatus();
    return {
      ok: false,
      failure: {
        kind: 'rejected',
        error: outcome.error,
        state: refreshed.ok ? refreshed.value : visibleState(),
      },
    };
  }

  async function refreshStatus(): Promise<SessionResult<SessionState>> {
    const outcome = await call(() => transport.status());
    if (!outcome.ok) {
      return readFailure(outcome);
    }
    acceptStatus(outcome.value);
    return { ok: true, value: liveState() };
  }

  async function ensureStatus(): Promise<SessionResult<SessionState>> {
    const state = visibleState();
    if (state !== null) {
      return { ok: true, value: state };
    }
    return refreshStatus();
  }

  function gate(capability: SessionCapability, availability: Availability): SessionFailure | null {
    if (availability.available) {
      return null;
    }
    return {
      kind: 'unavailable',
      capability,
      blocker: availability.blocker ?? null,
      detail: `${capability} is unavailable`,
    };
  }

  async function refreshAfterCommand<T>(
    value: T,
  ): Promise<{ value: T; state: SessionState | null }> {
    const refreshed = await refreshStatus();
    return { value, state: refreshed.ok ? refreshed.value : null };
  }

  async function bindInstallation(): Promise<SessionResult<SessionState>> {
    const picked = await call(() => transport.pickInstallation());
    if (!picked.ok) {
      return readFailure(picked);
    }
    const selection = picked.value;
    if (selection === null) {
      return { ok: false, failure: { kind: 'cancelled', selection: 'installation' } };
    }
    const setup = await call(() => transport.registerGame(selection.selectionId));
    if (!setup.ok) {
      return commandFailure(setup);
    }
    // A bind replaces the profile and installation, so no held plan survives it.
    preview = null;
    prepared = null;
    return refreshStatus();
  }

  async function previewArchive(
    name: string, selectionId?: string, beforeMemberId?: string,
  ): Promise<SessionResult<Prepared>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const status = ready.value.status;
    const unavailableImport = gate('import', status.availability.import);
    if (unavailableImport !== null) {
      return { ok: false, failure: unavailableImport };
    }
    const trimmed = name.trim();
    if (trimmed.length === 0) {
      return {
        ok: false,
        failure: {
          kind: 'invalid-request',
          detail: 'a mod name is required before importing',
          state: ready.value,
        },
      };
    }
    // Starting a new import abandons any previously prepared one.
    prepared = null;
    let selected = selectionId;
    if (selected === undefined) {
      const picked = await call(() => transport.pickArchive());
      if (!picked.ok) {
        return readFailure(picked);
      }
      if (picked.value === null) {
        return { ok: false, failure: { kind: 'cancelled', selection: 'archive' } };
      }
      selected = picked.value.selectionId;
    }
    if (status.profile === null) {
      return unavailable('import', status.profileError ?? null, 'no readable profile is selected');
    }
    const sourceId = selected;
    const previewed = await call(() =>
      transport.importPreview(
        sourceId,
        status.profile!.id,
        status.profile!.revision,
        { kind: 'append', name: trimmed, ...(beforeMemberId === undefined ? {} : { beforeMemberId }) },
      ),
    );
    if (!previewed.ok) {
      return commandFailure(previewed);
    }
    prepared = previewed.value;
    return { ok: true, value: prepared };
  }

  async function applyArchive(importId: string): Promise<SessionResult<SessionState>> {
    if (prepared?.id !== importId) {
      return {
        ok: false,
        failure: { kind: 'invalid-request', detail: 'Review the archive again before applying.', state: liveState() },
      };
    }
    const applied = await call(() => transport.importApply(importId));
    prepared = null;
    if (!applied.ok) {
      return commandFailure(applied);
    }
    return refreshStatus();
  }

  async function discardArchive(importId: string): Promise<SessionResult<void>> {
    if (prepared?.id === importId) prepared = null;
    const discarded = await call(() => transport.importDiscard(importId));
    return discarded.ok ? { ok: true, value: undefined } : commandFailure(discarded);
  }

  async function reorderMembers(
    atRevision: Revision,
    memberIds: readonly Id[],
  ): Promise<SessionResult<SessionState>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const ordered = await call(() => transport.order(atRevision, memberIds));
    if (!ordered.ok) {
      return commandFailure(ordered);
    }
    return refreshStatus();
  }

  async function reviewDeploy(
    settings: ClientDeploySettings = 'assets_only',
  ): Promise<SessionResult<SessionState>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const status = ready.value.status;
    const unavailableDeploy = gate('deploy', status.availability.deploy);
    if (unavailableDeploy !== null) {
      return { ok: false, failure: unavailableDeploy };
    }
    const physical = (status.modes.physical ?? null) as PhysicalMode | null;
    if (physical === null) {
      return unavailable(
        'deploy',
        null,
        'no physical deployment mode is offered on this platform',
      );
    }
    // The selected settings choice is sent as-is; a `full` refusal is surfaced
    // and never retried as `assets_only`.
    if (status.profile === null) {
      return unavailable('deploy', status.profileError ?? null, 'no readable profile is selected');
    }
    preview = null;
    const reviewed = await call(() =>
      transport.deployPreview(status.profile!.revision, physical, settings),
    );
    if (!reviewed.ok) {
      return commandFailure(reviewed);
    }
    preview = reviewed.value;
    return { ok: true, value: liveState() };
  }

  function discardDeploy(): void {
    preview = null;
  }

  async function applyDeploy(
    planId: Id,
    onProgress?: ProgressHandler,
  ): Promise<SessionResult<DeployOutcome>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const status = ready.value.status;
    const unavailableDeploy = gate('deploy', status.availability.deploy);
    if (unavailableDeploy !== null) {
      return { ok: false, failure: unavailableDeploy };
    }
    if (status.pending != null) {
      return {
        ok: false,
        failure: { kind: 'busy', operation: status.pending, state: ready.value },
      };
    }
    if (preview === null) {
      return {
        ok: false,
        failure: {
          kind: 'invalid-request',
          detail: 'no deployment plan has been reviewed',
          state: ready.value,
        },
      };
    }
    if (preview.id === null) {
      return {
        ok: false,
        failure: {
          kind: 'invalid-request',
          detail: 'the reviewed deployment issued no plan',
          state: ready.value,
        },
      };
    }
    if (preview.id !== planId) {
      return {
        ok: false,
        failure: {
          kind: 'invalid-request',
          detail: 'the plan is not the reviewed deployment',
          state: ready.value,
        },
      };
    }
    if (preview.blockers.length > 0) {
      return {
        ok: false,
        failure: {
          kind: 'invalid-request',
          detail: 'the reviewed deployment still has blockers',
          state: ready.value,
        },
      };
    }
    if (!previewIsCurrent(status)) {
      preview = null;
      return {
        ok: false,
        failure: { kind: 'invalidated', code: null, error: null, state: liveState() },
      };
    }
    const applied = await call(() =>
      transport.deployApply(planId, onProgress, options.onProgressFault),
    );
    if (!applied.ok) {
      // The write may have landed before the refusal; only a fresh review may
      // send this plan again.
      preview = null;
      return commandFailure(applied);
    }
    preview = null;
    const result = await refreshAfterCommand(applied.value);
    return { ok: true, value: { operation: result.value, state: result.state } };
  }

  async function restore(onProgress?: ProgressHandler): Promise<SessionResult<RestoreOutcome>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const status = ready.value.status;
    const unavailableRestore = gate('restore', status.availability.restore);
    if (unavailableRestore !== null) {
      return { ok: false, failure: unavailableRestore };
    }
    const installation = status.installation;
    if (installation == null) {
      return unavailable('restore', null, 'no installation is bound');
    }
    if (status.pending != null) {
      return {
        ok: false,
        failure: { kind: 'busy', operation: status.pending, state: ready.value },
      };
    }
    const restored = await call(() =>
      transport.restore(installation.id, onProgress, options.onProgressFault),
    );
    if (!restored.ok) {
      return commandFailure(restored);
    }
    const result = await refreshAfterCommand(restored.value);
    return { ok: true, value: { restore: result.value, state: result.state } };
  }

  async function recover(): Promise<SessionResult<RecoverOutcome>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const installation = ready.value.status.installation;
    if (installation == null) {
      return unavailable('recover', null, 'no installation is bound');
    }
    const recovered = await call(() => transport.recover(installation.id));
    if (!recovered.ok) {
      return commandFailure(recovered);
    }
    const result = await refreshAfterCommand(recovered.value);
    return { ok: true, value: { recovered: result.value, state: result.state } };
  }

  async function launch(): Promise<SessionResult<LaunchOutcome>> {
    const ready = await ensureStatus();
    if (!ready.ok) {
      return ready;
    }
    const status = ready.value.status;
    const installation = status.installation;
    if (installation == null) {
      return unavailable('launch', null, 'no installation is bound');
    }
    if (status.modes.managed == null) {
      return unavailable('launch', null, 'no managed launch mode is offered on this platform');
    }
    if (status.profile == null) {
      return unavailable('launch', status.profileError ?? null, 'no readable profile is selected');
    }
    const reviewed = await call(() =>
      transport.launchPreview(
        installation.id,
        status.profile!.revision,
        launchExecutable.kind,
        launchExecutable.id,
      ),
    );
    if (!reviewed.ok) {
      return commandFailure(reviewed);
    }
    const applied = await call(() => transport.launchApply(reviewed.value.launchId));
    if (!applied.ok) {
      return commandFailure(applied);
    }
    const result = await refreshAfterCommand(applied.value);
    return { ok: true, value: { record: result.value, state: result.state } };
  }

  async function operation(operationId: Id): Promise<SessionResult<Operation>> {
    const outcome = await call(() => transport.operation(operationId));
    return outcome.ok ? { ok: true, value: outcome.value } : readFailure(outcome);
  }

  async function launchStatus(launchId: Id): Promise<SessionResult<LaunchRecord>> {
    const outcome = await call(() => transport.launchStatus(launchId));
    return outcome.ok ? { ok: true, value: outcome.value } : readFailure(outcome);
  }

  async function launchList(
    installationId: Id,
  ): Promise<SessionResult<UnresolvedLaunch[]>> {
    const outcome = await call(() => transport.launchList(installationId));
    return outcome.ok ? { ok: true, value: outcome.value } : readFailure(outcome);
  }

  async function launchCleanup(launchId: Id): Promise<SessionResult<LaunchRecord>> {
    const outcome = await call(() => transport.launchCleanup(launchId));
    return outcome.ok ? { ok: true, value: outcome.value } : readFailure(outcome);
  }

  async function launchDiscard(launchId: Id): Promise<SessionResult<LaunchDiscard>> {
    const outcome = await call(() => transport.launchDiscard(launchId));
    return outcome.ok ? { ok: true, value: outcome.value } : readFailure(outcome);
  }

  return {
    status: refreshStatus,
    bindInstallation,
    previewArchive,
    applyArchive,
    discardArchive,
    reorderMembers,
    reviewDeploy,
    discardDeploy,
    applyDeploy,
    restore,
    recover,
    launch,
    operation,
    launchStatus,
    launchList,
    launchCleanup,
    launchDiscard,
  };
}
