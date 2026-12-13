import { describe, expect, it, vi } from 'vitest';

import { createTransportApi } from './transportApi';
import { createTauriTransport } from '../transport/client';
import type { WorkspaceStatus } from '../transport/wire';
import {
  createStubTransport,
  fixtureInstallerPreview,
  fixtureOperation,
  fixturePluginView,
  fixturePreview,
  fixtureProfileView,
  fixtureProfileViewTesting,
  fixtureStatus,
} from '../test/fixtureTransport';

describe('desktop preferences', () => {
  const key = 'marduk.desktop.preferences';

  it('restores saved preferences in a fresh client', async () => {
    const { transport } = createStubTransport();
    const api = createTransportApi(transport);
    try {
      const { settings } = await api.load();
      const preferences = {
        theme: 'nord',
        accent: 'sage',
        density: 'compact',
        interfaceScale: 115,
        compactButtons: true,
        showStatusBar: false,
        confirmRestore: false,
      } as const;
      await api.saveSettings({ ...settings, ...preferences });

      const reopened = await createTransportApi(transport).load();
      expect(reopened.settings).toMatchObject(preferences);
    } finally {
      localStorage.removeItem(key);
    }
  });

  it('loads usable preferences when another stored field is invalid', async () => {
    const { transport } = createStubTransport();
    try {
      localStorage.setItem(key, JSON.stringify({
        theme: 'nord',
        density: 'tiny',
        interfaceScale: 999,
        showPlay: false,
        confirmRestore: 'false',
      }));
      const reopened = await createTransportApi(transport).load();
      expect(reopened.settings).toMatchObject({
        theme: 'nord',
        density: 'comfortable',
        interfaceScale: 100,
        showPlay: false,
        confirmRestore: true,
      });
    } finally {
      localStorage.removeItem(key);
    }
  });

  it('keeps the last applied preferences when storage refuses a save', async () => {
    const { transport } = createStubTransport();
    const api = createTransportApi(transport);
    const { settings } = await api.load();
    const write = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('Storage is full', 'QuotaExceededError');
    });
    try {
      await expect(api.saveSettings({ ...settings, theme: 'nord' })).rejects.toThrow();
      expect((await api.load()).settings.theme).toBe(settings.theme);
    } finally {
      write.mockRestore();
      localStorage.removeItem(key);
    }
  });
});

const statusRevision =
  '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
const defaultProfileId = '9007199254740995';
const testingProfileId = '9007199254741011';
const defaultMemberId = '9007199254741001';

it('uses the native Overwrite list, review and apply commands for the selected profile', async () => {
  const stub = createStubTransport();
  const file = {
    profileId: defaultProfileId,
    launchId: '9007199254742991',
    role: 'data' as const,
    path: 'textures/Generated.dds',
    identity: 'capture-identity',
    sha256: 'a'.repeat(64),
    len: 42,
  };
  const calls: unknown[] = [];
  const native = createTauriTransport(async (command, args) => {
    calls.push([command, args]);
    if (command === 'overwrite_list') {
      return { ok: true, result: { at: statusRevision, files: [file] } };
    }
    if (command === 'overwrite_change_preview') {
      return { ok: true, result: { planId: '9', files: [file], action: { kind: 'delete' } } };
    }
    if (command === 'overwrite_change_apply') {
      return { ok: true, result: {
        memberId: null,
        entries: [{ path: file.path, status: 'applied' }],
      } };
    }
    throw new Error(`Unexpected command: ${command}`);
  });
  const api = createTransportApi({
    ...stub.transport,
    overwriteList: native.overwriteList,
    overwriteChangePreview: native.overwriteChangePreview,
    overwriteChangeApply: native.overwriteChangeApply,
  });
  const data = await api.load();
  expect(data.overwrite?.files).toEqual([file]);
  const scope = { installationId: data.activeInstallationId, profileId: defaultProfileId };
  const request = { ...scope, at: statusRevision, files: [file], action: { kind: 'delete' as const } };
  const review = await api.previewOverwrite(request);
  const apply = { installationId: scope.installationId, planId: review.planId };
  expect((await api.applyOverwrite(apply)).entries).toEqual([{ path: file.path, status: 'applied' }]);
  expect(calls).toEqual([
    ['overwrite_list', { request: scope }],
    ['overwrite_change_preview', { request }],
    ['overwrite_change_apply', { request: apply }],
  ]);
});

