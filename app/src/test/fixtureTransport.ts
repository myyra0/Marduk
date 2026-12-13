/**
 * Test-only transport fixtures. Product code never imports this module, so a
 * fixture can never grant mutation authority or produce a success in the app.
 */

import installationScanFixture from '../transport/fixtures/installation-scan.json';
import installationsFixture from '../transport/fixtures/installations.json';
import gamesFixture from '../transport/fixtures/games.json';
import operationFixture from '../transport/fixtures/operation.json';
import launchDiscardFixture from '../transport/fixtures/launch-discard.json';
import launchIntentFixture from '../transport/fixtures/launch-intent.json';
import launchRecordFixture from '../transport/fixtures/launch-record.json';
import preparedFixture from '../transport/fixtures/prepared.json';
import pluginViewFixture from '../transport/fixtures/plugin-view.json';
import previewFixture from '../transport/fixtures/preview.json';
import profileHeadersFixture from '../transport/fixtures/profile-headers.json';
import profileViewFixture from '../transport/fixtures/profile-view.json';
import profileViewTestingFixture from '../transport/fixtures/profile-view-testing.json';
import progressFixture from '../transport/fixtures/progress.json';
import restoreFixture from '../transport/fixtures/restore-no-active.json';
import snapshotFixture from '../transport/fixtures/snapshot.json';
import statusFixture from '../transport/fixtures/status.json';
import type { Command, WorkspaceTransport } from '../transport/client';
import {
  parseEnvelope,
  parseGameCatalog,
  parseInstallationScan,
  parseLaunchDiscard,
  parseLaunchIntent,
  parseLaunchRecord,
  parseListedInstallation,
  parseOperation,
  parsePrepared,
  parsePluginView,
  parsePreview,
  parseProfileHeader,
  parseProfileView,
  parseProgress,
  parseRestoreResult,
  parseSnapshot,
  parseWorkspaceStatus,
  type HeaderPatch,
  type InstallationScan,
  type ModlistEdit,
  type LaunchDiscard,
  type LaunchIntent,
  type LaunchRecord,
  type LaunchTool,
  type ListedInstallation,
  type InstallerApply,
  type InstallerClosed,
  type InstallerOptionId,
  type InstallerPreview,
  type InstallerSession,
  type Member,
  type Operation,
  type Discarded,
  type ImportTarget,
  type PluginEditEntry,
  type PluginView,
  type Prepared,
  type Preview,
  type ProfileHeader,
  type ProfileView,
  type Progress,
  type RemovedProfile,
  type RestoreResult,
  type Snapshot,
  type WorkspaceStatus,
} from '../transport/wire';

export type RecordedCall = { command: Command; args?: Record<string, unknown> };

function fixtureResult<T>(
  raw: unknown,
  parse: (value: unknown, field: string) => T,
): T {
  const envelope = parseEnvelope(raw, parse);
  if (!envelope.ok) {
    throw new Error('fixture must be a success envelope');
  }
  return envelope.result;
}

function fixtureArray<T>(
  raw: unknown,
  parse: (value: unknown, field: string) => T,
): T[] {
  return fixtureResult(raw, (value, field) => {
    if (!Array.isArray(value)) {
      throw new Error(`${field}: expected array`);
    }
    return value.map((entry, index) => parse(entry, `${field}[${index}]`));
  });
}

export const fixtureStatus = (): WorkspaceStatus =>
  fixtureResult(statusFixture, parseWorkspaceStatus);
export const fixtureGames = () => fixtureResult(gamesFixture, parseGameCatalog);
export const fixtureSnapshot = (): Snapshot => fixtureResult(snapshotFixture, parseSnapshot);
export const fixtureInstallations = (): ListedInstallation[] =>
  fixtureArray(installationsFixture, parseListedInstallation);
export const fixtureProfileHeaders = (): ProfileHeader[] =>
  fixtureArray(profileHeadersFixture, parseProfileHeader);
export const fixtureProfileView = (): ProfileView =>
  fixtureResult(profileViewFixture, parseProfileView);
export const fixtureProfileViewTesting = (): ProfileView =>
  fixtureResult(profileViewTestingFixture, parseProfileView);
export const fixtureInstallationScan = (): InstallationScan =>
  fixtureResult(installationScanFixture, parseInstallationScan);
