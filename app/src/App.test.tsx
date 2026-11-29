import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { StrictMode } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { App } from './App';
import { describeBlocker } from './format';
import errorStalePlan from './transport/fixtures/error-stale-plan.json';
import operationFixture from './transport/fixtures/operation.json';
import statusFixture from './transport/fixtures/status.json';
import {
  createTauriTransport,
  TransportFault,
  type InvokeFn,
  type WorkspaceTransport,
} from './transport/client';
import type {
  Operation,
  Prepared,
  Preview,
  Progress,
  WorkspaceStatus,
} from './transport/wire';
import {
  createStubTransport,
  fixtureLaunchIntent,
  fixtureLaunchRecord,
  fixtureOperation,
  fixturePreview,
  fixturePrepared,
  fixtureRestore,
  fixtureSnapshot,
  fixtureStatus,
} from './test/fixtureTransport';

async function renderReady(overrides: Partial<WorkspaceTransport> = {}) {
  const { transport, calls } = createStubTransport(overrides);
  render(<App transport={transport} />);
  await screen.findByText(/revision 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/);
  return { calls };
}

function statusWithImport(): WorkspaceStatus {
  const status = fixtureStatus();
  return {
    ...status,
    availability: { ...status.availability, import: { available: true } },
  };
}

function statusWithEffects(): WorkspaceStatus {
  const status = fixtureStatus();
  return {
    ...status,
    pending: null,
    availability: {
      ...status.availability,
      deploy: { available: true },
      restore: { available: true },
    },
  };
}

function preparedFor(status: WorkspaceStatus): Prepared {
  return {
    ...fixturePrepared(),
    profileId: status.profile!.id,
    expectedRevision: status.profile!.revision,
  };
}

function reviewFor(status: WorkspaceStatus, overrides: Partial<Preview> = {}): Preview {
  return {
    ...fixturePreview(),
    profileId: status.profile!.id,
    revision: status.profile!.revision,
    installationId: status.installation?.id ?? fixturePreview().installationId,
    blockers: [],
    ...overrides,
  };
}

function mutations(calls: Array<{ command: string }>): string[] {
  return calls
    .map((call) => call.command)
    .filter((command) => command === 'deploy_apply' || command === 'restore');
}

