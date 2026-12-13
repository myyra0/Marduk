import type { Channel } from '@tauri-apps/api/core';
import { describe, expect, it, vi } from 'vitest';

import errorStalePlan from './fixtures/error-stale-plan.json';
import installationScanFixture from './fixtures/installation-scan.json';
import installationsFixture from './fixtures/installations.json';
import operationFixture from './fixtures/operation.json';
import preparedFixture from './fixtures/prepared.json';
import pluginViewFixture from './fixtures/plugin-view.json';
import previewFixture from './fixtures/preview.json';
import previewFullFixture from './fixtures/preview-full.json';
import mixedRootPreviewFixture from './fixtures/preview-mixed-root.json';
import profileHeadersFixture from './fixtures/profile-headers.json';
import profileViewFixture from './fixtures/profile-view.json';
import progressFixture from './fixtures/progress.json';
import restoreFixture from './fixtures/restore-no-active.json';
import snapshotFixture from './fixtures/snapshot.json';
import statusFixture from './fixtures/status.json';
import {
  createTauriTransport,
  type ChannelFactory,
  type InvokeFn,
  TransportFault,
} from './client';
import type { Progress } from './wire';

const selectionFixture = {
  ok: true,
  result: { selectionId: '7', label: 'mods.zip' },
};

function invokeReturning(value: unknown) {
  return vi.fn<InvokeFn>(async () => value);
}

class FakeChannel<T> {
  onmessage?: (message: T) => void;
}

function fakeChannel<T>(): Channel<T> {
  return new FakeChannel<T>() as unknown as Channel<T>;
}

