import { describe, expect, it } from 'vitest';

import {
  createStubTransport,
  fixtureLaunchIntent,
  fixtureLaunchRecord,
  fixtureOperation,
  fixturePreview,
  fixtureRestore,
  fixtureStatus,
} from '../test/fixtureTransport';
import { TransportFault } from '../transport/client';
import type { AvailabilitySet, Preview, WorkspaceStatus } from '../transport/wire';
import { modRows } from './model';
import { createTransportSession, toDisplayState } from './transportSession';

function statusWith(patch: Partial<WorkspaceStatus> = {}): WorkspaceStatus {
  const base = fixtureStatus();
  const availability: AvailabilitySet = patch.availability ?? {
    target: { available: true },
    import: { available: true },
    deploy: { available: true },
    restore: { available: true },
  };
  return {
    ...base,
    ...patch,
    availability,
    modes: patch.modes ?? { physical: 'linux_hardlink', managed: 'linux_private_view' },
    pending: patch.pending === undefined ? null : patch.pending,
    deployment: patch.deployment === undefined ? null : patch.deployment,
  };
}

/** A stub whose status result is the given value and is recorded as a call. */
function withStatus(status: WorkspaceStatus) {
  const stub = createStubTransport();
  stub.transport.status = async () => {
    stub.calls.push({ command: 'status' });
    return { ok: true, result: status };
  };
  return stub;
}

function currentPreview(status: WorkspaceStatus): Preview {
  const preview = fixturePreview();
  return {
    ...preview,
    profileId: status.profile!.id,
    revision: status.profile!.revision,
    installationId: status.installation?.id ?? preview.installationId,
    blockers: [],
  };
}

describe('toDisplayState', () => {
  it('projects only the fields the status carries', () => {
    const status = fixtureStatus();
    const data = toDisplayState(status);
    const memberIds = status.profile!.members.map((member) => member.id);

    expect(data.library.map((mod) => mod.id)).toEqual(memberIds);
    expect(data.library.map((mod) => mod.name)).toEqual(['Base textures', 'Weather overhaul']);
    for (const mod of data.library) {
      expect(mod.author).toBe('');
      expect(mod.version).toBe('');
      expect(mod.category).toBe('');
      expect(mod.files).toEqual([]);
      expect(mod.missingMaster).toBeNull();
    }

    expect(data.profiles).toHaveLength(1);
    expect(data.activeProfileId).toBe(status.profile!.id);
    expect(data.profiles[0]?.entries).toEqual([
      { kind: 'mod', modId: memberIds[0], enabled: true, pinned: false },
      { kind: 'mod', modId: memberIds[1], enabled: false, pinned: false },
    ]);

    expect(data.installations).toHaveLength(1);
    expect(data.installations[0]).toMatchObject({
      id: status.installation?.id,
      label: status.installation?.label,
      path: '',
      source: '',
      version: '',
      monogram: '',
      detected: false,
    });
    expect(data.activeInstallationId).toBe(status.installation?.id);
    expect(data.conflicts).toEqual([]);
    expect(modRows(data).map((row) => row.priority)).toEqual([1, 2]);
    expect(data.profiles[0]?.deployedAt).toBe(status.activeGenerationId);

    expect(data.pendingRecovery).toMatchObject({
      operationId: status.pending?.id,
      kind: 'deploy',
      phase: 'applying',
      progress: '1 retained entry',
      target: status.installation?.label,
    });
    expect(data.pendingRecovery?.blocker).toContain('RecoveryConflict');
    expect(data.physicalMode).toBe('linux_hardlink');
    expect(data.managedMode).toBe('linux_private_view');
    expect(data.lastDeployedAt).toBe(status.activeGenerationId);
  });

  it('projects conflicts only from a supplied preview', () => {
    const data = toDisplayState(fixtureStatus(), fixturePreview());

    expect(data.conflicts).toEqual([
      {
        path: 'textures/winner.dds',
        winnerId: '9007199254741001',
        candidates: ['9007199254740997', '9007199254741001'],
      },
    ]);
  });

  it('leaves conflicts empty for a preview with no competing candidates', () => {
    const preview = fixturePreview();
    const single = {
      ...preview,
      files: preview.files.map((file) => ({ ...file, candidates: [file.winner] })),
    };

    expect(toDisplayState(fixtureStatus(), single).conflicts).toEqual([]);
  });

  it('does not claim another catalog deployment as this profile deployment', () => {
    const status = fixtureStatus();
    const data = toDisplayState({ ...status, activeGenerationId: null });

    expect(status.deployment).not.toBeNull();
    expect(data.profiles[0]?.deployedAt).toBeNull();
    expect(data.lastDeployedAt).toBeNull();
  });
});