describe('workspace shell', () => {
  it('loads authoritative status and shows exact IDs', async () => {
    await renderReady();

    expect(screen.getByText('Skyrim Special Edition')).toBeInTheDocument();
    expect(screen.getByText(/installation 9007199254740993/)).toBeInTheDocument();
    expect(screen.getByText(/id 9007199254740997/)).toBeInTheDocument();
    expect(screen.getByText(/id 9007199254741001/)).toBeInTheDocument();
  });

  it('shows blocked operations with their stable code and detail', async () => {
    await renderReady();

    expect(screen.getAllByText('UnsupportedTarget (Configuration)').length).toBeGreaterThanOrEqual(
      2,
    );
    expect(screen.getAllByText('StageUnavailable')).toHaveLength(2);
    expect(screen.queryByRole('button', { name: /Preview ZIP/ })).not.toBeInTheDocument();
  });

  it('keeps Restore enabled when the selected profile is unreadable', async () => {
    const user = userEvent.setup();
    const base = statusWithEffects();
    const status: WorkspaceStatus = {
      ...base,
      profile: null,
      profileError: {
        code: 'InvalidProfileFile',
        message: '/tmp/app/profiles/1/modlist.toml',
      },
      availability: { ...base.availability, import: { available: true } },
    };
    const restore = vi.fn(async () => ({ ok: true as const, result: fixtureRestore() }));
    const { transport } = createStubTransport({
      status: async () => ({ ok: true, result: status }),
      restore,
    });
    render(<App transport={transport} />);
    await screen.findByText(/revision InvalidProfileFile/);

    const restoreButton = screen.getByRole('button', { name: /Restore deployment/ });
    expect(restoreButton).toBeEnabled();
    await user.click(restoreButton);
    expect(restore).toHaveBeenCalledTimes(1);

    expect(screen.getByRole('button', { name: /Preview ZIP/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Review deployment/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Review managed launch/ })).toBeDisabled();
  });

  it('shows quarantined imports from the one startup reconciliation', async () => {
    const status = fixtureStatus();
    await renderReady({
      status: async () => ({
        ok: true,
        result: {
          ...status,
          reconciliation: {
            reclaimed: ['9007199254740995'],
            quarantined: [{ id: '9007199254740997', reason: 'stage_changed' }],
            quarantinedCount: 1,
          },
        },
      }),
    });

    expect(screen.getByText(/1 reclaimed, 1 quarantined/)).toBeInTheDocument();
    expect(screen.getByText('9007199254740997 (stage_changed)')).toBeInTheDocument();
  });

  it('shows the deployment owner from status', async () => {
    await renderReady();

    expect(screen.getByText('/home/user/.local/share/com.marduk.desktop')).toBeInTheDocument();
  });

  it('shows the typed effects blocker in the operations hint when deploy is blocked', async () => {
    await renderReady();

    expect(screen.getByText(/Blocked operations stay disabled/)).toBeInTheDocument();
    // Two availability badges plus the hint carry the same typed reason; the
    // hint is not a hard-coded sentence about a disconnected port.
    expect(screen.getAllByText('UnsupportedTarget (Configuration)').length).toBeGreaterThanOrEqual(
      3,
    );
  });

  it('drops the operations hint when the availability record opens deploy', async () => {
    const status = statusWithEffects();
    await renderReady({ status: async () => ({ ok: true, result: status }) });

    expect(screen.queryByText(/Blocked operations stay disabled/)).not.toBeInTheDocument();
    expect(screen.queryByText(/native effect port/)).not.toBeInTheDocument();
  });

  it('tells Windows users about standard flushing when deploy is available', async () => {
    const userAgent = vi
      .spyOn(window.navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Windows NT 10.0; Win64; x64)');
    try {
      await renderReady({ status: async () => ({ ok: true, result: statusWithEffects() }) });

      expect(screen.getByRole('note')).toHaveTextContent(/standard Windows flushing/i);
      expect(screen.getByRole('note')).toHaveTextContent(/interrupted deploy/i);
    } finally {
      userAgent.mockRestore();
    }
  });

  it('hides the Windows flushing note on Linux', async () => {
    const userAgent = vi
      .spyOn(window.navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (X11; Linux x86_64)');
    try {
      await renderReady({ status: async () => ({ ok: true, result: statusWithEffects() }) });

      expect(screen.queryByRole('note')).not.toBeInTheDocument();
      expect(screen.queryByText(/standard Windows flushing/i)).not.toBeInTheDocument();
    } finally {
      userAgent.mockRestore();
    }
  });

  it('hides the Windows flushing note when deploy is blocked', async () => {
    const userAgent = vi
      .spyOn(window.navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Windows NT 10.0; Win64; x64)');
    try {
      await renderReady();

      expect(screen.queryByRole('note')).not.toBeInTheDocument();
      expect(screen.queryByText(/standard Windows flushing/i)).not.toBeInTheDocument();
    } finally {
      userAgent.mockRestore();
    }
  });

  it('shows the recorded pending operation and retained recovery state', async () => {
    await renderReady();

    expect(screen.getByText(/Pending operation/)).toBeInTheDocument();
    expect(screen.getByText('RecoveryConflict')).toBeInTheDocument();
    expect(screen.getByText(/ordinal 2/)).toBeInTheDocument();
    expect(screen.getByText(/forward · original/)).toBeInTheDocument();
    expect(screen.getByText(/Nothing is retried automatically/)).toBeInTheDocument();
  });

  it('refuses an invalid status DTO and does not enable any action', async () => {
    const invoke: InvokeFn = async () => ({
      ok: true,
      result: {
        ...(statusFixture as any).result,
        profile: { ...(statusFixture as any).result.profile, revision: '01' },
      },
    });
    render(<App transport={createTauriTransport(invoke)} />);

    expect(await screen.findByText('Status unavailable')).toBeInTheDocument();
    expect(screen.getAllByText(/status: refused an invalid response/).length).toBeGreaterThan(0);
    expect(screen.queryByText('Available')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Choose game folder/ })).not.toBeInTheDocument();
  });

  it('renders a typed status failure as a blocker, not a success', async () => {
    const invoke: InvokeFn = async () => errorStalePlan;
    render(<App transport={createTauriTransport(invoke)} />);

    expect(await screen.findByText('Status unavailable')).toBeInTheDocument();
    expect(screen.getAllByText('StalePlan').length).toBeGreaterThan(0);
  });

  it('submits the exact membership permutation from the keyboard', async () => {
    const user = userEvent.setup();
    const { calls } = await renderReady();
    const list = screen.getByRole('listbox');

    list.focus();
    await user.keyboard('{Alt>}{ArrowDown}{/Alt}');

    await waitFor(() => {
      expect(calls.some((call) => call.command === 'order')).toBe(true);
    });
    const orderCall = calls.find((call) => call.command === 'order');
    expect(orderCall?.args).toEqual({
      atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      memberIds: ['9007199254741001', '9007199254740997'],
    });
    await waitFor(() => {
      expect(screen.getByText(/revision ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff/)).toBeInTheDocument();
    });
    // The selected row kept its ID and moved with the member, not the index.
    expect(list).toHaveAttribute('aria-activedescendant', 'member-9007199254740997');
  });

  it('binds a successful installation pick through its opaque handle', async () => {
    const user = userEvent.setup();
    const pickInstallation = vi.fn(async () => ({
      ok: true as const,
      result: { selectionId: '7', label: 'Skyrim Special Edition' },
    }));
    const registerGame = vi.fn(async () => ({ ok: true as const, result: fixtureStatus() }));
    await renderReady({ pickInstallation, registerGame });

    await user.click(screen.getByRole('button', { name: /Choose game folder/ }));

    await waitFor(() => expect(registerGame).toHaveBeenCalledWith('7'));
    expect(pickInstallation).toHaveBeenCalledTimes(1);
  });

  it('reports a cancelled installation pick without calling setup', async () => {
    const user = userEvent.setup();
    const pickInstallation = vi.fn(async () => ({ ok: true as const, result: null }));
    const registerGame = vi.fn(async () => ({ ok: true as const, result: fixtureStatus() }));
    await renderReady({ pickInstallation, registerGame });

    await user.click(screen.getByRole('button', { name: /Choose game folder/ }));

    expect(await screen.findByText('Installation selection cancelled.')).toBeInTheDocument();
    expect(registerGame).not.toHaveBeenCalled();
  });

  it('shows a typed installation pick failure and does not call setup', async () => {
    const user = userEvent.setup();
    const pickInstallation = vi.fn(async () => ({
      ok: false as const,
      error: { code: 'InvalidPath' as const, detail: { reason: 'MissingParent' as const } },
    }));
    const registerGame = vi.fn(async () => ({ ok: true as const, result: fixtureStatus() }));
    await renderReady({ pickInstallation, registerGame });

    await user.click(screen.getByRole('button', { name: /Choose game folder/ }));

    expect(await screen.findByText(/InvalidPath \(MissingParent\)/)).toBeInTheDocument();
    expect(registerGame).not.toHaveBeenCalled();
  });

  it('previews an archive at the current revision and enables Apply', async () => {
    const user = userEvent.setup();
    const status = statusWithImport();
    const prepared = preparedFor(status);
    const importPreview = vi.fn(async () => ({ ok: true as const, result: prepared }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      importPreview,
    });

    await user.type(screen.getByLabelText('Mod name'), 'Textures');
    await user.click(screen.getByRole('button', { name: /Preview ZIP/ }));

    expect(await screen.findByText(new RegExp(prepared.id))).toBeInTheDocument();
    expect(importPreview).toHaveBeenCalledWith(
      '2',
      status.profile!.id,
      status.profile!.revision,
      { kind: 'append', name: 'Textures' },
    );
    expect(screen.getByRole('button', { name: /Apply import/ })).toBeEnabled();
  });

  it('previews a replacement bound to the chosen member', async () => {
    const user = userEvent.setup();
    const status = statusWithImport();
    const prepared = preparedFor(status);
    const importPreview = vi.fn(async () => ({ ok: true as const, result: prepared }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      importPreview,
    });

    await user.selectOptions(screen.getByLabelText('Action'), 'replace');
    await user.selectOptions(screen.getByLabelText('Member'), '9007199254741001');
    await user.click(screen.getByRole('button', { name: /Replace with ZIP/ }));

    expect(importPreview).toHaveBeenCalledWith(
      '2',
      status.profile!.id,
      status.profile!.revision,
      { kind: 'replace', memberId: '9007199254741001' },
    );
    expect(await screen.findByText(/mapping/)).toBeInTheDocument();
  });

  it('previews a reinstall and discards it without touching the source', async () => {
    const user = userEvent.setup();
    const status = statusWithImport();
    const prepared = preparedFor(status);
    const reinstallPreview = vi.fn(async () => ({ ok: true as const, result: prepared }));
    const importDiscard = vi.fn(async () => ({
      ok: true as const,
      result: { discarded: true as const },
    }));
    const importApply = vi.fn(async () => ({ ok: true as const, result: fixtureSnapshot() }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      reinstallPreview,
      importDiscard,
      importApply,
    });

    await user.selectOptions(screen.getByLabelText('Action'), 'reinstall');
    await user.selectOptions(screen.getByLabelText('Member'), '9007199254740997');
    await user.click(screen.getByRole('button', { name: /Reinstall with ZIP/ }));

    expect(reinstallPreview).toHaveBeenCalledWith(
      '2',
      status.profile!.id,
      status.profile!.revision,
      '9007199254740997',
    );
    await user.click(await screen.findByRole('button', { name: /Discard import/ }));

    expect(importDiscard).toHaveBeenCalledWith(prepared.id);
    expect(importApply).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: /Apply import/ })).not.toBeInTheDocument();
  });

  it('drops a prepared import when a reorder changes the profile revision', async () => {
    const user = userEvent.setup();
    const status = statusWithImport();
    const prepared = preparedFor(status);
    const importPreview = vi.fn(async () => ({ ok: true as const, result: prepared }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      importPreview,
    });

    await user.type(screen.getByLabelText('Mod name'), 'Textures');
    await user.click(screen.getByRole('button', { name: /Preview ZIP/ }));
    await screen.findByRole('button', { name: /Apply import/ });

    screen.getByRole('listbox').focus();
    await user.keyboard('{Alt>}{ArrowDown}{/Alt}');

    await screen.findByText(/revision ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff/);
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: /Apply import/ })).not.toBeInTheDocument();
    });
  });

  it('clears a prepared import when Apply reports a stale plan', async () => {
    const user = userEvent.setup();
    const status = statusWithImport();
    const prepared = preparedFor(status);
    const importPreview = vi.fn(async () => ({ ok: true as const, result: prepared }));
    const importApply = vi.fn(async () => ({
      ok: false as const,
      error: { code: 'StalePlan' as const },
    }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      importPreview,
      importApply,
    });

    await user.type(screen.getByLabelText('Mod name'), 'Textures');
    await user.click(screen.getByRole('button', { name: /Preview ZIP/ }));
    await user.click(await screen.findByRole('button', { name: /Apply import/ }));

    expect(await screen.findByText(/Not applied: StalePlan/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Apply import/ })).not.toBeInTheDocument();
  });

  it('reloads status after Import Apply instead of trusting a replay snapshot', async () => {
    const user = userEvent.setup();
    const base = statusWithImport();
    const later: WorkspaceStatus = {
      ...base,
      profile: { ...base.profile!, revision: 'fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210' },
    };
    expect(later.profile!.revision).toHaveLength(64);
    expect(later.profile!.revision).not.toBe(base.profile!.revision);
    let advanced = false;
    const status = vi.fn<WorkspaceTransport['status']>(async () => ({
      ok: true,
      result: advanced ? later : base,
    }));
    const prepared = preparedFor(base);
    await renderReady({
      status,
      importPreview: async () => ({ ok: true, result: prepared }),
      importApply: async () => {
        advanced = true;
        return { ok: true, result: fixtureSnapshot() };
      },
    });

    await user.type(screen.getByLabelText('Mod name'), 'Textures');
    await user.click(screen.getByRole('button', { name: /Preview ZIP/ }));
    await user.click(await screen.findByRole('button', { name: /Apply import/ }));

    expect(await screen.findByText(/revision fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210/)).toBeInTheDocument();
    expect(status.mock.calls.length).toBeGreaterThan(1);
  });

  it('disables mutating controls when a status refresh fails', async () => {
    const user = userEvent.setup();
    const status = vi.fn<WorkspaceTransport['status']>(async () => ({
      ok: true,
      result: statusWithImport(),
    }));
    await renderReady({ status });

    status.mockResolvedValueOnce({
      ok: false as const,
      error: { code: 'StalePlan' as const },
    });

    await user.click(screen.getByRole('button', { name: /Refresh status/ }));

    expect(await screen.findByText(/previous authoritative state/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Choose game folder/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: /Preview ZIP/ })).toBeDisabled();

    status.mockResolvedValueOnce({ ok: true as const, result: statusWithImport() });
    await user.click(screen.getByRole('button', { name: /Refresh status/ }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Choose game folder/ })).toBeEnabled();
    });
  });

  it('shows a blocked deployment preview with the exact code and keeps writes disabled', async () => {
    const user = userEvent.setup();
    const deployPreview = vi.fn(async () => ({
      ok: false as const,
      error: {
        code: 'UnsupportedTarget' as const,
        detail: { reason: 'Configuration' as const },
      },
    }));
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    const restore = vi.fn(async () => ({ ok: true as const, result: fixtureRestore() }));
    const { calls } = await renderReady({ deployPreview, deployApply, restore });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));

    expect(
      await screen.findByText(/Deployment preview blocked: UnsupportedTarget \(Configuration\)/),
    ).toBeInTheDocument();
    expect(screen.getByText(/Apply unavailable/)).toBeInTheDocument();
    expect(screen.getByText(/Restore unavailable/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Apply deployment/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Restore deployment/ })).toBeDisabled();

    await user.click(screen.getByRole('button', { name: /Restore deployment/ }));

    expect(deployApply).not.toHaveBeenCalled();
    expect(restore).not.toHaveBeenCalled();
    expect(mutations(calls)).toEqual([]);
    expect(deployPreview).toHaveBeenCalledWith('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 'linux_hardlink', 'assets_only');
  });

  it('managed_launch_uses_selected_profile_without_physical_deploy', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const launchPreview = vi.fn(async () => ({
      ok: true as const,
      result: fixtureLaunchIntent(),
    }));
    const launchApply = vi.fn(async () => ({
      ok: true as const,
      result: fixtureLaunchRecord(),
    }));
    const deployPreview = vi.fn(async () => ({ ok: true as const, result: fixturePreview() }));
    const { calls } = await renderReady({ launchPreview, launchApply, deployPreview });

    expect(screen.getAllByText('linux_private_view').length).toBeGreaterThanOrEqual(1);
    await user.click(screen.getByRole('button', { name: /Review managed launch/ }));

    expect(await screen.findByText(/Reviewed launch/)).toBeInTheDocument();
    expect(launchPreview).toHaveBeenCalledWith(
      status.installation?.id,
      status.profile!.revision,
      'game',
    );

    await user.click(screen.getByRole('button', { name: /Start managed launch/ }));

    await waitFor(() => expect(launchApply).toHaveBeenCalledTimes(1));
    expect(
      await screen.findByRole('button', { name: /Retry capture and cleanup/ }),
    ).toBeInTheDocument();
    expect(calls.some((call) => call.command === 'deploy_preview')).toBe(false);
    expect(calls.some((call) => call.command === 'deploy_apply')).toBe(false);
    expect(calls.some((call) => call.command === 'restore')).toBe(false);
  });

  it('renders every review field and applies only the reviewed plan ID', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const preview = reviewFor(status);
    const deployPreview = vi.fn(async () => ({ ok: true as const, result: preview }));
    const deployApply = vi.fn(async () => ({
      ok: true as const,
      result: fixtureOperation(),
    }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview,
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));

    expect(await screen.findByText(/Reviewed plan/)).toBeInTheDocument();
    expect(screen.getByText('textures/winner.dds')).toBeInTheDocument();
    expect(screen.getAllByText('9007199254741001').length).toBeGreaterThanOrEqual(1);
    expect(screen.getAllByText('9007199254740997').length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText(/original backup required/)).toBeInTheDocument();

    const apply = screen.getByRole('button', { name: /Apply deployment/ });
    expect(apply).toBeEnabled();
    await user.click(apply);

    await waitFor(() => {
      expect(deployApply).toHaveBeenCalledTimes(1);
    });
    expect(deployApply).toHaveBeenCalledWith(
      preview.id,
      expect.any(Function),
      expect.any(Function),
    );
    expect(deployApply).toHaveBeenCalledTimes(1);
  });

  it('reports an Ok Apply result with a blocker as blocked, not accepted', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const replayed: Operation = {
      ...fixtureOperation(),
      kind: 'deploy',
      phase: 'rolled_back',
      blocker: { code: 'RecoveryConflict' },
    };
    const statusCall = vi.fn(async () => ({ ok: true as const, result: status }));
    const deployApply = vi.fn(async () => ({ ok: true as const, result: replayed }));
    const restore = vi.fn(async () => ({ ok: true as const, result: fixtureRestore() }));
    await renderReady({
      status: statusCall,
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
      restore,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/Deployment blocked: RecoveryConflict/);
    expect(alert).not.toHaveTextContent(/accepted/i);
    expect(screen.queryByText(/accepted/i)).not.toBeInTheDocument();

    // The authoritative reload still happens, and the blocked write is not retried.
    await waitFor(() => expect(statusCall).toHaveBeenCalledTimes(2));
    expect(deployApply).toHaveBeenCalledTimes(1);
    expect(restore).not.toHaveBeenCalled();
  });

  it('reports an Ok Apply result that is still running as pending, not accepted', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const running: Operation = {
      ...fixtureOperation(),
      kind: 'deploy',
      phase: 'applying',
      blocker: null,
    };
    const deployApply = vi.fn(async () => ({ ok: true as const, result: running }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/Deployment still pending \(applying\)/);
    expect(screen.queryByText(/accepted/i)).not.toBeInTheDocument();
    expect(deployApply).toHaveBeenCalledTimes(1);
  });

  it('still announces a clean completed Apply as accepted', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const completed: Operation = {
      ...fixtureOperation(),
      kind: 'deploy',
      phase: 'completed',
      blocker: null,
    };
    const deployApply = vi.fn(async () => ({ ok: true as const, result: completed }));
    const restore = vi.fn(async () => ({ ok: true as const, result: fixtureRestore() }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
      restore,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Deployment accepted; authoritative state reloaded.');
    expect(deployApply).toHaveBeenCalledTimes(1);
    expect(restore).not.toHaveBeenCalled();
  });

  it('keeps Apply disabled with the typed blocker when availability forbids it', async () => {
    const user = userEvent.setup();
    const status = fixtureStatus();
    const preview = reviewFor(status);
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    await renderReady({
      deployPreview: async () => ({ ok: true, result: preview }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));

    const apply = await screen.findByRole('button', { name: /Apply deployment/ });
    expect(apply).toBeDisabled();
    expect(screen.getByText(/Apply unavailable/)).toBeInTheDocument();
    expect(
      screen.getAllByText('UnsupportedTarget (Configuration)').length,
    ).toBeGreaterThanOrEqual(1);
    await user.click(apply);
    expect(deployApply).not.toHaveBeenCalled();
  });

  it('keeps Apply disabled when a pending operation exists', async () => {
    const user = userEvent.setup();
    const status = {
      ...statusWithEffects(),
      pending: { ...fixtureOperation(), phase: 'applying' as const },
    };
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));

    const apply = await screen.findByRole('button', { name: /Apply deployment/ });
    expect(apply).toBeDisabled();
    await user.click(apply);
    expect(deployApply).not.toHaveBeenCalled();
  });

  it('keeps Apply disabled when the review issued no plan ID', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status, { id: null }) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));

    const apply = await screen.findByRole('button', { name: /Apply deployment/ });
    expect(apply).toBeDisabled();
    expect(screen.getByText(/none issued/)).toBeInTheDocument();
    await user.click(apply);
    expect(deployApply).not.toHaveBeenCalled();
  });

  it('keeps Apply disabled when the review has blockers', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({
        ok: true,
        result: reviewFor(status, { blockers: [{ code: 'Busy' }] }),
      }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));

    const apply = await screen.findByRole('button', { name: /Apply deployment/ });
    expect(apply).toBeDisabled();
    expect(screen.getByText(/A review with blockers cannot be applied/)).toBeInTheDocument();
    await user.click(apply);
    expect(deployApply).not.toHaveBeenCalled();
  });

  it('keeps Apply disabled while a status refresh is stale after a valid review', async () => {
    const user = userEvent.setup();
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({ ok: true as const, result: statusWithEffects() })
      .mockResolvedValueOnce({ ok: false as const, error: { code: 'StalePlan' as const } });
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    await renderReady({
      status,
      deployPreview: async () => ({ ok: true, result: reviewFor(statusWithEffects()) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    expect(await screen.findByRole('button', { name: /Apply deployment/ })).toBeEnabled();

    await user.click(screen.getByRole('button', { name: /Refresh status/ }));

    expect(await screen.findByText(/previous authoritative state/)).toBeInTheDocument();
    const apply = screen.getByRole('button', { name: /Apply deployment/ });
    expect(apply).toBeDisabled();
    await user.click(apply);
    expect(deployApply).not.toHaveBeenCalled();
  });

  it('clears the review when the installation root changes', async () => {
    const user = userEvent.setup();
    const current = statusWithEffects();
    const moved = {
      ...current,
      installation: { id: '9007199254740994', label: 'Other installation' },
    };
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({ ok: true as const, result: current })
      .mockResolvedValueOnce({ ok: true as const, result: moved });
    const deployApply = vi.fn(async () => ({ ok: true as const, result: fixtureOperation() }));
    await renderReady({
      status,
      deployPreview: async () => ({ ok: true, result: reviewFor(current) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    expect(await screen.findByRole('button', { name: /Apply deployment/ })).toBeEnabled();

    await user.click(screen.getByRole('button', { name: /Refresh status/ }));

    await waitFor(() => {
      expect(screen.queryByRole('button', { name: /Apply deployment/ })).not.toBeInTheDocument();
    });
    expect(deployApply).not.toHaveBeenCalled();
  });

  it('requires a new review after the profile revision changes', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployPreview = vi.fn(async () => ({
      ok: true as const,
      result: reviewFor(status),
    }));
    const { calls } = await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await screen.findByRole('button', { name: /Apply deployment/ });

    screen.getByRole('listbox').focus();
    await user.keyboard('{Alt>}{ArrowDown}{/Alt}');

    await screen.findByText(/revision ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff/);
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: /Apply deployment/ })).not.toBeInTheDocument();
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await waitFor(() => {
      expect(deployPreview).toHaveBeenLastCalledWith('ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff', 'linux_hardlink', 'assets_only');
    });
    expect(calls.filter((call) => call.command === 'deploy_apply')).toEqual([]);
  });

  it('clears the review and reloads status when Apply reports a stale plan', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployApply = vi.fn(async () => ({
      ok: false as const,
      error: { code: 'StalePlan' as const },
    }));
    const statusCall = vi.fn<WorkspaceTransport['status']>(async () => ({
      ok: true as const,
      result: status,
    }));
    await renderReady({
      status: statusCall,
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    expect(
      await screen.findByText(/Outcome unknown; refreshing authoritative state\./),
    ).toBeInTheDocument();
    expect(screen.getByText(/StalePlan/)).toBeInTheDocument();
    await waitFor(() => expect(statusCall).toHaveBeenCalledTimes(2));
    expect(screen.queryByRole('button', { name: /Apply deployment/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Review deployment/ })).toBeEnabled();
  });

  it('clears the review and keeps Apply absent when the Apply transport faults', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployApply = vi.fn(async () => {
      throw new TransportFault('ipc', 'deploy_apply: request failed');
    });
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    expect(
      await screen.findByText(/Connection lost; authoritative state reloaded\. No write was retried\./),
    ).toBeInTheDocument();
    expect(screen.getByText(/review the deployment again before applying/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Apply deployment/ })).not.toBeInTheDocument();
    expect(deployApply).toHaveBeenCalledTimes(1);
  });

  it('reloads authoritative status and keeps the review-again hint after Apply fails', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const refreshed = {
      ...status,
      pending: { ...fixtureOperation(), phase: 'applying' as const },
    };
    const statusCall = vi.fn<WorkspaceTransport['status']>();
    statusCall
      .mockResolvedValueOnce({ ok: true as const, result: status })
      .mockResolvedValueOnce({ ok: true as const, result: refreshed });
    const deployApply = vi.fn(async () => ({
      ok: false as const,
      error: { code: 'RecoveryConflict' as const },
    }));
    await renderReady({
      status: statusCall,
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    expect(
      await screen.findByText(/Outcome unknown; refreshing authoritative state\./),
    ).toBeInTheDocument();
    expect(screen.getByText(/review the deployment again before applying/)).toBeInTheDocument();
    await waitFor(() => expect(statusCall).toHaveBeenCalledTimes(2));
    expect(screen.queryByRole('button', { name: /Apply deployment/ })).not.toBeInTheDocument();
    expect(deployApply).toHaveBeenCalledTimes(1);
  });

  it('reloads authoritative status and operation on a progress gap without retrying', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const statusCalls = vi.fn(async () => ({ ok: true as const, result: status }));
    const applying: Operation = { ...fixtureOperation(), phase: 'applying', blocker: null };
    const deployApply = vi.fn(
      async (
        _planId: string,
        onProgress?: (progress: Progress) => void,
      ) => {
        onProgress?.({ operationId: '9223372036854775803', sequence: '1', phase: 'applying' });
        onProgress?.({ operationId: '9223372036854775803', sequence: '3', phase: 'completed' });
        return { ok: true as const, result: applying };
      },
    );
    const { calls } = await renderReady({
      status: statusCalls,
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    expect(await screen.findByText(/Progress gap/)).toBeInTheDocument();
    expect(
      calls.filter((call) => call.command === 'operation' && call.args?.operationId === '9223372036854775803')
        .length,
    ).toBeGreaterThan(0);
    expect(deployApply).toHaveBeenCalledTimes(1);
    expect(screen.getByText(/Authoritative operation/)).toBeInTheDocument();
    expect(screen.getAllByText(/no write was retried/i).length).toBeGreaterThanOrEqual(1);
    // The dropped sequence caused exactly one extra authoritative load (the
    // initial mount, the gap refresh, the post-write refresh) and no repeated
    // write. A fourth load, a second apply or a restore would be a retry.
    await waitFor(() => expect(statusCalls).toHaveBeenCalledTimes(3));
    expect(deployApply).toHaveBeenCalledTimes(1);
    expect(calls.filter((call) => call.command === 'restore')).toHaveLength(0);
  });

  it('reloads authoritative state on duplicate progress without a second apply', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployApply = vi.fn(
      async (
        _planId: string,
        onProgress?: (progress: Progress) => void,
      ) => {
        onProgress?.({ operationId: '9223372036854775803', sequence: '2', phase: 'applying' });
        onProgress?.({ operationId: '9223372036854775803', sequence: '2', phase: 'applying' });
        return { ok: true as const, result: { ...fixtureOperation(), phase: 'applying' as const } };
      },
    );
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    expect(await screen.findByText(/Progress duplicate/)).toBeInTheDocument();
    expect(deployApply).toHaveBeenCalledTimes(1);
  });

  it('reloads authoritative state when the progress channel faults', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const deployApply = vi.fn(
      async (
        _planId: string,
        _onProgress?: (progress: Progress) => void,
        onFault?: () => void,
      ) => {
        onFault?.();
        return { ok: true as const, result: { ...fixtureOperation(), phase: 'applying' as const } };
      },
    );
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      deployPreview: async () => ({ ok: true, result: reviewFor(status) }),
      deployApply,
    });

    await user.click(screen.getByRole('button', { name: /Review deployment/ }));
    await user.click(await screen.findByRole('button', { name: /Apply deployment/ }));

    expect(await screen.findByText(/Progress fault/)).toBeInTheDocument();
    expect(deployApply).toHaveBeenCalledTimes(1);
  });

  it('reconnect reloads a stale status without claiming reconciliation', async () => {
    const user = userEvent.setup();
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({
        ok: true as const,
        result: { ...fixtureStatus(), pending: null },
      })
      .mockResolvedValue({ ok: true as const, result: fixtureStatus() });
    const recover = vi.fn(async () => ({ ok: true as const, result: null }));
    await renderReady({ status, recover });

    expect(screen.queryByText(/Pending operation/)).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /Reconnect/ }));

    expect(await screen.findByText(/Pending operation/)).toBeInTheDocument();
    expect(screen.getByText('RecoveryConflict')).toBeInTheDocument();
    expect(screen.getByText(/ordinal 2/)).toBeInTheDocument();
    await waitFor(() => expect(status).toHaveBeenCalledTimes(3));
    expect(recover).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/Interrupted work was reconciled/)).not.toBeInTheDocument();
  });

  it('reports an Ok recovery result with a blocker as refused, not reconciled', async () => {
    const user = userEvent.setup();
    const pendingStatus = statusWithEffects();
    const withPending = {
      ...pendingStatus,
      pending: { ...fixtureOperation(), phase: 'applying' as const },
    };
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({ ok: true as const, result: pendingStatus })
      .mockResolvedValue({ ok: true as const, result: withPending });
    const recover = vi.fn(async () => ({
      ok: true as const,
      result: {
        ...fixtureOperation(),
        phase: 'rolling_back' as const,
        blocker: { code: 'RecoveryConflict' as const },
      },
    }));

    await renderReady({ status, recover });
    await user.click(screen.getByRole('button', { name: /Reconnect/ }));

    expect(await screen.findByText('Recovery refused')).toBeInTheDocument();
    expect(screen.getByText('RecoveryConflict')).toBeInTheDocument();
    expect(screen.getByText(/Recovery stopped: RecoveryConflict/)).toBeInTheDocument();
    expect(screen.queryByText(/Interrupted work was reconciled/)).not.toBeInTheDocument();
    expect(recover).toHaveBeenCalledTimes(1);
    // A refused reconciliation keeps the authoritative status; it never
    // pretends the work settled.
    await waitFor(() => expect(status).toHaveBeenCalledTimes(2));
    expect(screen.getByText(/Pending operation/)).toBeInTheDocument();
  });

  it('runs one recovery when the mount effect is double-invoked', async () => {
    const pendingStatus = fixtureStatus();
    const reconciled = { ...fixtureStatus(), pending: null };
    const status = vi
      .fn<WorkspaceTransport['status']>()
      .mockResolvedValueOnce({ ok: true as const, result: pendingStatus })
      .mockResolvedValue({ ok: true as const, result: reconciled });
    const recover = vi.fn(async () => ({
      ok: true as const,
      result: { ...fixtureOperation(), phase: 'completed' as const, blocker: null },
    }));
    const { transport } = createStubTransport({ status, recover });

    render(
      <StrictMode>
        <App transport={transport} />
      </StrictMode>,
    );

    await waitFor(() => expect(recover).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getByText(/Interrupted work was reconciled/)).toBeInTheDocument());
    expect(recover).toHaveBeenCalledTimes(1);
    expect(status).toHaveBeenCalledTimes(2);
  });

  it('reconciles pending work once on the first status load and reloads status', async () => {
    const pendingStatus = fixtureStatus();
    const reconciled = { ...fixtureStatus(), pending: null };
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({ ok: true as const, result: pendingStatus })
      .mockResolvedValue({ ok: true as const, result: reconciled });
    const recover = vi.fn(async () => ({
      ok: true as const,
      result: { ...fixtureOperation(), phase: 'completed' as const, blocker: null },
    }));

    await renderReady({ status, recover });

    await waitFor(() => expect(recover).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(status).toHaveBeenCalledTimes(2));
    expect(screen.queryByText(/Pending operation/)).not.toBeInTheDocument();
    expect(screen.getByText(/Interrupted work was reconciled/)).toBeInTheDocument();
    expect(recover).toHaveBeenCalledTimes(1);
  });

  it('calls recover exactly once on reconnect and reloads authoritative status', async () => {
    const user = userEvent.setup();
    const pendingStatus = statusWithEffects();
    const withPending = {
      ...pendingStatus,
      pending: { ...fixtureOperation(), phase: 'applying' as const },
    };
    const reconciled = { ...pendingStatus, pending: null };
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({ ok: true as const, result: pendingStatus })
      .mockResolvedValueOnce({ ok: true as const, result: withPending })
      .mockResolvedValue({ ok: true as const, result: reconciled });
    const recover = vi.fn(async () => ({
      ok: true as const,
      result: { ...fixtureOperation(), phase: 'rolled_back' as const, blocker: null },
    }));

    await renderReady({ status, recover });
    expect(recover).not.toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: /Reconnect/ }));

    expect(await screen.findByText(/Interrupted work was reconciled/)).toBeInTheDocument();
    expect(recover).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(status).toHaveBeenCalledTimes(3));
    expect(screen.queryByText(/Pending operation/)).not.toBeInTheDocument();
    expect(screen.getByText(/rolled_back/)).toBeInTheDocument();
  });

  it('shows a typed recovery refusal once without looping', async () => {
    const user = userEvent.setup();
    const pendingStatus = statusWithEffects();
    const withPending = {
      ...pendingStatus,
      pending: { ...fixtureOperation(), phase: 'applying' as const },
    };
    const status = vi.fn<WorkspaceTransport['status']>();
    status
      .mockResolvedValueOnce({ ok: true as const, result: pendingStatus })
      .mockResolvedValue({ ok: true as const, result: withPending });
    const recover = vi.fn(async () => ({
      ok: false as const,
      error: { code: 'RecoveryConflict' as const },
    }));

    await renderReady({ status, recover });

    await user.click(screen.getByRole('button', { name: /Reconnect/ }));

    expect(await screen.findByText('Recovery refused')).toBeInTheDocument();
    expect(screen.getByText('RecoveryConflict')).toBeInTheDocument();
    expect(screen.getByText(/Recovery stopped: RecoveryConflict/)).toBeInTheDocument();
    expect(recover).toHaveBeenCalledTimes(1);
    expect(status).toHaveBeenCalledTimes(2);
    expect(screen.getByText(/Pending operation/)).toBeInTheDocument();
  });

  it('does not call recover when status has no pending work', async () => {
    const user = userEvent.setup();
    const status = vi.fn<WorkspaceTransport['status']>(async () => ({
      ok: true,
      result: { ...fixtureStatus(), pending: null },
    }));
    const recover = vi.fn(async () => ({ ok: true as const, result: null }));

    await renderReady({ status, recover });
    await user.click(screen.getByRole('button', { name: /Reconnect/ }));

    await waitFor(() => expect(status).toHaveBeenCalledTimes(2));
    expect(recover).not.toHaveBeenCalled();
  });

  it('shows NoActiveDeployment cleanly and never retries Restore', async () => {
    const user = userEvent.setup();
    const status = { ...statusWithEffects(), activeGenerationId: null };
    const restore = vi.fn(async () => ({ ok: true as const, result: fixtureRestore() }));
    await renderReady({
      status: async () => ({ ok: true, result: status }),
      restore,
    });

    const button = screen.getByRole('button', { name: /Restore deployment/ });
    expect(button).toBeEnabled();
    await user.click(button);

    expect(await screen.findByText('NoActiveDeployment')).toBeInTheDocument();
    expect(screen.getByText(/nothing was restored or changed/i)).toBeInTheDocument();
    expect(restore).toHaveBeenCalledTimes(1);
  });

  it('reloads authoritative status and lets pending disable Restore after it fails', async () => {
    const user = userEvent.setup();
    const status = statusWithEffects();
    const refreshed = {
      ...status,
      pending: { ...fixtureOperation(), phase: 'applying' as const },
    };
    const statusCall = vi.fn<WorkspaceTransport['status']>();
    statusCall
      .mockResolvedValueOnce({ ok: true as const, result: status })
      .mockResolvedValueOnce({ ok: true as const, result: refreshed });
    const restore = vi.fn(async () => ({
      ok: false as const,
      error: { code: 'RecoveryConflict' as const },
    }));
    await renderReady({ status: statusCall, restore });

    const button = screen.getByRole('button', { name: /Restore deployment/ });
    expect(button).toBeEnabled();
    await user.click(button);

    expect(
      await screen.findByText(/Outcome unknown; refreshing authoritative state\./),
    ).toBeInTheDocument();
    expect(screen.getByText(/RecoveryConflict/)).toBeInTheDocument();
    await waitFor(() => expect(statusCall).toHaveBeenCalledTimes(2));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Restore deployment/ })).toBeDisabled();
    });
    expect(restore).toHaveBeenCalledTimes(1);
  });

  it('formats typed blockers without free-form error text', () => {
    expect(describeBlocker({ code: 'InvalidPath', detail: { reason: 'MissingParent' } })).toBe(
      'InvalidPath (MissingParent)',
    );
    expect(describeBlocker({ code: 'LimitExceeded', detail: { kind: 'Entries' } })).toBe(
      'LimitExceeded (Entries)',
    );
    expect(describeBlocker(operationFixture.result.blocker ?? { code: 'Busy' })).toBe(
      'Busy',
    );
    expect(
      describeBlocker({
        code: 'ActiveDeployment',
        message: 'this installation is deployed by another configuration: /catalog',
      }),
    ).toBe('ActiveDeployment: this installation is deployed by another configuration: /catalog');
  });
});
