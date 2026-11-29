import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import { WorkspaceProvider } from '../../data/WorkspaceProvider';
import { createStubTransport, fixtureGames } from '../../test/fixtureTransport';
import { TransportFault, type WorkspaceTransport } from '../../transport/client';
import type {
  Code,
  SupportClearResult,
  SupportExported,
  SupportExportPreview,
  SupportSnapshot,
} from '../../transport/wire';
import { SettingsDialog } from './SettingsDialog';

/**
 * The local support oracle: one reviewed snapshot is copied and exported by
 * exact bytes, the destination is chosen only by the native picker, and no
 * remote share control exists.
 */

const DESTINATION = '/home/player/Desktop/marduk-support.txt';
const SNAPSHOT_TEXT = [
  'marduk support snapshot v1',
  'app: 0.1.0',
  'os: linux',
  'arch: x86_64',
  'root: app-data',
  'installations: 1',
  'profiles: 2',
  'mods: 18',
  'enabled-mods: 15',
  'pending: none',
  'unresolved-launches: 0',
  'log: session',
  'log-bytes: 42',
  'log-omitted: 0',
  '--- log ---',
  'deploy ok',
].join('\n');
const ROTATED_TEXT = SNAPSHOT_TEXT.replace('deploy ok', 'restore ok');
const EXPORT_SHA = 'a'.repeat(64);

const SNAPSHOT_ONE: SupportSnapshot = {
  snapshotId: '11',
  text: SNAPSHOT_TEXT,
  bytes: SNAPSHOT_TEXT.length,
  facts: {
    appVersion: '0.1.0',
    os: 'linux',
    arch: 'x86_64',
    rootRole: 'app-data',
    installations: 1,
    profiles: 2,
    mods: 18,
    enabledMods: 15,
    pendingOperation: false,
    unresolvedLaunches: 0,
  },
  log: { source: 'session', tailBytes: 42, omittedBytes: 0, truncated: false },
  redactions: 0,
};

const SNAPSHOT_TWO: SupportSnapshot = {
  ...SNAPSHOT_ONE,
  snapshotId: '12',
  text: ROTATED_TEXT,
  bytes: ROTATED_TEXT.length,
};

const PREVIEW: SupportExportPreview = {
  planId: '41',
  snapshotId: SNAPSHOT_ONE.snapshotId,
  destination: DESTINATION,
  bytes: SNAPSHOT_TEXT.length,
  sha256: EXPORT_SHA,
  replaces: true,
};

type SupportCall = [command: string, args: unknown];

type Refusal = { code: Code; message?: string };

const ok = <T,>(result: T) => ({ ok: true as const, result });
const refuse = (refusal: Refusal) => ({
  ok: false as const,
  error: {
    code: refusal.code,
    ...(refusal.message === undefined ? {} : { message: refusal.message }),
  },
});

async function renderSupport(
  options: {
    snapshots?: SupportSnapshot[];
    destination?: string | null;
    previewRefusal?: Refusal;
    applyRefusal?: Refusal;
    applyFault?: TransportFault;
    clear?: SupportClearResult;
  } = {},
) {
  const user = userEvent.setup();
  const calls: SupportCall[] = [];
  const snapshots = options.snapshots ?? [SNAPSHOT_ONE];
  let created = 0;

  const base = createStubTransport();
  const transport: WorkspaceTransport = {
    ...base.transport,
    async supportSnapshot() {
      calls.push(['support_snapshot', undefined]);
      const next = snapshots[Math.min(created, snapshots.length - 1)]!;
      created += 1;
      return ok(next);
    },
    async pickSupportExportDestination() {
      calls.push(['pick_support_export_destination', undefined]);
      return ok(options.destination === undefined ? DESTINATION : options.destination);
    },
    async supportExportPreview(snapshotId, destination) {
      calls.push(['support_export_preview', { snapshotId, destination }]);
      if (options.previewRefusal !== undefined) {
        return refuse(options.previewRefusal);
      }
      return ok({ ...PREVIEW, snapshotId, destination });
    },
    async supportExportApply(planId) {
      calls.push(['support_export_apply', { planId }]);
      if (options.applyFault !== undefined) {
        throw options.applyFault;
      }
      if (options.applyRefusal !== undefined) {
        return refuse(options.applyRefusal);
      }
      const exported: SupportExported = {
        planId,
        snapshotId: SNAPSHOT_ONE.snapshotId,
        destination: DESTINATION,
        bytes: SNAPSHOT_TEXT.length,
        sha256: EXPORT_SHA,
      };
      return ok(exported);
    },
    async supportClear() {
      calls.push(['support_clear', undefined]);
      return ok(options.clear ?? { removed: 2, retained: 1 });
    },
  };

  const api = createTransportApi(transport);
  const data = await api.load();
  const view = render(
    <WorkspaceProvider api={api}>
      <SettingsDialog
        data={data}
        games={fixtureGames()}
        initialSection="advanced"
        onClose={() => undefined}
        onSetup={() => undefined}
        onReconfigure={() => undefined}
      />
    </WorkspaceProvider>,
  );
  await screen.findByRole('button', { name: 'Create support snapshot' });

  return { user, calls, api, view };
}