export const fixturePrepared = (): Prepared => fixtureResult(preparedFixture, parsePrepared);
export const fixturePreview = (): Preview => fixtureResult(previewFixture, parsePreview);
export const fixturePluginView = (): PluginView =>
  fixtureResult(pluginViewFixture, parsePluginView);
export const fixtureOperation = (): Operation => fixtureResult(operationFixture, parseOperation);
export const fixtureRestore = (): RestoreResult =>
  fixtureResult(restoreFixture, parseRestoreResult);
export const fixtureProgress = (): Progress => parseProgress(progressFixture, 'progress');
export const fixtureLaunchIntent = (): LaunchIntent =>
  fixtureResult(launchIntentFixture, parseLaunchIntent);
export const fixtureLaunchRecord = (): LaunchRecord =>
  fixtureResult(launchRecordFixture, parseLaunchRecord);
export const fixtureLaunchDiscard = (): LaunchDiscard =>
  fixtureResult(launchDiscardFixture, parseLaunchDiscard);

const INSTALLER_AT_ONE = '1';
const INSTALLER_AT_TWO = '2';
const SHA_BASE =
  'f34848ca92665c342abd5816c9e3eda0e82180671195362bcd0080544a3bc2ac';
const SHA_B =
  '0263829989b6fd954f72baaf2fc64bc2e2f01d692d4de72986ea808f6e99813f';

export function fixtureInstallerSession(
  selected: 'A' | 'B' = 'B',
  at = INSTALLER_AT_TWO,
): InstallerSession {
  return {
    sessionId: '30',
    draftId: '40',
    profileId: '9007199254740995',
    at,
    format: 'fomod',
    steps: [
      {
        label: 'Step',
        groups: [
          {
            label: 'Choice',
            cardinality: 'exactly_one',
            options: [
              {
                id: { step: 0, group: 0, option: 0 },
                label: 'A',
                state: 'optional',
                selected: selected === 'A',
                enabled: true,
                required: false,
              },
              {
                id: { step: 0, group: 0, option: 1 },
                label: 'B',
                state: 'optional',
                selected: selected === 'B',
                enabled: true,
                required: false,
              },
            ],
          },
        ],
      },
    ],
    children: [],
    violations: [],
  };
}

export function fixtureInstallerPreview(): InstallerPreview {
  return {
    planId: '50',
    sessionId: '30',
    profileId: '9007199254740995',
    at: INSTALLER_AT_TWO,
    expectedRevision:
      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
    children: [
      {
        index: 0,
        target: { kind: 'append', name: 'Selected' },
        files: [
          {
            source: 'base.dds',
            target: { role: 'data', path: 'textures/base.dds' },
            sha256: SHA_BASE,
            len: 5,
          },
          {
            source: 'b.dds',
            target: { role: 'data', path: 'textures/choice.dds' },
            sha256: SHA_B,
            len: 2,
          },
        ],
      },
    ],
  };
}

function reordered(members: Member[], memberIds: readonly string[]): Member[] {
  const byId = new Map(members.map((member) => [member.id, member]));
  const ordered = memberIds
    .map((id) => byId.get(id))
    .filter((member): member is Member => member !== undefined);
  return ordered.length === members.length ? ordered : members;
}

function nextMemberId(view: ProfileView): string {
  let max = 0n;
  for (const row of view.rows) {
    const value = BigInt(row.memberId);
    if (value > max) {
      max = value;
    }
  }
  return (max + 1n).toString();
}

/** Apply one tagged edit the way the workspace would, for stub sequencing. */
function applyEdit(view: ProfileView, edit: ModlistEdit): ProfileView {
  let rows = view.rows.map((row) => ({ ...row }));
  switch (edit.kind) {
    case 'set_member':
      rows = rows.map((row) =>
        row.memberId === edit.memberId ? { ...row, ...edit.patch } : row,
      );
      break;
    case 'set_enabled': {
      const ids = new Set(edit.memberIds);
      rows = rows.map((row) =>
        ids.has(row.memberId) && row.kind === 'mod'
          ? { ...row, enabled: edit.enabled }
          : row,
      );
      break;
    }
    case 'remove': {
      const ids = new Set(edit.memberIds);
      rows = rows.filter((row) => !ids.has(row.memberId));
      break;
    }
    case 'create_empty': {
      const id = nextMemberId(view);
      rows.push({
        kind: 'mod',
        memberId: id,
        modId: id,
        name: edit.name,
        enabled: true,
        notes: '',
        url: '',
      });
      break;
    }
    case 'add_separator':
      rows.push({
        kind: 'separator',
        memberId: nextMemberId(view),
        name: edit.name,
        locked: false,
      });
      break;
    case 'set_separator':
      rows = rows.map((row) =>
        row.memberId === edit.memberId ? { ...row, ...edit.patch } : row,
      );
      break;
    case 'remove_separator':
      rows = rows.filter((row) => row.memberId !== edit.memberId);
      break;
    case 'reorder': {
      const byId = new Map(rows.map((row) => [row.memberId, row]));
      const ordered = edit.memberIds
        .map((id) => byId.get(id))
        .filter((row): row is ProfileView['rows'][number] => row !== undefined);
      rows = ordered.length === rows.length ? ordered : rows;
      break;
    }
  }
  return {
    ...view,
    modlistAt: 'dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd',
    rows,
  };
}

