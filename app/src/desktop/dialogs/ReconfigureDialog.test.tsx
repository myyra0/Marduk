import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import {
  createStubTransport,
  fixtureInstallations,
  fixtureLaunchRecord,
  fixtureStatus,
} from '../../test/fixtureTransport';
import type { WorkspaceTransport } from '../../transport/client';
import type {
  CleanupState,
  FolderChoice,
  LaunchState,
  ListedInstallation,
  ReconfigureDestination,
  ReconfigureManifest,
  ReconfigurePreview,
  ReconfigureResult,
  WorkspaceStatus,
} from '../../transport/wire';
import { DesktopApp } from '../DesktopApp';

const SELECTED = fixtureInstallations()[0]!;
const PICKED_HANDLE = '9007199254741021';
const PICKED_LABEL = 'Skyrim Special Edition (picked)';
const RELOCATE_HANDLE = '9007199254741023';
const RELOCATE_LABEL = 'Skyrim SE (moved)';
const APPLIED_REVISION = 'b'.repeat(64);
const RELOCATED_REVISION = 'c'.repeat(64);
const MANIFEST: ReconfigureManifest = {
  files: 42,
  bytes: 1048576,
  sha256: 'a'.repeat(64),
};

/** The picker mints a one-use handle for an absent destination, never a path. */
type RelocateChoice = { selectionId: string; label: string };

/**
 * G02 final status shape: the unsettled launches that block a configuration
 * change, named so the client can offer Discard and Cleanup per launch.
 */