describe('Tauri transport', () => {
  it('loads authoritative status and preserves exact revisions', async () => {
    const invoke = invokeReturning(statusFixture);
    const transport = createTauriTransport(invoke);

    const envelope = await transport.status();

    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('status');
    expect(envelope.ok).toBe(true);
    if (envelope.ok) {
      expect(envelope.result.profile!.revision).toBe('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef');
      expect(envelope.result.profile!.members[0].id).toBe('9007199254740997');
    }
  });

  it('maps installation and profile commands to their exact DTO arguments', async () => {
    const at = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
    const revision = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
    const invoke = vi.fn<InvokeFn>(async (command) => {
      switch (command) {
        case 'scan_installations':
          return installationScanFixture;
        case 'list_installations':
          return installationsFixture;
        case 'list_profiles':
          return profileHeadersFixture;
        case 'profile_view':
        case 'select_profile':
        case 'create_profile':
        case 'copy_profile':
        case 'edit_modlist':
          return profileViewFixture;
        case 'edit_profile':
          return { ok: true, result: profileHeadersFixture.result[0] };
        case 'remove_profile':
          return {
            ok: true,
            result: {
              removedProfileId: '9007199254741011',
              selectedProfileId: '9007199254740995',
            },
          };
        default:
          return statusFixture;
      }
    });
    const transport = createTauriTransport(invoke);

    await transport.scanInstallations();
    await transport.listInstallations();
    await transport.selectInstallation('9007199254740993');
    await transport.listProfiles('9007199254740993');
    await transport.profileView('9007199254740995');
    await transport.selectProfile('9007199254740993', '9007199254740995');
    await transport.createProfile('9007199254740993', 'Testing');
    await transport.copyProfile('9007199254740995', 'Testing copy');
    await transport.editProfile('9007199254740995', at, { name: 'Renamed' });
    await transport.removeProfile('9007199254741011', at);
    await transport.editModlist('9007199254740995', revision, {
      kind: 'set_enabled',
      memberIds: ['9007199254740997'],
      enabled: false,
    });

    expect(invoke).toHaveBeenNthCalledWith(1, 'scan_installations');
    expect(invoke).toHaveBeenNthCalledWith(2, 'list_installations');
    expect(invoke).toHaveBeenNthCalledWith(3, 'select_installation', {
      installationId: '9007199254740993',
    });
    expect(invoke).toHaveBeenNthCalledWith(4, 'list_profiles', {
      installationId: '9007199254740993',
    });
    expect(invoke).toHaveBeenNthCalledWith(5, 'profile_view', {
      profileId: '9007199254740995',
    });
    expect(invoke).toHaveBeenNthCalledWith(6, 'select_profile', {
      installationId: '9007199254740993',
      profileId: '9007199254740995',
    });
    expect(invoke).toHaveBeenNthCalledWith(7, 'create_profile', {
      installationId: '9007199254740993',
      name: 'Testing',
    });
    expect(invoke).toHaveBeenNthCalledWith(8, 'copy_profile', {
      profileId: '9007199254740995',
      name: 'Testing copy',
    });
    expect(invoke).toHaveBeenNthCalledWith(9, 'edit_profile', {
      profileId: '9007199254740995',
      at,
      patch: { name: 'Renamed' },
    });
    expect(invoke).toHaveBeenNthCalledWith(10, 'remove_profile', {
      profileId: '9007199254741011',
      at,
    });
    expect(invoke).toHaveBeenNthCalledWith(11, 'edit_modlist', {
      profileId: '9007199254740995',
      at: revision,
      edit: {
        kind: 'set_enabled',
        memberIds: ['9007199254740997'],
        enabled: false,
      },
    });
  });

  it('maps plugin view and edit to their exact arguments', async () => {
    const at = 'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc';
    const invoke = invokeReturning(pluginViewFixture);
    const transport = createTauriTransport(invoke);
    const entries = [
      { name: 'One.esp', enabled: true },
      { name: 'Two.esp', enabled: true },
    ];

    await transport.pluginView('9007199254740993', '9007199254740995');
    await transport.pluginEdit('9007199254740993', '9007199254740995', at, entries);

    expect(invoke).toHaveBeenNthCalledWith(1, 'plugin_view', {
      installationId: '9007199254740993',
      profileId: '9007199254740995',
    });
    expect(invoke).toHaveBeenNthCalledWith(2, 'plugin_edit', {
      installationId: '9007199254740993',
      profileId: '9007199254740995',
      at,
      entries,
    });
  });

  it('passes only typed IDs and revisions for reorder', async () => {
    const invoke = invokeReturning(snapshotFixture);
    const transport = createTauriTransport(invoke);
    const ids = ['9007199254741001', '9007199254740997'];

    await transport.order('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', ids);

    expect(invoke).toHaveBeenCalledWith('order', {
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      memberIds: ids,
    });
  });

  it('passes opaque selection handles and no paths', async () => {
    const invoke = vi.fn<InvokeFn>(async (command) =>
      command === 'import_preview' ? preparedFixture : statusFixture,
    );
    const transport = createTauriTransport(invoke);

    await transport.registerGame('7');
    await transport.importPreview(
      '8',
      '1',
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      { kind: 'append', name: 'Textures' },
    );

    expect(invoke).toHaveBeenNthCalledWith(1, 'register_game', { selectionId: '7' });
    expect(invoke).toHaveBeenNthCalledWith(2, 'import_preview', {
      selectionId: '8',
      profileId: '1',
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      target: { kind: 'append', name: 'Textures' },
    });
    const setupArgs = invoke.mock.calls[0][1] as Record<string, unknown>;
    expect(Object.keys(setupArgs)).toEqual(['selectionId']);
  });

  it('sends replacement, reinstall and discard without a path', async () => {
    const invoke = vi.fn<InvokeFn>(async (command) => {
      if (command === 'import_discard') {
        return { ok: true, result: { discarded: true } };
      }
      return preparedFixture;
    });
    const transport = createTauriTransport(invoke);
    const revision = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

    await transport.importPreview('8', '1', revision, {
      kind: 'replace',
      memberId: '9007199254740997',
    });
    await transport.reinstallPreview('8', '1', revision, '9007199254740997');
    await transport.importDiscard('9223372036854775702');

    expect(invoke).toHaveBeenNthCalledWith(1, 'import_preview', {
      selectionId: '8',
      profileId: '1',
      atRevision: revision,
      target: { kind: 'replace', memberId: '9007199254740997' },
    });
    expect(invoke).toHaveBeenNthCalledWith(2, 'reinstall_preview', {
      selectionId: '8',
      profileId: '1',
      atRevision: revision,
      memberId: '9007199254740997',
    });
    expect(invoke).toHaveBeenNthCalledWith(3, 'import_discard', {
      importId: '9223372036854775702',
    });
  });

  it('maps every folder-open target to registered IDs only', async () => {
    const invoke = invokeReturning({ ok: true, result: { opened: true } });
    const transport = createTauriTransport(invoke);

    await transport.openFolder({ kind: 'library' });
    await transport.openFolder({ kind: 'game', installationId: '9007199254740993' });
    await transport.openFolder({
      kind: 'profile',
      installationId: '9007199254740993',
      profileId: '9007199254740995',
    });
    await transport.openFolder({ kind: 'mod', modId: '9007199254741001' });
    await transport.openFolder({
      kind: 'settings',
      installationId: '9007199254740993',
      profileId: '9007199254740995',
    });

    expect(invoke).toHaveBeenNthCalledWith(1, 'open_folder', { kind: 'library' });
    expect(invoke).toHaveBeenNthCalledWith(2, 'open_folder', {
      kind: 'game',
      installationId: '9007199254740993',
    });
    expect(invoke).toHaveBeenNthCalledWith(3, 'open_folder', {
      kind: 'profile',
      installationId: '9007199254740993',
      profileId: '9007199254740995',
    });
    expect(invoke).toHaveBeenNthCalledWith(4, 'open_folder', {
      kind: 'mod',
      modId: '9007199254741001',
    });
    expect(invoke).toHaveBeenNthCalledWith(5, 'open_folder', {
      kind: 'settings',
      installationId: '9007199254740993',
      profileId: '9007199254740995',
    });
    for (const [, args] of invoke.mock.calls) {
      expect(args).not.toHaveProperty('path');
    }
  });

  it('passes no arguments to the picker commands', async () => {
    const invoke = invokeReturning(selectionFixture);
    const transport = createTauriTransport(invoke);

    await expect(transport.pickInstallation()).resolves.toEqual(selectionFixture);
    await expect(transport.pickArchive()).resolves.toEqual(selectionFixture);

    expect(invoke).toHaveBeenNthCalledWith(1, 'pick_installation');
    expect(invoke).toHaveBeenNthCalledWith(2, 'pick_archive');
  });

  it('passes the exact import, deploy and operation arguments', async () => {
    const invoke = vi.fn<InvokeFn>(async (command) => {
      switch (command) {
        case 'import_apply':
          return snapshotFixture;
        case 'deploy_preview':
          return previewFixture;
        case 'deploy_apply':
        case 'operation':
          return operationFixture;
        case 'restore':
          return restoreFixture;
        default:
          return statusFixture;
      }
    });
    const channel = fakeChannel();
    const transport = createTauriTransport(
      invoke,
      (() => channel) as unknown as ChannelFactory,
    );

    await transport.importApply('9223372036854775702');
    await transport.deployPreview('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 'linux_hardlink', 'assets_only');
    await transport.deployApply('9223372036854775700');
    await transport.operation('9223372036854775801');
    await transport.restore('9007199254740993');

    expect(invoke).toHaveBeenNthCalledWith(1, 'import_apply', {
      importId: '9223372036854775702',
    });
    expect(invoke).toHaveBeenNthCalledWith(2, 'deploy_preview', {
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      mode: 'linux_hardlink',
      settings: 'assets_only',
    });
    const deployArgs = invoke.mock.calls[2][1] as Record<string, unknown>;
    expect(deployArgs.planId).toBe('9223372036854775700');
    expect(deployArgs.onProgress).toBe(channel);
    expect(Object.keys(deployArgs)).toEqual(['planId', 'onProgress']);
    expect(invoke).toHaveBeenNthCalledWith(4, 'operation', {
      operationId: '9223372036854775801',
    });
    const restoreArgs = invoke.mock.calls[4][1] as Record<string, unknown>;
    expect(restoreArgs.installationId).toBe('9007199254740993');
    expect(restoreArgs.onProgress).toBe(channel);
    expect(Object.keys(restoreArgs)).toEqual(['installationId', 'onProgress']);
  });

  it('accepts Data and GameRoot targets in a Rust deployment preview', async () => {
    const transport = createTauriTransport(invokeReturning(mixedRootPreviewFixture));

    const preview = await transport.deployPreview(
      mixedRootPreviewFixture.result.revision, 'linux_hardlink', 'assets_only',
    );

    expect(preview).toEqual(mixedRootPreviewFixture);
  });

  it('keeps Data then GameRoot preview targets and refuses an unknown role', async () => {
    const revision = mixedRootPreviewFixture.result.revision;
    const accepted = createTauriTransport(invokeReturning(mixedRootPreviewFixture));

    const preview = await accepted.deployPreview(revision, 'linux_hardlink', 'assets_only');

    expect(preview.ok && preview.result.files.map((file) => file.target)).toEqual([
      { role: 'data', path: 'textures/winner.dds' },
      { role: 'game_root', path: 'extras/loader.toml' },
    ]);

    const unknown = structuredClone(mixedRootPreviewFixture);
    unknown.result.files[1].target.role = 'game_data';
    const refused = createTauriTransport(invokeReturning(unknown));

    await expect(refused.deployPreview(revision, 'linux_hardlink', 'assets_only')).rejects
      .toMatchObject({ name: 'TransportFault', kind: 'invalid-response' });
  });

  it('lets full reach the command and refuses an unknown token before IPC', async () => {
    const invoke = invokeReturning(previewFullFixture);
    const transport = createTauriTransport(invoke);
    const revision =
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

    await transport.deployPreview(revision, 'linux_hardlink', 'full');

    expect(invoke).toHaveBeenCalledWith('deploy_preview', {
      atRevision: revision,
      mode: 'linux_hardlink',
      settings: 'full',
    });

    await expect(
      transport.deployPreview(revision, 'linux_hardlink', 'everything' as never),
    ).rejects.toMatchObject({ kind: 'invalid-request' });
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('recovers the requested installation and accepts an operation or null', async () => {
    const invoke = invokeReturning(operationFixture);
    const transport = createTauriTransport(invoke);

    const envelope = await transport.recover('9007199254740993');

    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('recover', { installationId: '9007199254740993' });
    expect(envelope.ok).toBe(true);
    if (envelope.ok) {
      expect(envelope.result?.id).toBe('9223372036854775801');
      expect(envelope.result?.phase).toBe('completed');
    }

    const empty = createTauriTransport(invokeReturning({ ok: true, result: null }));
    await expect(empty.recover('9007199254740993')).resolves.toEqual({ ok: true, result: null });
  });

  it('validates progress channel messages and reports undecodable ones', async () => {
    const channel = new FakeChannel<Progress>();
    const invoke: InvokeFn = async (command) => {
      if (command === 'deploy_apply') {
        return operationFixture;
      }
      throw new Error(`unexpected ${command}`);
    };
    const transport = createTauriTransport(invoke, (() => channel) as unknown as ChannelFactory);
    const received: Progress[] = [];
    const faults = vi.fn();

    await transport.deployApply('9007199254740997', (event) => received.push(event), faults);

    const payload = progressFixture as Progress;
    channel.onmessage?.(payload);
    channel.onmessage?.({ ...payload, phase: 'sideways' } as unknown as Progress);

    expect(received).toEqual([
      {
        operationId: '9223372036854775801',
        sequence: '9007199254741009',
        phase: 'applying',
      },
    ]);
    expect(faults).toHaveBeenCalledTimes(1);
  });

  it('returns a typed error envelope without throwing', async () => {
    const invoke = invokeReturning(errorStalePlan);
    const transport = createTauriTransport(invoke);

    const envelope = await transport.status();

    expect(envelope).toEqual({ ok: false, error: { code: 'StalePlan' } });
  });

  it('refuses an invalid response and does not retry or write', async () => {
    const broken = {
      ok: true,
      result: {
        ...(statusFixture as any).result,
        profile: {
          ...(statusFixture as any).result.profile,
          revision: '01',
        },
      },
    };
    const invoke = invokeReturning(broken);
    const transport = createTauriTransport(invoke);

    await expect(transport.status()).rejects.toMatchObject({
      name: 'TransportFault',
      kind: 'invalid-response',
    });
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('status');
  });

  it('reports an IPC failure as a fault, never as success', async () => {
    const invoke = vi.fn<InvokeFn>(async () => {
      throw new Error('sensitive native detail: /home/user/game');
    });
    const transport = createTauriTransport(
      invoke,
      (() => fakeChannel()) as unknown as ChannelFactory,
    );

    const failure = await transport.restore('9007199254740993').catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(TransportFault);
    expect((failure as TransportFault).kind).toBe('ipc');
    expect((failure as TransportFault).message).toBe('restore: request failed');
    expect((failure as TransportFault).message).not.toContain('/home/user/game');
  });
});
