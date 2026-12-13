import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../data/transportApi';
import { deferred, desktopCommands } from '../test/desktopCommands';
import { createStubTransport, fixtureInstallations, fixturePluginView, fixtureStatus } from '../test/fixtureTransport';
import catalog from '../transport/fixtures/games.json';
import { DesktopApp } from './DesktopApp';

const files = fixtureInstallations()[0]!;
const config = { ...files, id: '101', gameKey: 'morrowind_openmw', label: 'External installation' };
const ok = <T,>(result: T) => ({ ok: true as const, result });
const picker = { selectionId: '70', label: 'replacement.cfg' };
const bindPreview = ['config_bind_preview', { installationId: config.id, selectionId: '70' }];
const bindApply = ['config_bind_apply', { planId: '71' }];

async function workspace(installation: typeof files, {
  withoutOptionalRoutes = false,
  cancelPick = false,
  pendingApply,
}: {
  withoutOptionalRoutes?: boolean;
  cancelPick?: boolean;
  pendingApply?: Promise<unknown>;
} = {}) {
  const user = userEvent.setup();
  const base = fixtureStatus();
  const saveReads: unknown[] = [];
  let selected = installation;
  let configLabel = 'current-player.cfg';
  const status = () => ({
    ...base,
    pending: null,
    // The config-only fixture has no deployment to restore; a title that only
    // writes config never produces one.
    activeGenerationId: selected.id === config.id ? null : base.activeGenerationId,
    installation: { id: selected.id, label: selected.label },
    profile: { ...base.profile!, installationId: selected.id },
  });
  const native = desktopCommands([
    'games', 'gameConfigStatus', 'pickGameConfig', 'configBindPreview', 'configBindApply',
    'configProjectPreview', 'externalLaunchPreview',
  ], async (command) => {
    switch (command) {
      case 'games':
        return withoutOptionalRoutes
          ? ok(catalog.result.map((game) => game.key !== config.gameKey ? game : {
            ...game, key: installation.gameKey, plugin: 'none', archive: 'none', launch: 'none',
          }))
          : catalog;
      case 'game_config_status':
        return ok({
          installationId: config.id, profileId: base.profile!.id, configLabel, programLabel: 'Engine',
        });
      case 'pick_game_config':
        return ok(cancelPick ? null : picker);
      case 'config_bind_preview':
        return ok({ planId: '71', label: picker.label, bytes: 37 });
      case 'config_bind_apply': {
        const result = await (pendingApply ?? ok(null));
        configLabel = picker.label;
        return result;
      }
      case 'config_project_preview':
        return ok({ planId: '72', counts: { data: 2, content: 1, groundcover: 0, fallbackArchives: 0 } });
      case 'external_launch_preview':
        return ok({ planId: '73', argv: ['/test/Engine'], cwd: '/test', encoding: 'utf8' });
      default:
        throw new Error(`Unexpected desktop request: ${command}`);
    }
  });
  const stub = createStubTransport({
    ...native.transport,
    async saveLocations(scope) {
      saveReads.push(scope);
      return ok({ locations: [] });
    },
    async status() { return ok(status()); },
    async listInstallations() {
      return ok([files, installation.id === config.id ? installation : config].map((entry) => ({
        ...entry, selected: entry.id === selected.id,
      })));
    },
    async selectInstallation(id) {
      selected = id === files.id ? files : config;
      return ok(status());
    },
  });
  render(<DesktopApp api={createTransportApi(stub.transport)} />);
  await screen.findByRole('tablist', { name: 'Detail views' });
  const tools = () => user.click(screen.getByRole('button', { name: 'Tools' }));
  const paths = async () => {
    await user.click(screen.getByRole('button', { name: 'Settings' }));
    await user.click(screen.getByRole('tab', { name: 'Paths' }));
    return within(screen.getByRole('group', { name: `${selected.label} installation` }));
  };
  const calls = () => native.calls.filter(([command]) => command !== 'games' && command !== 'game_config_status');
  return { user, tools, paths, calls, stub, saveReads };
}

