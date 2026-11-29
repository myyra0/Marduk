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

/// The same recorded row as a later refresh would report it.
function refreshed(row: ListedInstallation): Installation {
  return installationFrom({ ...row, target: { available: true } });
}

function replacementTransport(row: ListedInstallation, calls: [string, Record<string, unknown>?][]) {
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
        currentLabel: row.label,
        destinationLabel: PICKED_LABEL,
        gameKey: row.gameKey,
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
  return transport;
}

function setup(row: ListedInstallation) {
  const calls: [string, Record<string, unknown>?][] = [];
  const api = createTransportApi(replacementTransport(row, calls));
  const state = { current: installationFrom(row) };
  function Harness() {
    return (
      <WorkspaceProvider api={api}>
        <ReconfigureDialog installation={state.current} onClose={() => {}} />
      </WorkspaceProvider>
    );
  }
  const { rerender } = render(<Harness />);
  return { calls, state, rerender: () => rerender(<Harness />) };
}

describe('replacement mode after an availability refresh', () => {
  it('availability_refresh_exits_replace_mode_and_clears_an_unsubmitted_selection', async () => {
    const user = userEvent.setup();
    const unavailable = fixtureInstallations()[1]!;
    const { calls, state, rerender } = setup(unavailable);
    const dialog = await screen.findByRole('dialog', { name: 'Change game location' });
    const owner = within(dialog);
    const reviewButton = () => owner.getByRole('button', { name: 'Review change' });

    await user.click(owner.getByRole('radio', { name: 'Replace moved folder' }));
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    expect(owner.getByText(PICKED_LABEL)).toBeTruthy();
    expect(reviewButton()).toBeEnabled();

    // The same id becomes available before the selection is reviewed. Replace
    // has no visible radio now, so its pending selection must not survive.
    state.current = refreshed(unavailable);
    rerender();

    const path = owner.getByRole('radio', { name: 'Path' });
    await waitFor(() => expect(path).toBeChecked());
    expect(owner.queryByRole('radio', { name: 'Replace moved folder' })).not.toBeInTheDocument();
    expect(owner.queryByText(PICKED_LABEL)).not.toBeInTheDocument();
    expect(reviewButton()).toBeDisabled();
    await user.click(reviewButton());
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(0);
  });

  it('availability_refresh_exits_replace_mode_and_drops_a_pending_review', async () => {
    const user = userEvent.setup();
    const unavailable = fixtureInstallations()[1]!;
    const { calls, state, rerender } = setup(unavailable);
    const dialog = await screen.findByRole('dialog', { name: 'Change game location' });
    const owner = within(dialog);
    const reviewButton = () => owner.getByRole('button', { name: 'Review change' });

    await user.click(owner.getByRole('radio', { name: 'Replace moved folder' }));
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    await user.click(reviewButton());
    expect(await owner.findByRole('region', { name: 'Location change review' })).toBeTruthy();

    state.current = refreshed(unavailable);
    rerender();

    const path = owner.getByRole('radio', { name: 'Path' });
    await waitFor(() => expect(path).toBeChecked());
    expect(owner.queryByRole('radio', { name: 'Replace moved folder' })).not.toBeInTheDocument();
    expect(owner.queryByRole('region', { name: 'Location change review' })).not.toBeInTheDocument();
    expect(reviewButton()).toBeDisabled();
    await user.click(reviewButton());
    expect(calls.filter(([command]) => command === 'game_reconfigure_preview')).toHaveLength(1);
  });

  it('a_completed_replacement_survives_an_availability_refresh', async () => {
    const user = userEvent.setup();
    const unavailable = fixtureInstallations()[1]!;
    const { state, rerender } = setup(unavailable);
    const dialog = await screen.findByRole('dialog', { name: 'Change game location' });
    const owner = within(dialog);
    const reviewButton = () => owner.getByRole('button', { name: 'Review change' });

    await user.click(owner.getByRole('radio', { name: 'Replace moved folder' }));
    await user.click(owner.getByRole('button', { name: 'Choose existing folder' }));
    await waitFor(() => expect(reviewButton()).toBeEnabled());
    await user.click(reviewButton());
    await owner.findByRole('region', { name: 'Location change review' });
    await user.click(owner.getByRole('button', { name: 'Apply location change' }));
    const done = await owner.findByRole('region', { name: 'Location changed' });
    expect(done).toHaveTextContent(PICKED_LABEL);
    expect(done).toHaveTextContent('Replace');

    // The applied replacement moved the row to its new location; the update
    // must not discard the completed Replace result.
    state.current = installationFrom({
      ...unavailable,
      revision: APPLIED_REVISION,
      target: { available: true },
    });
    rerender();

    await waitFor(() =>
      expect(owner.getByRole('radio', { name: 'Path' })).toBeChecked(),
    );
    expect(owner.queryByRole('radio', { name: 'Replace moved folder' })).not.toBeInTheDocument();
    const survived = owner.getByRole('region', { name: 'Location changed' });
    expect(survived).toHaveTextContent(PICKED_LABEL);
    expect(survived).toHaveTextContent('Replace');
  });
});
