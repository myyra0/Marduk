import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { createDemoApi } from '../data/demoApi';
import { createTransportApi } from '../data/transportApi';
import {
  createStubTransport,
  fixtureInstallations,
  fixtureLaunchIntent,
  fixtureLaunchRecord,
  fixturePluginView,
  fixturePreview,
  fixtureProfileView,
  fixtureProfileViewTesting,
  fixtureSnapshot,
  fixtureStatus,
} from '../test/fixtureTransport';
import { createTauriTransport, type ArchiveDrop, type InvokeFn } from '../transport/client';
import catalog from '../transport/fixtures/games.json';
import type {
  FileIndexView,
  FileMutation,
  GroupPreview,
  GroupPreviewRequest,
  GroupPublished,
  ModlistEdit,
  ModFileOrigin,
  ProfileTransferScope,
  ProfileView,
} from '../transport/wire';
import { DesktopApp } from './DesktopApp';

afterEach(() => window.localStorage.removeItem('marduk.desktop.preferences'));

async function renderWorkspace() {
  render(<DesktopApp api={createDemoApi()} />);
  await screen.findByRole('listbox', { name: /mods, low priority to high priority/i });
}

async function renderTransportWorkspace() {
  const stub = createStubTransport({
    async status() {
      return { ok: true, result: { ...fixtureStatus(), pending: null } };
    },
  });
  render(<DesktopApp api={createTransportApi(stub.transport)} />);
  await screen.findByRole('option', { name: /Weather overhaul/i });
  return stub;
}

it('reviews a picked archive before publishing it', async () => {
  const user = userEvent.setup();
  const status = fixtureStatus();
  const { calls, transport } = createStubTransport({
    async status() {
      return { ok: true, result: { ...status, pending: null, availability: {
        ...status.availability, import: { available: true },
      } } };
    },
  });
  render(<DesktopApp api={createTransportApi(transport)} />);
  await user.click(await screen.findByRole('button', { name: 'Add mod' }));
  await user.click(screen.getByRole('menuitem', { name: 'Import archive' }));
  const dialog = await screen.findByRole('dialog', { name: 'Import archive' });
  await user.type(within(dialog).getByRole('textbox', { name: 'Mod name' }), 'Local textures');
  await user.click(within(dialog).getByRole('button', { name: 'Import archive' }));
  await waitFor(() => expect(calls.some((call) => call.command === 'import_preview')).toBe(true));
  expect(calls.some((call) => call.command === 'import_apply')).toBe(false);
  await user.click(await within(dialog).findByRole('button', { name: 'Apply import' }));
  await waitFor(() => expect(calls.some((call) => call.command === 'import_apply')).toBe(true));
});

it('reviews a dropped archive at the mod row before publishing it', async () => {
  const status = fixtureStatus();
  let drop: ((value: ArchiveDrop) => void) | undefined;
  const { calls, transport } = createStubTransport({
    async status() {
      return { ok: true, result: { ...status, pending: null, availability: {
        ...status.availability, import: { available: true },
      } } };
    },
    async watchArchiveDrop(listener) {
      drop = listener;
      return () => { drop = undefined; };
    },
    nextDroppedArchive: vi.fn()
      .mockResolvedValueOnce({ ok: false, error: { code: 'InvalidPath' } })
      .mockResolvedValueOnce({ ok: true, result: { selectionId: '44', label: 'Archive.tar.gz' } })
      .mockResolvedValueOnce({ ok: true, result: { selectionId: '45', label: 'Broken.zip' } })
      .mockResolvedValueOnce({ ok: true, result: { selectionId: '46', label: 'Later.7z' } })
      .mockResolvedValueOnce({ ok: true, result: null }),
  });
  const importPreview = transport.importPreview;
  transport.importPreview = (selectionId, profileId, at, target) =>
    selectionId === '45'
      ? Promise.resolve({ ok: false, error: { code: 'UnsupportedContainer' } })
      : importPreview(selectionId, profileId, at, target);
  render(<DesktopApp api={createTransportApi(transport)} />);
  const row = await screen.findByRole('option', { name: /Weather overhaul/i });
  const hitTest = document.elementFromPoint;
  document.elementFromPoint = () => row;
  try {
    await waitFor(() => expect(drop).toBeDefined());
    await act(async () => drop?.({ batchId: '19', x: 0, y: 0 }));
    const dialog = await screen.findByRole('dialog', { name: 'Import archive' });
    expect(within(dialog).getByRole('textbox', { name: 'Mod name' })).toHaveValue('Archive');
    const user = userEvent.setup();
    await user.click(within(dialog).getByRole('button', { name: 'Import archive' }));
    const apply = await within(dialog).findByRole('button', { name: 'Apply import' });
    expect(calls.find((call) => call.command === 'import_preview')?.args?.target).toEqual({
      kind: 'append', name: 'Archive', beforeMemberId: '9007199254741001',
    });
    expect(calls.some((call) => call.command === 'import_apply')).toBe(false);
    await user.click(apply);
    await waitFor(() => expect(calls.some((call) => call.command === 'import_apply')).toBe(true));
    const name = await within(dialog).findByRole('textbox', { name: 'Mod name' });
    expect(name).toHaveValue('Broken');
    await user.click(within(dialog).getByRole('button', { name: 'Import archive' }));
    await waitFor(() => expect(name).toHaveValue('Later'));
    await user.click(within(dialog).getByRole('button', { name: 'Import archive' }));
    await within(dialog).findByRole('button', { name: 'Apply import' });
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Import archive' })).not.toBeInTheDocument());
    expect(calls.filter((call) => call.command === 'import_apply')).toHaveLength(1);
    expect(calls.filter((call) => call.command === 'import_discard')).toHaveLength(1);
    expect(calls.filter((call) => call.command === 'archive_drop_cancel')).toHaveLength(1);
  } finally {
    document.elementFromPoint = hitTest;
  }
});

it('accepts a native drop through the existing listener after filtering the mod list', async () => {
  const status = fixtureStatus();
  const listeners = new Set<(value: ArchiveDrop) => void>();
  const { transport, calls } = createStubTransport({
    async status() {
      return { ok: true, result: { ...status, pending: null, availability: {
        ...status.availability, import: { available: true },
      } } };
    },
    async watchArchiveDrop(listener) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    async nextDroppedArchive() {
      return { ok: true, result: { selectionId: '44', label: 'Archive.zip' } };
    },
  });
  const user = userEvent.setup();
  render(<DesktopApp api={createTransportApi(transport)} />);
  await screen.findByRole('option', { name: /Weather overhaul/i });
  const listening = [...listeners];
  await user.type(screen.getByRole('textbox', { name: /search mods/i }), 'Weather');
  const hitTest = document.elementFromPoint;
  document.elementFromPoint = () => screen.getByRole('option', { name: /Weather overhaul/i });
  try {
    await act(async () => {
      for (const listener of listening) {
        if (listeners.has(listener)) listener({ batchId: '19', x: 0, y: 0 });
      }
    });
    const dialog = await screen.findByRole('dialog', { name: 'Import archive' });
    await user.click(within(dialog).getByRole('button', { name: 'Import archive' }));
    await within(dialog).findByRole('button', { name: 'Apply import' });
    expect(calls.find((call) => call.command === 'import_preview')?.args?.target).toEqual({
      kind: 'append', name: 'Archive',
    });
  } finally {
    document.elementFromPoint = hitTest;
  }
});

async function renderGroupTransport({
  existing = false,
  deferred = false,
  missing = false,
  failApply = false,
} = {}) {
  const user = userEvent.setup();
  const [a, b] = [fixtureProfileView(), fixtureProfileViewTesting()];
  const first = a.rows.find((row) => row.kind === 'mod')!;
  const second = b.rows.find((row) => row.kind === 'mod')!;
  const group: GroupPublished = {
    profile: { ...b.profile, id: '9007199254741090', name: 'Combined' },
    groupAt: 'b'.repeat(64),
    spec: { members: [a.profile.id, b.profile.id], exclusions: [] },
  };
  const groupView = {
    profile: { ...group.profile, kind: 'group' },
    modlistAt: b.modlistAt,
    rows: [],
  };
  const installationId = a.profile.installationId;
  const calls: Parameters<InvokeFn>[] = [];
  const previews: {
    change: GroupPreviewRequest['change'];
    resolve: (rowName?: string) => void;
  }[] = [];
  let selected = a.profile.id;
  let published = existing;
  const view = (id: unknown) => [a, b, ...(published ? [groupView] : [])]
    .find(({ profile }) => profile.id === id);
  const success = (result: unknown) => ({ ok: true, result });
  const invoke: InvokeFn = async (command, args) => {
    calls.push([command, args]);
    switch (command) {
      case 'status': {
        const status = fixtureStatus();
        return success({
          ...status,
          pending: null,
          profile: {
            ...status.profile!,
            id: selected,
            members: (view(selected)?.rows ?? []).filter((row) => row.kind === 'mod')
              .map((row) => ({
                id: row.memberId, modId: row.modId!, displayName: row.name, enabled: row.enabled!,
              })),
          },
        });
      }
      case 'list_installations':
        return success(fixtureInstallations());
      case 'list_profiles':
        return success([a.profile, b.profile, ...(published ? [groupView.profile] : [])]);
      case 'profile_view':
        return success(view(args?.profileId));
      case 'plugin_view':
        return success(fixturePluginView());
      case 'group_preview': {
        const change = args?.change as GroupPreviewRequest['change'];
        const planId = String(41 + previews.length);
        const spec = change.kind === 'create' ? { members: change.members, exclusions: [] } : group.spec;
        return new Promise((reply) => {
          const resolve = (rowName = 'Stone textures') => {
            const rows: GroupPreview['rows'] = [
              {
                owner: { profileId: a.profile.id, memberId: first.memberId },
                ownerName: a.profile.name, modId: first.modId!, name: rowName, status: 'active' as const,
              },
              {
                owner: { profileId: b.profile.id, memberId: second.memberId },
                ownerName: b.profile.name, modId: second.modId!, name: 'Travel mesh',
                status: missing ? 'missing' as const : 'active' as const,
              },
            ].filter((row) => spec.members.includes(row.owner.profileId));
            reply(success({
              planId,
              spec,
              rows,
              counts: {
                effectiveRows: rows.length, excludedRows: 0,
                missingOwners: rows.filter((row) => row.status === 'missing').length,
              },
              winners: rows.filter((row) => row.status === 'active').map(({ owner }) => ({
                role: 'data',
                path: owner.profileId === a.profile.id ? 'textures/stone.dds' : 'textures/travel.dds',
                owner,
              })),
            } satisfies GroupPreview));
          };
          previews.push({ change, resolve });
          if (!deferred) resolve();
        });
      }
      case 'group_apply':
        if (failApply) {
          return { ok: false, error: { code: 'MissingPrerequisite' } };
        }
        published = true;
        return success({ ...group, profile: groupView.profile });
      case 'select_profile':
        selected = String(args?.profileId);
        return success(view(selected));
      case 'profile_transfer_preview':
        return success({
          installationId, planId: '81', transfer: args?.transfer,
          sourceProfileName: a.profile.name, targetProfileName: b.profile.name,
          sourceModId: first.modId,
        });
      default:
        throw new Error(`Unexpected desktop request: ${command}`);
    }
  };
  render(<DesktopApp api={createTransportApi(createTauriTransport(invoke))} />);
  await screen.findByRole('option', { name: /Weather overhaul/i });
  await user.click(screen.getByRole('button', { name: 'Active profile' }));
  await user.click(screen.getByRole('menuitem', { name: 'Manage profiles' }));
  return { user, a, b, first, group, calls, previews, installationId };
}

const applyGroupButton = () => screen.queryByRole('button', { name: 'Apply group' });

