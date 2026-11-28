import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import {
  createStubTransport,
  fixtureProfileView,
  fixtureStatus,
} from '../../test/fixtureTransport';
import type { WorkspaceTransport } from '../../transport/client';
import {
  parseSaveChangeApplied,
  parseSaveChangePreview,
  parseSaveLocation,
  parseSaveScope,
  SAVE_CLEANUP_REASONS,
  WireFormatError,
  type SaveChange,
  type SaveChangeApplied,
  type SaveEntriesView,
  type SaveEntry,
  type SaveLocation,
  type SaveLocationsView,
  type SaveScope,
} from '../../transport/wire';
import { DesktopApp } from '../DesktopApp';

const profile = fixtureProfileView();
const installationId = profile.profile.installationId;
const profileId = profile.profile.id;
const scope: SaveScope = { installationId, profileId, store: 'steam' };

const native: SaveLocation = {
  id: 'native',
  kind: 'native',
  path: '/home/player/Documents/My Games/Skyrim Special Edition/Saves',
  availability: 'available',
  revision: 'a'.repeat(64),
};
const profileLocation: SaveLocation = {
  id: 'profile',
  kind: 'profile',
  path: '/home/player/.local/share/marduk/profiles/9007199254740995/saves',
  availability: 'available',
  revision: 'b'.repeat(64),
};
const prefix: SaveLocation = {
  id: 'prefix',
  kind: 'prefix',
  path: '/home/player/.steam/steamapps/compatdata/489830/pfx/drive_c/users/steamuser/Documents/My Games/Skyrim Special Edition/Saves',
  availability: 'available',
  revision: 'c'.repeat(64),
};
const manualMissing: SaveLocation = {
  id: 'manual',
  kind: 'manual',
  path: '/home/player/My Saves',
  availability: 'missing',
  revision: '',
};
const saveOne: SaveEntry = {
  relative: 'Save1.ess',
  revision: 'Save1.ess:4096:1700000000000000000',
};
const saveTwo: SaveEntry = {
  relative: 'Save2.skse',
  revision: 'Save2.skse:128:1700000000000000001',
};

async function renderSaves(
  options: {
    locations?: SaveLocation[];
    entries?: SaveEntry[];
    previewError?: 'StalePlan' | 'TargetUnavailable';
    applyError?: 'Io';
    applied?: SaveChangeApplied;
  } = {},
) {
  const user = userEvent.setup();
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const reviews = new Map<string, SaveChange[]>();
  const locations = options.locations ?? [native, profileLocation];
  const entries = options.entries ?? [saveOne, saveTwo];
  const planId = '71';
  let applyAttempts = 0;
  const success = <T,>(result: T) => ({ ok: true as const, result });
  const transport: WorkspaceTransport = {
    ...createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    }).transport,
    async saveLocations(value) {
      calls.push(['save_locations', { scope: value }]);
      return success({ locations } satisfies SaveLocationsView);
    },
    async saveEntries(value, location) {
      calls.push(['save_entries', { scope: value, location }]);
      return success({
        location,
        availability: 'available' as const,
        entries,
      });
    },
    async saveChangePreview(value, changes) {
      calls.push(['save_change_preview', { scope: value, changes: [...changes] }]);
      if (options.previewError !== undefined) {
        return { ok: false, error: { code: options.previewError } };
      }
      reviews.set(planId, [...changes]);
      return success({ installationId, profileId, planId, changes: [...changes] });
    },
    async saveChangeApply(value, appliedPlanId) {
      calls.push(['save_change_apply', { installationId: value, planId: appliedPlanId }]);
      applyAttempts += 1;
      if (options.applyError !== undefined && applyAttempts === 1) {
        return { ok: false, error: { code: options.applyError } };
      }
      const reviewed = reviews.get(appliedPlanId) ?? [];
      return success(
        options.applied ?? {
          installationId,
          profileId,
          entries: reviewed.map((change) => ({
            kind: change.kind,
            source: change.source,
            ...(change.destination === undefined
              ? {}
              : { destination: change.destination }),
            status: 'applied' as const,
          })),
        } satisfies SaveChangeApplied,
      );
    },
  };
  render(<DesktopApp api={createTransportApi(transport)} />);
  await screen.findByRole('option', { name: /Weather overhaul/i });
  await user.click(screen.getByRole('button', { name: 'Saves' }));
  await screen.findByRole('heading', { name: 'Saves' });
  return { user, calls, planId, scope };
}

