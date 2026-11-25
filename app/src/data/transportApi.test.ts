import { describe, expect, it } from 'vitest';

import { createTransportApi } from './transportApi';
import { createStubTransport, fixtureProfileView, fixtureStatus } from '../test/fixtureTransport';

const statusRevision =
  '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

describe('transport workspace API', () => {
  it('projects real installations, profiles and members from the transport', async () => {
    const { transport } = createStubTransport();
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.activeInstallationId).toBe('9007199254740993');
    expect(data.installations).toHaveLength(2);
    expect(data.installations[0]).toMatchObject({
      id: '9007199254740993',
      label: 'Skyrim Special Edition',
      path: '',
      source: 'skyrimse',
      version: '',
    });

    expect(data.activeProfileId).toBe('9007199254740995');
    expect(data.profiles.map((profile) => profile.name)).toEqual(['Default', 'Testing']);
    expect(data.profiles[0]).toMatchObject({
      id: '9007199254740995',
      deployedAt: fixtureStatus().activeGenerationId,
    });
    expect(data.profiles[0]?.entries.map((entry) => entry.kind)).toEqual([
      'mod',
      'separator',
      'mod',
    ]);

    expect(data.library.map((mod) => mod.name)).toEqual([
      'Base textures',
      'Weather overhaul',
    ]);
    expect(data.library[0]?.notes).toBe('Installed from a reviewed archive.');
    expect(data.settings.deployMethod).toBe('hardlink');
    expect(data.pendingRecovery?.operationId).toBe(
      fixtureStatus().pending?.id,
    );

    // M3+ domains have no workspace data yet and are never fabricated.
    expect(data.downloads).toEqual([]);
    expect(data.collections).toEqual([]);
    expect(data.tools).toEqual([]);
    expect(data.browse).toEqual([]);
    expect(data.providers).toEqual([]);
    expect(data.archives).toEqual([]);
    expect(data.saves).toEqual([]);
    expect(data.plugins).toEqual([]);
  });

  it('edits enabled bits with the fresh modlist token, not the status token', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    const data = await api.updateMods(['9007199254741001'], { enabled: true });

    expect(data.library[1]?.name).toBe('Weather overhaul');
    const edit = calls.find((call) => call.command === 'edit_modlist');
    expect(edit?.args).toEqual({
      profileId: '9007199254740995',
      at: fixtureProfileView().modlistAt,
      edit: {
        kind: 'set_enabled',
        memberIds: ['9007199254741001'],
        enabled: true,
      },
    });
    expect(edit?.args?.at).not.toBe(statusRevision);
  });

  it('sends a reorder with the scoped status revision and member IDs', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    const memberIds = [
      '9007199254741001',
      '9007199254740997',
      '9007199254741013',
    ];

    await api.reorderEntries('9007199254740995', memberIds);

    const order = calls.find((call) => call.command === 'order');
    expect(order?.args).toEqual({
      atRevision: statusRevision,
      memberIds,
    });
  });

  it('refuses an unsupported domain instead of succeeding in memory', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await expect(api.setPluginEnabled('1', true)).rejects.toThrow(/Plugins/);
    await expect(api.installDownload('1')).rejects.toThrow(/Downloads/);
    await expect(api.keepCaptured()).rejects.toThrow(/Captured files/);
    expect(calls).toEqual([]);
  });

  it('adds an installation through the native picker, never a renderer path', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.addInstallation('Skyrim Special Edition', '/home/user/game');

    expect(calls.map((call) => call.command)).toContain('pick_installation');
    expect(calls.map((call) => call.command)).toContain('setup');
    expect(JSON.stringify(calls)).not.toContain('/home/user/game');
  });
});