const indexScope = {
  installationId: '9007199254740993',
  profileId: defaultProfileId,
  revision: statusRevision,
  indexId: 'f'.repeat(64),
};
const modFile = { memberId: defaultMemberId, modId: '9007199254741003', source: 'Scripts/Test.ini' };
const indexedMod = { kind: 'mod', ...modFile };
const fileTarget = { role: 'data' as const, path: modFile.source };
const archive = {
  kind: 'archive',
  memberId: '9007199254740997',
  modId: '9007199254740999',
  archive: { role: 'data', path: 'Textures.ba2' },
  entry: 'scripts/test.INI',
};
const captured = { kind: 'captured_output', profileId: defaultProfileId, source: 'settings/Game.ini' };
const fileIndex = {
  scope: indexScope,
  loose: [
    { target: fileTarget, candidates: [indexedMod], winner: indexedMod, warningSuppressed: true },
    {
      target: { role: 'game_ini', path: 'Game.ini' },
      candidates: [captured], winner: captured, warningSuppressed: false,
    },
  ],
  packed: [{
    target: { ...fileTarget, path: archive.entry },
    candidates: [archive], winner: archive, warningSuppressed: false,
  }],
  requirements: [{
    ownerModId: modFile.modId, requiredModId: '9007199254741031', satisfied: false, warning: true,
  }],
  invalidRules: [{ target: fileTarget, origin: modFile }],
};
const changes = [
  {
    kind: 'replace', origin: modFile, expectedSha256: 'a'.repeat(64), replacement: [0, 128, 255],
  },
  { kind: 'set_exclusion', origin: modFile, excluded: true },
  { kind: 'set_override', target: fileTarget, origin: null },
  { kind: 'set_blacklist', target: fileTarget, rule: 'deployment', matches: 'folder', enabled: false },
];

// The tests define the future adapter seam without installing a production stub.
type FileApi = {
  fileIndex(installationId: string, profileId: string): Promise<unknown>;
  fileMapExport(scope: typeof indexScope): Promise<unknown>;
  fileMutationPreview(scope: typeof indexScope, changes: readonly unknown[]): Promise<unknown>;
  fileMutationApply(installationId: string, planId: string): Promise<unknown>;
};

function fileApi(reply: (command: string, args?: Record<string, unknown>) => unknown) {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const api = createTransportApi(createTauriTransport(async (command, args) => {
    calls.push([command, args]);
    return reply(command, args);
  })) as Partial<FileApi>;
  return { api, calls };
}

function statusWith(overrides: {
  importAvailable?: boolean;
  deployAvailable?: boolean;
  restoreAvailable?: boolean;
}): WorkspaceStatus {
  const status = fixtureStatus();
  return {
    ...status,
    pending: null,
    availability: {
      ...status.availability,
      import: overrides.importAvailable
        ? { available: true }
        : status.availability.import,
      deploy: overrides.deployAvailable
        ? { available: true }
        : status.availability.deploy,
      restore: overrides.restoreAvailable
        ? { available: true }
        : status.availability.restore,
    },
  };
}

