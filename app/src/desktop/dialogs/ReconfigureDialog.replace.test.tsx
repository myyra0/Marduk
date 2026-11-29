import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import type { Installation } from '../../data/model';
import { createTransportApi } from '../../data/transportApi';
import { WorkspaceProvider } from '../../data/WorkspaceProvider';
import {
  createStubTransport,
  fixtureInstallations,
  fixtureStatus,
} from '../../test/fixtureTransport';
import type { WorkspaceTransport } from '../../transport/client';
import type {
  ListedInstallation,
  ReconfigureDestination,
  ReconfigurePreview,
  ReconfigureResult,
} from '../../transport/wire';
import { ReconfigureDialog } from './ReconfigureDialog';

const PICKED_HANDLE = '9007199254741021';
const PICKED_LABEL = 'Skyrim SE (new Steam library)';
const APPLIED_REVISION = 'b'.repeat(64);

function installationFrom(row: ListedInstallation): Installation {
  return {
    id: row.id,
    label: row.label,
    path: '',
    source: row.gameKey,
    version: '',
    monogram: 'S',
    detected: row.target.available,
    revision: row.revision,
  };
}

describe('replacement mode after an availability refresh', () => {
  it('availability_refresh_exits_replace_mode_and_clears_the_preview', async () => {
    const user = userEvent.setup();
    const rows = fixtureInstallations();
    const unavailable = rows[1]!;
    const available = rows[0]!;
    const current: Installation = installationFrom(unavailable);
    const calls: [string, Record<string, unknown>?][] = [];
    let planId = '0';
    const planKinds = new Map<string, ReconfigureDestination['kind']>();

    const { transport: base } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    const transport: WorkspaceTransport = {
      ...base,
      async pickInstallation() {
        calls.push(['pick_installation']);
        return { ok: true, result: { selectionId: PICKED_HANDLE, label: PICKED_LABEL } };
      },
      async reconfigurePreview(installationId, at, destination) {
        calls.push(['game_reconfigure_preview', { installationId, at, destination }]);
        planId = String(Number(planId) + 1);
        planKinds.set(planId, destination.kind);
        const preview: ReconfigurePreview = {
          id: planId,
          installationId,
          at,
          kind: destination.kind,
          currentLabel: unavailable.label,
          destinationLabel: PICKED_LABEL,
          gameKey: unavailable.gameKey,
          sourceKept: true,
        };
        return { ok: true, result: preview };
      },
      async reconfigureApply(installationId, id) {
        calls.push(['game_reconfigure_apply', { installationId, planId: id }]);
        const result: ReconfigureResult = {
          installationId,
          at: APPLIED_REVISION,
          kind: planKinds.get(id) ?? 'rebind',
          label: PICKED_LABEL,
          sourceKept: true,
        };
        return { ok: true, result };
      },
    };
    const api = createTransportApi(transport);

    const state = { current };
    function Harness() {
      return (
        <WorkspaceProvider api={api}>
          <ReconfigureDialog installation={state.current} onClose={() => {}} />
        </WorkspaceProvider>
      );
    }
    const { rerender } = render(<Harness />);
    const dialog = await screen.findByRole('dialog', { name: 'Change game location' });
    const owner = within(dialog);
    const reviewButton = () => owner.getByRole('button', { name: 'Review change' });

    const replace = owner.getByRole('radio', { name: 'Replace moved folder' });
    await user.click(replace);
    expect(replace).toBeChecked();
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    await user.click(reviewButton());
    expect(await owner.findByRole('region', { name: 'Location change review' })).toBeTruthy();

    // A refresh makes the recorded row available. Replace has no visible
    // radio now, so the dialog must leave the mode and drop the review.
    state.current = installationFrom(available);
    rerender(<Harness />);

    const path = owner.getByRole('radio', { name: 'Path' });
    await waitFor(() => expect(path).toBeChecked());
    expect(owner.queryByRole('radio', { name: 'Replace moved folder' })).not.toBeInTheDocument();
    expect(owner.queryByRole('region', { name: 'Location change review' })).not.toBeInTheDocument();
    expect(reviewButton()).toBeDisabled();
    await user.click(reviewButton());
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1);

    // Path still works after the reset, and its completed result survives a
    // later refresh.
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    await user.click(reviewButton());
    await owner.findByRole('region', { name: 'Location change review' });
    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    const done = await owner.findByRole('region', { name: 'Location changed' });
    expect(done).toHaveTextContent(PICKED_LABEL);

    state.current = installationFrom({ ...available, revision: APPLIED_REVISION });
    rerender(<Harness />);
    expect(owner.getByRole('region', { name: 'Location changed' })).toHaveTextContent(PICKED_LABEL);
  });
});
