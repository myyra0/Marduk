import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import {
  createStubTransport,
  fixtureInstallations,
  fixtureStatus,
} from '../../test/fixtureTransport';
import type { WorkspaceTransport } from '../../transport/client';
import type {
  ListedInstallation,
  ReconfigureDestination,
  ReconfigureManifest,
  ReconfigurePreview,
  ReconfigureResult,
} from '../../transport/wire';
import { DesktopApp } from '../DesktopApp';

const SELECTED = fixtureInstallations()[0]!;
const PICKED_HANDLE = '9007199254741021';
const PICKED_LABEL = 'Skyrim Special Edition (picked)';
const RELOCATE_PATH = '/games/Skyrim SE moved';
const RELOCATE_LABEL = 'Skyrim SE (moved)';
const APPLIED_REVISION = 'b'.repeat(64);
const RELOCATED_REVISION = 'c'.repeat(64);
const MANIFEST: ReconfigureManifest = {
  files: 42,
  bytes: 1048576,
  sha256: 'a'.repeat(64),
};

type RefusalCode =
  | 'ActiveDeployment'
  | 'Busy'
  | 'StalePlan'
  | 'TargetUnavailable'
  | 'TargetCollision'
  | 'UnsupportedTarget';

const REFUSALS: Record<RefusalCode, { message?: string; remedy: RegExp }> = {
  ActiveDeployment: {
    message: 'this installation has an active deployment; use Recorded Restore, then retry',
    remedy: /Recorded Restore/i,
  },
  Busy: {
    message: 'this installation has an unresolved launch; finish or discard it, then retry',
    remedy: /Recover/i,
  },
  StalePlan: { remedy: /Refresh the review/i },
  TargetUnavailable: { remedy: /different physical installation/i },
  TargetCollision: { remedy: /does not exist yet/i },
  UnsupportedTarget: { remedy: /Steam/i },
};

async function renderReconfigure(
  options: {
    previewError?: RefusalCode;
    applyError?: RefusalCode;
    relocatePath?: string | null;
    holdPreview?: boolean;
  } = {},
) {
  const user = userEvent.setup();
  let installations: ListedInstallation[] = fixtureInstallations();
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const plans = new Map<string, ReconfigureDestination>();
  const ok = <T,>(result: T) => ({ ok: true as const, result });
  let release: (() => void) | null = null;
  const previewGate =
    options.holdPreview === true
      ? new Promise<void>((resolve) => {
          release = resolve;
        })
      : null;

  const base = createStubTransport({
    async status() {
      return ok({ ...fixtureStatus(), pending: null });
    },
  });

  const transport: WorkspaceTransport = {
    ...base.transport,
    async listInstallations() {
      calls.push(['list_installations', undefined]);
      return ok(installations);
    },
    async pickInstallation() {
      calls.push(['pick_installation', undefined]);
      return ok({ selectionId: PICKED_HANDLE, label: PICKED_LABEL });
    },
    async pickRelocateDestination() {
      calls.push(['pick_relocate_destination', undefined]);
      const path = options.relocatePath === undefined ? RELOCATE_PATH : options.relocatePath;
      return ok(path === null ? null : { path });
    },
    async reconfigurePreview(installationId, at, destination) {
      calls.push(['game_reconfigure_preview', { installationId, at, destination }]);
      if (previewGate !== null) {
        await previewGate;
      }
      if (options.previewError !== undefined) {
        const refusal = REFUSALS[options.previewError];
        return {
          ok: false,
          error: {
            code: options.previewError,
            ...(refusal.message === undefined ? {} : { message: refusal.message }),
          },
        };
      }
      const planId = '71';
      plans.set(planId, destination);
      const preview: ReconfigurePreview = {
        id: planId,
        installationId,
        at,
        kind: destination.kind === 'relocate' ? 'relocate' : 'rebind',
        currentLabel: SELECTED.label,
        destinationLabel: destination.kind === 'relocate' ? RELOCATE_LABEL : PICKED_LABEL,
        gameKey: SELECTED.gameKey,
        ...(destination.kind === 'relocate' ? { manifest: MANIFEST } : {}),
        sourceKept: true,
      };
      return ok(preview);
    },
    async reconfigureApply(installationId, planId) {
      calls.push(['game_reconfigure_apply', { installationId, planId }]);
      if (options.applyError !== undefined) {
        const refusal = REFUSALS[options.applyError];
        return {
          ok: false,
          error: {
            code: options.applyError,
            ...(refusal.message === undefined ? {} : { message: refusal.message }),
          },
        };
      }
      const destination = plans.get(planId) ?? { kind: 'rebind', selectionId: PICKED_HANDLE };
      const relocated = destination.kind === 'relocate';
      const result: ReconfigureResult = {
        installationId,
        at: relocated ? RELOCATED_REVISION : APPLIED_REVISION,
        kind: destination.kind,
        label: relocated ? RELOCATE_LABEL : PICKED_LABEL,
        ...(relocated ? { manifest: MANIFEST } : {}),
        sourceKept: true,
      };
      installations = installations.map((entry) =>
        entry.id === installationId
          ? { ...entry, label: result.label, revision: result.at }
          : entry,
      );
      return ok(result);
    },
  };

  render(<DesktopApp api={createTransportApi(transport)} />);
  await screen.findByRole('option', { name: /Weather overhaul/i });
  await user.click(screen.getByRole('button', { name: 'Settings' }));
  await user.click(screen.getByRole('tab', { name: 'Paths' }));
  const row = screen.getByRole('group', { name: `${SELECTED.label} installation` });
  await user.click(within(row).getByRole('button', { name: 'Change location' }));
  const dialog = await screen.findByRole('dialog', { name: 'Change game location' });
  return {
    user,
    dialog,
    row,
    calls,
    releasePreview: () => {
      release?.();
    },
  };
}

