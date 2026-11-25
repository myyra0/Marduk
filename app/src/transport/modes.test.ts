/**
 * A01 client-surface witnesses: the mode matrix, refusal without a substitute
 * and the managed-launch operations the desktop transport exposes.
 */

import { describe, expect, it, vi } from 'vitest';

import statusFixture from './fixtures/status.json';
import previewFixture from './fixtures/preview.json';
import launchIntentFixture from './fixtures/launch-intent.json';
import launchRecordFixture from './fixtures/launch-record.json';
import {
  createTauriTransport,
  type ChannelFactory,
  type InvokeFn,
} from './client';
import {
  MANAGED_MODES,
  PHYSICAL_MODES,
  WireFormatError,
  parseEnvelope,
  parseLaunchIntent,
  parseLaunchRecord,
  parsePreview,
  parseWorkspaceStatus,
} from './wire';

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function refused(code: string, message: string) {
  return {
    ok: false as const,
    error: { code, detail: { reason: 'Configuration' }, message },
  };
}

describe('deployment mode client surface', () => {
  it('copy_is_not_selectable_or_a_fallback', async () => {
    expect(PHYSICAL_MODES).toEqual(['linux_hardlink']);
    for (const mode of [...PHYSICAL_MODES, ...MANAGED_MODES]) {
      expect(mode).not.toBe('copy');
    }

    // A preview that claims Copy is refused by the wire mirror.
    const copyPreview = clone(previewFixture);
    copyPreview.result.mode = 'copy';
    expect(() => parseEnvelope(copyPreview, parsePreview)).toThrow(WireFormatError);

    // A typed refusal is returned as-is; the transport never retries with Copy.
    const invoke = vi.fn<InvokeFn>(async () =>
      refused('UnsupportedTarget', 'copy is not a deployment mode; the supported mode is linux_hardlink'),
    );
    const transport = createTauriTransport(invoke);
    const envelope = await transport.deployPreview(
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      'linux_hardlink',
      'assets_only',
    );

    expect(envelope.ok).toBe(false);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('deploy_preview', {
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      mode: 'linux_hardlink',
      settings: 'assets_only',
    });

    // Full settings is a requestable choice; a qualified-route refusal comes
    // from the backend and is never retried as assets_only.
    const fullInvoke = vi.fn<InvokeFn>(async () => previewFixture);
    const fullTransport = createTauriTransport(fullInvoke);
    await fullTransport.deployPreview(
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      'linux_hardlink',
      'full',
    );
    expect(fullInvoke).toHaveBeenCalledTimes(1);
    expect(fullInvoke).toHaveBeenCalledWith('deploy_preview', {
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      mode: 'linux_hardlink',
      settings: 'full',
    });
  });

  it('windows_hardlink_is_not_offered', () => {
    const windows: unknown = clone(statusFixture);
    (windows as { result: { modes: unknown } }).result.modes = {
      managed: 'windows_usvfs',
    };
    const status = parseEnvelope(windows, parseWorkspaceStatus);
    expect(status.ok && status.result.modes).toEqual({
      physical: null,
      managed: 'windows_usvfs',
    });

    const hardlink: unknown = clone(statusFixture);
    (hardlink as { result: { modes: unknown } }).result.modes = {
      physical: 'windows_hardlink',
      managed: 'windows_usvfs',
    };
    expect(() => parseEnvelope(hardlink, parseWorkspaceStatus)).toThrow(WireFormatError);

    expect(MANAGED_MODES).toEqual(['linux_private_view', 'windows_usvfs']);
    expect([...PHYSICAL_MODES, ...MANAGED_MODES]).not.toContain('windows_hardlink');
  });

  it('unqualified_route_is_explained_without_spawn', async () => {
    const invoke = vi.fn<InvokeFn>(async () =>
      refused(
        'UnsupportedTarget',
        'linux_private_view: the bind wrapper is unavailable',
      ),
    );
    const transport = createTauriTransport(invoke);
    const envelope = await transport.launchPreview(
      '9007199254740993',
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      'game',
    );

    expect(envelope.ok).toBe(false);
    if (!envelope.ok) {
      expect(envelope.error.code).toBe('UnsupportedTarget');
      expect(envelope.error.message).toContain('linux_private_view');
      expect(envelope.error.message).toContain('bind wrapper');
    }
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('launch_preview', {
      installationId: '9007199254740993',
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      executableKind: 'game',
      executableId: undefined,
    });
    expect(invoke.mock.calls.some(([command]) => command === 'launch_apply')).toBe(false);
  });

  it('managed_launch_uses_selected_profile_without_physical_deploy', async () => {
    const invoke = vi.fn<InvokeFn>(async (command) => {
      switch (command) {
        case 'launch_preview':
          return launchIntentFixture;
        case 'launch_status':
          return launchRecordFixture;
        default:
          return statusFixture;
      }
    });
    const transport = createTauriTransport(invoke);

    const intentEnvelope = await transport.launchPreview(
      '9007199254740993',
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      'game',
    );
    expect(intentEnvelope.ok).toBe(true);
    if (intentEnvelope.ok) {
      expect(intentEnvelope.result.revision).toBe('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef');
      expect(intentEnvelope.result.profileId).toBe('1');
      expect(intentEnvelope.result.mode).toBe('linux_private_view');
    }

    const recordEnvelope = await transport.launchStatus('9007199254742001');
    expect(recordEnvelope.ok).toBe(true);
    if (recordEnvelope.ok) {
      expect(recordEnvelope.result.launch.state).toBe('running');
      expect(recordEnvelope.result.cleanup.state).toBe('pending');
    }

    expect(invoke).toHaveBeenCalledWith('launch_preview', {
      installationId: '9007199254740993',
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      executableKind: 'game',
      executableId: undefined,
    });
    expect(invoke.mock.calls.some(([command]) => command === 'deploy_preview')).toBe(false);
    expect(invoke.mock.calls.some(([command]) => command === 'deploy_apply')).toBe(false);
  });

  it('restore_stays_reachable_for_active_state', async () => {
    const invoke = vi.fn<InvokeFn>(async (command) => {
      switch (command) {
        case 'launch_status':
          return launchRecordFixture;
        case 'restore':
          return { ok: true, result: { outcome: 'noActiveDeployment', code: 'NoActiveDeployment' } };
        default:
          return statusFixture;
      }
    });
    const channel = { onmessage: null as unknown } as never;
    const transport = createTauriTransport(
      invoke,
      (() => channel) as unknown as ChannelFactory,
    );

    await transport.launchStatus('9007199254742001');
    const restore = await transport.restore('9007199254740993');

    // The managed route records no physical generation, and Restore remains a
    // callable client surface instead of disappearing behind the mode choice.
    expect(restore.ok).toBe(true);
    if (restore.ok) {
      expect(restore.result.outcome).toBe('noActiveDeployment');
    }
    expect(invoke).toHaveBeenCalledWith('launch_status', { launchId: '9007199254742001' });
    expect(invoke.mock.calls.filter(([command]) => command === 'restore')).toHaveLength(1);
  });

  it('parses the launch intent and record fixtures', () => {
    const envelope = parseEnvelope(launchIntentFixture, parseLaunchIntent);
    expect(envelope.ok && envelope.result.launchId).toBe('9007199254742001');
    const record = parseEnvelope(launchRecordFixture, parseLaunchRecord);
    expect(record.ok && record.result.cleanup.state).toBe('pending');
    if (record.ok) {
      expect(record.result.launch.pid).toBe(4242);
    }
  });
});