const fileTarget = { role: 'data', path: 'Textures/Stone.dds' } as const;
const fileCommands = [
  'file_index', 'file_map_export', 'file_mutation_preview', 'file_mutation_apply',
] as const;
type FileCommand = (typeof fileCommands)[number];

async function renderFileWorkspace(options: {
  staleAt?: 'preview' | 'apply' | 'export';
  deferPreview?: boolean;
  deferExport?: boolean;
  reviewBoundary?: 'revision' | 'repair' | 'race' | 'exclusion';
  deferFirstIndex?: boolean;
  noDataTab?: boolean;
  indexFault?: 'error' | 'mismatch';
} = {}) {
  const user = userEvent.setup();
  const a = fixtureProfileView();
  const b = fixtureProfileViewTesting();
  const { installationId } = a.profile;
  const [base, weather] = a.rows.filter((row) => row.kind === 'mod');
  weather!.enabled = options.reviewBoundary !== 'revision';
  const testing = b.rows[0]!;
  const testingPatch = {
    ...testing, memberId: '9007199254741091', modId: '9007199254741093', name: 'Testing patch',
  };
  if (options.reviewBoundary === 'race') b.rows.push(testingPatch);
  const origin = (row: typeof base, source: string) => ({
    memberId: row!.memberId, modId: row!.modId!, source,
  });
  const winner = origin(base, fileTarget.path);
  const loser = origin(weather, 'textures/stone.DDS');
  const looseWinner = { kind: 'mod', ...winner };
  const looseLoser = { kind: 'mod', ...loser };
  const [bsa, ba2] = [base, weather].map((row, i) => ({
    kind: 'archive', memberId: row!.memberId, modId: row!.modId!,
    archive: { role: 'data', path: i === 0 ? 'Z-Base.bsa' : 'A-Weather.ba2' },
    entry: i === 0 ? loser.source : winner.source,
  }));
  const packedSingle = {
    kind: 'archive' as const, memberId: winner.memberId, modId: winner.modId,
    archive: { role: 'data' as const, path: 'Z-Base.bsa' }, entry: 'Solo-packed.ini',
  };
  const scope = {
    installationId, profileId: a.profile.id,
    revision: fixtureStatus().profile!.revision, indexId: '1'.repeat(64),
  };
  const scopeB = { ...scope, profileId: b.profile.id, revision: 'b'.repeat(64), indexId: '2'.repeat(64) };
  const freshScope = { ...scope, revision: 'c'.repeat(64), indexId: '3'.repeat(64) };
  const stale = { ok: false, error: { code: 'StalePlan', message: 'The reviewed file index changed' } };
  const calls: [Parameters<InvokeFn>[0] | FileCommand, Record<string, unknown> | undefined][] = [];
  const pending: {
    command: 'file_map_export' | 'file_mutation_apply';
    settle: (result: 'success' | 'failure') => void;
  }[] = [];
  const reviews = new Map<string, { scope: FileIndexView['scope']; changes: FileMutation[] }>();
  let selected = a;
  let changed = false;
  let revision = scope.revision;
  let indexId = scope.indexId;
  let reread = false;
  let excluded = false;
  let cleared = false;
  let finishPreview: (() => void) | undefined;
  let finishExport: ((reply: unknown) => void) | undefined;
  let indexFault = options.indexFault;
  let deferIndex = options.deferFirstIndex;
  let finishIndex: ((result: 'success' | 'failure') => void) | undefined;
  const ok = (result: unknown) => ({ ok: true, result });
  const readFailure = { ok: false, error: { code: 'Io', message: 'The file index could not be read' } };
  const isBlocked = () => options.reviewBoundary === 'repair' && !base!.enabled && !cleared;
  const refusesOverride = {
    ok: false, error: { code: 'StalePlan', message: 'Invalid override for Textures/Stone.dds' },
  };
  const blocked = { target: fileTarget, origin: winner };
  const rereadTarget = { role: 'data', path: 'Scanned-new.ini' } as const;
  function indexed(profileId: unknown): FileIndexView & { excluded?: FileIndexView['invalidRules'] } {
    const isTesting = profileId === b.profile.id;
    const current = isTesting ? scopeB : { ...scope, revision, indexId };
    const singleton = (file: ModFileOrigin, path: string) => ({
      target: { role: 'data' as const, path },
      candidates: [{ ...file, source: path }],
      winner: { ...file, source: path }, warningSuppressed: false,
    });
    if (isTesting) {
      const source = { kind: 'mod' as const, ...origin(testing, 'Testing-only.ini') };
      const patch = { kind: 'mod' as const, ...origin(testingPatch, 'testing-only.INI') };
      return {
        scope: current,
        loose: options.reviewBoundary === 'race'
          ? [{ ...singleton(source, source.source), candidates: [patch, source] }]
          : [singleton(source, source.source)],
        packed: [], requirements: [], invalidRules: [],
      };
    }
    const typedBase = { ...looseWinner, kind: 'mod' as const };
    const typedWeather = { ...looseLoser, kind: 'mod' as const };
    const candidates = a.rows.flatMap((row) => row === base && row.enabled ? [typedBase]
      : row === weather && row.enabled && !excluded ? [typedWeather] : []);
    const currentWinner = options.reviewBoundary === 'revision' || !base!.enabled
      ? candidates[candidates.length - 1]! : typedBase;
    return {
      scope: current,
      loose: [
        { target: fileTarget, candidates, winner: currentWinner, warningSuppressed: false },
        ...(base!.enabled ? [singleton(typedBase, 'Solo-base.ini')] : []),
        ...(reread ? [singleton(typedBase, rereadTarget.path)] : []),
      ],
      packed: options.reviewBoundary === 'race' ? [{
        target: { role: 'data', path: packedSingle.entry },
        candidates: [packedSingle], winner: packedSingle, warningSuppressed: false,
      }] : [],
      requirements: [
        { ownerModId: winner.modId, requiredModId: '9007199254741023', satisfied: false, warning: base!.enabled === true },
        { ownerModId: winner.modId, requiredModId: loser.modId, satisfied: weather!.enabled === true, warning: base!.enabled === true && !weather!.enabled },
      ],
      invalidRules: isBlocked() ? [blocked] : [],
      ...(options.reviewBoundary === 'exclusion' && { excluded: excluded ? [{ target: fileTarget, origin: loser }] : [] }),
    };
  }
  const delay = (command: typeof pending[number]['command'], response: unknown) =>
    new Promise((reply) => pending.push({
      command, settle: (result) => reply(result === 'success' ? response : stale),
    }));
  const invoke = async (command: (typeof calls)[number][0], args?: Record<string, unknown>) => {
    calls.push([command, args]);
    switch (command) {
      case 'status': {
        const status = fixtureStatus();
        return ok({
          ...status, pending: null,
          ...(options.reviewBoundary !== undefined && { activeProfileId: selected.profile.id }),
          ...(options.reviewBoundary === 'repair' && {
            availability: { ...status.availability, deploy: { available: true } },
          }),
          profile: {
            id: selected.profile.id,
            revision: selected === b ? scopeB.revision : changed ? freshScope.revision : revision,
            members: selected.rows.filter((row) => row.kind === 'mod').map((row) => ({
              id: row.memberId, modId: row.modId, displayName: row.name, enabled: row.enabled,
            })),
          },
        });
      }
      case 'list_installations':
        return ok(fixtureInstallations());
      case 'games':
        return ok(catalog.result);
      case 'list_profiles':
        return ok([a.profile, b.profile]);
      case 'profile_view':
        return ok([a, b].find(({ profile }) => profile.id === args?.profileId));
      case 'plugin_view':
        return ok(fixturePluginView());
      case 'select_profile':
        selected = args?.profileId === b.profile.id ? b : a;
        return ok(selected);
      case 'edit_modlist': {
        const edit = args?.edit as ModlistEdit;
        if (edit.kind !== 'set_enabled' || args?.profileId !== a.profile.id) {
          throw new Error('Expected an enable/disable in Default');
        }
        for (const row of a.rows) {
          if (edit.memberIds.includes(row.memberId)) row.enabled = edit.enabled;
        }
        revision = revision === scope.revision ? freshScope.revision : 'e'.repeat(64);
        indexId = indexId === scope.indexId ? freshScope.indexId : '7'.repeat(64);
        a.modlistAt = revision;
        return ok(a);
      }
      case 'order': {
        const ids = args?.memberIds as string[];
        a.rows.sort((left, right) => ids.indexOf(left.memberId) - ids.indexOf(right.memberId));
        revision = 'd'.repeat(64);
        indexId = '5'.repeat(64);
        return ok({ ...fixtureSnapshot(), revision });
      }
      case 'deploy_preview':
        return isBlocked() ? refusesOverride : ok({
          ...fixturePreview(), profileId: selected.profile.id, revision, blockers: [],
        });
      case 'launch_preview':
        return isBlocked() ? refusesOverride : ok(fixtureLaunchIntent());
      case 'launch_apply':
        return ok(fixtureLaunchRecord());
      case 'file_index': {
        if (options.reviewBoundary !== undefined) {
          if (indexFault === 'error') {
            return readFailure;
          }
          const view = indexed(args?.profileId);
          const response = ok(indexFault === 'mismatch'
            ? { ...view, scope: { ...view.scope, profileId: b.profile.id } }
            : view);
          if (deferIndex) {
            deferIndex = false;
            return new Promise((reply) => {
              finishIndex = (result) => reply(result === 'success' ? response : readFailure);
            });
          }
          return response;
        }
        const isTesting = args?.profileId === b.profile.id;
        const single = { kind: 'mod', ...origin(b.rows[0], 'Testing-only.ini') };
        return ok({
          scope: isTesting ? scopeB : changed ? freshScope : scope,
          loose: isTesting || changed ? [{
            target: { role: 'data', path: isTesting ? single.source : 'Weather-only.ini' },
            candidates: [isTesting ? single : { ...looseLoser, source: 'Weather-only.ini' }],
            winner: isTesting ? single : { ...looseLoser, source: 'Weather-only.ini' },
            warningSuppressed: false,
          }] : [{
            target: fileTarget, candidates: [looseWinner, looseLoser],
            // Explicit override: the suffix of candidates and profile order both favor Weather.
            winner: looseWinner, warningSuppressed: false,
          }, {
            target: { role: 'data', path: 'Alpha.ini' },
            candidates: [{ ...looseLoser, source: 'Alpha.ini' }],
            winner: { ...looseLoser, source: 'Alpha.ini' }, warningSuppressed: false,
          }],
          packed: isTesting || changed ? [] : [{
            target: fileTarget, candidates: [bsa, ba2], winner: ba2, warningSuppressed: false,
          }],
          requirements: isTesting || changed ? [] : [
            { ownerModId: winner.modId, requiredModId: '9007199254741023', satisfied: false, warning: true },
            { ownerModId: winner.modId, requiredModId: '9007199254741025', satisfied: false, warning: false },
          ],
          invalidRules: [],
        });
      }
      case 'file_mutation_preview': {
        if (options.staleAt === 'preview') {
          changed = true;
          return stale;
        }
        if (options.reviewBoundary !== undefined) {
          const planId = String(71 + reviews.size);
          const review = { scope: args?.scope as FileIndexView['scope'], changes: args?.changes as FileMutation[] };
          reviews.set(planId, review);
          return ok({ planId, ...review });
        }
        const reviewed = ok({ scope: args?.scope, changes: args?.changes, planId: '71' });
        if (options.deferPreview) return new Promise((reply) => { finishPreview = () => reply(reviewed); });
        return reviewed;
      }
      case 'file_mutation_apply': {
        if (options.reviewBoundary !== undefined) {
          const review = reviews.get(String(args?.planId))!;
          if (options.reviewBoundary === 'race') return delay(command, ok({ scope: review.scope }));
          for (const change of review.changes) {
            if (change.kind === 'set_override' && change.origin === null) cleared = true;
            if (change.kind === 'set_exclusion') excluded = change.excluded;
          }
          indexId = '4'.repeat(64);
          return ok({ scope: indexed(selected.profile.id).scope });
        }
        if (options.staleAt === 'apply') {
          changed = true;
          return stale;
        }
        return ok({ scope });
      }
      case 'file_map_export':
        if (options.reviewBoundary === 'race') return delay(command, ok({ path: '/data/file-map-default.json' }));
        if (isBlocked()) return refusesOverride;
        if (options.deferExport) return new Promise((reply) => { finishExport = reply; });
        if (options.staleAt === 'export') {
          changed = true;
          return stale;
        }
        return ok({ path: '/data/file-map.json' });
      default:
        throw new Error(`Unexpected file workspace request: ${command}`);
    }
  };
  render(<DesktopApp api={createTransportApi(createTauriTransport(invoke))} />);
  await screen.findByRole('option', { name: /Base textures/i });
  if (!options.noDataTab) {
    await user.click(screen.getByRole('tab', { name: 'Data' }));
  }
  return {
    user, calls, scope, scopeB, freshScope, loser, pending, rereadTarget,
    changeDisk: () => { reread = true; indexId = '6'.repeat(64); },
    recoverIndex: () => { indexFault = undefined; },
    deferNextIndex: () => { deferIndex = true; },
    resolveIndex: (result: 'success' | 'failure' = 'success') => {
      if (finishIndex === undefined) throw new Error('No pending file index read');
      const finish = finishIndex;
      finishIndex = undefined;
      finish(result);
    },
    resolvePreview: () => finishPreview!(),
    refuseExport: () => finishExport!(stale),
  };
}