const review = () => screen.queryByRole('region', { name: /location change review/i });

describe('installation reconfiguration', () => {
  it('shows the selected binding and keeps Path and Relocate distinct', async () => {
    const { user, dialog, row, calls } = await renderReconfigure();

    expect(row).toHaveTextContent(SELECTED.label);
    expect(row).toHaveTextContent(SELECTED.revision);
    expect(row).toHaveTextContent('Selected');

    const owner = within(dialog);
    const current = within(owner.getByRole('region', { name: 'Current installation' }));
    expect(current.getByText(SELECTED.label)).toBeInTheDocument();
    expect(current.getByText(SELECTED.revision)).toBeInTheDocument();

    const path = owner.getByRole('radio', { name: 'Path' });
    const relocate = owner.getByRole('radio', { name: 'Relocate' });
    expect(path).toBeChecked();
    expect(relocate).not.toBeChecked();
    expect(owner.getByRole('button', { name: 'Choose existing folder' })).toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Choose new location' })).not.toBeInTheDocument();

    await user.click(relocate);
    expect(relocate).toBeChecked();
    expect(owner.getByRole('button', { name: 'Choose new location' })).toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Choose existing folder' })).not.toBeInTheDocument();
    expect(owner.getByText(/does not exist yet/i)).toBeInTheDocument();

    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toEqual([]);
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
  });

  it('reviews the exact rebind destination and applies only the reviewed plan', async () => {
    const { user, dialog, calls } = await renderReconfigure();
    const owner = within(dialog);

    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(calls).toContainEqual(['pick_installation', undefined]));

    expect(owner.getByRole('button', { name: 'Review change' })).toBeEnabled();
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const plan = await owner.findByRole('region', { name: /location change review/i });
    expect(calls).toContainEqual([
      'game_reconfigure_preview',
      {
        installationId: SELECTED.id,
        at: SELECTED.revision,
        destination: { kind: 'rebind', selectionId: PICKED_HANDLE },
      },
    ]);
    const sent = calls.find(([command]) => command === 'game_reconfigure_preview')?.[1];
    expect(sent?.destination).not.toHaveProperty('gameDir');

    expect(plan).toHaveTextContent(SELECTED.label);
    expect(plan).toHaveTextContent(PICKED_LABEL);
    expect(plan).toHaveTextContent(/Path/);
    expect(plan).toHaveTextContent(SELECTED.revision);
    expect(plan).toHaveTextContent(/source kept/i);
    expect(plan).not.toHaveTextContent(/Manifest SHA-256/i);
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);

    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    await waitFor(() =>
      expect(calls).toContainEqual([
        'game_reconfigure_apply',
        { installationId: SELECTED.id, planId: '71' },
      ]),
    );

    const done = await owner.findByRole('region', { name: /location changed/i });
    expect(done).toHaveTextContent(PICKED_LABEL);
    expect(done).toHaveTextContent(APPLIED_REVISION);
    expect(done).toHaveTextContent(/source kept/i);
    expect(review()).not.toBeInTheDocument();
  });

  it('reviews the relocation manifest before applying it', async () => {
    const { user, dialog, calls } = await renderReconfigure();
    const owner = within(dialog);

    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await waitFor(() => expect(calls).toContainEqual(['pick_relocate_destination', undefined]));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const plan = await owner.findByRole('region', { name: /location change review/i });
    expect(calls).toContainEqual([
      'game_reconfigure_preview',
      {
        installationId: SELECTED.id,
        at: SELECTED.revision,
        destination: { kind: 'relocate', gameDir: RELOCATE_PATH },
      },
    ]);
    expect(plan).toHaveTextContent(SELECTED.label);
    expect(plan).toHaveTextContent(RELOCATE_LABEL);
    expect(plan).toHaveTextContent(/Relocate/);
    expect(plan).toHaveTextContent(String(MANIFEST.files));
    expect(plan).toHaveTextContent(String(MANIFEST.bytes));
    expect(plan).toHaveTextContent(MANIFEST.sha256);
    expect(plan).toHaveTextContent(/source kept/i);
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);

    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    await waitFor(() =>
      expect(calls).toContainEqual([
        'game_reconfigure_apply',
        { installationId: SELECTED.id, planId: '71' },
      ]),
    );

    const done = await owner.findByRole('region', { name: /location changed/i });
    expect(done).toHaveTextContent(RELOCATE_LABEL);
    expect(done).toHaveTextContent(RELOCATED_REVISION);
    expect(done).toHaveTextContent(/source kept/i);
  });

  it('refuses a missing destination without guessing one', async () => {
    const { user, dialog, calls } = await renderReconfigure({ relocatePath: null });
    const owner = within(dialog);

    const submit = owner.getByRole('button', { name: 'Review change' });
    expect(submit).toBeDisabled();
    await user.click(submit);
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toEqual([]);

    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    expect(owner.getByText(/does not exist yet/i)).toBeInTheDocument();
    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await waitFor(() => expect(calls).toContainEqual(['pick_relocate_destination', undefined]));

    const relocateSubmit = owner.getByRole('button', { name: 'Review change' });
    expect(relocateSubmit).toBeDisabled();
    await user.click(relocateSubmit);
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toEqual([]);
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
  });

  it('renders the recorded-restore refusal for an active deployment', async () => {
    const { user, dialog, calls } = await renderReconfigure({ previewError: 'ActiveDeployment' });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('ActiveDeployment');
    expect(alert).toHaveTextContent(/Recorded Restore/i);
    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
  });

  it('renders Recover and the unresolved launch for a busy installation', async () => {
    const { user, dialog, calls } = await renderReconfigure({ previewError: 'Busy' });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('Busy');
    expect(alert).toHaveTextContent(/Recover/i);
    expect(alert).toHaveTextContent(/launch/i);
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
  });

  it('refuses a lookalike installation without offering a guessed path', async () => {
    const { user, dialog, calls } = await renderReconfigure({
      previewError: 'TargetUnavailable',
    });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('TargetUnavailable');
    expect(alert).toHaveTextContent(/different physical installation/i);
    expect(alert).toHaveTextContent(/will not guess a path/i);
    expect(owner.queryByRole('button', { name: /use .*folder/i })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
  });

  it.each(['TargetCollision', 'UnsupportedTarget'] as const)(
    'renders the %s refusal without an apply action',
    async (code) => {
      const { user, dialog } = await renderReconfigure({ previewError: code });
      const owner = within(dialog);
      await user.click(owner.getByRole('radio', { name: 'Relocate' }));
      await user.click(owner.getByRole('button', { name: 'Choose new location' }));
      await user.click(owner.getByRole('button', { name: 'Review change' }));

      const alert = await owner.findByRole('alert');
      expect(alert).toHaveTextContent(code);
      expect(alert).toHaveTextContent(REFUSALS[code].remedy);
      expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    },
  );

  it('refuses to apply a stale review and refreshes instead', async () => {
    const { user, dialog, calls } = await renderReconfigure({ previewError: 'StalePlan' });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('StalePlan');
    expect(alert).toHaveTextContent(/Refresh the review/i);
    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);

    const refresh = owner.getByRole('button', { name: 'Refresh review' });
    await user.click(refresh);
    await waitFor(() => expect(owner.queryByRole('alert')).not.toBeInTheDocument());
    expect(owner.getByRole('button', { name: 'Review change' })).toBeEnabled();
  });

  it('drops a review whose plan the backend refuses as stale', async () => {
    const { user, dialog, calls } = await renderReconfigure({ applyError: 'StalePlan' });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('StalePlan');
    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toHaveLength(1);
  });

  it('invalidates a review when the chosen change or destination changes', async () => {
    const { user, dialog, calls } = await renderReconfigure();
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();

    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    const second = await owner.findByRole('region', { name: /location change review/i });
    expect(second).toHaveTextContent(RELOCATE_LABEL);
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
    expect(
      calls.filter(([command]) => command === 'game_reconfigure_preview'),
    ).toHaveLength(2);
  });

  it('an_apply_refusal_other_than_stale_drops_the_review', async () => {
    const { user, dialog, calls } = await renderReconfigure({ applyError: 'TargetCollision' });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    await user.click(owner.getByRole('button', { name: 'Apply location change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('TargetCollision');
    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toHaveLength(1);
  });

  it('a_late_preview_after_a_mode_change_is_ignored', async () => {
    const { user, dialog, calls, releasePreview } = await renderReconfigure({ holdPreview: true });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await waitFor(() =>
      expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1),
    );

    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    releasePreview();
    await waitFor(() =>
      expect(owner.getByRole('button', { name: 'Choose new location' })).toBeEnabled(),
    );

    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    expect(owner.getByRole('button', { name: 'Review change' })).toBeDisabled();
  });
});