const locationRegion = () => screen.getByRole('region', { name: 'Save locations' });

async function chooseLocation(user: ReturnType<typeof userEvent.setup>, name: RegExp) {
  await user.click(within(locationRegion()).getByRole('button', { name }));
}

describe('desktop save inspection and local actions', () => {
  it('loads the selected scope and reports a missing root without offering to create it', async () => {
    const { user, calls } = await renderSaves({
      locations: [native, profileLocation, manualMissing],
    });

    expect(calls).toContainEqual(['save_locations', { scope }]);
    const region = await screen.findByRole('region', { name: 'Save locations' });
    const nativeRow = within(region).getByRole('button', { name: /native/i });
    expect(nativeRow).toHaveTextContent(native.path);
    expect(nativeRow).toHaveTextContent(/available/i);
    const missingRow = within(region).getByRole('button', { name: /manual/i });
    expect(missingRow).toHaveTextContent(/missing/i);

    expect(screen.queryByRole('button', { name: /create/i })).not.toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'Copy' })).toBeDisabled();
    expect(screen.getByRole('radio', { name: 'Move' })).toBeDisabled();
    expect(screen.getByRole('radio', { name: 'Remove' })).toBeDisabled();
    expect(calls.some(([command]) => command === 'save_entries')).toBe(false);

    await chooseLocation(user, /native/i);
    expect(await screen.findByRole('checkbox', { name: 'Select Save1.ess' })).not.toBeChecked();
    expect(calls).toContainEqual(['save_entries', { scope, location: 'native' }]);
    expect(screen.getByRole('radio', { name: 'Copy' })).toBeEnabled();

    await chooseLocation(user, /manual/i);
    expect(
      await screen.findByText(/this save location is missing; nothing was read or created\./i),
    ).toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'save_entries')).toEqual([
      ['save_entries', { scope, location: 'native' }],
    ]);
    expect(screen.getByRole('radio', { name: 'Copy' })).toBeDisabled();

    await user.selectOptions(screen.getByRole('combobox', { name: 'Store' }), 'gog');
    await waitFor(() => {
      expect(calls).toContainEqual([
        'save_locations',
        { scope: { ...scope, store: 'gog' } },
      ]);
    });
    expect(calls.some(([command]) => command === 'save_change_preview')).toBe(false);
  });

  it('reviews exact source and destination identity before applying a typed copy', async () => {
    const { user, calls, planId } = await renderSaves();
    await chooseLocation(user, /native/i);
    await user.click(await screen.findByRole('checkbox', { name: 'Select Save1.ess' }));
    expect(calls.some(([command]) => command === 'save_change_preview')).toBe(false);
    expect(screen.queryByRole('button', { name: 'Apply save change' })).not.toBeInTheDocument();

    await user.click(screen.getByRole('radio', { name: 'Copy' }));
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Destination location' }),
      'profile',
    );
    await user.click(screen.getByRole('button', { name: 'Review copy' }));

    const changes: SaveChange[] = [
      {
        kind: 'copy',
        source: {
          location: 'native',
          relative: saveOne.relative,
          revision: saveOne.revision,
        },
        destination: 'profile',
      },
    ];
    expect(calls).toContainEqual(['save_change_preview', { scope, changes }]);
    const review = await screen.findByRole('region', { name: 'Save change review' });
    expect(review).toHaveTextContent(native.path);
    expect(review).toHaveTextContent(native.revision);
    expect(review).toHaveTextContent(profileLocation.path);
    expect(review).toHaveTextContent(profileLocation.revision);
    expect(review).toHaveTextContent(saveOne.relative);
    expect(review).toHaveTextContent(saveOne.revision);
    expect(calls.some(([command]) => command === 'save_change_apply')).toBe(false);

    await user.click(screen.getByRole('button', { name: 'Apply save change' }));
    expect(calls).toContainEqual([
      'save_change_apply',
      { installationId, planId },
    ]);
    const result = await screen.findByRole('region', { name: 'Save change result' });
    expect(result).toHaveTextContent(/Save1\.ess.*Applied/);
  });

  it('keeps a partial Move visible as pending cleanup without another copy', async () => {
    const source = {
      location: 'native',
      relative: saveOne.relative,
      revision: saveOne.revision,
    };
    const { user, calls, planId } = await renderSaves({
      locations: [native, prefix],
      applied: {
        installationId,
        profileId,
        entries: [
          {
            kind: 'move',
            source,
            destination: 'prefix',
            status: 'cleanup_pending',
            reason: 'source_changed',
          },
        ],
      },
    });
    await chooseLocation(user, /native/i);
    await user.click(await screen.findByRole('checkbox', { name: 'Select Save1.ess' }));
    await user.click(screen.getByRole('radio', { name: 'Move' }));
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Destination location' }),
      'prefix',
    );
    await user.click(screen.getByRole('button', { name: 'Review move' }));
    await user.click(await screen.findByRole('button', { name: 'Apply save change' }));

    const result = await screen.findByRole('region', { name: 'Save change result' });
    expect(result).toHaveTextContent(/Save1\.ess.*Pending cleanup.*source_changed/);
    expect(calls).toContainEqual(['save_change_apply', { installationId, planId }]);

    await waitFor(() => {
      expect(calls.filter(([command]) => command === 'save_change_preview')).toHaveLength(1);
      expect(calls.filter(([command]) => command === 'save_change_apply')).toHaveLength(1);
    });
    expect(result).toBeInTheDocument();
  });

  it.each(['StalePlan', 'TargetUnavailable'] as const)(
    'shows the typed %s refusal and writes nothing until an explicit refresh',
    async (code) => {
      const { user, calls } = await renderSaves({ previewError: code });
      await chooseLocation(user, /native/i);
      await user.click(await screen.findByRole('checkbox', { name: 'Select Save1.ess' }));
      await user.click(screen.getByRole('radio', { name: 'Copy' }));
      await user.selectOptions(
        screen.getByRole('combobox', { name: 'Destination location' }),
        'profile',
      );
      await user.click(screen.getByRole('button', { name: 'Review copy' }));

      const alert = await screen.findByRole('alert');
      expect(alert).toHaveTextContent(code);
      expect(screen.queryByRole('button', { name: 'Apply save change' })).not.toBeInTheDocument();
      expect(calls.some(([command]) => command === 'save_change_apply')).toBe(false);

      const reads = calls.filter(([command]) => command === 'save_locations').length;
      await user.click(screen.getByRole('button', { name: 'Refresh save locations' }));
      await waitFor(() => {
        expect(calls.filter(([command]) => command === 'save_locations')).toHaveLength(reads + 1);
      });
      expect(calls.some(([command]) => command === 'save_change_apply')).toBe(false);
    },
  );

  it('keeps a failed apply reviewable for retry without claiming nothing was written', async () => {
    const { user, calls, planId } = await renderSaves({ applyError: 'Io' });
    await chooseLocation(user, /native/i);
    await user.click(await screen.findByRole('checkbox', { name: 'Select Save1.ess' }));
    await user.click(screen.getByRole('radio', { name: 'Copy' }));
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Destination location' }),
      'profile',
    );
    await user.click(screen.getByRole('button', { name: 'Review copy' }));
    await screen.findByRole('region', { name: 'Save change review' });

    await user.click(screen.getByRole('button', { name: 'Apply save change' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Io');
    expect(alert).not.toHaveTextContent(/nothing was written/i);
    expect(alert.getAttribute('style') ?? '').toContain('var(--error)');
    expect(screen.getByRole('region', { name: 'Save change review' })).toBeInTheDocument();
    const retry = screen.getByRole('button', { name: 'Apply save change' });
    expect(retry).toBeEnabled();
    expect(screen.queryByRole('region', { name: 'Save change result' })).not.toBeInTheDocument();

    await user.click(retry);
    const result = await screen.findByRole('region', { name: 'Save change result' });
    expect(result).toHaveTextContent(/Save1\.ess.*Applied/);
    expect(calls.filter(([command]) => command === 'save_change_apply')).toEqual([
      ['save_change_apply', { installationId, planId }],
      ['save_change_apply', { installationId, planId }],
    ]);
  });
});