describe('transport file workspace API', () => {
  it('round-trips the scope, separate origin variants and exact reviewed effects', async () => {
    const otherScope = { ...indexScope, profileId: testingProfileId, revision: 'b'.repeat(64), indexId: 'e'.repeat(64) };
    const preview = { scope: indexScope, planId: '9007199254741033', changes };
    const results: Record<string, unknown> = {
      file_index: fileIndex,
      file_mutation_preview: preview,
      file_mutation_apply: { scope: indexScope },
      file_map_export: { path: '/exports/file-map.json' },
    };
    const { api, calls } = fileApi((command, args) => ({
      ok: true,
      result: command === 'file_index' && args?.profileId === testingProfileId
        ? { ...fileIndex, scope: otherScope }
        : results[command],
    }));

    expect(api.fileIndex).toBeTypeOf('function');
    await expect(api.fileIndex!(indexScope.installationId, defaultProfileId)).resolves.toEqual(fileIndex);
    await expect(api.fileIndex!(indexScope.installationId, testingProfileId))
      .resolves.toMatchObject({ scope: otherScope });
    await expect(api.fileMutationPreview?.(indexScope, changes) ?? Promise.resolve())
      .resolves.toEqual(preview);
    await expect(api.fileMutationApply?.(indexScope.installationId, preview.planId) ?? Promise.resolve())
      .resolves.toEqual({ scope: indexScope });
    await expect(api.fileMapExport?.(indexScope) ?? Promise.resolve())
      .resolves.toEqual(results.file_map_export);
    expect(calls).toEqual([
      ['file_index', { installationId: indexScope.installationId, profileId: defaultProfileId }],
      ['file_index', { installationId: indexScope.installationId, profileId: testingProfileId }],
      ['file_mutation_preview', { scope: indexScope, changes }],
      ['file_mutation_apply', { installationId: indexScope.installationId, planId: preview.planId }],
      ['file_map_export', expect.objectContaining({ scope: indexScope })],
    ]);
  });

  it('refuses malformed structured file origins at the transport boundary', async () => {
    const { api } = fileApi(() => ({
      ok: true,
      result: {
        ...fileIndex,
        packed: [{
          ...fileIndex.packed[0],
          winner: { ...archive, memberId: 9007199254740996 },
        }],
      },
    }));
    expect(api.fileIndex).toBeTypeOf('function');
    await expect(api.fileIndex!(indexScope.installationId, defaultProfileId))
      .rejects.toMatchObject({ kind: 'invalid-response' });
  });

  it('preserves the typed refusal and does not fall back to another scope or candidate', async () => {
    const { api, calls } = fileApi(() => ({
      ok: false, error: { code: 'StalePlan', message: 'Inventory changed' },
    }));
    expect(api.fileMutationPreview).toBeTypeOf('function');
    const replacement = [changes[0]];
    await expect(api.fileMutationPreview!(indexScope, replacement))
      .rejects.toMatchObject({ code: 'StalePlan', message: expect.stringContaining('Inventory changed') });
    expect(calls).toEqual([['file_mutation_preview', { scope: indexScope, changes: replacement }]]);
  });
});