async function draftGroup(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'New group' }));
  await user.type(screen.getByRole('textbox', { name: 'Group name' }), 'Combined');
  await user.click(screen.getByRole('checkbox', { name: 'Default' }));
  await user.click(screen.getByRole('checkbox', { name: 'Testing' }));
}

describe('desktop file workspace', () => {
  it('shares the indexed winner and exact losing source across Data and Conflicts', async () => {
    const { user, calls, scope, loser } = await renderFileWorkspace();
    const data = screen.getByRole('tabpanel', { name: 'Data' });
    const loose = await within(data).findByRole('region', { name: /loose/i });
    expect(loose).toHaveTextContent(fileTarget.path);
    expect(loose).toHaveTextContent(/winner:?\s*Base textures/i);
    const indexCall = ['file_index', { installationId: scope.installationId, profileId: scope.profileId }];
    expect(calls).toContainEqual(indexCall);

    await user.click(screen.getByRole('option', { name: /Base textures/i }));
    await user.click(screen.getByRole('tab', { name: 'Conflicts' }));
    const conflicts = screen.getByRole('tabpanel', { name: 'Conflicts' });
    const winning = await within(conflicts).findByRole('region', { name: /loose/i });
    expect(winning).toHaveTextContent(/winner:?\s*Base textures/i);
    expect(winning).toHaveTextContent(/los(?:er|ing).*Weather overhaul/i);
    expect(winning).toHaveTextContent(loser.source);
    const requirements = within(conflicts).getByRole('region', { name: /requirements/i });
    expect(requirements).toHaveTextContent(/missing required mod\s*9007199254741023\s*warning shown/i);
    expect(requirements).toHaveTextContent(/missing required mod\s*9007199254741025\s*warning suppressed/i);
    expect(calls.filter(([command]) => command === 'file_index')).toEqual([indexCall]);
    expect(calls.some(([command]) => command === 'deploy_preview')).toBe(false);
  });

  it('keeps BSA/BA2 precedence out of the loose winner and sorting out of mutations', async () => {
    const { user, calls } = await renderFileWorkspace();
    const data = screen.getByRole('tabpanel', { name: 'Data' });
    const loose = await within(data).findByRole('region', { name: /loose/i });
    const packed = within(data).getByRole('region', { name: /packed/i });
    expect(loose).toHaveTextContent(/winner:?\s*Base textures/i);
    expect(loose).not.toHaveTextContent(/\.(bsa|ba2)/i);
    expect(packed).toHaveTextContent(fileTarget.path);
    expect(packed).toHaveTextContent(/Z-Base\.bsa.*A-Weather\.ba2/i);
    expect(packed).toHaveTextContent(/winner:?.*A-Weather\.ba2/i);

    expect(loose).toHaveTextContent(/Textures\/Stone\.dds.*Alpha\.ini/s);
    await user.click(within(loose).getByRole('button', { name: /sort.*path/i }));
    expect(loose).toHaveTextContent(/Alpha\.ini.*Textures\/Stone\.dds/s);
    expect(loose).not.toHaveTextContent(/Textures\/Stone\.dds.*Alpha\.ini/s);
    expect(loose).toHaveTextContent(/winner:?\s*Base textures/i);
    expect(calls.some(([command]) =>
      ['order', 'edit_modlist', 'file_mutation_preview', 'file_mutation_apply'].includes(command),
    )).toBe(false);
  });

  it.each([
    ['Use Weather overhaul as winner', { kind: 'set_override' }],
    ['Exclude Weather overhaul file', { kind: 'set_exclusion', excluded: true }],
    ['Suppress conflict warning', {
      kind: 'set_blacklist', rule: 'conflict_warning', matches: 'file', enabled: true,
    }],
  ])('reviews %s before applying the exact file effect', async (label, change) => {
    const { user, calls, scope, loser } = await renderFileWorkspace();
    const data = screen.getByRole('tabpanel', { name: 'Data' });
    await user.click(await within(data).findByRole('button', { name: label }));
    const confirm = await screen.findByRole('button', { name: 'Apply file changes' });
    const changes = [{
      ...change,
      ...(change.kind !== 'set_exclusion' && { target: fileTarget }),
      ...(change.kind !== 'set_blacklist' && { origin: loser }),
    }];
    expect(calls).toContainEqual(['file_mutation_preview', { scope, changes }]);
    expect(calls.some(([command]) => command === 'file_mutation_apply')).toBe(false);
    await user.click(confirm);
    await waitFor(() => {
      const apply = calls.findIndex(([command]) => command === 'file_mutation_apply');
      expect(apply).toBeGreaterThan(-1);
      expect(calls[apply]).toEqual([
        'file_mutation_apply', { installationId: scope.installationId, planId: '71' },
      ]);
      expect(calls.slice(apply + 1)).toContainEqual([
        'file_index', { installationId: scope.installationId, profileId: scope.profileId },
      ]);
    });
    expect(calls.some(([command]) => command === 'order' || command === 'edit_modlist')).toBe(false);
  });

  it.each(['preview', 'apply'] as const)('refreshes a stale %s without retrying the file effect', async (staleAt) => {
    const { user, calls, scope, loser } = await renderFileWorkspace({ staleAt });
    const data = screen.getByRole('tabpanel', { name: 'Data' });
    await user.click(await within(data).findByRole('button', { name: 'Use Weather overhaul as winner' }));
    if (staleAt === 'apply') {
      await user.click(await screen.findByRole('button', { name: 'Apply file changes' }));
    }
    expect(await screen.findByText(/StalePlan|reviewed file index changed/i)).toBeInTheDocument();
    expect(await within(data).findByText('Weather-only.ini', { exact: true })).toBeInTheDocument();
    expect(within(data).queryByText(fileTarget.path, { exact: true })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'file_mutation_preview')).toEqual([[
      'file_mutation_preview', { scope, changes: [{ kind: 'set_override', target: fileTarget, origin: loser }] },
    ]]);
    expect(calls.filter(([command]) => command === 'file_index')).toHaveLength(2);
    expect(calls.filter(([command]) => command === 'file_mutation_apply')).toEqual(staleAt === 'apply'
      ? [['file_mutation_apply', { installationId: scope.installationId, planId: '71' }]]
      : []);
    expect(screen.queryByRole('button', { name: 'Apply file changes' })).not.toBeInTheDocument();
    expect(calls.some(([command]) => ['file_map_export', 'edit_modlist', 'order'].includes(command))).toBe(false);
  });

  it('refreshes a stale export without exporting the new snapshot', async () => {
    const { user, calls, scope } = await renderFileWorkspace({ staleAt: 'export' });
    await user.click(await screen.findByRole('button', { name: /export file map/i }));
    expect(await screen.findByText(/StalePlan|reviewed file index changed/i)).toBeInTheDocument();
    expect(await screen.findByText('Weather-only.ini', { exact: true })).toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'file_map_export')).toEqual([
      ['file_map_export', expect.objectContaining({ scope })],
    ]);
    expect(calls.some(([command]) => command === 'file_mutation_apply')).toBe(false);
  });

  it('redirects a losing-source edit to the exact owner without changing priority or bytes', async () => {
    const { user, calls, loser } = await renderFileWorkspace();
    await user.click(await screen.findByRole('button', { name: /edit.*Weather overhaul/i }));
    const owner = await screen.findByRole('dialog', { name: /Weather overhaul information/i });
    expect(await within(owner).findByRole('tabpanel', { name: 'Files' })).toHaveTextContent(loser.source);
    expect(calls.some(([command]) => [
      'file_mutation_preview', 'file_mutation_apply', 'order', 'edit_modlist',
    ].includes(command))).toBe(false);
  });

  it('does not attach a late file edit review to a different profile', async () => {
    const { user, calls, scope, loser, resolvePreview } = await renderFileWorkspace({ deferPreview: true });
    await user.click(await screen.findByRole('button', { name: 'Exclude Weather overhaul file' }));
    expect(calls.filter(([command]) => command === 'file_mutation_preview')).toEqual([[
      'file_mutation_preview', { scope, changes: [{ kind: 'set_exclusion', origin: loser, excluded: true }] },
    ]]);

    await user.click(screen.getByRole('button', { name: 'Active profile' }));
    await user.click(screen.getByRole('menuitem', { name: /Testing.*mods/i }));
    await screen.findByRole('option', { name: /Testing texture pack/i });
    await act(async () => resolvePreview());
    expect(screen.getByRole('button', { name: 'Active profile' })).toHaveTextContent('Testing');
    expect(await screen.findByText('Testing-only.ini', { exact: true })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Apply file changes' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'file_mutation_preview')).toHaveLength(1);
    expect(calls.some(([command]) => command === 'file_mutation_apply')).toBe(false);
  });

  it('does not retarget a pending export to the profile picked while the request is open', async () => {
    const { user, calls, scope, scopeB, refuseExport } = await renderFileWorkspace({ deferExport: true });
    await user.click(await screen.findByRole('button', { name: /export file map/i }));
    expect(calls.filter(([command]) => command === 'file_map_export')).toEqual([
      ['file_map_export', expect.objectContaining({ scope })],
    ]);
    await user.click(screen.getByRole('button', { name: 'Active profile' }));
    await user.click(screen.getByRole('menuitem', { name: /Testing.*mods/i }));
    await screen.findByRole('option', { name: /Testing texture pack/i });
    expect(await screen.findByText('Testing-only.ini', { exact: true })).toBeInTheDocument();

    await act(async () => refuseExport());
    expect(await screen.findByText(/StalePlan|reviewed file index changed/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Active profile' })).toHaveTextContent('Testing');
    expect(screen.getByText('Testing-only.ini', { exact: true })).toBeInTheDocument();
    expect(calls).toContainEqual(['file_index', { installationId: scopeB.installationId, profileId: scopeB.profileId }]);
    expect(calls.filter(([command]) => command === 'file_map_export')).toEqual([
      ['file_map_export', expect.objectContaining({ scope })],
    ]);
    expect(calls.some(([command]) => command === 'file_mutation_apply')).toBe(false);
  });
});

describe('file workspace review boundaries', () => {
  const dataPanel = () => screen.getByRole('tabpanel', { name: 'Data' });
  const fileReview = () => within(dataPanel()).getByRole('region', { name: /file change review/i });
  const weatherOption = () => screen.getByRole('option', { name: /Weather overhaul/i });
  const chooseWinner = 'Use Weather overhaul as winner';
  const applyFiles = 'Apply file changes';
  const exportMap = /export file map/i;
  const tab = (name: string) => screen.getByRole('tab', { name });

  it.each(['Data', 'Conflicts'])('index_error_retry_recovers in %s', async (name) => {
    const { user, calls, scope, recoverIndex, deferNextIndex, resolveIndex } = await renderFileWorkspace({
      reviewBoundary: 'race', noDataTab: name === 'Conflicts', indexFault: 'error',
    });
    const panel = within(screen.getByRole('tabpanel', { name }));
    expect(await panel.findByRole('alert')).toHaveTextContent('The file index could not be read');
    const retry = panel.getByRole('button', { name: 'Retry' });
    const before = calls.length;
    recoverIndex();
    deferNextIndex();
    await user.click(retry);
    expect(calls.slice(before)).toEqual([
      ['file_index', { installationId: scope.installationId, profileId: scope.profileId }],
    ]);
    expect(panel.queryByRole('alert')).not.toBeInTheDocument();
    await act(async () => resolveIndex());
    expect(await panel.findByText(fileTarget.path, { exact: true })).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: 'Retry' })).not.toBeInTheDocument();
  });

  it('edit_dialog_state_survives_delayed_reread', async () => {
    const { user, calls, scope, deferNextIndex, resolveIndex, changeDisk, rereadTarget } = await renderFileWorkspace({
      reviewBoundary: 'race',
    });
    const reread = within(dataPanel()).getByRole('button', { name: 'Reread files' });
    await user.click(within(dataPanel()).getByRole('button', { name: 'Edit Weather overhaul' }));
    const getOwner = () => screen.getByRole('dialog', { name: /Weather overhaul information/i });
    const owner = getOwner();
    const conflicts = within(owner).getByRole('tab', { name: 'Conflicts' });
    await user.click(conflicts);
    expect(conflicts).toHaveFocus();
    expect(within(owner).getByRole('tabpanel', { name: 'Conflicts' })).toHaveTextContent(fileTarget.path);

    const readStart = calls.length;
    changeDisk();
    deferNextIndex();
    // Trigger the parent reread without moving focus out of the modal.
    fireEvent.click(reread);
    const expectSameDialog = () => {
      const current = getOwner();
      expect.soft(current === owner, 'dialog was not remounted').toBe(true);
      expect.soft(within(current).getByRole('tab', { name: 'Conflicts' })).toHaveAttribute('aria-selected', 'true');
      expect.soft(document.activeElement === conflicts, 'original Conflicts tab retained focus').toBe(true);
      expect.soft(calls.slice(readStart).filter(([command]) => command === 'file_index')).toEqual([
        ['file_index', { installationId: scope.installationId, profileId: scope.profileId }],
      ]);
    };
    expect(within(dataPanel()).getByText(/reading resolved files/i)).toBeInTheDocument();
    expectSameDialog();
    await act(async () => resolveIndex());
    expect(await within(dataPanel()).findByText(rereadTarget.path, { exact: true })).toBeInTheDocument();
    expectSameDialog();
    expect.soft(within(getOwner()).queryByRole('tabpanel', { name: 'Conflicts' })).toHaveTextContent(fileTarget.path);
  });

  it('invalid_profile_stays_blocked_across_switch', async () => {
    const { user, calls, scope, deferNextIndex, resolveIndex } = await renderFileWorkspace({ reviewBoundary: 'repair' });
    const playButton = () => screen.getByRole('button', { name: 'Play' });
    const tools = () => screen.getByRole('button', { name: 'Tools' });
    const deployDialog = () => screen.queryByRole('dialog', { name: 'Review deployment' });
    const pick = async (name: string) => {
      await user.click(screen.getByRole('button', { name: 'Active profile' }));
      await user.click(screen.getByRole('menuitem', { name: new RegExp(`${name}.*mods`, 'i') }));
      expect(screen.getByRole('button', { name: 'Active profile' })).toHaveTextContent(name);
    };
    const expectBlocked = async (phase: string) => {
      await user.click(tools());
      expect.soft(screen.getByRole('menuitem', { name: 'Deploy' }), phase).toBeDisabled();
      expect.soft(screen.getByRole('menuitem', { name: 'Launch game' }), phase).toBeDisabled();
      expect(screen.getByRole('menuitem', { name: 'Restore deployment' })).toBeEnabled();
      await user.keyboard('{Escape}');
      expect.soft(playButton(), phase).toBeDisabled();

      const before = calls.length;
      for (const modifier of ['Control', 'Meta']) {
        await user.keyboard(`{${modifier}>}d{/${modifier}}`);
        const opened = deployDialog() !== null;
        expect.soft(opened, `${phase}: ${modifier}+D did not open Deploy`).toBe(false);
        if (opened) await user.keyboard('{Escape}');
        await user.keyboard(`{${modifier}>}l{/${modifier}}`);
      }
      expect.soft(calls.slice(before).filter(([command]) =>
        ['deploy_preview', 'deploy_apply', 'launch_preview', 'launch_apply'].includes(command),
      ), phase).toEqual([]);
    };

    await user.click(screen.getByRole('checkbox', { name: 'Disable Base textures' }));
    expect(await within(dataPanel()).findByRole('alert')).toHaveTextContent('Invalid override');
    await expectBlocked('known invalid index');
    deferNextIndex();
    await user.click(within(dataPanel()).getByRole('button', { name: 'Reread files' }));
    expect(within(dataPanel()).getByText(/reading resolved files/i)).toBeInTheDocument();
    await expectBlocked('reread pending');
    await act(async () => resolveIndex('failure'));
    expect(await within(dataPanel()).findByRole('alert')).toHaveTextContent('The file index could not be read');
    await expectBlocked('reread failed');

    await user.keyboard('{F4}');
    expect(screen.queryByRole('complementary', { name: 'Mod details' })).not.toBeInTheDocument();
    await expectBlocked('detail pane hidden');
    await user.click(tools());
    await user.click(screen.getByRole('menuitem', { name: 'Restore deployment' }));
    expect(screen.getByRole('dialog', { name: 'Restore deployment' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    const reads = calls.filter(([command]) => command === 'file_index').length;
    await pick('Testing');
    expect(playButton()).toBeEnabled();
    await pick('Default');
    expect(calls.filter(([command]) => command === 'file_index')).toHaveLength(reads);
    await expectBlocked('reselected before reread');

    deferNextIndex();
    await user.keyboard('{F4}');
    expect(within(dataPanel()).getByText(/reading resolved files/i)).toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'file_index').slice(reads)).toEqual([
      ['file_index', { installationId: scope.installationId, profileId: scope.profileId }],
    ]);
    await expectBlocked('reselected read pending');
    await act(async () => resolveIndex());
    expect(await within(dataPanel()).findByRole('alert')).toHaveTextContent('Invalid override');
  });

  it('self_read_dialog_rereads_on_profile_generation', async () => {
    const { user, calls, scope, deferNextIndex, resolveIndex } = await renderFileWorkspace({
      reviewBoundary: 'race', noDataTab: true,
    });
    await user.click(tab('Plugins'));
    const readStart = calls.length;
    fireEvent.contextMenu(weatherOption());
    await user.click(screen.getByRole('menuitem', { name: 'Information' }));
    const owner = within(screen.getByRole('dialog', { name: /Weather overhaul information/i }));
    const indexCall = ['file_index', { installationId: scope.installationId, profileId: scope.profileId }];
    expect(calls.slice(readStart).filter(([command]) => command === 'file_index')).toEqual([indexCall]);
    const openConflicts = async () => {
      await user.click(owner.getByRole('tab', { name: 'Conflicts' }));
      return owner.getByRole('tabpanel', { name: 'Conflicts' });
    };
    expect(await openConflicts()).toHaveTextContent(/loser:\s*Weather overhaul/i);
    for (const action of ['Disable', 'Enable']) {
      await user.click(owner.getByRole('tab', { name: 'General' }));
      const nextRead = calls.length;
      deferNextIndex();
      await user.click(owner.getByRole('button', { name: action }));
      await owner.findByRole('button', { name: action === 'Disable' ? 'Enable' : 'Disable' });
      const panel = await openConflicts();
      expect.soft(panel).toHaveTextContent(/(?:reading|loading).*conflicts/i);
      expect.soft(panel).not.toHaveTextContent(fileTarget.path);
      expect(calls.slice(nextRead).filter(([command]) => command === 'file_index')).toEqual([indexCall]);
      await act(async () => resolveIndex());
      if (action === 'Disable') {
        expect(panel).toHaveTextContent(/no conflicting files/i);
        expect(panel).not.toHaveTextContent(fileTarget.path);
      } else {
        expect(panel).toHaveTextContent(fileTarget.path);
        expect(panel).toHaveTextContent(/loser:\s*Weather overhaul/i);
      }
    }
  });

  it('exposes Information by name and its shortcut by accessible description', async () => {
    await renderFileWorkspace({ noDataTab: true });
    fireEvent.contextMenu(weatherOption());
    expect(screen.getByRole('menuitem', { name: 'Information' })).toHaveAccessibleDescription('Alt+Enter');
  });

  it('omits loose and packed single-provider rows from Conflicts, not Data', async () => {
    const { user, calls } = await renderFileWorkspace({ reviewBoundary: 'race' });
    const data = await within(dataPanel()).findByRole('region', { name: 'Loose files' });
    expect(data).toHaveTextContent('Solo-base.ini');
    expect(within(dataPanel()).getByRole('region', { name: 'Packed files' })).toHaveTextContent('Solo-packed.ini');
    await user.click(screen.getByRole('option', { name: /Base textures/i }));
    await user.click(tab('Conflicts'));
    const conflicts = await screen.findByRole('tabpanel', { name: 'Conflicts' });
    expect(conflicts).toHaveTextContent(fileTarget.path);
    expect.soft(conflicts).not.toHaveTextContent('Solo-base.ini');
    expect(conflicts).not.toHaveTextContent('Solo-packed.ini');
    expect(calls.filter(([command]) => command === 'file_index')).toHaveLength(1);
  });

  it('shows a missing requirement warning without labeling a met requirement as suppressed', async () => {
    const { user } = await renderFileWorkspace({ reviewBoundary: 'race' });
    await within(dataPanel()).findByRole('region', { name: 'Loose files' });
    await user.click(screen.getByRole('option', { name: /Base textures/i }));
    await user.click(tab('Conflicts'));
    const requirements = await screen.findByRole('region', { name: /requirements/i });
    expect(requirements).toHaveTextContent(/missing required mod\s*9007199254741023\s*warning shown/i);
    expect(requirements).toHaveTextContent(/met required mod\s*9007199254741003/i);
    expect(requirements).not.toHaveTextContent(/warning suppressed/i);
  });

  it('describes path sorting as display-only, separate from deployment priority', async () => {
    const { user, calls } = await renderFileWorkspace();
    const data = dataPanel();
    const loose = await within(data).findByRole('region', { name: 'Loose files' });
    expect(data).toHaveTextContent(/priority.*sorting only changes this view/i);
    await user.click(within(loose).getByRole('button', { name: /sort.*path/i }));
    expect(loose).toHaveTextContent(/Alpha\.ini.*Textures\/Stone\.dds/);
    expect(loose).toHaveTextContent(/winner:\s*Base textures/i);
    expect(calls.some(([command]) => ['order', 'edit_modlist', 'file_mutation_apply'].includes(command))).toBe(false);
  });

  it.each(['Data', 'Conflicts'])('reports loading in %s before the index arrives', async (name) => {
    const { user, resolveIndex, calls } = await renderFileWorkspace({
      reviewBoundary: 'race', deferFirstIndex: true,
    });
    if (name === 'Conflicts') {
      await user.click(screen.getByRole('option', { name: /Base textures/i }));
      await user.click(tab('Conflicts'));
    }
    const panel = screen.getByRole('tabpanel', { name });
    expect(calls.filter(([command]) => command === 'file_index')).toHaveLength(1);
    expect.soft(panel).toHaveTextContent(/(?:reading|loading).*(?:files|index|conflicts)/i);
    expect(panel).not.toHaveTextContent(fileTarget.path);
    await act(async () => resolveIndex());
    expect(panel).toHaveTextContent(fileTarget.path);
  });

  it('self-reads the index for an owner information dialog opened from the context menu', async () => {
    const { user, calls, scope, loser } = await renderFileWorkspace({
      reviewBoundary: 'race', noDataTab: true,
    });
    const reads = calls.filter(([command]) => command === 'file_index').length;
    fireEvent.contextMenu(weatherOption());
    await user.click(await screen.findByRole('menuitem', { name: 'Information' }));
    const owner = await screen.findByRole('dialog', { name: /Weather overhaul information/i });
    await user.click(within(owner).getByRole('tab', { name: 'Conflicts' }));
    const conflicts = within(owner).getByRole('tabpanel', { name: 'Conflicts' });
    expect(conflicts).toHaveTextContent(fileTarget.path);
    expect(conflicts).toHaveTextContent(loser.source);
    expect(conflicts).toHaveTextContent('Base textures');
    expect(conflicts).not.toHaveTextContent('Solo-base.ini');
    await waitFor(() => expect(calls.filter(([command]) => command === 'file_index'))
      .toHaveLength(reads + 1));
    expect(calls.filter(([command]) => command === 'file_index').at(-1)).toEqual([
      'file_index', { installationId: scope.installationId, profileId: scope.profileId },
    ]);
  });

  it.each(['error', 'mismatch'] as const)(
    'reports %s owner index without falling back to profile conflicts',
    async (indexFault) => {
      const { user, calls } = await renderFileWorkspace({
        reviewBoundary: 'race', noDataTab: true, indexFault,
      });
      fireEvent.contextMenu(weatherOption());
      await user.click(await screen.findByRole('menuitem', { name: 'Information' }));
      const owner = await screen.findByRole('dialog', { name: /Weather overhaul information/i });
      await user.click(within(owner).getByRole('tab', { name: 'Conflicts' }));
      const conflicts = within(owner).getByRole('tabpanel', { name: 'Conflicts' });
      expect(within(conflicts).getByRole('alert')).toHaveTextContent(
        indexFault === 'error' ? /could not be read/i : /another profile/i,
      );
      expect(conflicts).not.toHaveTextContent(fileTarget.path);
      expect(calls.some(([command]) => command === 'file_index')).toBe(true);
    },
  );

  it('shows the same indexed conflict and exact losing source in the owner dialog', async () => {
    const { user, calls, loser } = await renderFileWorkspace();
    await user.click(await within(dataPanel()).findByRole('button', { name: 'Edit Weather overhaul' }));
    const owner = await screen.findByRole('dialog', { name: /Weather overhaul information/i });
    await user.click(within(owner).getByRole('tab', { name: 'Conflicts' }));
    const conflicts = within(owner).getByRole('tabpanel', { name: 'Conflicts' });
    expect(conflicts).toHaveTextContent(fileTarget.path);
    expect(conflicts).toHaveTextContent(loser.source);
    expect(conflicts).toHaveTextContent('Base textures');
    expect(conflicts).not.toHaveTextContent('Alpha.ini');
    expect(calls.filter(([command]) => command === 'file_index')).toHaveLength(1);
  });

  it('refreshes Data on enable and Conflicts on reorder without reviving cached rows on tab switch', async () => {
    const { user, calls, scope } = await renderFileWorkspace({ reviewBoundary: 'revision' });
    const data = dataPanel();
    expect(await within(data).findByText('winner: Base textures — Textures/Stone.dds')).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: 'Enable Weather overhaul' }));
    await screen.findByRole('checkbox', { name: 'Disable Weather overhaul' });
    expect.soft(data).toHaveTextContent(/winner:\s*Weather overhaul/);

    await user.click(weatherOption());
    await user.click(tab('Conflicts'));
    const conflicts = screen.getByRole('tabpanel', { name: 'Conflicts' });
    expect.soft(conflicts).toHaveTextContent(/winner:\s*Weather overhaul/);
    fireEvent.dragStart(weatherOption(), { dataTransfer: { setData() {} } });
    fireEvent.drop(screen.getByRole('option', { name: /Base textures/i }));
    await waitFor(() => expect(calls).toContainEqual(['order', {
      atRevision: 'c'.repeat(64),
      memberIds: ['9007199254741001', '9007199254740997', '9007199254741013'],
    }]));
    expect.soft(conflicts).toHaveTextContent(/winner:\s*Base textures/);
    await user.click(tab('Data'));
    expect.soft(data).toHaveTextContent(/winner:\s*Base textures/);
    expect.soft(data).toHaveTextContent(/loser:\s*Weather overhaul/);
    const reversed = within(data).queryByRole('button', { name: chooseWinner });
    expect(reversed).not.toBeNull();
    await user.click(reversed!);
    expect(calls).toContainEqual(['file_mutation_preview', expect.objectContaining({
      scope: { ...scope, revision: 'd'.repeat(64), indexId: '5'.repeat(64) },
    })]);
  });

  it('drops a pending review when disabling its chosen origin changes the same profile revision', async () => {
    const { user, calls } = await renderFileWorkspace({ reviewBoundary: 'race' });
    const data = dataPanel();
    await user.click(await within(data).findByRole('button', { name: chooseWinner }));
    expect(fileReview()).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: 'Disable Weather overhaul' }));
    await screen.findByRole('checkbox', { name: 'Enable Weather overhaul' });
    expect.soft(data).not.toHaveTextContent(/loser:\s*Weather overhaul/);
    expect.soft(within(data).queryByRole('button', { name: applyFiles })).not.toBeInTheDocument();
    await user.click(screen.getByRole('option', { name: /Base textures/i }));
    await user.click(tab('Conflicts'));
    expect.soft(screen.getByRole('tabpanel', { name: 'Conflicts' })).not.toHaveTextContent(fileTarget.path);
    await user.click(tab('Data'));
    expect.soft(data).not.toHaveTextContent(/loser:\s*Weather overhaul/);
    expect(calls.some(([command]) => command === 'file_mutation_apply')).toBe(false);
  });

  it('explicitly rereads changed disk inventory and retires the superseded review', async () => {
    const { user, calls, loser, scope, rereadTarget, changeDisk } = await renderFileWorkspace({ reviewBoundary: 'race' });
    const data = dataPanel();
    await user.click(await within(data).findByRole('button', { name: chooseWinner }));
    expect(fileReview()).toBeInTheDocument();
    changeDisk();
    expect(data).not.toHaveTextContent(rereadTarget.path);
    await user.click(within(data).getByRole('button', { name: /reread|refresh/i }));
    expect(await within(data).findByText(rereadTarget.path)).toBeInTheDocument();
    expect(within(data).queryByRole('button', { name: applyFiles })).not.toBeInTheDocument();
    await user.click(within(data).getByRole('button', { name: chooseWinner }));
    expect(calls.filter(([command]) => command === 'file_mutation_preview')).toEqual([
      ['file_mutation_preview', { scope, changes: [{ kind: 'set_override', target: fileTarget, origin: loser }] }],
      ['file_mutation_preview', {
        scope: { ...scope, indexId: '6'.repeat(64) }, changes: [{ kind: 'set_override', target: fileTarget, origin: loser }],
      }],
    ]);
  });

  it('reports and clears the disabled override origin using the fresh scope', async () => {
    const { user, calls, freshScope } = await renderFileWorkspace({ reviewBoundary: 'repair' });
    const data = dataPanel();
    await within(data).findByRole('region', { name: 'Loose files' });
    await user.click(screen.getByRole('checkbox', { name: 'Disable Base textures' }));
    await screen.findByRole('checkbox', { name: 'Enable Base textures' });
    const clear = await within(data).findByRole('button', { name: /clear override/i });
    expect(within(data).getByRole('alert')).toHaveTextContent(/invalid override/i);
    expect(within(data).getByRole('alert')).toHaveTextContent('Base textures');
    expect(within(data).getByRole('alert')).toHaveTextContent(fileTarget.path);
    await user.click(clear);
    expect(calls).toContainEqual(['file_mutation_preview', {
      scope: freshScope, changes: [{ kind: 'set_override', target: fileTarget, origin: null }],
    }]);
    await user.click(within(fileReview()).getByRole('button', { name: applyFiles }));
    await waitFor(() => expect(within(data).queryByRole('button', { name: /clear override/i })).not.toBeInTheDocument());
    expect(data).toHaveTextContent(/winner:\s*Weather overhaul/);
    await user.click(within(data).getByRole('button', { name: exportMap }));
    expect(await screen.findByText(/exported the file map/i)).toBeInTheDocument();
    expect(calls).toContainEqual(['file_map_export', { scope: { ...freshScope, indexId: '4'.repeat(64) } }]);
    await user.click(screen.getByRole('button', { name: 'Tools' }));
    await user.click(screen.getByRole('menuitem', { name: /Deploy/ }));
    const deploy = screen.getByRole('dialog', { name: 'Review deployment' });
    await waitFor(() => expect(within(deploy).getByRole('button', { name: 'Apply deployment' })).toBeEnabled());
    await user.click(within(deploy).getByRole('button', { name: 'Back' }));
    await user.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => expect(calls.some(([command]) => command === 'launch_apply')).toBe(true));
  });

  it('refuses export, Deploy and Play after disabling the override origin', async () => {
    const { user, calls } = await renderFileWorkspace({ reviewBoundary: 'repair' });
    const data = dataPanel();
    await within(data).findByRole('region', { name: 'Loose files' });
    await user.click(screen.getByRole('checkbox', { name: 'Disable Base textures' }));
    await screen.findByRole('checkbox', { name: 'Enable Base textures' });
    expect(await within(data).findByRole('alert')).toHaveTextContent(/invalid override/i);
    expect(within(data).getByRole('button', { name: exportMap })).toBeDisabled();
    expect(screen.queryByText(/exported the file map/i)).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Tools' }));
    expect(screen.getByRole('menuitem', { name: 'Deploy' })).toBeDisabled();
    await user.keyboard('{Escape}');
    expect(screen.getByRole('button', { name: 'Play' })).toBeDisabled();
    expect(calls.some(([command]) =>
      ['deploy_preview', 'deploy_apply', 'launch_preview', 'launch_apply'].includes(command),
    )).toBe(false);
  });

  it('shows the target role and exact chosen origin in the confirmation', async () => {
    const { user, loser } = await renderFileWorkspace();
    await user.click(await within(dataPanel()).findByRole('button', { name: chooseWinner }));
    const review = fileReview();
    expect.soft(review).toHaveTextContent(/\bData\b/i);
    expect.soft(review).toHaveTextContent(fileTarget.path);
    expect.soft(review).toHaveTextContent('Weather overhaul');
    expect(review).toHaveTextContent(loser.source);
  });

  it('reviews the excluded origin by mod and path before applying', async () => {
    const { user } = await renderFileWorkspace({ reviewBoundary: 'exclusion' });
    const data = dataPanel();
    await within(data).findByRole('region', { name: 'Loose files' });
    const exclude = within(data).getByRole('button', { name: 'Exclude Weather overhaul file' });
    expect(exclude).toBeEnabled();
    await user.click(exclude);
    const review = fileReview();
    expect(review).toHaveTextContent(/exclude weather overhaul\s*—\s*textures\/stone\.dds/i);
  });

  it('offers reviewed inclusion for an excluded source', async () => {
    const { user, calls, scope, loser } = await renderFileWorkspace({ reviewBoundary: 'exclusion' });
    const data = dataPanel();
    await within(data).findByRole('region', { name: 'Loose files' });
    const exclude = within(data).getByRole('button', { name: 'Exclude Weather overhaul file' });
    expect(exclude).toBeEnabled();
    await user.click(exclude);
    await user.click(within(fileReview()).getByRole('button', { name: applyFiles }));
    await waitFor(() => expect(data).not.toHaveTextContent(/loser:\s*Weather overhaul/));
    const include = await within(data).findByRole('button', { name: /include weather overhaul/i });
    expect(include).toBeEnabled();
    await user.click(include);
    expect(calls.filter(([command]) => command === 'file_mutation_preview')).toEqual([
      ['file_mutation_preview', { scope, changes: [{ kind: 'set_exclusion', origin: loser, excluded: true }] }],
      ['file_mutation_preview', {
        scope: { ...scope, indexId: '4'.repeat(64) },
        changes: [{ kind: 'set_exclusion', origin: loser, excluded: false }],
      }],
    ]);
    expect(calls.filter(([command]) => command === 'file_mutation_apply')).toHaveLength(1);
    await user.click(within(fileReview()).getByRole('button', { name: applyFiles }));
    await waitFor(() => expect(data).toHaveTextContent(/loser:\s*Weather overhaul/));
  });

  it.each([
    ['file_map_export', 'failure', 'Testing'],
    ['file_mutation_apply', 'failure', 'Testing'],
    ['file_mutation_apply', 'success', 'Testing'],
    ['file_map_export', 'failure', 'Default'],
    ['file_map_export', 'success', 'Default'],
    ['file_mutation_apply', 'failure', 'Default'],
    ['file_mutation_apply', 'success', 'Default'],
  ] as const)('isolates a late %s %s from a new %s review', async (command, result, active) => {
    const { user, calls, pending, scope, scopeB } = await renderFileWorkspace({ reviewBoundary: 'race' });
    const data = dataPanel();
    if (command === 'file_map_export') {
      await user.click(await within(data).findByRole('button', { name: exportMap }));
    } else {
      await user.click(await within(data).findByRole('button', { name: chooseWinner }));
      await user.click(within(fileReview()).getByRole('button', { name: applyFiles }));
    }
    expect(pending.map((reply) => reply.command)).toEqual([command]);
    expect(calls).toContainEqual(command === 'file_map_export'
      ? [command, { scope }]
      : [command, { installationId: scope.installationId, planId: '71' }]);
    const pick = async (name: 'Default' | 'Testing') => {
      await user.click(screen.getByRole('button', { name: 'Active profile' }));
      await user.click(screen.getByRole('menuitem', { name: new RegExp(`${name}.*mods`, 'i') }));
      expect(await screen.findByRole('button', { name: 'Active profile' })).toHaveTextContent(name);
    };
    await pick('Testing');
    if (active === 'Default') {
      await within(data).findByText('Testing-only.ini', { exact: true });
      await pick('Default');
    }
    const target = active === 'Testing' ? 'Testing-only.ini' : fileTarget.path;
    const chosen = active === 'Testing' ? 'Use Testing patch as winner' : 'Suppress conflict warning';
    await user.click(await within(data).findByRole('button', { name: chosen }));
    const current = fileReview();
    const expectedScope = active === 'Testing' ? scopeB : scope;
    expect(calls.filter(([op]) => op === 'file_mutation_preview').at(-1)?.[1]?.scope).toEqual(expectedScope);

    const reads = calls.filter(([op]) => op === 'file_index').length;
    await act(async () => pending[0]!.settle(result));
    expect.soft(current).toBeInTheDocument();
    expect.soft(within(current).getByRole('button', { name: applyFiles })).toBeEnabled();
    expect.soft(data).toHaveTextContent(target);
    expect.soft(data).not.toHaveTextContent(/reviewed file index changed|StalePlan|file-map-default\.json/i);
    expect.soft(calls.filter(([op]) => op === 'file_index')).toHaveLength(reads);
    for (const notice of screen.queryAllByText(/reviewed file index changed|file-map-default\.json/i)) {
      expect(notice.closest('[role="tabpanel"]')).toBeNull();
      expect(notice.closest('[role="alert"], [role="status"]') ?? notice.parentElement).toHaveTextContent('Default');
    }
  });

  it('does not release a newer apply when an export from the previous Default selection settles', async () => {
    const { user, pending } = await renderFileWorkspace({ reviewBoundary: 'race' });
    const data = dataPanel();
    await user.click(await within(data).findByRole('button', { name: exportMap }));
    for (const name of ['Testing', 'Default']) {
      await user.click(screen.getByRole('button', { name: 'Active profile' }));
      await user.click(screen.getByRole('menuitem', { name: new RegExp(`${name}.*mods`, 'i') }));
      expect(await screen.findByRole('button', { name: 'Active profile' })).toHaveTextContent(name);
    }
    await user.click(await within(data).findByRole('button', { name: chooseWinner }));
    const confirm = within(fileReview()).getByRole('button', { name: applyFiles });
    await user.click(confirm);
    expect(pending.map((reply) => reply.command)).toEqual(['file_map_export', 'file_mutation_apply']);
    expect(confirm).toBeDisabled();
    await act(async () => pending[0]!.settle('failure'));
    expect.soft(confirm).toBeInTheDocument();
    expect.soft(confirm).toBeDisabled();
    expect(data).not.toHaveTextContent(/reviewed file index changed/i);
    await act(async () => pending[1]!.settle('success'));
    expect(within(data).queryByRole('button', { name: applyFiles })).not.toBeInTheDocument();
  });
});