const detail = () => within(screen.getByRole('tablist', { name: 'Detail views' }));
const deployReview = () => screen.queryByRole('dialog', { name: 'Review deployment' });
const launchReview = () => screen.queryByRole('dialog', { name: 'Game launch review' });
const bindReview = () => screen.queryByRole('region', { name: /config binding review/i });

it('archives_tab_shows_current_read_only_rows', async () => {
  const status = fixtureStatus();
  const { transport } = createStubTransport({
    async status() { return ok({ ...status, pending: null }); },
    async archiveView(installationId, profileId) {
      return ok({ installationId, profileId, rows: [
        { name: 'Weather.bsa', owner: 'Weather overhaul', state: 'active', reason: 'Weather.esp' },
      ] });
    },
  });
  render(<DesktopApp api={createTransportApi(transport)} />);
  await userEvent.click(await screen.findByRole('tab', { name: 'Archives' }));
  const panel = screen.getByRole('tabpanel', { name: 'Archives' });
  expect(await within(panel).findByText('Weather.bsa')).toBeInTheDocument();
  expect(within(panel).getByText('Active')).toBeInTheDocument();
  expect(within(panel).queryByRole('checkbox', { name: /Weather.bsa/ })).not.toBeInTheDocument();
});

it('desktop_reviews_light_flag_batch_before_apply', async () => {
  const status = fixtureStatus();
  const rows = fixturePluginView();
  const scope = {
    installationId: status.installation!.id, profileId: status.profile!.id,
    revision: status.profile!.revision, indexId: 'a'.repeat(64),
  };
  const applyCalls: unknown[] = [];
  const first = rows.profile.find((row) => !row.implicit)!.name;
  const { transport } = createStubTransport({
    async status() { return ok({ ...status, pending: null }); },
    async pluginView() { return ok({ ...rows, lightFlagEdits: true }); },
    async fileIndex() { return ok({ scope, loose: [], packed: [], requirements: [], invalidRules: [] }); },
    async previewLightFlags(request) {
      expect(request).toEqual({ scope, names: [first], enabled: true });
      return ok({ scope, planId: '73', items: [{ plugin: first, disposition: { kind: 'would_edit' } }] });
    },
    async applyLightFlags(installationId, planId) {
      applyCalls.push({ installationId, planId });
      return ok({ scope, items: [{ plugin: first, disposition: { kind: 'would_edit' } }] });
    },
  });
  render(<DesktopApp api={createTransportApi(transport)} />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole('tab', { name: 'Plugins' }));
  await user.selectOptions(await screen.findByRole('listbox', { name: 'Plugins to edit' }), first);
  await user.click(screen.getByRole('button', { name: 'Mark as Light (ESL)' }));
  const apply = await screen.findByRole('button', { name: 'Apply flag changes' });
  expect(applyCalls).toEqual([]);
  await user.click(apply);
  await waitFor(() => expect(applyCalls).toEqual([{ installationId: scope.installationId, planId: '73' }]));
});

it('desktop_groundcover_is_profile_scoped', async () => {
  const base = fixtureStatus();
  const applied: unknown[] = [];
  const profile = { ...base.profile!, installationId: config.id };
  const { transport } = createStubTransport({
    async status() {
      return ok({ ...base, pending: null, profile, installation: { id: config.id, label: config.label } });
    },
    async listInstallations() { return ok([{ ...config, selected: true }]); },
    async groundcoverView(installationId, profileId) {
      expect([installationId, profileId]).toEqual([config.id, profile.id]);
      return ok({ selection: { profileId, at: null, plugins: [] }, eligible: ['Grass.esp'] });
    },
    async editGroundcover(installationId, request) {
      applied.push({ installationId, request });
      return ok({ profileId: profile.id, at: 'b'.repeat(64), plugins: ['Grass.esp'] });
    },
  });
  render(<DesktopApp api={createTransportApi(transport)} />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole('tab', { name: 'Plugins' }));
  expect(await screen.findByText('Inherited from the game config')).toBeInTheDocument();
  await user.selectOptions(screen.getByRole('listbox', { name: 'Groundcover plugins' }), 'Grass.esp');
  await user.click(screen.getByRole('button', { name: 'Add as groundcover' }));
  expect(await screen.findByText('Profile selection')).toBeInTheDocument();
  expect(applied).toEqual([{ installationId: config.id, request: {
    profileId: profile.id, at: null, names: ['Grass.esp'], classified: true,
  } }]);
});