describe('save transport wire', () => {
  it('passes exact camelCase save requests with identities instead of paths', async () => {
    const calls: [string, Record<string, unknown> | undefined][] = [];
    const scopeWithRoots: SaveScope = {
      ...scope,
      store: 'gog',
      nativeDocuments: '/docs',
      prefixDocuments: '/prefix',
      manual: '/manual',
    };
    const change: SaveChange = {
      kind: 'copy',
      source: {
        location: 'native',
        relative: saveOne.relative,
        revision: saveOne.revision,
      },
      destination: 'profile',
    };
    const locationsView: SaveLocationsView = { locations: [native, profileLocation] };
    const entriesView: SaveEntriesView = {
      location: 'native',
      availability: 'available',
      entries: [saveOne],
    };
    const previewView = {
      installationId,
      profileId,
      planId: '81',
      changes: [change],
    };
    const appliedView: SaveChangeApplied = {
      installationId,
      profileId,
      entries: [{ ...change, status: 'applied' }],
    };
    const transport: WorkspaceTransport = {
      ...createStubTransport().transport,
      async saveLocations(value) {
        calls.push(['save_locations', { scope: value }]);
        return { ok: true, result: locationsView };
      },
      async saveEntries(value, location) {
        calls.push(['save_entries', { scope: value, location }]);
        return { ok: true, result: entriesView };
      },
      async saveChangePreview(value, changes) {
        calls.push(['save_change_preview', { scope: value, changes: [...changes] }]);
        return { ok: true, result: previewView };
      },
      async saveChangeApply(value, planId) {
        calls.push(['save_change_apply', { installationId: value, planId }]);
        return { ok: true, result: appliedView };
      },
    };
    const api = createTransportApi(transport);

    expect(await api.saveLocations(scopeWithRoots)).toEqual(locationsView);
    expect(await api.saveEntries(scopeWithRoots, 'native')).toEqual(entriesView);
    expect(await api.saveChangePreview(scopeWithRoots, [change])).toEqual(previewView);
    expect(await api.saveChangeApply(installationId, '81')).toEqual(appliedView);

    expect(calls).toEqual([
      ['save_locations', { scope: scopeWithRoots }],
      ['save_entries', { scope: scopeWithRoots, location: 'native' }],
      ['save_change_preview', { scope: scopeWithRoots, changes: [change] }],
      ['save_change_apply', { installationId, planId: '81' }],
    ]);
    const previewArgs = calls[2]?.[1] ?? {};
    expect(JSON.stringify(previewArgs)).not.toContain(native.path);
    expect(previewArgs).not.toHaveProperty('path');
  });

  it('decodes camelCase DTOs, omits absent roots and rejects unknown tokens', () => {
    const bare = parseSaveScope({ installationId, profileId, store: 'manual' });
    expect(bare).toEqual({ installationId, profileId, store: 'manual' });
    expect('nativeDocuments' in bare).toBe(false);
    expect(parseSaveScope({ ...bare, nativeDocuments: '/docs' })).toHaveProperty(
      'nativeDocuments',
      '/docs',
    );
    expect(() =>
      parseSaveLocation({ ...manualMissing, availability: 'present' }),
    ).toThrow(WireFormatError);

    const change: SaveChange = {
      kind: 'copy',
      source: {
        location: 'native',
        relative: saveOne.relative,
        revision: saveOne.revision,
      },
      destination: 'profile',
    };
    expect(
      parseSaveChangePreview({
        installationId,
        profileId,
        planId: '81',
        changes: [change],
      }).changes,
    ).toEqual([change]);
    expect(
      parseSaveChangeApplied({
        installationId,
        profileId,
        entries: [
          {
            kind: 'move',
            source: change.source,
            destination: 'prefix',
            status: 'cleanup_pending',
            reason: 'source_changed',
          },
        ],
      }).entries[0]?.reason,
    ).toBe('source_changed');
    expect(() =>
      parseSaveChangePreview({
        installationId,
        profileId,
        planId: '81',
        changes: [{ ...change, kind: 'delete' }],
      }),
    ).toThrow(WireFormatError);
    expect(SAVE_CLEANUP_REASONS).toContain('source_changed');
  });
});
