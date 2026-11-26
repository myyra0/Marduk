import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createDemoApi } from '../data/demoApi';
import { createTransportApi } from '../data/transportApi';
import {
  createStubTransport,
  fixtureInstallations,
  fixturePluginView,
  fixturePreview,
  fixtureProfileView,
  fixtureProfileViewTesting,
  fixtureStatus,
} from '../test/fixtureTransport';
import { createTauriTransport, type InvokeFn } from '../transport/client';
import type {
  GroupPreview,
  GroupPreviewRequest,
  GroupPublished,
  ProfileTransferScope,
  ProfileView,
} from '../transport/wire';
import { DesktopApp } from './DesktopApp';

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

async function draftGroup(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'New group' }));
  await user.type(screen.getByRole('textbox', { name: 'Group name' }), 'Combined');
  await user.click(screen.getByRole('checkbox', { name: 'Default' }));
  await user.click(screen.getByRole('checkbox', { name: 'Testing' }));
}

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
    expect(screen.getByRole('dialog', { name: 'Review deployment' })).toBeInTheDocument();

    const apply = screen.getByRole('button', { name: /Apply deployment/i });
    await waitFor(() => expect(apply).toBeEnabled());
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
    await user.click(screen.getByRole('button', { name: 'Dracula' }));
    expect(document.documentElement.dataset.theme).toBe('dracula');

    await user.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Settings' })).not.toBeInTheDocument(),
    );
    expect(document.documentElement.dataset.theme).toBe('dracula');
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

    for (const name of ['Fixes', 'Interface', 'Textures', 'Gameplay', 'Overwrite']) {
      const toggle = screen.getByRole('button', { name: new RegExp(`^${name.replace('Interface', 'Interface')} \\(`) });
      await user.click(toggle);
    }

    expect(await screen.findByText('All sections are collapsed')).toBeInTheDocument();
    expect(screen.queryByText('No mods yet')).not.toBeInTheDocument();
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
    await user.click(screen.getByRole('button', { name: 'Close' }));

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
    await user.click(within(screen.getByRole('list')).getByText('Combined'));
    await user.click(await screen.findByRole('button', { name: /review group/i }));
    const review = within(await screen.findByRole('region', { name: 'Group preview' }));

    const draftName = screen.getByRole('textbox', { name: 'Group name' });
    await user.clear(draftName);
    await user.type(draftName, 'Renamed draft');
    const apply = review.getByRole('button', { name: 'Apply group' });
    expect(apply).toBeEnabled();
    await user.click(apply);

    const published = within(await screen.findByRole('region', { name: 'Group published' }));
    expect(published.getByRole('heading', { name: 'Combined' })).toBeInTheDocument();
    expect(await screen.findByText('Applied Combined.')).toBeInTheDocument();
    expect(screen.queryByText('Applied Renamed draft.')).not.toBeInTheDocument();
    expect(screen.queryByText('Renamed draft')).not.toBeInTheDocument();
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
