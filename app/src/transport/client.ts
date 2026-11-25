/**
 * The desktop transport. One method per frozen Tauri command; every result is
 * validated by the wire mirrors before it reaches the UI.
 *
 * There is deliberately no generic invoke wrapper and no path or file argument
 * in this API. Selections are opaque IDs minted by the Rust process.
 */

import { Channel, invoke as tauriInvoke } from '@tauri-apps/api/core';

import {
  CLIENT_DEPLOY_SETTINGS,
  parseEnvelope,
  parseLaunchDiscard,
  parseLaunchIntent,
  parseLaunchRecord,
  parseOperation,
  parseDiscarded,
  parsePrepared,
  parsePreview,
  parseProgress,
  parseRecover,
  parseRestoreResult,
  parseSelection,
  parseSnapshot,
  parseWorkspaceStatus,
  type ClientDeploySettings,
  type Envelope,
  type Id,
  type LaunchDiscard,
  type LaunchIntent,
  type LaunchRecord,
  type Operation,
  type PhysicalMode,
  type Discarded,
  type ImportTarget,
  type Prepared,
  type Preview,
  type Progress,
  type Recover,
  type RestoreResult,
  type Revision,
  type Selection,
  type Snapshot,
  type WorkspaceStatus,
} from './wire';

/** Exact command names accepted by the Rust handler. */
export const COMMANDS = [
  'pick_installation',
  'pick_zip',
  'setup',
  'status',
  'import_preview',
  'import_apply',
  'import_discard',
  'reinstall_preview',
  'order',
  'deploy_preview',
  'deploy_apply',
  'restore',
  'recover',
  'operation',
  'launch_preview',
  'launch_apply',
  'launch_status',
  'launch_cleanup',
  'launch_discard',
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

export interface WorkspaceTransport {
  pickInstallation(): Promise<Envelope<Selection | null>>;
  pickZip(): Promise<Envelope<Selection | null>>;
  setup(selectionId: Id): Promise<Envelope<WorkspaceStatus>>;
  status(): Promise<Envelope<WorkspaceStatus>>;
  importPreview(
    selectionId: Id,
    profileId: Id,
    atRevision: Revision,
    target: ImportTarget,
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
  ): Promise<Envelope<LaunchIntent>>;
  launchApply(launchId: Id): Promise<Envelope<LaunchRecord>>;
  launchStatus(launchId: Id): Promise<Envelope<LaunchRecord>>;
  launchCleanup(launchId: Id): Promise<Envelope<LaunchRecord>>;
  launchDiscard(launchId: Id): Promise<Envelope<LaunchDiscard>>;
}

export type ChannelFactory = <T>() => Channel<T>;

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
 * Refuse a settings choice the client cannot request, before any IPC call.
 * `full` is never silently converted to `assets_only`.
 */
function requireClientSettings(settings: ClientDeploySettings): ClientDeploySettings {
  if (!(CLIENT_DEPLOY_SETTINGS as readonly string[]).includes(settings)) {
    throw new TransportFault(
      'invalid-request',
      'deploy_preview: full settings transfer is not implemented; request assets_only',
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
    pickInstallation: () => request('pick_installation', undefined, parseSelection),
    pickZip: () => request('pick_zip', undefined, parseSelection),
    setup: (selectionId) => request('setup', { selectionId }, parseWorkspaceStatus),
    status: () => request('status', undefined, parseWorkspaceStatus),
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
    launchPreview: (installationId, atRevision, executable, executableId) =>
      request(
        'launch_preview',
        { installationId, atRevision, executableKind: executable, executableId },
        parseLaunchIntent,
      ),
    launchApply: (launchId) => request('launch_apply', { launchId }, parseLaunchRecord),
    launchStatus: (launchId) => request('launch_status', { launchId }, parseLaunchRecord),
    launchCleanup: (launchId) => request('launch_cleanup', { launchId }, parseLaunchRecord),
    launchDiscard: (launchId) => request('launch_discard', { launchId }, parseLaunchDiscard),
  };
}

export function isTransportFault(error: unknown): error is TransportFault {
  return error instanceof TransportFault;
}
