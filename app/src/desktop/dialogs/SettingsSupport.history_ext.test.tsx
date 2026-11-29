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
 * Export reconciliation extensions: a known pre-write refusal keeps the honest
 * "nothing was written" wording, and a successful apply settles the visible
 * history row from the reply instead of requiring a second status read.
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
const EXPORT_SHA = 'a'.repeat(64);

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
  planId: PREVIEW.planId,
  snapshotId: SNAPSHOT.snapshotId,
  destination: DESTINATION,
  bytes: SNAPSHOT_TEXT.length,
  sha256: EXPORT_SHA,
  state: 'reviewed',
};

type SupportCall = [command: string, args: unknown];

const ok = <T,>(result: T) => ({ ok: true as const, result });
const refuse = (code: Code) => ({
  ok: false as const,
  error: { code },
});

async function renderSupport(options: { applyRefusal?: Code } = {}) {
  const user = userEvent.setup();
  const calls: SupportCall[] = [];
  let entries: SupportExportHistoryEntry[] = [REVIEWED];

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
        entries = entries.map((entry) =>
          entry.planId === planId ? { ...entry, state: 'attempted' } : entry,
        );
        return refuse(options.applyRefusal);
      }
      const exported: SupportExported = {
        planId,
        snapshotId: SNAPSHOT.snapshotId,
        destination: DESTINATION,
        bytes: SNAPSHOT_TEXT.length,
        sha256: EXPORT_SHA,
      };
      entries = entries.map((entry) =>
        entry.planId === planId ? { ...entry, state: 'published' } : entry,
      );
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

async function reviewAndApply(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'Create support snapshot' }));
  await user.click(screen.getByRole('button', { name: 'Export snapshot' }));
  await screen.findByRole('region', { name: 'Export review' });
  await user.click(screen.getByRole('button', { name: 'Apply export' }));
}

describe('support export history extensions', () => {
  it('a_pre_write_refusal_says_nothing_was_written_and_offers_no_uncertain_wording', async () => {
    const { user } = await renderSupport({ applyRefusal: 'TargetCollision' });

    await reviewAndApply(user);

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/nothing was written/i);
    expect(alert).not.toHaveTextContent(/may have been written/i);
    expect(
      within(supportGroup()).getByRole('button', { name: 'Check export status' }),
    ).toBeInTheDocument();
  });

  it('a_successful_apply_updates_the_visible_history_without_another_status_call', async () => {
    const { user, calls } = await renderSupport();

    await user.click(screen.getByRole('button', { name: 'Check export status' }));
    const region = await screen.findByRole('region', { name: 'Export history' });
    expect(region).toHaveTextContent('reviewed');

    await reviewAndApply(user);

    const statusReads = calls.filter(([command]) => command === 'support_exports');
    expect(statusReads).toHaveLength(1);
    const settled = screen.getByRole('region', { name: 'Export history' });
    expect(settled).toHaveTextContent('published');
    expect(settled).not.toHaveTextContent('reviewed');
    expect(within(settled).getAllByRole('listitem')).toHaveLength(1);
    expect(settled).toHaveTextContent(DESTINATION);
    expect(settled).toHaveTextContent(String(REVIEWED.bytes));
    expect(settled).toHaveTextContent(EXPORT_SHA);
  });
});
