import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { WorkspaceApi } from '../../data/api';
import { createDemoApi } from '../../data/demoApi';
import { initialWorkspace } from '../../data/demo';
import type { WorkspaceData } from '../../data/model';
import { WorkspaceRequestError } from '../../data/transportApi';
import { fixtureProfileView } from '../../test/fixtureTransport';
import type {
  PendingProfileTransfer,
  ProfileTransferApplyRequest,
  ProfileTransferOutcome,
} from '../../transport/wire';
import { DesktopApp } from '../DesktopApp';

const RECEIPT: PendingProfileTransfer = {
  sourceProfileId: 'default',
  sourceMemberId: 'ussep',
  sourceRevision:
    '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
  targetProfileId: 'testing',
  targetMemberId: 'ussep-target',
  targetModId: 'ussep',
};

function seeded(): WorkspaceData {
  return { ...initialWorkspace(), pendingTransfers: [RECEIPT] };
}

async function renderProfiles(api: WorkspaceApi) {
  const user = userEvent.setup();
  render(<DesktopApp api={api} />);
  await screen.findByRole('listbox', { name: /mods, low priority to high priority/i });
  await user.click(screen.getByRole('button', { name: 'Active profile' }));
  await user.click(await screen.findByRole('menuitem', { name: 'Manage profiles' }));
  await screen.findByRole('heading', { name: 'Profiles' });
  return user;
}

function apiWith(
  seed: WorkspaceData,
  finish: (action: ProfileTransferApplyRequest['action']) => Promise<ProfileTransferOutcome>,
): { api: WorkspaceApi; finish: ReturnType<typeof vi.fn>; load: ReturnType<typeof vi.fn> } {
  const base = createDemoApi(seed);
  const finishMock = vi.fn(finish);
  const load = vi.fn(async () => seed);
  return {
    api: { ...base, load, profileTransferApply: finishMock },
    finish: finishMock,
    load,
  };
}

describe('pending profile transfers', () => {
  it('lists each receipt with source and target labels', async () => {
    const { api } = apiWith(seeded(), async () => ({
      outcome: 'complete',
      target: fixtureProfileView(),
    }));
    await renderProfiles(api);

    const section = screen.getByRole('region', { name: 'Pending transfers' });
    expect(section).toHaveTextContent('Default → Testing');
    expect(screen.getByRole('button', { name: 'Finish transfer' })).toBeEnabled();
  });

  it('sends the exact finish receipt and refreshes after completion', async () => {
    let completed = false;
    const load = vi.fn(async () =>
      completed ? { ...seeded(), pendingTransfers: [] } : seeded(),
    );
    const finish = vi.fn(async () => {
      completed = true;
      return { outcome: 'complete', target: fixtureProfileView() } as ProfileTransferOutcome;
    });
    const base = createDemoApi(seeded());
    const api: WorkspaceApi = {
      ...base,
      load,
      profileTransferApply: finish,
    };
    const user = await renderProfiles(api);

    await user.click(screen.getByRole('button', { name: 'Finish transfer' }));

    expect(finish).toHaveBeenCalledWith({ kind: 'finish', pending: RECEIPT });
    await waitFor(() =>
      expect(screen.queryByRole('region', { name: 'Pending transfers' })).not.toBeInTheDocument(),
    );
    expect(load.mock.calls.length).toBeGreaterThan(1);
  });

  it('keeps the row when the target committed but the source is still pending', async () => {
    const { api, finish } = apiWith(seeded(), async () => ({
      outcome: 'target_committed_source_pending',
      pending: RECEIPT,
    }));
    const user = await renderProfiles(api);

    await user.click(screen.getByRole('button', { name: 'Finish transfer' }));

    expect(finish).toHaveBeenCalledWith({ kind: 'finish', pending: RECEIPT });
    const section = screen.getByRole('region', { name: 'Pending transfers' });
    expect(section).toHaveTextContent('Default → Testing');
    expect(screen.getByRole('button', { name: 'Finish transfer' })).toBeEnabled();
    expect(screen.queryByText('Finished transfer.')).not.toBeInTheDocument();
  });

  it('shows a typed refusal without claiming success or dropping the row', async () => {
    const { api } = apiWith(seeded(), async () => {
      throw new WorkspaceRequestError(
        'Busy',
        'apply transfer: another operation is already pending',
      );
    });
    const user = await renderProfiles(api);

    await user.click(screen.getByRole('button', { name: 'Finish transfer' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'another operation is already pending',
    );
    expect(screen.getByRole('region', { name: 'Pending transfers' })).toHaveTextContent(
      'Default → Testing',
    );
    expect(screen.queryByText('Finished transfer.')).not.toBeInTheDocument();
  });

  it('disables the receipt while the finish request is in flight', async () => {
    let settle: ((outcome: ProfileTransferOutcome) => void) | undefined;
    const { api } = apiWith(
      seeded(),
      () =>
        new Promise<ProfileTransferOutcome>((resolve) => {
          settle = resolve;
        }),
    );
    const user = await renderProfiles(api);

    await user.click(screen.getByRole('button', { name: 'Finish transfer' }));

    const button = screen.getByRole('button', { name: 'Finishing…' });
    expect(button).toBeDisabled();
    settle!({ outcome: 'target_committed_source_pending', pending: RECEIPT });
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Finish transfer' })).toBeEnabled(),
    );
  });
});