export function createStubTransport(overrides: Partial<WorkspaceTransport> = {}): {
  transport: WorkspaceTransport;
  calls: RecordedCall[];
} {
  const calls: RecordedCall[] = [];
  let currentHeaders = fixtureProfileHeaders();
  let currentPluginView = fixturePluginView();
  let currentTools: LaunchTool[] = [
    {
      id: '1',
      name: 'SKSE',
      executable: '/game/skse64_loader.exe',
      bundled: true,
    },
    {
      id: '5',
      name: 'Custom tool',
      executable: '/tools/custom.exe',
      bundled: false,
    },
  ];
  const currentViews = new Map<string, ProfileView>([
    [currentHeaders[0]!.id, fixtureProfileView()],
    [currentHeaders[1]!.id, fixtureProfileViewTesting()],
  ]);
  function currentStatus(): WorkspaceStatus {
    return fixtureStatus();
  }
  function fallbackView(): ProfileView {
    return currentViews.get(currentHeaders[0]?.id ?? '') ?? fixtureProfileView();
  }
  function record(command: Command, args?: Record<string, unknown>) {
    calls.push(args === undefined ? { command } : { command, args });
  }

  const transport: WorkspaceTransport = {
    async overwriteList(request) {
      record('overwrite_list', { request });
      return { ok: true, result: { at: currentStatus().profile?.revision ?? '', files: [] } };
    },
    async overwriteChangePreview(request) {
      record('overwrite_change_preview', { request });
      return { ok: true, result: { planId: '1', files: request.files, action: request.action } };
    },
    async overwriteChangeApply(request) {
      record('overwrite_change_apply', { request });
      return { ok: true, result: { memberId: null, entries: [] } };
    },
    async games() {
      record('games');
      return { ok: true, result: fixtureGames() };
    },
    async pickInstallation() {
      record('pick_installation');
      return { ok: true, result: { selectionId: '1', label: 'Skyrim Special Edition' } };
    },
    async pickArchive() {
      record('pick_archive');
      return { ok: true, result: { selectionId: '2', label: 'mods.zip' } };
    },
    async nextDroppedArchive(batchId) {
      record('archive_drop_next', { batchId });
      return { ok: true, result: null };
    },
    async cancelArchiveDrop(batchId) {
      record('archive_drop_cancel', { batchId });
      return { ok: true, result: { discarded: true } };
    },
    async archiveView(installationId, profileId) {
      record('archive_view', { installationId, profileId });
      return { ok: true, result: { installationId, profileId, rows: [] } };
    },
    async previewLightFlags(request) {
      record('light_flags_preview', { request });
      return { ok: false, error: { code: 'UnsupportedTarget' } };
    },
    async applyLightFlags(installationId, planId) {
      record('light_flags_apply', { installationId, planId });
      return { ok: false, error: { code: 'UnsupportedTarget' } };
    },
    async groundcoverView(installationId, profileId) {
      record('groundcover_view', { installationId, profileId });
      return { ok: true, result: { selection: { profileId, at: null, plugins: [] }, eligible: [] } };
    },
    async editGroundcover(installationId, request) {
      record('groundcover_edit', { installationId, request });
      return { ok: false, error: { code: 'UnsupportedTarget' } };
    },
    async registerGame(selectionId) {
      record('register_game', { selectionId });
      return { ok: true, result: currentStatus() };
    },
    async status() {
      record('status');
      return { ok: true, result: currentStatus() };
    },
    async scanInstallations() {
      record('scan_installations');
      return { ok: true, result: fixtureInstallationScan() };
    },
    async listInstallations() {
      record('list_installations');
      return { ok: true, result: fixtureInstallations() };
    },
    async selectInstallation(installationId) {
      record('select_installation', { installationId });
      return { ok: true, result: currentStatus() };
    },
    async listProfiles(installationId) {
      record('list_profiles', { installationId });
      return { ok: true, result: currentHeaders };
    },
    async profileView(profileId) {
      record('profile_view', { profileId });
      return { ok: true, result: currentViews.get(profileId) ?? fallbackView() };
    },
    async selectProfile(installationId, profileId) {
      record('select_profile', { installationId, profileId });
      return { ok: true, result: currentViews.get(profileId) ?? fallbackView() };
    },
    async createProfile(installationId, name) {
      record('create_profile', { installationId, name });
      return {
        ok: true,
        result: { ...fallbackView(), profile: { ...fallbackView().profile, name } },
      };
    },
    async copyProfile(profileId, name) {
      record('copy_profile', { profileId, name });
      const source = currentViews.get(profileId) ?? fallbackView();
      return { ok: true, result: { ...source, profile: { ...source.profile, name } } };
    },
    async editProfile(profileId, at, patch: HeaderPatch) {
      record('edit_profile', { profileId, at, patch });
      currentHeaders = currentHeaders.map((header) =>
        header.id === profileId ? { ...header, ...patch } : header,
      );
      const view = currentViews.get(profileId) ?? fallbackView();
      const next = { ...view, profile: { ...view.profile, ...patch } };
      currentViews.set(profileId, next);
      return { ok: true, result: next.profile };
    },
    async removeProfile(profileId, at) {
      record('remove_profile', { profileId, at });
      currentHeaders = currentHeaders.filter((header) => header.id !== profileId);
      currentViews.delete(profileId);
      return {
        ok: true,
        result: {
          removedProfileId: profileId,
          selectedProfileId: currentHeaders[0]?.id ?? profileId,
        } satisfies RemovedProfile,
      };
    },
    async editModlist(profileId, at, edit) {
      record('edit_modlist', { profileId, at, edit });
      const view = applyEdit(currentViews.get(profileId) ?? fallbackView(), edit);
      currentViews.set(profileId, view);
      return { ok: true, result: view };
    },
    async pluginView(installationId, profileId) {
      record('plugin_view', { installationId, profileId });
      return { ok: true, result: currentPluginView };
    },
    async openFolder(target) {
      record('open_folder', { ...target });
      return { ok: true, result: { opened: true } };
    },
    async pluginEdit(installationId, profileId, at, entries: readonly PluginEditEntry[]) {
      record('plugin_edit', { installationId, profileId, at, entries: [...entries] });
      const enabledByName = new Map(entries.map((entry) => [entry.name, entry.enabled]));
      const managed = new Map(
        currentPluginView.profile
          .filter((entry) => !entry.implicit)
          .map((entry) => [entry.name, entry]),
      );
      const ordered = entries
        .map((entry) => managed.get(entry.name))
        .filter((entry): entry is PluginView['profile'][number] => entry !== undefined)
        .map((entry) => ({ ...entry, enabled: enabledByName.get(entry.name) ?? entry.enabled }));
      const profile: PluginView['profile'] = [];
      let next = 0;
      for (const row of currentPluginView.profile) {
        if (row.implicit) {
          profile.push(row);
        } else if (next < ordered.length) {
          profile.push(ordered[next]!);
          next += 1;
        }
      }
      for (; next < ordered.length; next += 1) {
        profile.push(ordered[next]!);
      }
      currentPluginView = {
        ...currentPluginView,
        at: 'eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee',
        profile,
      };
      return { ok: true, result: currentPluginView };
    },
    async importPreview(selectionId, profileId, atRevision, target: ImportTarget) {
      record('import_preview', { selectionId, profileId, atRevision, target });
      return { ok: true, result: fixturePrepared() };
    },
    async reinstallPreview(selectionId, profileId, atRevision, memberId) {
      record('reinstall_preview', { selectionId, profileId, atRevision, memberId });
      return { ok: true, result: fixturePrepared() };
    },
    async importApply(importId) {
      record('import_apply', { importId });
      return { ok: true, result: fixtureSnapshot() };
    },
    async importDiscard(importId) {
      record('import_discard', { importId });
      return { ok: true, result: { discarded: true as const } satisfies Discarded };
    },
    async order(atRevision, memberIds) {
      record('order', { atRevision, memberIds: [...memberIds] });
      const snapshot = fixtureSnapshot();
      return {
        ok: true,
        result: { ...snapshot, revision: 'ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff', members: reordered(snapshot.members, memberIds) },
      };
    },
    async deployPreview(atRevision, mode, settings) {
      record('deploy_preview', { atRevision, mode, settings });
      return { ok: true, result: fixturePreview() };
    },
    async deployApply(planId) {
      record('deploy_apply', { planId });
      return { ok: true, result: fixtureOperation() };
    },
    async restore(installationId) {
      record('restore', { installationId });
      return { ok: true, result: fixtureRestore() };
    },
    async recover(installationId) {
      record('recover', { installationId });
      return { ok: true, result: null };
    },
    async operation(operationId) {
      record('operation', { operationId });
      return { ok: true, result: fixtureOperation() };
    },
    async launchPreview(installationId, atRevision, executable, executableId, arguments_) {
      record('launch_preview', {
        installationId,
        atRevision,
        executable,
        executableId,
        ...(arguments_ === undefined ? {} : { arguments: [...arguments_] }),
      });
      return { ok: true, result: fixtureLaunchIntent() };
    },
    async launchApply(launchId) {
      record('launch_apply', { launchId });
      return { ok: true, result: fixtureLaunchRecord() };
    },
    async launchStatus(launchId) {
      record('launch_status', { launchId });
      return { ok: true, result: fixtureLaunchRecord() };
    },
    async launchList(installationId) {
      record('launch_list', { installationId });
      return { ok: true, result: [] };
    },
    async launchCleanup(launchId) {
      record('launch_cleanup', { launchId });
      return {
        ok: true,
        result: {
          ...fixtureLaunchRecord(),
          launch: { ...fixtureLaunchRecord().launch, state: 'exited' },
          cleanup: { state: 'complete' },
        },
      };
    },
    async launchDiscard(launchId) {
      record('launch_discard', { launchId });
      return { ok: true, result: { ...fixtureLaunchDiscard(), launchId } };
    },
    async launchTools(installationId) {
      record('launch_tools', { installationId });
      return { ok: true, result: currentTools.map((tool) => ({ ...tool })) };
    },
    async addLaunchTool(installationId, name, selectionId) {
      record('launch_tool_add', { installationId, name, selectionId });
      const tool: LaunchTool = {
        id: '6',
        name,
        executable: '/tools/picked.exe',
        bundled: false,
      };
      currentTools = [...currentTools, tool];
      return { ok: true, result: tool };
    },
    async toolActions(installationId) {
      record('tool_actions', { installationId });
      return { ok: true, result: ['re_pak_restore'] };
    },
    async rePakRestore(installationId) {
      record('re_pak_restore', { installationId });
      return { ok: true, result: 0 };
    },
    async installerOpen(selectionId, profileId, at) {
      record('installer_open', { selectionId, profileId, at });
      return { ok: true, result: fixtureInstallerSession('A', INSTALLER_AT_ONE) };
    },
    async installerGet(sessionId) {
      record('installer_get', { sessionId });
      return { ok: true, result: fixtureInstallerSession() };
    },
    async installerUpdate(sessionId, at, option: InstallerOptionId, desired) {
      record('installer_update', { sessionId, at, option, desired });
      return {
        ok: true,
        result: fixtureInstallerSession(desired ? 'B' : 'A'),
      };
    },
    async installerResume(profileId, draftId, selectionId) {
      record('installer_resume', { profileId, draftId, selectionId });
      return { ok: true, result: fixtureInstallerSession() };
    },
    async installerPreview(sessionId, at, targets) {
      record('installer_preview', { sessionId, at, targets: [...targets] });
      return { ok: true, result: fixtureInstallerPreview() };
    },
    async installerApply(planId) {
      record('installer_apply', { planId });
      const result: InstallerApply = {
        planId,
        profileId: '9007199254740995',
        at: INSTALLER_AT_TWO,
        children: [
          {
            index: 0,
            target: { kind: 'append', name: 'Selected' },
            outcome: {
              status: 'complete',
              importId: '60',
              memberId: '61',
              modId: '62',
              revision:
                'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
            },
          },
        ],
      };
      return { ok: true, result };
    },
    async installerClose(sessionId, at) {
      record('installer_close', { sessionId, at });
      const result: InstallerClosed = { closed: true };
      return { ok: true, result };
    },
  };

  return { transport: { ...transport, ...overrides }, calls };
}