function supportGroup(): HTMLElement {
  return screen.getByRole('group', { name: 'Support' });
}

function snapshotRegion(): HTMLElement {
  return screen.getByRole('region', { name: 'Support snapshot' });
}

async function createSnapshot(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'Create support snapshot' }));
  return screen.findByRole('region', { name: 'Support snapshot' });
}

afterEach(() => {
  Reflect.deleteProperty(navigator, 'clipboard');
});

describe('local support section', () => {
  it('keeps one reviewed snapshot through a workspace refresh until a new snapshot is created', async () => {
    const { user, calls, api, view } = await renderSupport({
      snapshots: [SNAPSHOT_ONE, SNAPSHOT_TWO],
    });

    const first = await createSnapshot(user);
    expect(first.textContent).toBe(SNAPSHOT_TEXT);
    expect(calls).toEqual([['support_snapshot', undefined]]);

    // A later log append or workspace refresh must not edit the reviewed bytes.
    const refreshed = await api.load();
    view.rerender(
      <WorkspaceProvider api={api}>
        <SettingsDialog
          data={refreshed}
          games={fixtureGames()}
          initialSection="advanced"
          onClose={() => undefined}
          onSetup={() => undefined}
          onReconfigure={() => undefined}
        />
      </WorkspaceProvider>,
    );
    expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);

    await user.click(screen.getByRole('button', { name: 'Refresh snapshot' }));
    await waitFor(() => expect(snapshotRegion().textContent).toBe(ROTATED_TEXT));
    expect(calls).toEqual([
      ['support_snapshot', undefined],
      ['support_snapshot', undefined],
    ]);
  });

  it('copies exactly the reviewed snapshot text and reports a refused copy without losing it', async () => {
    const writes: string[] = [];
    let refuseCopy = false;
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        async writeText(value: string) {
          if (refuseCopy) {
            throw new Error('clipboard permission denied');
          }
          writes.push(value);
        },
      },
    });

    const { user } = await renderSupport();
    await createSnapshot(user);

    await user.click(screen.getByRole('button', { name: 'Copy snapshot' }));
    expect(writes).toEqual([SNAPSHOT_TEXT]);
    expect(await screen.findByRole('status')).toHaveTextContent(/copied/i);

    refuseCopy = true;
    await user.click(screen.getByRole('button', { name: 'Copy snapshot' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/could not be copied/i);
    expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);
  });

  it('reviews exact export bytes before writing and applies only the reviewed plan', async () => {
    const { user, calls } = await renderSupport();
    await createSnapshot(user);

    expect(calls).toEqual([['support_snapshot', undefined]]);
    const support = supportGroup();
    expect(within(support).queryByRole('textbox')).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
    const review = await screen.findByRole('region', { name: 'Export review' });
    expect(review).toHaveTextContent(DESTINATION);
    expect(review).toHaveTextContent(String(SNAPSHOT_TEXT.length));
    expect(review).toHaveTextContent(EXPORT_SHA);
    expect(review).toHaveTextContent(/replaces the reviewed file/i);
    expect(review).toHaveTextContent(/nothing is written until apply/i);

    expect(calls).toEqual([
      ['support_snapshot', undefined],
      ['pick_support_export_destination', undefined],
      ['support_export_preview', { snapshotId: SNAPSHOT_ONE.snapshotId, destination: DESTINATION }],
    ]);
    expect(calls.filter(([command]) => command === 'support_export_apply')).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: 'Apply export' }));
    await waitFor(() =>
      expect(calls).toContainEqual(['support_export_apply', { planId: PREVIEW.planId }]),
    );
    await waitFor(() =>
      expect(screen.queryByRole('region', { name: 'Export review' })).toBeNull(),
    );
    expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);
  });

  it('keeps the snapshot and explains a stale or unsupported export review', async () => {
    for (const [refusal, remedy] of [
      [{ code: 'StalePlan' } as Refusal, /create a new snapshot/i],
      [{ code: 'UnsupportedTarget' } as Refusal, /choose a regular file/i],
    ] as const) {
      const { user, calls, view } = await renderSupport({
        previewRefusal: refusal,
        snapshots: [SNAPSHOT_ONE],
      });
      await createSnapshot(user);

      await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
      const alert = await screen.findByRole('alert');
      expect(alert).toHaveTextContent(remedy);
      expect(alert).toHaveTextContent(/nothing was written/i);
      expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);
      expect(screen.queryByRole('region', { name: 'Export review' })).toBeNull();
      expect(calls.filter(([command]) => command === 'support_export_apply')).toHaveLength(0);

      view.unmount();
    }
  });

  it('reports a cancelled destination without previewing or writing', async () => {
    const { user, calls } = await renderSupport({ destination: null });
    await createSnapshot(user);

    await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
    expect(await screen.findByRole('status')).toHaveTextContent(/cancelled/i);
    expect(calls).toEqual([
      ['support_snapshot', undefined],
      ['pick_support_export_destination', undefined],
    ]);
    expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);
  });

  it('reports an uncertain export outcome for an Io failure at apply', async () => {
    const { user } = await renderSupport({ applyRefusal: { code: 'Io' } });
    await createSnapshot(user);

    await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
    await screen.findByRole('region', { name: 'Export review' });
    await user.click(screen.getByRole('button', { name: 'Apply export' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/may have been written/i);
    expect(alert).toHaveTextContent(/refresh/i);
    expect(alert).not.toHaveTextContent(/nothing was written/i);
    expect(screen.queryByRole('region', { name: 'Export review' })).toBeNull();
  });

  it('undecodable_apply_reply_reports_an_uncertain_export', async () => {
    const { user, calls } = await renderSupport({
      applyFault: new TransportFault(
        'invalid-response',
        'support_export_apply: refused an invalid response',
      ),
    });
    await createSnapshot(user);

    await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
    await screen.findByRole('region', { name: 'Export review' });
    await user.click(screen.getByRole('button', { name: 'Apply export' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/may have been written/i);
    expect(alert).toHaveTextContent(/refresh the destination/i);
    expect(alert).not.toHaveTextContent(/nothing was written/i);
    expect(calls.filter(([command]) => command === 'support_export_apply')).toHaveLength(1);
    expect(screen.queryByRole('region', { name: 'Export review' })).toBeNull();
    expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);
  });

  it('drops a stale export plan, keeps the snapshot, and asks for a new review', async () => {
    const { user, calls } = await renderSupport({ applyRefusal: { code: 'StalePlan' } });
    await createSnapshot(user);

    await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
    await screen.findByRole('region', { name: 'Export review' });
    await user.click(screen.getByRole('button', { name: 'Apply export' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(/create a new snapshot/i);
    expect(screen.queryByRole('region', { name: 'Export review' })).toBeNull();
    expect(snapshotRegion().textContent).toBe(SNAPSHOT_TEXT);
    expect(calls.filter(([command]) => command === 'support_export_apply')).toHaveLength(1);
  });

  it('clears old logs, reports removed and retained counts, and never claims to remove the active log', async () => {
    const { user, calls } = await renderSupport();

    await user.click(screen.getByRole('button', { name: 'Clear old logs' }));
    expect(calls).toEqual([['support_clear', undefined]]);

    const status = await screen.findByRole('status');
    expect(status).toHaveTextContent('Removed 2 old logs');
    expect(status).toHaveTextContent('retained 1 owned log');
    expect(status).toHaveTextContent(/active log is never removed/i);
    expect(status).not.toHaveTextContent(/active (session )?log was removed/i);
  });

  it('offers no remote share, upload, paste or destination text control', async () => {
    await renderSupport();
    const support = supportGroup();

    expect(
      within(support).queryByRole('button', { name: /share|upload|paste|send|publish/i }),
    ).toBeNull();
    expect(within(support).queryByRole('textbox')).toBeNull();
    expect(within(support).queryAllByRole('link')).toHaveLength(0);
  });
});