describe('generic desktop capability cutover', () => {
  it('serves file Deploy and Skyrim detail views without an installation config row', async () => {
    const { user, tools, paths } = await workspace(files);
    expect(detail().getByRole('tab', { name: 'Plugins' })).toBeEnabled();
    expect(detail().getByRole('tab', { name: 'Saves' })).toBeEnabled();
    expect(detail().getByRole('tab', { name: 'Archives' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Saves' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled();
    await tools();
    expect(screen.getByRole('menuitem', { name: 'Deploy' })).toBeEnabled();
    await user.keyboard('{Escape}');
    await user.keyboard('{Control>}d{/Control}');
    expect(deployReview()).toBeInTheDocument();
    await user.click(within(deployReview()!).getByRole('button', { name: 'Close' }));
    expect((await paths()).queryByRole('button', { name: 'Change config file' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'OpenMW' })).not.toBeInTheDocument();
  });

  it('serves content-list Plugins, Archives and Play but omits unsupported Saves and file Deploy', async () => {
    const { user, tools, paths, stub } = await workspace(config);
    expect(detail().getByRole('tab', { name: 'Plugins' })).toBeEnabled();
    expect(detail().getByRole('tab', { name: 'Archives' })).toBeEnabled();
    expect.soft(detail().queryByRole('tab', { name: 'Saves' })).not.toBeInTheDocument();
    expect.soft(screen.queryByRole('button', { name: 'Saves' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled();
    await user.click(detail().getByRole('tab', { name: 'Plugins' }));
    expect(screen.getByText(/content-list plugin format/i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Refresh plugins' })).not.toBeInTheDocument();
    expect(stub.calls.some(({ command }) => command === 'plugin_view')).toBe(false);
    await tools();
    expect(screen.getByRole('menuitem', { name: 'Launch game' })).toBeEnabled();
    expect.soft(screen.queryByRole('menuitem', { name: 'Deploy' })).not.toBeInTheDocument();
    await user.keyboard('{Escape}');
    const installation = await paths();
    expect.soft(installation.queryByRole('button', { name: 'Change config file' })).toBeEnabled();
    await waitFor(() => expect(installation.queryByText(/current-player\.cfg/)).toBeInTheDocument());
  });

  it('guards keyboard routes and gives a reason for absent actions', async () => {
    const { user, tools, stub } = await workspace(config);
    await user.keyboard('{Control>}5{/Control}');
    expect.soft(screen.queryByRole('heading', { name: 'Saves' })).not.toBeInTheDocument();
    expect.soft(stub.calls.some(({ command }) => command === 'save_locations' || command === 'save_entries')).toBe(false);
    expect.soft(screen.queryByText(/saves.*(?:not supported|not available)|(?:not supported|not available).*saves/i))
      .toBeInTheDocument();
    await user.keyboard('{Control>}d{/Control}');
    expect.soft(deployReview()).not.toBeInTheDocument();
    expect(screen.queryByText(/(?:file deploy|deploy.*files).*(?:not supported|not available)|config.*instead/i))
      .toBeInTheDocument();
    await tools();
    expect.soft(screen.queryByRole('menuitem', { name: 'Restore deployment' })).not.toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.keyboard('{Control>}{Shift>}d{/Shift}{/Control}');
    expect.soft(screen.queryByRole('dialog', { name: 'Restore deployment' })).not.toBeInTheDocument();
    expect(screen.getByText(/restore.*no deployment is recorded/i)).toBeInTheDocument();
    expect(stub.calls.some(({ command }) => command === 'restore')).toBe(false);
  });

  it('routes menu and keyboard Play into the same reviewed external launch without applying it', async () => {
    const { user, tools, calls } = await workspace(config);
    await tools();
    await user.click(screen.getByRole('menuitem', { name: 'Launch game' }));
    await waitFor(() => expect(launchReview()).toBeInTheDocument());
    await user.click(within(launchReview()!).getByRole('button', { name: 'Cancel' }));
    await user.keyboard('{Control>}l{/Control}');
    await waitFor(() => expect(launchReview()).toBeInTheDocument());
    const reviewed = [
      ['config_project_preview', { installationId: config.id, profileId: fixtureStatus().profile!.id }],
      ['external_launch_preview', { installationId: config.id }],
    ];
    expect(calls()).toEqual([...reviewed, ...reviewed]);
  });

  it('uses declared formats rather than title names to omit optional actions', async () => {
    const { tools } = await workspace(
      { ...config, gameKey: 'fixture_no_optional_routes' }, { withoutOptionalRoutes: true },
    );
    for (const name of ['Plugins', 'Saves', 'Archives']) {
      expect.soft(detail().queryByRole('tab', { name })).not.toBeInTheDocument();
    }
    expect.soft(screen.queryByRole('button', { name: 'Play' })).not.toBeInTheDocument();
    await tools();
    expect(screen.queryByRole('menuitem', { name: 'Launch game' })).not.toBeInTheDocument();
  });

  it('does not keep a stale Saves pane or screen after switching from files to config', async () => {
    const { user, saveReads } = await workspace(files);
    await user.click(detail().getByRole('tab', { name: 'Saves' }));
    await user.click(screen.getByRole('button', { name: 'Saves' }));
    await waitFor(() => expect(saveReads).toHaveLength(1));
    await user.click(screen.getByRole('button', { name: 'Game installation' }));
    await user.click(screen.getByRole('menuitem', { name: /External installation/ }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Game installation' })).toHaveTextContent(config.label));
    expect.soft(screen.queryByRole('heading', { name: 'Saves' })).not.toBeInTheDocument();
    expect(screen.getByRole('listbox', { name: /mods, low priority to high priority/i })).toBeInTheDocument();
    // Unmounting the screen must not start another location read for the new title.
    expect(saveReads).toHaveLength(1);
    const selectedTab = detail().queryByRole('tab', { selected: true });
    expect(selectedTab).toBeInTheDocument();
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', selectedTab?.id);
  });

  it('reviews a replacement scoped to the selected installation and updates its bound label only on Apply', async () => {
    const pending = deferred<unknown>();
    const { user, paths, calls } = await workspace(config, { pendingApply: pending.promise });
    const installation = await paths();
    const action = installation.queryByRole('button', { name: 'Change config file' });
    expect(action).toBeEnabled();
    await user.click(action!);
    await waitFor(() => expect(bindReview()).toBeInTheDocument());
    const review = within(bindReview()!);
    expect(review.getByText(picker.label)).toBeInTheDocument();
    expect(installation.queryByText(/current-player\.cfg/)).toBeInTheDocument();
    expect(calls()).toEqual([['pick_game_config'], bindPreview]);
    await user.click(review.getByRole('button', { name: 'Cancel' }));
    expect(bindReview()).not.toBeInTheDocument();
    expect(calls()).toEqual([['pick_game_config'], bindPreview]);

    await user.click(action!);
    await waitFor(() => expect(bindReview()).toBeInTheDocument());
    await user.click(within(bindReview()!).getByRole('button', { name: 'Apply' }));
    const settings = screen.getByRole('dialog', { name: 'Settings' });
    expect(screen.getByRole('button', { name: 'Close' })).toBeDisabled();
    expect(within(settings).getByRole('tab', { name: 'Appearance' })).toBeDisabled();
    expect(within(settings).getByRole('tab', { name: 'Paths' })).toHaveAttribute('aria-selected', 'true');
    const changeLocation = installation.getByRole('button', { name: 'Change location' });
    const setup = screen.getByRole('button', { name: 'Set up another game' });
    expect(changeLocation).toBeDisabled();
    expect(setup).toBeDisabled();
    await user.click(changeLocation);
    await user.click(setup);
    await user.keyboard('{Escape}');
    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();
    expect(installation.queryByText(/current-player\.cfg/)).toBeInTheDocument();
    expect(within(bindReview()!).getByText(picker.label)).toBeInTheDocument();
    expect(calls()).toEqual([['pick_game_config'], bindPreview, ['pick_game_config'], bindPreview, bindApply]);
    await act(async () => pending.resolve(ok(null)));
    await waitFor(() => expect(bindReview()).not.toBeInTheDocument());
    expect(installation.queryByText(/replacement\.cfg/)).toBeInTheDocument();
  });

  it('keeps the shell inert so the keyboard cannot leave a pending config bind', async () => {
    const pending = deferred<unknown>();
    const { user, paths, calls } = await workspace(config, { pendingApply: pending.promise });
    const installation = await paths();
    await user.click(installation.getByRole('button', { name: 'Change config file' }));
    await waitFor(() => expect(bindReview()).toBeInTheDocument());
    await user.click(within(bindReview()!).getByRole('button', { name: 'Apply' }));

    const settings = screen.getByRole('dialog', { name: 'Settings' });
    const downloads = screen.getByRole('button', { name: 'Downloads' });
    const search = screen.getByRole('textbox', { name: 'Search mods' });
    expect(downloads.closest('[inert]')).not.toBeNull();

    // Ctrl+K must not reach the search field behind the sheet.
    await user.keyboard('{Control>}k{/Control}');
    expect(search).not.toHaveFocus();
    expect(downloads).not.toHaveFocus();

    // Every control is disabled mid-apply, so Tab must stay on the sheet
    // rather than reaching Downloads and unmounting the review.
    for (let step = 0; step < 4; step += 1) {
      await user.tab();
      expect(settings.contains(document.activeElement)).toBe(true);
    }
    await user.keyboard('{Enter}');
    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();
    expect(within(bindReview()!).getByText(picker.label)).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Downloads' })).not.toBeInTheDocument();
    expect(calls()).toEqual([['pick_game_config'], bindPreview, bindApply]);

    await act(async () => pending.resolve(ok(null)));
    await waitFor(() => expect(bindReview()).not.toBeInTheDocument());
  });

  it('keeps the pending config bind review open when Escape asks to dismiss it', async () => {
    const pending = deferred<unknown>();
    const { user, paths } = await workspace(config, { pendingApply: pending.promise });
    const installation = await paths();
    await user.click(installation.getByRole('button', { name: 'Change config file' }));
    await waitFor(() => expect(bindReview()).toBeInTheDocument());
    await user.click(within(bindReview()!).getByRole('button', { name: 'Apply' }));

    await user.keyboard('{Escape}');

    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();
    const review = within(bindReview()!);
    expect(review.getByRole('button', { name: 'Cancel' })).toBeInTheDocument();
    expect(review.getByRole('button', { name: 'Applying…' })).toBeInTheDocument();

    await act(async () => pending.resolve(ok(null)));
    await waitFor(() => expect(bindReview()).not.toBeInTheDocument());
  });

  it('does not review or apply a cancelled config pick', async () => {
    const { user, paths, calls } = await workspace(config, { cancelPick: true });
    const installation = await paths();
    const action = installation.queryByRole('button', { name: 'Change config file' });
    expect(action).toBeEnabled();
    await user.click(action!);
    await waitFor(() => expect(action).toBeEnabled());
    expect(bindReview()).not.toBeInTheDocument();
    expect(installation.queryByText(/current-player\.cfg/)).toBeInTheDocument();
    expect(calls()).toEqual([['pick_game_config']]);
  });
});