type UnresolvedLaunch = {
  launchId: string;
  launch: LaunchState;
  cleanup: CleanupState;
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
    relocateChoice?: RelocateChoice | null;
    unresolved?: UnresolvedLaunch[];
    cleanupResult?: { launch: LaunchState; cleanup: CleanupState };
    previewErrors?: RefusalCode[];
    previewMessage?: string;
    applyMessage?: string;
    holdPreview?: boolean;
    holdPickCall?: number;
  } = {},
) {
  const user = userEvent.setup();
  let installations: ListedInstallation[] = fixtureInstallations();
  let unresolved = options.unresolved === undefined ? [] : [...options.unresolved];
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const plans = new Map<string, ReconfigureDestination>();
  const previewErrors = options.previewErrors === undefined ? null : [...options.previewErrors];
  const ok = <T,>(result: T) => ({ ok: true as const, result });
  let release: (() => void) | null = null;
  const previewGate =
    options.holdPreview === true
      ? new Promise<void>((resolve) => {
          release = resolve;
        })
      : null;
  let releasePick: (() => void) | null = null;
  const pickGate =
    options.holdPickCall === undefined
      ? null
      : new Promise<void>((resolve) => {
          releasePick = resolve;
        });
  let pickCount = 0;

  const base = createStubTransport({
    async status() {
      return ok({
        ...fixtureStatus(),
        pending: null,
        // The status parser gains this field with the feature; the shape is
        // frozen here so the client can name the work it must clear.
        unresolvedLaunches: unresolved.map((entry) => ({ ...entry })),
      } as WorkspaceStatus);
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
      pickCount += 1;
      if (pickGate !== null && pickCount === options.holdPickCall) {
        await pickGate;
      }
      return ok({ selectionId: PICKED_HANDLE, label: PICKED_LABEL });
    },
    async pickRelocateDestination() {
      calls.push(['pick_relocate_destination', undefined]);
      const choice =
        options.relocateChoice === undefined
          ? { selectionId: RELOCATE_HANDLE, label: RELOCATE_LABEL }
          : options.relocateChoice;
      // Frozen G02 shape: the picker returns a one-use handle, not a path.
      return ok(choice === null ? null : (choice as unknown as FolderChoice));
    },
    async launchDiscard(launchId) {
      calls.push(['launch_discard', { launchId }]);
      unresolved = unresolved.filter((entry) => entry.launchId !== launchId);
      return ok({ launchId, discarded: true });
    },
    async launchList(installationId) {
      calls.push(['launch_list', { installationId }]);
      return ok(unresolved.map((entry) => ({ ...entry })));
    },
    async launchCleanup(launchId) {
      calls.push(['launch_cleanup', { launchId }]);
      const record = fixtureLaunchRecord();
      return ok({
        ...record,
        launchId,
        launch: { ...record.launch, state: options.cleanupResult?.launch ?? 'exited' },
        cleanup: { state: options.cleanupResult?.cleanup ?? 'complete' },
      });
    },
    async reconfigurePreview(installationId, at, destination) {
      calls.push(['game_reconfigure_preview', { installationId, at, destination }]);
      if (previewGate !== null) {
        await previewGate;
      }
      const refusalCode =
        previewErrors !== null ? previewErrors.shift() : options.previewError;
      if (refusalCode !== undefined) {
        const refusal = REFUSALS[refusalCode];
        const message = options.previewMessage ?? refusal.message;
        return {
          ok: false,
          error: {
            code: refusalCode,
            ...(message === undefined ? {} : { message }),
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
        const message = options.applyMessage ?? refusal.message;
        return {
          ok: false,
          error: {
            code: options.applyError,
            ...(message === undefined ? {} : { message }),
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
    releasePick: () => {
      releasePick?.();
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
        destination: { kind: 'relocate', selectionId: RELOCATE_HANDLE },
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
    const { user, dialog, calls } = await renderReconfigure({ relocateChoice: null });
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

  it('shows the Steam remedy alongside a message-bearing preview refusal', async () => {
    const reason =
      'the destination root is not an exact owner-only 0700 directory (found 0300); the filesystem or umask does not preserve the relocation permissions';
    const { user, dialog } = await renderReconfigure({
      previewError: 'UnsupportedTarget',
      previewMessage: reason,
    });
    const owner = within(dialog);
    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('UnsupportedTarget');
    expect(alert).toHaveTextContent(reason);
    expect(alert).toHaveTextContent(/Steam/i);
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
  });

  it('shows the applied destination-permission refusal instead of the Steam remedy', async () => {
    const reason =
      'the destination root is not an exact owner-only 0700 directory (found 0300); the filesystem or umask does not preserve the relocation permissions';
    const { user, dialog, calls } = await renderReconfigure({
      applyError: 'UnsupportedTarget',
      applyMessage: reason,
    });
    const owner = within(dialog);
    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    await user.click(owner.getByRole('button', { name: 'Apply location change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('UnsupportedTarget');
    expect(alert).toHaveTextContent(reason);
    expect(alert).not.toHaveTextContent(/Steam/i);
    expect(review()).not.toBeInTheDocument();
    expect(owner.queryByRole('button', { name: 'Apply location change' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toHaveLength(1);
  });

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

  it('rebind_picker_handle_is_cleared_after_review', async () => {
    const { user, dialog, calls } = await renderReconfigure();
    const owner = within(dialog);

    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() =>
      expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(1),
    );
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    // The review consumed the one-use handle: the renderer must not replay it.
    expect(owner.getByRole('button', { name: 'Review change' })).toBeDisabled();
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1);

    // The already-issued plan stays applicable after the handle is cleared.
    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    await waitFor(() =>
      expect(calls).toContainEqual([
        'game_reconfigure_apply',
        { installationId: SELECTED.id, planId: '71' },
      ]),
    );
    await owner.findByRole('region', { name: /location changed/i });
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1);

    // Another review needs a fresh picker handle.
    expect(owner.getByRole('button', { name: 'Review change' })).toBeDisabled();
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() =>
      expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(2),
    );
    await waitFor(() =>
      expect(owner.getByRole('button', { name: 'Review change' })).toBeEnabled(),
    );
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1);
  });

  it('relocate_review_sends_a_selection_handle_not_a_raw_path', async () => {
    const { user, dialog, calls } = await renderReconfigure();
    const owner = within(dialog);

    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await waitFor(() =>
      expect(calls).toContainEqual(['pick_relocate_destination', undefined]),
    );
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    expect(calls).toContainEqual([
      'game_reconfigure_preview',
      {
        installationId: SELECTED.id,
        at: SELECTED.revision,
        destination: { kind: 'relocate', selectionId: RELOCATE_HANDLE },
      },
    ]);
    const sent = calls.find(([command]) => command === 'game_reconfigure_preview')?.[1];
    const destination = sent?.destination as Record<string, unknown> | undefined;
    expect(destination).not.toHaveProperty('gameDir');
    expect(destination).not.toHaveProperty('path');
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);
  });

  it('unresolved_launch_is_listed_with_safe_actions', async () => {
    const { user, dialog, calls } = await renderReconfigure({
      previewError: 'Busy',
      unresolved: [
        { launchId: '31', launch: 'prepared', cleanup: 'pending' },
        { launchId: '32', launch: 'running', cleanup: 'pending' },
      ],
    });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('Busy');
    expect(alert).toHaveTextContent('31');
    expect(alert).toHaveTextContent('32');
    const discard = within(alert).getByRole('button', { name: 'Discard launch 31' });
    const cleanup = within(alert).getByRole('button', { name: /clean ?up launch 32/i });
    expect(calls.filter(([command]) => command === 'game_reconfigure_apply')).toEqual([]);

    // Discard routes to the typed launch command and clears only that launch.
    await user.click(discard);
    await waitFor(() =>
      expect(calls).toContainEqual(['launch_discard', { launchId: '31' }]),
    );
    await waitFor(() => {
      const current = owner.getByRole('alert');
      expect(within(current).queryByText('31')).not.toBeInTheDocument();
      expect(current).toHaveTextContent('32');
    });

    await user.click(cleanup);
    await waitFor(() =>
      expect(calls).toContainEqual(['launch_cleanup', { launchId: '32' }]),
    );
    await waitFor(() =>
      expect(within(owner.getByRole('alert')).queryByText('32')).not.toBeInTheDocument(),
    );
  });

  it('nonterminal_cleanup_keeps_the_launch_visible', async () => {
    const { user, dialog, calls } = await renderReconfigure({
      previewError: 'Busy',
      unresolved: [{ launchId: '32', launch: 'running', cleanup: 'pending' }],
      cleanupResult: { launch: 'running', cleanup: 'blocked' },
    });
    const owner = within(dialog);
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    await user.click(within(alert).getByRole('button', { name: /clean ?up launch 32/i }));
    await waitFor(() =>
      expect(calls).toContainEqual(['launch_cleanup', { launchId: '32' }]),
    );

    // A cleanup that cannot finish keeps the launch and the retry action; the
    // row shows the state the backend returned, not the stale preview.
    await waitFor(() => {
      const current = owner.getByRole('alert');
      expect(current).toHaveTextContent('32');
      expect(current).toHaveTextContent(/running/);
      expect(current).toHaveTextContent(/blocked/);
      expect(
        within(current).getByRole('button', { name: /clean ?up launch 32/i }),
      ).toBeInTheDocument();
    });
  });

  it('failed_review_consumes_the_picker_handle', async () => {
    const { user, dialog, calls } = await renderReconfigure({
      previewErrors: ['TargetUnavailable'],
    });
    const owner = within(dialog);

    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('TargetUnavailable');
    expect(alert).toHaveTextContent(/different physical installation/i);
    // The refused review consumed the submitted one-use handle.
    expect(owner.getByRole('button', { name: 'Review change' })).toBeDisabled();
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1);

    // A second review needs a fresh pick; the previous handle is never replayed.
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() =>
      expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(2),
    );
    await waitFor(() =>
      expect(owner.getByRole('button', { name: 'Review change' })).toBeEnabled(),
    );
    await user.click(owner.getByRole('button', { name: 'Review change' }));
    await owner.findByRole('region', { name: /location change review/i });

    // The issued plan stays applicable after the handle was cleared.
    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    await waitFor(() =>
      expect(calls).toContainEqual([
        'game_reconfigure_apply',
        { installationId: SELECTED.id, planId: '71' },
      ]),
    );
    await owner.findByRole('region', { name: /location changed/i });
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(2);
  });

  it('busy_review_preserves_the_picker_handle', async () => {
    const { user, dialog, calls } = await renderReconfigure({ previewErrors: ['Busy'] });
    const owner = within(dialog);

    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const alert = await owner.findByRole('alert');
    expect(alert).toHaveTextContent('Busy');
    // The work-state guard refuses before the backend consumes the handle, so
    // the same pick can be reviewed again.
    expect(owner.getByRole('button', { name: 'Review change' })).toBeEnabled();
    await user.click(owner.getByRole('button', { name: 'Review change' }));

    const plan = await owner.findByRole('region', { name: /location change review/i });
    expect(plan).toHaveTextContent(PICKED_LABEL);
    expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(1);
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(2);
  });

  it('switching_modes_clears_both_picker_handles', async () => {
    const { user, dialog, calls } = await renderReconfigure();
    const owner = within(dialog);
    const reviewButton = () => owner.getByRole('button', { name: 'Review change' });

    // A Path handle does not survive leaving and re-entering Path.
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    expect(owner.queryByText(PICKED_LABEL)).not.toBeInTheDocument();
    expect(reviewButton()).toBeDisabled();
    await user.click(owner.getByRole('radio', { name: 'Path' }));
    expect(reviewButton()).toBeDisabled();
    expect(owner.queryByText(PICKED_LABEL)).not.toBeInTheDocument();

    // A fresh pick is required; the old handle is never replayed.
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(2);

    // A Relocate handle is cleared the same way.
    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    await user.click(owner.getByRole('button', { name: 'Choose new location' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    await user.click(owner.getByRole('radio', { name: 'Path' }));
    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    expect(owner.queryByText(RELOCATE_LABEL)).not.toBeInTheDocument();
    expect(reviewButton()).toBeDisabled();
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toEqual([]);
  });

  it('a_picker_result_from_an_earlier_epoch_is_ignored', async () => {
    const { user, dialog, calls, releasePick } = await renderReconfigure({ holdPickCall: 1 });
    const owner = within(dialog);
    const reviewButton = () => owner.getByRole('button', { name: 'Review change' });

    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() =>
      expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(1),
    );

    // The mode changes while the picker is pending; its handle belongs to the
    // abandoned choice and must not become the new selection.
    await user.click(owner.getByRole('radio', { name: 'Relocate' }));
    releasePick();
    await waitFor(() =>
      expect(owner.getByRole('button', { name: 'Choose new location' })).toBeEnabled(),
    );
    await user.click(owner.getByRole('radio', { name: 'Path' }));
    expect(owner.queryByText(PICKED_LABEL)).not.toBeInTheDocument();
    expect(reviewButton()).toBeDisabled();

    // Only a pick issued in the current epoch enables the review.
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    expect(calls.filter(([command]) => command === 'pick_installation')).toHaveLength(2);
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toEqual([]);
  });
});

it('offers replacement only for an unavailable row and submits only the picked, reviewed change', async () => {
  const user = userEvent.setup();
  let installations = fixtureInstallations();
  const unavailable = installations[1]!;
  const destinationLabel = 'Skyrim SE (new Steam library)';
  const planId = '83';
  const calls: [string, Record<string, unknown>?][] = [];
  const { transport: base } = createStubTransport({
    async status() {
      return { ok: true, result: { ...fixtureStatus(), pending: null } };
    },
  });
  const transport: WorkspaceTransport = {
    ...base,
    async listInstallations() {
      return { ok: true, result: installations };
    },
    async pickInstallation() {
      calls.push(['pick_installation']);
      return { ok: true, result: { selectionId: PICKED_HANDLE, label: destinationLabel } };
    },
    async reconfigurePreview(installationId, at, destination) {
      calls.push(['game_reconfigure_preview', { installationId, at, destination }]);
      return {
        ok: true,
        result: {
          id: planId,
          installationId,
          at,
          kind: 'replace',
          currentLabel: unavailable.label,
          destinationLabel,
          gameKey: unavailable.gameKey,
          sourceKept: true,
        },
      };
    },
    async reconfigureApply(installationId, planId) {
      calls.push(['game_reconfigure_apply', { installationId, planId }]);
      installations = installations.map((row) =>
        row.id === installationId
          ? { ...row, label: destinationLabel, revision: APPLIED_REVISION, target: { available: true } }
          : row,
      );
      return {
        ok: true,
        result: {
          installationId,
          at: APPLIED_REVISION,
          kind: 'replace',
          label: destinationLabel,
          sourceKept: true,
        },
      };
    },
  };
  render(<DesktopApp api={createTransportApi(transport)} />);
  await screen.findByRole('option', { name: /Weather overhaul/i });

  async function open(installation: ListedInstallation) {
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('tab', { name: 'Paths' }));
    const row = screen.getByRole('group', { name: `${installation.label} installation` });
    await user.click(within(row).getByRole('button', { name: 'Change location' }));
    return within(await screen.findByRole('dialog', { name: 'Change game location' }));
  }

  const mode = { name: 'Replace moved folder' };
  const reviewButton = { name: 'Review change' };
  const applyButton = { name: 'Apply location change' };
  const availableDialog = await open(SELECTED);
  expect(availableDialog.queryByRole('radio', mode)).not.toBeInTheDocument();
  await user.click(availableDialog.getByRole('button', { name: 'Close' }));

  const owner = await open(unavailable);
  const replace = owner.queryByRole('radio', mode);
  expect(replace).not.toBeNull();
  await user.click(replace!);
  expect(replace).toBeChecked();
  expect(owner.getByRole('region', { name: 'Location change mode' })).toHaveTextContent(
    /nothing (?:is|will be) copied/i,
  );
  expect(owner.getByRole('region', { name: 'Location change mode' })).toHaveTextContent(
    /same Steam game/i,
  );
  expect(owner.getByRole('button', reviewButton)).toBeDisabled();
  expect(owner.queryByRole('button', applyButton)).not.toBeInTheDocument();
  expect(calls).toEqual([]);

  await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
  await waitFor(() => expect(owner.getByRole('button', reviewButton)).toBeEnabled());
  expect(calls).toEqual([['pick_installation']]);
  expect(owner.queryByRole('button', applyButton)).not.toBeInTheDocument();

  await user.click(owner.getByRole('button', reviewButton));
  const reviewed = await owner.findByRole('region', { name: 'Location change review' });
  expect(reviewed).toHaveTextContent(destinationLabel);
  expect(calls).toEqual([
    ['pick_installation'],
    [
      'game_reconfigure_preview',
      {
        installationId: unavailable.id,
        at: unavailable.revision,
        destination: { kind: 'replace', selectionId: PICKED_HANDLE },
      },
    ],
  ]);

  await user.click(owner.getByRole('button', applyButton));
  expect(await owner.findByRole('region', { name: 'Location changed' })).toHaveTextContent(
    destinationLabel,
  );
  expect(calls.slice(2)).toEqual([
    ['game_reconfigure_apply', { installationId: unavailable.id, planId }],
  ]);
});
