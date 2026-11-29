import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import { WorkspaceProvider } from '../../data/WorkspaceProvider';
import { createStubTransport, fixtureGames } from '../../test/fixtureTransport';
import type { WorkspaceTransport } from '../../transport/client';
import type {
  Code,
  SupportExportHistory,
  SupportExportHistoryEntry,
  SupportExportPreview,
  SupportExported,
  SupportSnapshot,
} from '../../transport/wire';
import { SettingsDialog } from './SettingsDialog';

/**
 * Export reconciliation: the bounded in-memory history lists reviewed plans,
 * their state and the exact bytes/SHA the workspace recorded. Checking status
 * takes no argument and reads no file, and an uncertain apply is reported as a
 * write that may have happened.
 */

const DESTINATION = '/home/player/Desktop/marduk-support.txt';
const OTHER_DESTINATION = '/home/player/Desktop/older-support.txt';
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
const EXPORT_SHA = 'a'.repeat(64);
const OTHER_SHA = 'b'.repeat(64);

const SNAPSHOT: SupportSnapshot = {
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

const PREVIEW: SupportExportPreview = {
  planId: '41',
  snapshotId: SNAPSHOT.snapshotId,
  destination: DESTINATION,
  bytes: SNAPSHOT_TEXT.length,
  sha256: EXPORT_SHA,
  replaces: true,
};

const REVIEWED: SupportExportHistoryEntry = {
  planId: '41',
  snapshotId: SNAPSHOT.snapshotId,
  destination: DESTINATION,
  bytes: SNAPSHOT_TEXT.length,
  sha256: EXPORT_SHA,
  state: 'reviewed',
};

const PUBLISHED: SupportExportHistoryEntry = {
  planId: '40',
  snapshotId: SNAPSHOT.snapshotId,
  destination: OTHER_DESTINATION,
  bytes: 128,
  sha256: OTHER_SHA,
  state: 'published',
};

type SupportCall = [command: string, args: unknown];

const ok = <T,>(result: T) => ({ ok: true as const, result });
const refuse = (code: Code) => ({
  ok: false as const,
  error: { code },
});

async function renderSupport(options: {
  entries?: readonly SupportExportHistoryEntry[];
  applyRefusal?: Code;
}) {
  const user = userEvent.setup();
  const calls: SupportCall[] = [];
  let entries: SupportExportHistoryEntry[] = [...(options.entries ?? [])];

  const base = createStubTransport();
  const transport: WorkspaceTransport = {
    ...base.transport,
    async supportSnapshot() {
      calls.push(['support_snapshot', undefined]);
      return ok(SNAPSHOT);
    },
    async pickSupportExportDestination() {
      calls.push(['pick_support_export_destination', undefined]);
      return ok(DESTINATION);
    },
    async supportExportPreview(snapshotId, destination) {
      calls.push(['support_export_preview', { snapshotId, destination }]);
      return ok({ ...PREVIEW, snapshotId, destination });
    },
    async supportExportApply(planId) {
      calls.push(['support_export_apply', { planId }]);
      if (options.applyRefusal !== undefined) {
        const attempted: SupportExportHistoryEntry = {
          ...REVIEWED,
          planId,
          state: 'attempted',
        };
        entries = [attempted, ...entries.filter((entry) => entry.planId !== planId)];
        return refuse(options.applyRefusal);
      }
      const exported: SupportExported = {
        planId,
        snapshotId: SNAPSHOT.snapshotId,
        destination: DESTINATION,
        bytes: SNAPSHOT_TEXT.length,
        sha256: EXPORT_SHA,
      };
      entries = [
        { ...REVIEWED, planId, state: 'published' },
        ...entries.filter((entry) => entry.planId !== planId),
      ];
      return ok(exported);
    },
    async supportExports() {
      calls.push(['support_exports', undefined]);
      const history: SupportExportHistory = { entries };
      return ok(history);
    },
  };

  const api = createTransportApi(transport);
  const data = await api.load();
  render(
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

  return { user, calls };
}

function supportGroup(): HTMLElement {
  return screen.getByRole('group', { name: 'Support' });
}

async function checkStatus(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'Check export status' }));
  return screen.findByRole('region', { name: 'Export history' });
}

describe('support export history', () => {
  it('lists destination, state and bytes/SHA from the no-argument status op', async () => {
    const { user, calls } = await renderSupport({ entries: [REVIEWED, PUBLISHED] });

    expect(screen.queryByRole('region', { name: 'Export history' })).toBeNull();
    const region = await checkStatus(user);

    expect(calls).toEqual([['support_exports', undefined]]);
    expect(within(region).getByText(DESTINATION)).toBeInTheDocument();
    expect(region).toHaveTextContent('reviewed');
    expect(region).toHaveTextContent(String(REVIEWED.bytes));
    expect(region).toHaveTextContent(EXPORT_SHA);
    expect(region).toHaveTextContent(OTHER_DESTINATION);
    expect(region).toHaveTextContent('published');
    expect(region).toHaveTextContent(String(PUBLISHED.bytes));
    expect(region).toHaveTextContent(OTHER_SHA);
    // Newest first, exactly as the workspace returned it.
    expect(region.textContent?.indexOf(DESTINATION)).toBeLessThan(
      region.textContent?.indexOf(OTHER_DESTINATION) ?? -1,
    );
    expect(region.querySelector('input, textarea, a')).toBeNull();
  });

  it('offers the status check after an Apply failure and says a write may have happened', async () => {
    const { user, calls } = await renderSupport({
      entries: [REVIEWED],
      applyRefusal: 'Io',
    });

    await user.click(screen.getByRole('button', { name: 'Create support snapshot' }));
    await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
    await screen.findByRole('region', { name: 'Export review' });
    await user.click(screen.getByRole('button', { name: 'Apply export' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/may have been written/i);
    expect(
      within(supportGroup()).getByRole('button', { name: 'Check export status' }),
    ).toBeInTheDocument();

    const region = await checkStatus(user);
    expect(calls).toEqual([
      ['support_snapshot', undefined],
      ['pick_support_export_destination', undefined],
      ['support_export_preview', { snapshotId: SNAPSHOT.snapshotId, destination: DESTINATION }],
      ['support_export_apply', { planId: PREVIEW.planId }],
      ['support_exports', undefined],
    ]);
    expect(region).toHaveTextContent('attempted');
    expect(region).toHaveTextContent(DESTINATION);
    expect(region).not.toHaveTextContent(/nothing was written/i);
    expect(within(supportGroup()).queryAllByRole('link')).toHaveLength(0);
  });
});