describe('desktop workspace', () => {
  it('shows the conflicts for the selected mod', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.click(screen.getByRole('option', { name: /SkyUI/i }));
    expect(
      await screen.findByRole('heading', { name: /SkyUI conflicts/i }),
    ).toBeInTheDocument();
    expect(document.querySelector('.file-conflict--lose')).not.toBeNull();
  });

  it('collapses a separator and hides the mods below it', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    const smim = screen.getByRole('option', { name: /Static Mesh Improvement Mod/i });
    expect(smim).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /Textures \(3\)/i }));

    await waitFor(() =>
      expect(
        screen.queryByRole('option', { name: /Static Mesh Improvement Mod/i }),
      ).not.toBeInTheDocument(),
    );
    expect(screen.getByRole('option', { name: /Ordinator/i })).toBeInTheDocument();
  });

  it('creates a separator from the Edit menu', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.click(screen.getByRole('button', { name: 'Edit' }));
    await user.click(screen.getByRole('menuitem', { name: 'Create separator' }));

    expect(await screen.findByRole('button', { name: /New separator \(0\)/i })).toBeInTheDocument();
  });

  it('searches, then selects every visible result', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.type(screen.getByRole('textbox', { name: 'Search mods' }), 'Cathedral');

    expect(screen.getAllByRole('option')).toHaveLength(2);
    await user.click(screen.getByRole('option', { name: /Cathedral Landscapes/i }));
    await user.keyboard('{Control>}a{/Control}');

    expect(await screen.findByText('2 selected')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Selected mods' })).toBeInTheDocument();
  });

  it('enables a disabled mod from its row checkbox', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    const row = screen.getByRole('option', { name: /Alternate Start/i });
    expect(row).toHaveAttribute('aria-disabled', 'true');

    await user.click(screen.getByRole('checkbox', { name: /Enable Alternate Start/i }));

    await waitFor(() => expect(row).toHaveAttribute('aria-disabled', 'false'));
  });

  it('reviews and applies a deployment from the Tools menu', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.click(screen.getByRole('button', { name: 'Tools' }));
    await user.click(screen.getByRole('menuitem', { name: /Deploy/ }));
    const review = screen.getByRole('dialog', { name: 'Review deployment' });

    const apply = within(review).getByRole('button', { name: /Apply deployment/i });
    await waitFor(() => expect(apply).toBeEnabled());
    expect(within(review).getByText('Will write')).toBeInTheDocument();
    expect(within(review).queryByText('Will replace')).not.toBeInTheDocument();
    await user.click(apply);

    expect(await screen.findByText(/Deployed Default/i)).toBeInTheDocument();
    expect(screen.queryByRole('dialog', { name: 'Review deployment' })).not.toBeInTheDocument();
    expect(screen.getByText('Deployed · Default')).toBeInTheDocument();
  });

  it('opens settings as a sheet and previews a theme live', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.click(screen.getByRole('button', { name: 'Settings' }));

    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();
    await user.click(screen.getByRole('tab', { name: 'Downloads' }));
    expect(screen.getByText('Clear archive after install')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Appearance' }));
    expect(screen.getByRole('option', { name: 'Theme default' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Dracula' }));
    expect(document.documentElement.dataset.theme).toBe('dracula');

    await user.click(screen.getByRole('button', { name: 'Save settings' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Settings' })).not.toBeInTheDocument(),
    );
    expect(document.documentElement.dataset.theme).toBe('dracula');
  });

  it('discards a desktop appearance preview when Settings is dismissed', async () => {
    const user = userEvent.setup();
    await renderTransportWorkspace();
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('button', { name: 'Dracula' }));
    await user.click(screen.getByRole('button', { name: 'Increase interface scale' }));
    expect(document.documentElement.dataset.theme).toBe('dracula');
    expect(document.documentElement.style.zoom).toBe('105%');

    await user.keyboard('{Escape}');
    expect(screen.queryByRole('dialog', { name: 'Settings' })).not.toBeInTheDocument();
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(document.documentElement.style.zoom).toBe('100%');

    await user.click(screen.getByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('button', { name: 'Dark' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('shows why the workspace could not open instead of leaving it loading', async () => {
    const { transport } = createStubTransport({
      async status() {
        return { ok: false, error: { code: 'UnsupportedCatalog', message: 'Catalog left unchanged.' } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);

    expect(await screen.findByRole('alert')).toHaveTextContent('Catalog left unchanged.');
    expect(screen.queryByText('Loading workspace…')).not.toBeInTheDocument();
  });

  it('shows a rejected save inside Settings and keeps the draft for a retry', async () => {
    const user = userEvent.setup();
    await renderTransportWorkspace();
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    const dialog = screen.getByRole('dialog', { name: 'Settings' });
    await user.click(within(dialog).getByRole('button', { name: 'Nord' }));
    const write = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('Storage is full', 'QuotaExceededError');
    });
    try {
      await user.click(within(dialog).getByRole('button', { name: 'Save settings' }));
      expect(await within(dialog).findByRole('alert')).toHaveTextContent(/could not be saved/i);
      expect(document.documentElement.dataset.theme).toBe('dark');
      expect(within(dialog).getByRole('button', { name: 'Nord' })).toHaveAttribute('aria-pressed', 'true');
    } finally {
      write.mockRestore();
    }
    await user.click(within(dialog).getByRole('button', { name: 'Save settings' }));
    expect(screen.queryByRole('dialog', { name: 'Settings' })).not.toBeInTheDocument();
    expect(document.documentElement.dataset.theme).toBe('nord');
  });

  it('renames a mod from the context menu without losing typed text', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    fireEvent.contextMenu(screen.getByRole('option', { name: /SkyUI/i }));
    await user.click(await screen.findByRole('menuitem', { name: 'Rename' }));

    const dialog = screen.getByRole('dialog', { name: 'Rename mod' });
    const input = within(dialog).getByRole('textbox', { name: 'Name' });
    await user.clear(input);
    await user.type(input, 'SkyUI Renamed');
    expect(input).toHaveValue('SkyUI Renamed');

    await user.click(within(dialog).getByRole('button', { name: 'Save' }));

    expect(
      await screen.findByRole('option', { name: /SkyUI Renamed/i }),
    ).toBeInTheDocument();
  });

  it('shows a neutral state when every separator is collapsed', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    for (const name of ['Fixes', 'Interface', 'Textures', 'Gameplay']) {
      const toggle = screen.getByRole('button', { name: new RegExp(`^${name.replace('Interface', 'Interface')} \\(`) });
      await user.click(toggle);
    }

    expect(await screen.findByText('All sections are collapsed')).toBeInTheDocument();
    expect(screen.queryByText('No mods yet')).not.toBeInTheDocument();
  });

  it('moves selected Overwrite files only after reviewing a named mod', async () => {
    const user = userEvent.setup();
    await renderWorkspace();
    await user.click(screen.getByRole('button', { name: 'Open Overwrite' }));
    await user.click(screen.getAllByRole('checkbox', { name: /select .+/i })[0]!);
    await user.type(screen.getByRole('textbox', { name: 'New mod name' }), 'Generated patch');
    await user.click(screen.getByRole('button', { name: 'Review move' }));
    expect(await screen.findByText(/starts disabled/i)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getAllByRole('checkbox', { name: /select .+/i })[0]).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Review move' }));
    await user.click(await screen.findByRole('button', { name: 'Move reviewed files' }));
    expect(await screen.findByText('Moved 1 file.')).toBeInTheDocument();
  });

  it('refuses to delete a deployed profile', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.click(screen.getByRole('button', { name: 'Active profile' }));
    await user.click(screen.getByRole('menuitem', { name: 'Manage profiles' }));
    await user.click(await screen.findByRole('button', { name: /Delete profile/i }));

    expect(
      await screen.findByText('Restore this profile before deleting it.'),
    ).toBeInTheDocument();
    expect(document.querySelector('.profile-row')).not.toBeNull();
  });

  it('opens mod information from the context menu', async () => {
    const user = userEvent.setup();
    await renderWorkspace();

    await user.dblClick(screen.getByRole('option', { name: /SkyUI/i }));

    const dialog = await screen.findByRole('dialog', { name: /SkyUI information/i });
    expect(within(dialog).getByRole('tab', { name: 'Nexus' })).toBeInTheDocument();
    expect(within(dialog).getByText('Nexus Mods, mod 12604')).toBeInTheDocument();
  });

  it('renders transport plugin rows and toggles through plugin_edit', async () => {
    const user = userEvent.setup();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });

    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    expect(await screen.findByText('One.esp')).toBeInTheDocument();
    expect(screen.getAllByText('Live: on').length).toBeGreaterThan(0);
    const implicitToggle = screen.getByRole('checkbox', { name: /Disable Skyrim.esm/i });
    expect(implicitToggle).toBeDisabled();

    await user.click(screen.getByRole('checkbox', { name: /Enable Two.esp/i }));

    await waitFor(() =>
      expect(calls.some((call) => call.command === 'plugin_edit')).toBe(true),
    );
    const edit = calls.find((call) => call.command === 'plugin_edit');
    expect(edit?.args).toMatchObject({
      installationId: '9007199254740993',
      profileId: '9007199254740995',
      entries: [
        { name: 'One.esp', enabled: true },
        { name: 'Two.esp', enabled: true },
      ],
    });
  });

  it('refreshes the plugin projection from the workspace', async () => {
    const user = userEvent.setup();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));
    await screen.findByText('One.esp');

    const before = calls.filter((call) => call.command === 'plugin_view').length;
    await user.click(screen.getByRole('button', { name: 'Refresh plugins' }));

    await waitFor(() =>
      expect(
        calls.filter((call) => call.command === 'plugin_view').length,
      ).toBeGreaterThan(before),
    );
  });

  it('disables moving the first managed plugin above the implicit rows', async () => {
    const user = userEvent.setup();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    const up = screen.getByRole('button', { name: 'Move plugin up' });
    expect(up).toBeDisabled();

    await user.click(await screen.findByText('One.esp'));
    expect(up).toBeDisabled();
    await user.click(up);

    expect(calls.some((call) => call.command === 'plugin_edit')).toBe(false);
  });

  it('disables moving the last managed plugin below the managed rows', async () => {
    const user = userEvent.setup();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    await user.click(await screen.findByText('Two.esp'));
    const down = screen.getByRole('button', { name: 'Move plugin down' });
    expect(down).toBeDisabled();
    await user.click(down);

    expect(calls.some((call) => call.command === 'plugin_edit')).toBe(false);
  });

  it('moves a managed plugin within the managed rows only', async () => {
    const user = userEvent.setup();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    await user.click(await screen.findByText('Two.esp'));
    await user.click(screen.getByRole('button', { name: 'Move plugin up' }));

    await waitFor(() =>
      expect(calls.some((call) => call.command === 'plugin_edit')).toBe(true),
    );
    const edit = calls.find((call) => call.command === 'plugin_edit');
    expect(edit?.args).toMatchObject({
      entries: [
        { name: 'Two.esp', enabled: false },
        { name: 'One.esp', enabled: true },
      ],
    });
  });

  it('hides the master-warning count when the backend has no source', async () => {
    const user = userEvent.setup();
    const { transport } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    expect(await screen.findByText('4 shown')).toBeInTheDocument();
    expect(screen.queryByText('Missing master')).not.toBeInTheDocument();
  });

  it('renders Live: absent when the live plugin file is missing', async () => {
    const user = userEvent.setup();
    const view = fixturePluginView();
    const { transport } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
      async pluginView() {
        return { ok: true, result: { ...view, live: { absent: true, entries: [] } } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    expect((await screen.findAllByText('Live: absent')).length).toBeGreaterThan(0);
  });

  it('shows the plugin-view refusal as the tab empty state', async () => {
    const user = userEvent.setup();
    const { transport } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
      async pluginView() {
        return { ok: false, error: { code: 'TargetUnavailable' } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });
    await user.click(screen.getByRole('tab', { name: 'Plugins' }));

    expect(
      await screen.findByRole('heading', { name: 'Plugins unavailable' }),
    ).toBeInTheDocument();
    expect(screen.getByText('TargetUnavailable')).toBeInTheDocument();
  });

  it('reviews with full settings when the deployment setting is enabled', async () => {
    const user = userEvent.setup();
    const status = fixtureStatus();
    const stub = createStubTransport({
      async status() {
        return {
          ok: true,
          result: {
            ...status,
            pending: null,
            availability: { ...status.availability, deploy: { available: true } },
          },
        };
      },
    });
    stub.transport.deployPreview = async (atRevision, mode, settings) => {
      stub.calls.push({ command: 'deploy_preview', args: { atRevision, mode, settings } });
      return { ok: true, result: { ...fixturePreview(), settings } };
    };
    render(<DesktopApp api={createTransportApi(stub.transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });

    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('tab', { name: 'Deployment' }));
    await user.click(
      screen.getByRole('checkbox', { name: /Deploy settings files/i }),
    );
    await user.click(screen.getByRole('button', { name: 'Save settings' }));

    await user.click(screen.getByRole('button', { name: 'Tools' }));
    await user.click(screen.getByRole('menuitem', { name: /Deploy/ }));

    expect(await screen.findByRole('dialog', { name: 'Review deployment' })).toBeInTheDocument();
    await waitFor(() =>
      expect(
        stub.calls.find(
          (call) => call.command === 'deploy_preview' && call.args?.settings === 'full',
        ),
      ).toBeDefined(),
    );
    expect(await screen.findByText(/full/)).toBeInTheDocument();
  });

  it('opens the library and game folders through registered IDs', async () => {
    const user = userEvent.setup();
    const stub = await renderTransportWorkspace();

    await user.click(screen.getByRole('button', { name: 'Edit' }));
    await user.click(screen.getByRole('menuitem', { name: 'Open library folder' }));
    await waitFor(() =>
      expect(stub.calls.find((call) => call.command === 'open_folder')).toEqual({
        command: 'open_folder',
        args: { kind: 'library' },
      }),
    );

    await user.click(screen.getByRole('button', { name: 'Edit' }));
    await user.click(screen.getByRole('menuitem', { name: 'Open game folder' }));
    await waitFor(() =>
      expect(
        stub.calls.filter((call) => call.command === 'open_folder').at(-1),
      ).toEqual({
        command: 'open_folder',
        args: { kind: 'game', installationId: '9007199254740993' },
      }),
    );
    expect(await screen.findByText(/Opened the game folder/)).toBeInTheDocument();
  });

  it('opens the active profile folder from the Profiles screen', async () => {
    const user = userEvent.setup();
    const stub = await renderTransportWorkspace();

    await user.click(screen.getByRole('button', { name: 'Active profile' }));
    await user.click(screen.getByRole('menuitem', { name: 'Manage profiles' }));
    await user.click(await screen.findByRole('button', { name: 'Open profile folder' }));

    await waitFor(() =>
      expect(stub.calls.find((call) => call.command === 'open_folder')).toEqual({
        command: 'open_folder',
        args: {
          kind: 'profile',
          installationId: '9007199254740993',
          profileId: '9007199254740995',
        },
      }),
    );
  });

  it('opens the mod folder from the context menu', async () => {
    const user = userEvent.setup();
    const stub = await renderTransportWorkspace();

    fireEvent.contextMenu(screen.getByRole('option', { name: /Weather overhaul/i }));
    await user.click(await screen.findByRole('menuitem', { name: 'Open folder' }));

    await waitFor(() =>
      expect(stub.calls.find((call) => call.command === 'open_folder')).toEqual({
        command: 'open_folder',
        args: { kind: 'mod', modId: '9007199254741003' },
      }),
    );
  });

  it('reviews group origins, counts and effects before applying, then opens the row owner without editing', async () => {
    const user = userEvent.setup();
    const [a, b] = [fixtureProfileView(), fixtureProfileViewTesting()];
    const first = a.rows.find((row) => row.kind === 'mod')!;
    const second = b.rows.find((row) => row.kind === 'mod')!;
    a.rows = [{ ...first, enabled: true, name: 'Stone textures' }];
    b.rows = [{ ...second, enabled: true, name: 'Stone textures' }];
    const installationId = a.profile.installationId;
    const group: GroupPublished = {
      profile: { ...b.profile, id: '9007199254741090', name: 'Combined' },
      groupAt: 'b'.repeat(64),
      spec: { members: [a.profile.id, b.profile.id], exclusions: [] },
    };
    const request: GroupPreviewRequest = {
      installationId,
      change: { kind: 'create', name: 'Combined', members: group.spec.members },
    };
    const rows: GroupPreview['rows'] = [a, b].map(({ profile, rows: [row] }) => ({
      owner: { profileId: profile.id, memberId: row!.memberId },
      ownerName: profile.name,
      modId: row!.modId!,
      name: row!.name,
      status: 'active',
    }));
    const preview: GroupPreview = {
      planId: '41',
      spec: group.spec,
      rows,
      counts: { effectiveRows: 2, excludedRows: 0, missingOwners: 0 },
      winners: [{ role: 'data', path: 'textures/stone.dds', owner: rows[1]!.owner }],
    };
    const groupView: ProfileView = { ...b, profile: group.profile, rows: [] };
    const calls: Parameters<InvokeFn>[] = [];
    let selected = a.profile.id;
    let applied = false;
    const success = (result: unknown) => ({ ok: true, result });
    const view = (id: unknown) => [a, b, groupView].find(({ profile }) => profile.id === id);
    const invoke: InvokeFn = async (command, args) => {
      calls.push([command, args]);
      switch (command) {
        case 'status': {
          const status = fixtureStatus();
          const members = (view(selected)?.rows ?? []).map((row) => ({
            id: row.memberId,
            modId: row.modId!,
            displayName: row.name,
            enabled: row.enabled!,
          }));
          return success({
            ...status,
            pending: null,
            profile: { ...status.profile!, id: selected, members },
          });
        }
        case 'list_installations':
          return success(fixtureInstallations());
        case 'list_profiles':
          return success((applied ? [a, b, groupView] : [a, b]).map(({ profile }) => profile));
        case 'profile_view':
          return success(view(args?.profileId));
        case 'plugin_view':
          return success(fixturePluginView());
        case 'group_preview':
          return success(preview);
        case 'group_apply':
          applied = true;
          return success(group);
        case 'select_profile':
          selected = String(args?.profileId);
          return success(view(selected));
        default:
          throw new Error(`Unexpected desktop request: ${command}`);
      }
    };
    render(<DesktopApp api={createTransportApi(createTauriTransport(invoke))} />);
    await screen.findByRole('option', { name: /Stone textures/i });
    await user.click(screen.getByRole('button', { name: 'Active profile' }));
    await user.click(screen.getByRole('menuitem', { name: 'Manage profiles' }));

    expect(screen.queryByRole('button', { name: 'New group' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'New group' }));
    await user.type(screen.getByRole('textbox', { name: 'Group name' }), 'Combined');
    await user.click(screen.getByRole('checkbox', { name: 'Default' }));
    await user.click(screen.getByRole('checkbox', { name: 'Testing' }));
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    const review = await screen.findByRole('region', { name: 'Group preview' });
    expect(calls).toContainEqual(['group_preview', request]);
    expect(within(review).getAllByText('Stone textures')).toHaveLength(2);
    expect(within(review).getByText('Default', { exact: true })).toBeInTheDocument();
    expect(within(review).getByText('Testing', { exact: true })).toBeInTheDocument();
    expect(within(review).getByText(/2 effective rows/i)).toBeInTheDocument();
    expect(within(review).getByText(/0 excluded/i)).toBeInTheDocument();
    expect(within(review).getByText(/0 missing owners/i)).toBeInTheDocument();
    expect(within(review).getByText(/textures\/stone\.dds/i)).toBeInTheDocument();
    expect(calls.some(([command]) => command === 'group_apply')).toBe(false);

    await user.click(within(review).getByRole('button', { name: 'Apply group' }));
    await screen.findByRole('heading', { name: 'Combined' });
    expect(calls).toContainEqual(['group_apply', { installationId, planId: preview.planId }]);
    await user.click(screen.getByRole('button', { name: /edit Stone textures.*Testing/i }));
    const ownerSelection = ['select_profile', { installationId, profileId: b.profile.id }];
    expect(calls).not.toContainEqual(ownerSelection);
    await user.click(await screen.findByRole('button', { name: 'Open Testing' }));
    expect(await screen.findByRole('heading', { name: 'Testing' })).toBeInTheDocument();
    expect(calls).toContainEqual(ownerSelection);
    expect(calls.some(([command]) => command === 'edit_modlist')).toBe(false);
  });

  it.each(['name', 'members'])('draft_change_after_preview_invalidates_apply (%s)', async (field) => {
    const { user, calls } = await renderGroupTransport();
    await draftGroup(user);
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    expect(await screen.findByRole('button', { name: 'Apply group' })).toBeEnabled();

    if (field === 'name') {
      await user.type(screen.getByRole('textbox', { name: 'Group name' }), ' changed');
    } else {
      await user.click(screen.getByRole('checkbox', { name: 'Testing' }));
    }
    const oldApply = applyGroupButton();
    if (oldApply !== null) {
      expect.soft(oldApply).toBeDisabled();
      await user.click(oldApply);
    }
    expect(calls.filter(([command]) => command === 'group_apply')).toEqual([]);
  });

  it('ignores a superseded group preview response', async () => {
    const { user, a, b, previews, calls, installationId } = await renderGroupTransport({ deferred: true });
    await draftGroup(user);
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    await waitFor(() => expect(previews).toHaveLength(1));
    await user.click(screen.getByRole('checkbox', { name: 'Testing' }));
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    await waitFor(() => expect(previews).toHaveLength(2));
    expect(previews.map(({ change }) => change)).toEqual([
      { kind: 'create', name: 'Combined', members: [a.profile.id, b.profile.id] },
      { kind: 'create', name: 'Combined', members: [a.profile.id] },
    ]);
    await act(async () => previews[1]!.resolve('Current winner'));
    await screen.findByText('Current winner');
    await act(async () => previews[0]!.resolve('Obsolete winner'));
    expect.soft(screen.queryByText('Obsolete winner')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Apply group' }));
    expect(calls.filter(([command]) => command === 'group_apply')).toEqual([
      ['group_apply', { installationId, planId: '42' }],
    ]);
  });

  it('reports group publication separately from selection and retires Apply', async () => {
    const { user, calls, installationId } = await renderGroupTransport();
    await draftGroup(user);
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    await user.click(await screen.findByRole('button', { name: 'Apply group' }));

    await waitFor(() => expect(screen.getAllByRole('listitem').some((row) =>
      within(row).queryByText('Combined') !== null,
    )).toBe(true));
    expect.soft(screen.queryByRole('heading', { name: 'Default', level: 2 })).not.toBeNull();
    expect.soft(calls.filter(([command]) =>
      ['group_apply', 'select_profile', 'deploy_preview', 'deploy_apply', 'launch_preview', 'launch_apply']
        .includes(command),
    )).toEqual([['group_apply', { installationId, planId: '41' }]]);
    const retired = applyGroupButton();
    if (retired !== null) {
      expect.soft(retired).toBeDisabled();
      await user.click(retired);
    }
    expect(calls.filter(([command]) => command === 'group_apply')).toHaveLength(1);
  });

  it('desktop_shows_row_status_and_winner_origin', async () => {
    const { user } = await renderGroupTransport({ missing: true });
    await draftGroup(user);
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    const review = within(await screen.findByRole('region', { name: 'Group preview' }));
    const adjacentText = (...parts: RegExp[]) => (_text: string, node: Element | null) => {
      const matches = (element: Element) => parts.every((part) =>
        part.test(element.textContent ?? ''),
      );
      return node !== null && matches(node) && !Array.from(node.children).some(matches);
    };
    expect.soft(review.queryAllByText(adjacentText(/Stone textures/i, /Default/i, /\bactive\b/i))[0]).toBeVisible();
    expect.soft(review.queryAllByText(adjacentText(/Travel mesh/i, /Testing/i, /\bmissing\b/i))[0]).toBeVisible();
    const effects = within(review.getByRole('list'));
    expect(effects.queryAllByText(adjacentText(/textures\/stone\.dds/i, /Default/i))[0]).toBeVisible();
  });

  it('desktop_refuses_missing_owner_before_apply', async () => {
    const { user, calls } = await renderGroupTransport({ missing: true });
    await draftGroup(user);
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    const review = within(await screen.findByRole('region', { name: 'Group preview' }));
    expect(review.getByText(/1 missing owners/i)).toBeInTheDocument();

    const apply = review.getByRole('button', { name: 'Apply group' });
    expect(apply).toBeDisabled();
    await user.click(apply);
    expect(calls.filter(([command]) => command === 'group_apply')).toEqual([]);
  });

  it('desktop_settles_failed_apply', async () => {
    const { user, calls, installationId } = await renderGroupTransport({ failApply: true });
    await draftGroup(user);
    await user.click(screen.getByRole('button', { name: 'Preview group' }));
    const review = await screen.findByRole('region', { name: 'Group preview' });
    const apply = within(review).getByRole('button', { name: 'Apply group' });

    await user.click(apply);
    expect(await screen.findByText(/apply group: MissingPrerequisite/)).toBeInTheDocument();
    expect(screen.queryByText('Applied Combined.')).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Group preview' })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Group published' })).not.toBeInTheDocument();
    expect(applyGroupButton()).toBeNull();
    expect(apply).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'group_apply')).toEqual([
      ['group_apply', { installationId, planId: '41' }],
    ]);
  });

  it('desktop_publishes_reviewed_group_name', async () => {
    const { user, calls } = await renderGroupTransport({ existing: true });
    await user.click(screen.getByRole('button', { name: 'New group' }));
    await user.type(screen.getByRole('textbox', { name: 'Group name' }), 'Draft label');
    await user.click(within(screen.getByRole('list')).getByText('Combined'));
    await user.click(await screen.findByRole('button', { name: 'Review group' }));
    const review = within(await screen.findByRole('region', { name: 'Group preview' }));

    await user.click(review.getByRole('button', { name: 'Apply group' }));
    const published = within(await screen.findByRole('region', { name: 'Group published' }));
    expect(published.getByRole('heading', { name: 'Combined' })).toBeInTheDocument();
    expect(await screen.findByText('Applied Combined.')).toBeInTheDocument();
    expect(screen.queryByText('Applied Draft label.')).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Draft label' })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'group_apply')).toHaveLength(1);
  });

  it('opens existing-group review and previews a transfer scoped to its row owner without writing', async () => {
    const { user, a, b, first, group, calls, installationId } = await renderGroupTransport({ existing: true });
    await user.click(within(screen.getByRole('list')).getByText('Combined'));
    const reviewGroup = await screen.findByRole('button', { name: /review group/i });
    await user.click(reviewGroup);
    const review = within(await screen.findByRole('region', { name: 'Group preview' }));
    expect(calls).toContainEqual(['group_preview', {
      installationId,
      change: expect.objectContaining({ kind: 'edit', profileId: group.profile.id }),
    }]);
    await user.click(review.getByRole('button', { name: /transfer Stone textures/i }));
    await user.selectOptions(screen.getByRole('combobox', { name: /target profile/i }), b.profile.id);
    await user.click(screen.getByRole('button', { name: /preview transfer/i }));
    await waitFor(() => expect(calls).toContainEqual(['profile_transfer_preview', {
      installationId,
      transfer: expect.objectContaining({
        sourceProfileId: a.profile.id, sourceMemberId: first.memberId, targetProfileId: b.profile.id,
      } satisfies Partial<ProfileTransferScope>),
    }]));
    expect(calls.filter(([command]) =>
      ['edit_modlist', 'group_apply', 'profile_transfer_apply'].includes(command),
    )).toEqual([]);
  });

  it('opens the settings folder from the plugin header', async () => {
    const user = userEvent.setup();
    const stub = await renderTransportWorkspace();

    await user.click(screen.getByRole('tab', { name: 'Plugins' }));
    await user.click(screen.getByRole('button', { name: 'Open settings folder' }));

    await waitFor(() =>
      expect(stub.calls.find((call) => call.command === 'open_folder')).toEqual({
        command: 'open_folder',
        args: {
          kind: 'settings',
          installationId: '9007199254740993',
          profileId: '9007199254740995',
        },
      }),
    );
  });

  it('shows a typed refusal when a folder cannot be opened', async () => {
    const user = userEvent.setup();
    const stub = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
      async openFolder() {
        return { ok: false, error: { code: 'TargetUnavailable' } };
      },
    });
    render(<DesktopApp api={createTransportApi(stub.transport)} />);
    await screen.findByRole('option', { name: /Weather overhaul/i });

    await user.click(screen.getByRole('button', { name: 'Edit' }));
    await user.click(screen.getByRole('menuitem', { name: 'Open library folder' }));

    expect(await screen.findByText(/open folder: TargetUnavailable/)).toBeInTheDocument();
  });

  it('renders transport data and performs a real enabled-bit edit', async () => {
    const user = userEvent.setup();
    const { transport, calls } = createStubTransport({
      async status() {
        return { ok: true, result: { ...fixtureStatus(), pending: null } };
      },
    });
    render(<DesktopApp api={createTransportApi(transport)} />);

    const row = await screen.findByRole('option', { name: /Weather overhaul/i });
    expect(row).toHaveAttribute('aria-disabled', 'true');

    await user.click(screen.getByRole('checkbox', { name: /Enable Weather overhaul/i }));

    await waitFor(() => expect(row).toHaveAttribute('aria-disabled', 'false'));
    const edit = calls.find((call) => call.command === 'edit_modlist');
    expect(edit?.args).toMatchObject({
      profileId: '9007199254740995',
      edit: {
        kind: 'set_enabled',
        memberIds: ['9007199254741001'],
        enabled: true,
      },
    });
  });
});