describe('transport workspace API', () => {
  it('selects B, closes and reopens, then previews exactly B bytes', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    const profileId = defaultProfileId;

    const opened = await api.installerOpen(
      '2',
      profileId,
      '1',
    );
    expect(opened.steps[0]?.groups[0]?.options[1]?.selected).toBe(false);

    const selected = await api.installerUpdate(
      opened.sessionId,
      opened.at,
      { step: 0, group: 0, option: 1 },
      true,
    );
    expect(selected.steps[0]?.groups[0]?.options[0]?.selected).toBe(false);
    expect(selected.steps[0]?.groups[0]?.options[1]?.selected).toBe(true);

    await api.installerClose(selected.sessionId, selected.at);
    const reopened = await api.installerResume(profileId, selected.draftId!);
    expect(reopened.steps[0]?.groups[0]?.options[1]?.selected).toBe(true);

    const preview = await api.installerPreview(
      reopened.sessionId,
      reopened.at,
      [{ kind: 'append', name: 'Selected' }],
    );
    expect(preview).toEqual(fixtureInstallerPreview());

    expect(calls.map((call) => call.command)).toEqual([
      'installer_open',
      'installer_update',
      'installer_close',
      'installer_resume',
      'installer_preview',
    ]);
    const update = calls.find((call) => call.command === 'installer_update');
    expect(update?.args).toMatchObject({
      desired: true,
      option: { step: 0, group: 0, option: 1 },
    });
    expect(calls.some((call) => call.command === 'installer_apply')).toBe(false);
    expect(
      preview.children[0]?.files.map((file) => [file.target.path, file.sha256]),
    ).toEqual([
      [
        'textures/base.dds',
        'f34848ca92665c342abd5816c9e3eda0e82180671195362bcd0080544a3bc2ac',
      ],
      [
        'textures/choice.dds',
        '0263829989b6fd954f72baaf2fc64bc2e2f01d692d4de72986ea808f6e99813f',
      ],
    ]);
  });

  it('projects real installations, profiles and members from the transport', async () => {
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({}) };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.activeInstallationId).toBe('9007199254740993');
    expect(data.installations).toHaveLength(2);
    expect(data.installations[0]).toMatchObject({
      id: '9007199254740993',
      label: 'Skyrim Special Edition',
      path: '',
      source: 'skyrim_se',
      version: '',
    });

    expect(data.activeProfileId).toBe(defaultProfileId);
    expect(data.profiles.map((profile) => profile.name)).toEqual(['Default', 'Testing']);
    expect(data.profiles[0]).toMatchObject({
      id: defaultProfileId,
      deployedAt: statusWith({}).activeGenerationId,
    });
    expect(data.profiles[0]?.entries.map((entry) => entry.kind)).toEqual([
      'mod',
      'separator',
      'mod',
    ]);
    expect(data.profiles[1]?.entries.map((entry) => entry.kind)).toEqual([
      'mod',
      'separator',
    ]);
    expect(data.profiles[1]?.entries[0]).toEqual({
      kind: 'mod',
      modId: '9007199254741017',
      enabled: true,
      pinned: false,
    });

    expect(data.library.map((mod) => mod.name)).toEqual([
      'Base textures',
      'Weather overhaul',
    ]);
    expect(data.library[0]?.notes).toBe('Installed from a reviewed archive.');
    expect(data.physicalMode).toBe('linux_hardlink');
    expect(data.managedMode).toBe('linux_private_view');

    // With no pending work there is no recovery call to reconcile.
    expect(calls.some((call) => call.command === 'recover')).toBe(false);
    expect(data.pendingRecovery).toBeNull();

    // Domains without a typed workspace read are never fabricated.
    expect(data.downloads).toEqual([]);
    expect(data.collections).toEqual([]);
    expect(data.browse).toEqual([]);
    expect(data.providers).toEqual([]);
    expect(data.saves).toEqual([]);
    expect(data.plugins.map((plugin) => plugin.name)).toEqual([
      'Skyrim.esm',
      'Update.esm',
      'One.esp',
      'Two.esp',
    ]);
    expect(data.plugins[0]).toMatchObject({
      implicit: true,
      enabled: true,
      liveEnabled: true,
      origin: 'Implicit',
    });
    expect(data.plugins[2]).toMatchObject({
      implicit: false,
      enabled: true,
      liveEnabled: true,
    });
    expect(data.plugins[3]).toMatchObject({
      implicit: false,
      enabled: false,
      liveEnabled: false,
    });
  });

  it('settles recorded pending work once during load', async () => {
    let pending = true;
    let recoveries = 0;
    const { transport } = createStubTransport({
      async status() {
        const status = fixtureStatus();
        return { ok: true, result: pending ? status : { ...status, pending: null } };
      },
      async recover() {
        recoveries += 1;
        pending = false;
        return { ok: true, result: null };
      },
    });
    const api = createTransportApi(transport);

    const first = await api.load();
    const second = await api.load();

    expect(recoveries).toBe(1);
    expect(first.pendingRecovery).toBeNull();
    expect(second.pendingRecovery).toBeNull();
  });

  it('keeps a blocked recovery visible with its typed reason', async () => {
    const blocked = fixtureStatus();
    const { transport } = createStubTransport({
      async recover() {
        return {
          ok: true,
          result: {
            ...fixtureOperation(),
            kind: 'deploy',
            phase: 'applying',
            blocker: { code: 'RecoveryConflict' },
          },
        };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.pendingRecovery?.operationId).toBe(blocked.pending?.id);
    expect(data.pendingRecovery?.blocker).toContain('RecoveryConflict');
  });

  it('creates an empty mod without opening the archive picker', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.addMod('New mod');

    expect(calls.some((call) => call.command === 'pick_archive')).toBe(false);
    const edit = calls.find((call) => call.command === 'edit_modlist');
    expect(edit?.args).toEqual({
      profileId: defaultProfileId,
      at: fixtureProfileView().modlistAt,
      edit: { kind: 'create_empty', name: 'New mod' },
    });
  });

  it('imports an archive through the picker and append preview', async () => {
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({ importAvailable: true }) };
      },
    });
    const api = createTransportApi(transport);

    const reviewed = await api.previewArchive!('Imported mod');

    expect(calls.map((call) => call.command)).toContain('pick_archive');
    const preview = calls.find((call) => call.command === 'import_preview');
    expect(preview?.args).toEqual({
      selectionId: '2',
      profileId: defaultProfileId,
      atRevision: statusRevision,
      target: { kind: 'append', name: 'Imported mod' },
    });
    expect(calls.map((call) => call.command)).not.toContain('import_apply');
    await api.applyArchive!(reviewed!.id);
    expect(calls.map((call) => call.command)).toContain('import_apply');
  });

  it('edits enabled bits with the fresh modlist token, not the status token', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    const data = await api.updateMods([defaultMemberId], { enabled: true });

    expect(data.library[1]?.name).toBe('Weather overhaul');
    const edit = calls.find((call) => call.command === 'edit_modlist');
    expect(edit?.args).toEqual({
      profileId: defaultProfileId,
      at: fixtureProfileView().modlistAt,
      edit: {
        kind: 'set_enabled',
        memberIds: [defaultMemberId],
        enabled: true,
      },
    });
    expect(edit?.args?.at).not.toBe(statusRevision);
  });

  it('renames and annotates one member with a fresh token per edit', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.updateMods([defaultMemberId], { name: 'Renamed' });
    await api.updateMods([defaultMemberId], { notes: 'New note' });

    const edits = calls.filter((call) => call.command === 'edit_modlist');
    expect(edits).toHaveLength(2);
    expect(edits[0]?.args).toMatchObject({
      at: fixtureProfileView().modlistAt,
      edit: {
        kind: 'set_member',
        memberId: defaultMemberId,
        patch: { name: 'Renamed' },
      },
    });
    expect(edits[1]?.args).toMatchObject({
      edit: {
        kind: 'set_member',
        memberId: defaultMemberId,
        patch: { notes: 'New note' },
      },
    });
    expect(edits[1]?.args?.at).not.toBe(edits[0]?.args?.at);
  });

  it('creates, renames and removes separators through modlist edits', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.createSeparator('Load order');
    await api.renameSeparator('9007199254741013', 'Renamed separator');
    await api.removeSeparator('9007199254741013');

    const edits = calls.filter((call) => call.command === 'edit_modlist');
    expect(edits.map((call) => call.args?.edit)).toEqual([
      { kind: 'add_separator', name: 'Load order' },
      {
        kind: 'set_separator',
        memberId: '9007199254741013',
        patch: { name: 'Renamed separator' },
      },
      { kind: 'remove_separator', memberId: '9007199254741013' },
    ]);
  });

  it('sends a reorder with the scoped status revision and member IDs', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    const memberIds = [
      '9007199254741001',
      '9007199254740997',
      '9007199254741013',
    ];

    await api.reorderEntries(defaultProfileId, memberIds);

    const order = calls.find((call) => call.command === 'order');
    expect(order?.args).toEqual({
      atRevision: statusRevision,
      memberIds,
    });
  });

  it('uses the profile header token to delete a profile', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.deleteProfile(testingProfileId);

    const remove = calls.find((call) => call.command === 'remove_profile');
    expect(remove?.args).toEqual({
      profileId: testingProfileId,
      at: fixtureProfileViewTesting().profile.at,
    });
  });

  it('creates, copies and selects profiles through their own commands', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.createProfile('Fresh');
    await api.createProfile('Default copy', defaultProfileId);
    await api.selectProfile(testingProfileId);

    expect(calls.find((call) => call.command === 'create_profile')?.args).toEqual({
      installationId: '9007199254740993',
      name: 'Fresh',
    });
    expect(calls.find((call) => call.command === 'copy_profile')?.args).toEqual({
      profileId: defaultProfileId,
      name: 'Default copy',
    });
    expect(calls.find((call) => call.command === 'select_profile')?.args).toEqual({
      installationId: '9007199254740993',
      profileId: testingProfileId,
    });
  });

  it('renames and selects the setup profile by its document token', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.finishSetup('9007199254740993', 'Main');

    const rename = calls.find((call) => call.command === 'edit_profile');
    expect(rename?.args).toEqual({
      profileId: defaultProfileId,
      at: fixtureProfileView().profile.at,
      patch: { name: 'Main' },
    });
    expect(calls.find((call) => call.command === 'select_profile')?.args).toEqual({
      installationId: '9007199254740993',
      profileId: defaultProfileId,
    });
  });

  it('reviews the real plan, switches profile, and refuses a blocked apply', async () => {
    const withBlocker = {
      ...fixturePreview(),
      profileId: defaultProfileId,
      revision: statusRevision,
      blockers: [{ code: 'TargetUnavailable' as const }],
    };
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({ deployAvailable: true }) };
      },
      async deployPreview() {
        return { ok: true, result: withBlocker };
      },
    });
    const api = createTransportApi(transport);

    const review = await api.reviewDeploy();
    expect(review.preview.blockers).toHaveLength(1);
    expect(review.preview.id).toBe(withBlocker.id);

    await expect(api.deploy(testingProfileId)).rejects.toThrow(/blockers/);
    expect(calls.find((call) => call.command === 'select_profile')?.args).toEqual({
      installationId: '9007199254740993',
      profileId: testingProfileId,
    });
    expect(calls.some((call) => call.command === 'deploy_apply')).toBe(false);
  });

  it('refuses a reviewed plan whose settings were downgraded', async () => {
    const { transport } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({ deployAvailable: true }) };
      },
      async deployPreview() {
        return { ok: true, result: { ...fixturePreview(), settings: 'assets_only' } };
      },
    });
    const api = createTransportApi(transport);

    await expect(api.reviewDeploy('full')).rejects.toThrow(
      /assets_only settings for a full request/,
    );
  });

  it('drops a downgraded plan so it cannot be applied later', async () => {
    const plan = { ...fixturePreview(), settings: 'assets_only' as const };
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({ deployAvailable: true }) };
      },
      async deployPreview() {
        return { ok: true, result: plan };
      },
    });
    const api = createTransportApi(transport);

    await expect(api.reviewDeploy('full')).rejects.toThrow(
      /assets_only settings for a full request/,
    );
    await expect(api.applyDeploy(plan.id ?? '')).rejects.toThrow(
      /no deployment plan has been reviewed/,
    );
    expect(calls.some((call) => call.command === 'deploy_apply')).toBe(false);
  });

  it('applies a real reviewed plan and reports the operation', async () => {
    const plan = {
      ...fixturePreview(),
      profileId: defaultProfileId,
      revision: statusRevision,
      blockers: [],
    };
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({ deployAvailable: true }) };
      },
      async deployPreview() {
        return { ok: true, result: plan };
      },
    });
    const api = createTransportApi(transport);

    const review = await api.reviewDeploy();
    const applied = await api.applyDeploy(review.preview.id ?? '');

    expect(applied.operation.phase).toBe('completed');
    expect(calls.find((call) => call.command === 'deploy_apply')?.args).toEqual({
      planId: plan.id,
    });
  });

  it('restores through the session without a physical fallback', async () => {
    let restoreInstallation: string | null = null;
    const { transport } = createStubTransport({
      async status() {
        return { ok: true, result: statusWith({ restoreAvailable: true }) };
      },
      async restore(installationId) {
        restoreInstallation = installationId;
        return { ok: true, result: { outcome: 'operation', operation: fixtureOperation() } };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.restore();

    expect(restoreInstallation).toBe('9007199254740993');
    expect(data.physicalMode).toBe('linux_hardlink');
  });

  it('degrades an unavailable plugin view to no rows without failing the load', async () => {
    const { transport } = createStubTransport({
      async pluginView() {
        return { ok: false, error: { code: 'TargetUnavailable' } };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.plugins).toEqual([]);
    expect(data.pluginError).toBe('TargetUnavailable');
    expect(data.profiles).toHaveLength(2);
    expect(data.library.map((mod) => mod.name)).toEqual([
      'Base textures',
      'Weather overhaul',
    ]);
  });

  it('keeps a thrown plugin-view fault as the empty-state reason', async () => {
    const { transport } = createStubTransport({
      async pluginView() {
        throw new Error('plugin settings route failed');
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.plugins).toEqual([]);
    expect(data.pluginError).toContain('plugin settings route failed');
    expect(data.library.map((mod) => mod.name)).toEqual([
      'Base textures',
      'Weather overhaul',
    ]);
  });

  it('explains an unreadable selected profile on the plugin tab', async () => {
    const { transport, calls } = createStubTransport({
      async status() {
        return {
          ok: true,
          result: {
            ...statusWith({}),
            profile: null,
            profileError: { code: 'InvalidProfileFile' },
          },
        };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.plugins).toEqual([]);
    expect(data.pluginError).toContain('InvalidProfileFile');
    expect(calls.some((call) => call.command === 'plugin_view')).toBe(false);
  });

  it('names a missing profile when no profile error is recorded', async () => {
    const { transport } = createStubTransport({
      async status() {
        return {
          ok: true,
          result: { ...statusWith({}), profile: null, profileError: null },
        };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.plugins).toEqual([]);
    expect(data.pluginError).toBe('No readable profile is selected.');
  });

  it('surfaces a StalePlan plugin edit without retrying it', async () => {
    const { transport, calls } = createStubTransport();
    transport.pluginEdit = async (installationId, profileId, at, entries) => {
      calls.push({
        command: 'plugin_edit',
        args: { installationId, profileId, at, entries: [...entries] },
      });
      return { ok: false, error: { code: 'StalePlan' } };
    };
    const api = createTransportApi(transport);
    await api.load();

    await expect(api.setPluginEnabled('Two.esp', true)).rejects.toThrow(/StalePlan/);
    expect(calls.filter((call) => call.command === 'plugin_edit')).toHaveLength(1);
  });

  it('refuses an implicit-only plugin toggle before any edit', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    await expect(api.setPluginEnabled('Skyrim.esm', false)).rejects.toThrow(/implicit/i);
    expect(calls.some((call) => call.command === 'plugin_edit')).toBe(false);
  });

  it('refuses an implicit-only plugin order before any edit', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    await expect(
      api.reorderPlugins(['Skyrim.esm', 'Update.esm']),
    ).rejects.toThrow(/implicit/i);
    expect(calls.some((call) => call.command === 'plugin_edit')).toBe(false);
  });

  it('appends managed rows omitted from a partial plugin order', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    await api.reorderPlugins(['Two.esp']);

    const edit = calls.find((call) => call.command === 'plugin_edit');
    expect(edit?.args).toEqual({
      installationId: '9007199254740993',
      profileId: defaultProfileId,
      at: fixturePluginView().at,
      entries: [
        { name: 'Two.esp', enabled: false },
        { name: 'One.esp', enabled: true },
      ],
    });
  });

  it('toggles one plugin with the complete non-implicit set and reloads', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    const data = await api.setPluginEnabled('Two.esp', true);

    const edit = calls.find((call) => call.command === 'plugin_edit');
    expect(edit?.args).toEqual({
      installationId: '9007199254740993',
      profileId: defaultProfileId,
      at: fixturePluginView().at,
      entries: [
        { name: 'One.esp', enabled: true },
        { name: 'Two.esp', enabled: true },
      ],
    });
    expect(JSON.stringify(edit?.args)).not.toContain('Skyrim.esm');
    expect(JSON.stringify(edit?.args)).not.toContain('Update.esm');
    expect(data.plugins.find((plugin) => plugin.name === 'Two.esp')?.enabled).toBe(true);
    const commands = calls.map((call) => call.command);
    expect(commands.lastIndexOf('plugin_view')).toBeGreaterThan(commands.indexOf('plugin_edit'));
  });

  it('reorders only the non-implicit rows and reloads', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    const data = await api.reorderPlugins([
      'Two.esp',
      'Skyrim.esm',
      'Update.esm',
      'One.esp',
    ]);

    const edit = calls.find((call) => call.command === 'plugin_edit');
    expect(edit?.args).toEqual({
      installationId: '9007199254740993',
      profileId: defaultProfileId,
      at: fixturePluginView().at,
      entries: [
        { name: 'Two.esp', enabled: false },
        { name: 'One.esp', enabled: true },
      ],
    });
    expect(data.plugins.map((plugin) => plugin.name)).toEqual([
      'Skyrim.esm',
      'Update.esm',
      'Two.esp',
      'One.esp',
    ]);
    const commands = calls.map((call) => call.command);
    expect(commands.lastIndexOf('plugin_view')).toBeGreaterThan(commands.indexOf('plugin_edit'));
  });

  it('refuses an unsupported domain instead of succeeding in memory', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await expect(api.installDownload('1')).rejects.toThrow(/Downloads/);
    expect(api).not.toHaveProperty('setArchiveEnabled');
    expect(calls).toEqual([]);
  });

  it('projects discovered and custom tools with the declared tool actions', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.tools.map((tool) => [tool.name, tool.bundled])).toEqual([
      ['SKSE', true],
      ['Custom tool', false],
    ]);
    expect(data.toolActions).toEqual(['re_pak_restore']);
    expect(calls.filter((call) => call.command === 'launch_tools')).toEqual([
      { command: 'launch_tools', args: { installationId: indexScope.installationId } },
    ]);
    expect(calls.filter((call) => call.command === 'tool_actions')).toEqual([
      { command: 'tool_actions', args: { installationId: indexScope.installationId } },
    ]);
  });

  it('runs a tool through the managed launch preview and apply, then reloads', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();
    const before = calls.length;

    await api.runTool('5');

    const run = calls.slice(before);
    expect(run.find((call) => call.command === 'launch_preview')?.args).toEqual({
      installationId: indexScope.installationId,
      atRevision: fixtureStatus().profile!.revision,
      executable: 'tool',
      executableId: '5',
    });
    expect(run.some((call) => call.command === 'launch_apply')).toBe(true);
    expect(run.some((call) => call.command === 'launch_tools')).toBe(true);
  });

  it('adds a tool from the opaque picker selection without a renderer path', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    await api.addTool!(indexScope.installationId, '41', 'custom.exe');

    expect(calls.find((call) => call.command === 'launch_tool_add')?.args).toEqual({
      installationId: indexScope.installationId,
      name: 'custom.exe',
      selectionId: '41',
    });
    expect(JSON.stringify(calls)).not.toContain('/tools/');
  });

  it('runs PAK restore for the selected installation only when asked', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);
    await api.load();

    await api.rePakRestore!(indexScope.installationId);

    expect(calls.find((call) => call.command === 're_pak_restore')?.args).toEqual({
      installationId: indexScope.installationId,
    });
  });

  it('reads no tool list when no installation is selected', async () => {
    const status = fixtureStatus();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...status, installation: null, profile: null } };
      },
      async listInstallations() {
        return { ok: true, result: [] };
      },
    });
    const api = createTransportApi(transport);

    const data = await api.load();

    expect(data.activeInstallationId).toBe('');
    expect(data.tools).toEqual([]);
    expect(data.toolActions).toEqual([]);
    expect(calls.some((call) => call.command === 'launch_tools')).toBe(false);
  });

  it('adds an installation through the native picker, never a renderer path', async () => {
    const { transport, calls } = createStubTransport();
    const api = createTransportApi(transport);

    await api.addInstallation('Skyrim Special Edition', '/home/user/game');

    expect(calls.map((call) => call.command)).toContain('pick_installation');
    expect(calls.map((call) => call.command)).toContain('register_game');
    expect(JSON.stringify(calls)).not.toContain('/home/user/game');
  });
});