describe('transport session', () => {
  it('loads status through the transport', async () => {
    const stub = createStubTransport();
    const result = await createTransportSession(stub.transport).status();

    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.value.status.profile!.id).toBe(fixtureStatus().profile!.id);
    expect(result.value.preview).toBeNull();
    expect(result.value.prepared).toBeNull();
    expect(stub.calls).toEqual([{ command: 'status' }]);
  });

  it('binds a picked installation and reloads status', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const result = await createTransportSession(stub.transport).bindInstallation();

    expect(result.ok).toBe(true);
    expect(stub.calls.map((call) => call.command)).toEqual([
      'pick_installation',
      'register_game',
      'status',
    ]);
    expect(stub.calls[1]).toEqual({ command: 'register_game', args: { selectionId: '1' } });
    if (result.ok) {
      expect(result.value.data.activeInstallationId).toBe(status.installation?.id);
    }
  });

  it('reports a cancelled installation pick without sending setup', async () => {
    const stub = createStubTransport({
      pickInstallation: async () => ({ ok: true, result: null }),
    });
    const result = await createTransportSession(stub.transport).bindInstallation();

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('cancelled');
    }
    expect(stub.calls.some((call) => call.command === 'register_game')).toBe(false);
  });

  it('runs the import preview, apply and reload sequence', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const session = createTransportSession(stub.transport);
    const review = await session.previewArchive('  Textures  ');
    expect(stub.calls.map((call) => call.command)).not.toContain('import_apply');
    if (!review.ok) throw new Error('Expected the archive review.');
    const result = await session.applyArchive(review.value.id);

    expect(result.ok).toBe(true);
    expect(stub.calls.map((call) => call.command)).toEqual([
      'status',
      'pick_archive',
      'import_preview',
      'import_apply',
      'status',
    ]);
    expect(stub.calls[2]).toEqual({
      command: 'import_preview',
      args: {
        selectionId: '2',
        profileId: status.profile!.id,
        atRevision: status.profile!.revision,
        target: { kind: 'append', name: 'Textures' },
      },
    });
    expect(stub.calls[3]).toEqual({
      command: 'import_apply',
      args: { importId: '9223372036854775702' },
    });
    if (result.ok) {
      expect(result.value.prepared).toBeNull();
    }
  });

  it('refuses an empty mod name before picking an archive', async () => {
    const stub = withStatus(statusWith());
    const result = await createTransportSession(stub.transport).previewArchive('   ');

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('invalid-request');
    }
    expect(stub.calls.some((call) => call.command === 'pick_archive')).toBe(false);
  });

  it.each(['StalePlan', 'StageChanged'] as const)(
    'discards a prepared import when the preview returns %s',
    async (code) => {
      const stub = withStatus(statusWith());
      stub.transport.importPreview = async () => {
        stub.calls.push({ command: 'import_preview' });
        return { ok: false, error: { code } };
      };
      const result = await createTransportSession(stub.transport).previewArchive('Textures');

      expect(result.ok).toBe(false);
      if (!result.ok) {
        expect(result.failure.kind).toBe('invalidated');
        if (result.failure.kind === 'invalidated') {
          expect(result.failure.code).toBe(code);
          expect(result.failure.state.prepared).toBeNull();
        }
      }
      expect(stub.calls.some((call) => call.command === 'import_apply')).toBe(false);
    },
  );

  it.each(['UnknownImport', 'ImportNotPrepared'] as const)(
    'discards a prepared import when the apply returns %s',
    async (code) => {
      const stub = withStatus(statusWith());
      stub.transport.importApply = async (importId) => {
        stub.calls.push({ command: 'import_apply', args: { importId } });
        return { ok: false, error: { code } };
      };
      const session = createTransportSession(stub.transport);
      const review = await session.previewArchive('Textures');
      if (!review.ok) throw new Error('Expected the archive review.');
      const result = await session.applyArchive(review.value.id);

      expect(result.ok).toBe(false);
      if (!result.ok) {
        expect(result.failure.kind).toBe('invalidated');
        if (result.failure.kind === 'invalidated') {
          expect(result.failure.code).toBe(code);
          expect(result.failure.state.prepared).toBeNull();
        }
      }
      expect(stub.calls.some((call) => call.command === 'import_apply')).toBe(true);
    },
  );

  it('sends the exact member permutation and reloads status', async () => {
    const status = fixtureStatus();
    const stub = createStubTransport();
    const permuted = status.profile!.members.map((member) => member.id).reverse();
    const result = await createTransportSession(stub.transport).reorderMembers(
      status.profile!.revision,
      permuted,
    );

    expect(result.ok).toBe(true);
    expect(stub.calls).toContainEqual({
      command: 'order',
      args: { atRevision: status.profile!.revision, memberIds: permuted },
    });
    expect(stub.calls.at(-1)?.command).toBe('status');
  });

  it('refuses a deployment review when deploy is unavailable', async () => {
    const stub = createStubTransport();
    const result = await createTransportSession(stub.transport).reviewDeploy();

    expect(result.ok).toBe(false);
    if (!result.ok && result.failure.kind === 'unavailable') {
      expect(result.failure.capability).toBe('deploy');
      expect(result.failure.blocker?.code).toBe('UnsupportedTarget');
    }
    expect(stub.calls.some((call) => call.command === 'deploy_preview')).toBe(false);
  });

  it('refuses a deployment review without a physical mode', async () => {
    const stub = withStatus(
      statusWith({ modes: { physical: null, managed: 'linux_private_view' } }),
    );
    const result = await createTransportSession(stub.transport).reviewDeploy();

    expect(result.ok).toBe(false);
    if (!result.ok && result.failure.kind === 'unavailable') {
      expect(result.failure.blocker).toBeNull();
      expect(result.failure.detail).toContain('physical');
    }
    expect(stub.calls.some((call) => call.command === 'deploy_preview')).toBe(false);
  });

  it('sends the selected deploy settings without falling back', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const requested: string[] = [];
    stub.transport.deployPreview = async (atRevision, mode, settings) => {
      requested.push(settings);
      stub.calls.push({ command: 'deploy_preview', args: { atRevision, mode, settings } });
      return { ok: true, result: currentPreview(status) };
    };
    const session = createTransportSession(stub.transport);

    await session.reviewDeploy();
    await session.reviewDeploy('full');

    expect(requested).toEqual(['assets_only', 'full']);
  });

  it('surfaces a full settings refusal without retrying as assets_only', async () => {
    const stub = withStatus(statusWith());
    const requested: string[] = [];
    stub.transport.deployPreview = async (_atRevision, _mode, settings) => {
      requested.push(settings);
      return { ok: false, error: { code: 'UnsupportedTarget' } };
    };
    const result = await createTransportSession(stub.transport).reviewDeploy('full');

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('rejected');
    }
    expect(requested).toEqual(['full']);
  });

  it('reviews and applies the current plan, then reloads status', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const preview = currentPreview(status);
    stub.transport.deployPreview = async (atRevision, mode, settings) => {
      stub.calls.push({ command: 'deploy_preview', args: { atRevision, mode, settings } });
      return { ok: true, result: preview };
    };
    stub.transport.deployApply = async (planId) => {
      stub.calls.push({ command: 'deploy_apply', args: { planId } });
      return { ok: true, result: fixtureOperation() };
    };
    const session = createTransportSession(stub.transport);

    const reviewed = await session.reviewDeploy();
    expect(reviewed.ok).toBe(true);
    if (!reviewed.ok) return;
    expect(reviewed.value.preview?.id).toBe(preview.id);
    expect(reviewed.value.data.conflicts).toHaveLength(1);

    const planId = preview.id ?? '';
    expect(planId).not.toBe('');
    const applied = await session.applyDeploy(planId);
    expect(applied.ok).toBe(true);
    if (applied.ok) {
      expect(applied.value.operation.id).toBe(fixtureOperation().id);
      expect(applied.value.state?.preview).toBeNull();
    }
    expect(stub.calls.at(-1)?.command).toBe('status');
  });

  it('refuses to apply a plan that was not reviewed', async () => {
    const stub = withStatus(statusWith());
    const result = await createTransportSession(stub.transport).applyDeploy('1');

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('invalid-request');
    }
    expect(stub.calls.some((call) => call.command === 'deploy_apply')).toBe(false);
  });

  it('refuses to apply a plan that is not the reviewed one', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const preview = currentPreview(status);
    stub.transport.deployPreview = async () => ({ ok: true, result: preview });
    const session = createTransportSession(stub.transport);

    const reviewed = await session.reviewDeploy();
    expect(reviewed.ok).toBe(true);
    const result = await session.applyDeploy('999');

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('invalid-request');
    }
    expect(stub.calls.some((call) => call.command === 'deploy_apply')).toBe(false);
  });

  it('refuses to apply while an operation is pending', async () => {
    const pending = fixtureStatus().pending;
    const stub = withStatus(statusWith({ pending }));
    const result = await createTransportSession(stub.transport).applyDeploy('1');

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('busy');
      if (result.failure.kind === 'busy') {
        expect(result.failure.operation?.id).toBe(pending?.id);
      }
    }
    expect(stub.calls.some((call) => call.command === 'deploy_apply')).toBe(false);
  });

  it('discards a stale deployment plan and reloads status', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const preview = currentPreview(status);
    stub.transport.deployPreview = async () => ({ ok: true, result: preview });
    stub.transport.deployApply = async (planId) => {
      stub.calls.push({ command: 'deploy_apply', args: { planId } });
      return { ok: false, error: { code: 'StalePlan' } };
    };
    const session = createTransportSession(stub.transport);

    const reviewed = await session.reviewDeploy();
    expect(reviewed.ok).toBe(true);
    const result = await session.applyDeploy(preview.id ?? '');

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('invalidated');
      if (result.failure.kind === 'invalidated') {
        expect(result.failure.code).toBe('StalePlan');
        expect(result.failure.state.preview).toBeNull();
      }
    }
    expect(stub.calls.at(-1)?.command).toBe('status');
  });

  it('restores the bound installation and reloads status', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const result = await createTransportSession(stub.transport).restore();

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.restore).toEqual(fixtureRestore());
    }
    expect(stub.calls).toContainEqual({
      command: 'restore',
      args: { installationId: status.installation?.id },
    });
    expect(stub.calls.at(-1)?.command).toBe('status');
  });

  it('refuses restore when the backend reports it unavailable', async () => {
    const stub = createStubTransport();
    const result = await createTransportSession(stub.transport).restore();

    expect(result.ok).toBe(false);
    if (!result.ok && result.failure.kind === 'unavailable') {
      expect(result.failure.capability).toBe('restore');
      expect(result.failure.blocker?.code).toBe('UnsupportedTarget');
    }
    expect(stub.calls.some((call) => call.command === 'restore')).toBe(false);
  });

  it('recovers recorded work and reloads status', async () => {
    const status = statusWith({ pending: fixtureStatus().pending });
    const stub = withStatus(status);
    const operation = fixtureOperation();
    stub.transport.recover = async (installationId) => {
      stub.calls.push({ command: 'recover', args: { installationId } });
      return { ok: true, result: operation };
    };
    const result = await createTransportSession(stub.transport).recover();

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.recovered?.id).toBe(operation.id);
    }
    expect(stub.calls).toContainEqual({
      command: 'recover',
      args: { installationId: status.installation?.id },
    });
    expect(stub.calls.at(-1)?.command).toBe('status');
  });

  it('reviews and starts the managed launch, then reloads status', async () => {
    const status = statusWith();
    const stub = withStatus(status);
    const intent = fixtureLaunchIntent();
    const record = fixtureLaunchRecord();
    stub.transport.launchPreview = async (
      installationId,
      atRevision,
      executable,
      executableId,
    ) => {
      stub.calls.push({
        command: 'launch_preview',
        args: { installationId, atRevision, executable, executableId },
      });
      return { ok: true, result: intent };
    };
    stub.transport.launchApply = async (launchId) => {
      stub.calls.push({ command: 'launch_apply', args: { launchId } });
      return { ok: true, result: record };
    };
    const result = await createTransportSession(stub.transport).launch();

    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.value.record.launchId).toBe(record.launchId);
    }
    const reviewCall = stub.calls.find((call) => call.command === 'launch_preview');
    expect(reviewCall?.args).toMatchObject({
      installationId: status.installation?.id,
      atRevision: status.profile!.revision,
      executable: 'game',
    });
    expect(stub.calls.at(-1)?.command).toBe('status');
  });

  it('refuses launch when no managed mode is offered', async () => {
    const stub = withStatus(
      statusWith({ modes: { physical: 'linux_hardlink', managed: null } }),
    );
    const result = await createTransportSession(stub.transport).launch();

    expect(result.ok).toBe(false);
    if (!result.ok && result.failure.kind === 'unavailable') {
      expect(result.failure.capability).toBe('launch');
    }
    expect(stub.calls.some((call) => call.command === 'launch_preview')).toBe(false);
  });

  it('forwards launch lifecycle ids and operation ids', async () => {
    const stub = createStubTransport();
    const session = createTransportSession(stub.transport);

    expect((await session.operation('12')).ok).toBe(true);
    expect((await session.launchStatus('11')).ok).toBe(true);
    expect((await session.launchCleanup('11')).ok).toBe(true);
    expect((await session.launchDiscard('11')).ok).toBe(true);

    expect(stub.calls.map((call) => call.command)).toEqual([
      'operation',
      'launch_status',
      'launch_cleanup',
      'launch_discard',
    ]);
  });

  it('refuses import when staging is unavailable', async () => {
    const stub = createStubTransport();
    const result = await createTransportSession(stub.transport).previewArchive('Textures');

    expect(result.ok).toBe(false);
    if (!result.ok && result.failure.kind === 'unavailable') {
      expect(result.failure.capability).toBe('import');
      expect(result.failure.blocker?.code).toBe('StageUnavailable');
    }
    expect(stub.calls.some((call) => call.command === 'pick_archive')).toBe(false);
  });

  it('returns a typed fault instead of throwing', async () => {
    const stub = createStubTransport({
      status: async () => {
        throw new TransportFault('ipc', 'status: request failed');
      },
    });
    const result = await createTransportSession(stub.transport).status();

    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.failure.kind).toBe('fault');
      if (result.failure.kind === 'fault') {
        expect(result.failure.message).toContain('status');
      }
    }
  });
});
