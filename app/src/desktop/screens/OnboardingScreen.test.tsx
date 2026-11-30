import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createDemoApi } from '../../data/demoApi';
import { createTransportApi } from '../../data/transportApi';
import { deferred, desktopCommands } from '../../test/desktopCommands';
import { createStubTransport, fixtureInstallations, fixtureStatus } from '../../test/fixtureTransport';
import type { InvokeFn } from '../../transport/client';
import catalog from '../../transport/fixtures/games.json';
import type { WorkspaceStatus } from '../../transport/wire';
import { DesktopApp } from '../DesktopApp';

const files = catalog.result.find(({ key }) => key === 'skyrim_se');
const config = catalog.result.find(({ deploy }) => deploy === 'config');
const ok = <T,>(result: T) => ({ ok: true as const, result });
const scan = (candidates: { selectionId: string; gameKey: string; label: string }[] = []) =>
  ok({ candidates, issues: [] });
const folder = { selectionId: '81', label: 'Second library folder' };
const configFolder = { selectionId: '82', label: 'Game data root' };
const configFile = { selectionId: '83', label: 'player.cfg' };
const steam = { selectionId: '84', label: 'First Steam library', gameKey: files!.key };
const bindPlan = { planId: '85', label: configFile.label, bytes: 37 };

async function openSetup(
  respond: InvokeFn = async (command) => { throw new Error(`Unexpected ${command}`); },
  {
    games = catalog,
    status,
  }: { games?: unknown; status?: Partial<WorkspaceStatus> } = {},
) {
  let registeredKey: string | null = null;
  const base = { ...fixtureStatus(), ...status };
  const registered = () => ({
    ...base,
    pending: null,
    activeGenerationId: null,
    activeProfileId: null,
    installation: {
      id: base.installation!.id,
      label: catalog.result.find(({ key }) => key === registeredKey)!.displayName,
    },
  });
  const empty = { ...base, pending: null, activeGenerationId: null, activeProfileId: null, installation: null, profile: null };
  const native = desktopCommands([
    'games', 'scanInstallations', 'pickInstallation', 'registerGame',
    'pickGameConfig', 'configBindPreview', 'configBindApply',
  ], async (command, args) => {
    switch (command) {
      case 'games':
        return games;
      case 'register_game':
        registeredKey = args?.gameKey as string;
        return ok(registered());
      default:
        return respond(command, args);
    }
  });
  const stub = createStubTransport({
    ...native.transport,
    async status() { return ok(registeredKey === null ? empty : registered()); },
    async listInstallations() {
      return ok(registeredKey === null ? [] : [{
        ...fixtureInstallations()[0]!,
        gameKey: registeredKey,
        label: registered().installation.label,
      }]);
    },
  });
  const user = userEvent.setup();
  render(<DesktopApp api={createTransportApi(stub.transport)} />);
  await user.click(await screen.findByRole('button', { name: 'Game installation' }));
  await user.click(screen.getByRole('menuitem', { name: 'Add installation' }));

  const button = (name: string | RegExp) => waitFor(() => {
    const target = screen.queryByRole('button', { name });
    expect(target, `visible button: ${name}`).toBeInTheDocument();
    return target!;
  });
  const next = () => screen.getByRole('button', { name: 'Continue' });
  const choose = async (title: typeof files) => {
    await user.click(await button(title!.displayName));
    await user.click(next());
  };
  const review = async (applyName: string | RegExp = 'Apply') => {
    // The storage/profile step can remain between the picks and the review.
    if (screen.queryByRole('heading', { name: 'Set storage and profile' })) {
      await user.click(next());
    }
    expect(await screen.findByRole('heading', { name: 'Review setup' })).toBeInTheDocument();
    return button(applyName);
  };
  return { ...native, user, button, next, choose, review, registered };
}

describe('catalogue onboarding', () => {
  it('offers only built-in titles and warns about refused user files', async () => {
    const userRow = {
      ...files!,
      key: 'daffy',
      displayName: 'Daffy (local metadata)',
      source: 'user' as const,
    };
    await openSetup(undefined, {
      games: { ok: true, result: [...catalog.result, userRow] },
      status: {
        catalogueIssues: [{ file: 'bad.json', reason: 'expected value at line 1' }],
      },
    });

    expect(await screen.findByText(files!.displayName)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: userRow.displayName })).not.toBeInTheDocument();
    const warning = screen.getByRole('status', { name: 'Game catalogue issues' });
    expect(warning).toHaveTextContent(/bad\.json/);
    expect(warning).toHaveTextContent(/expected value at line 1/);
  });

  it('shows every catalogue title with no discovered or registered installations', async () => {
    const { calls, button } = await openSetup();
    await button(files!.displayName);
    const titles = screen.getAllByRole('button').filter((entry) => entry.hasAttribute('aria-pressed'));
    expect(titles.map((entry) => entry.getAttribute('aria-label'))).toEqual(
      catalog.result.map(({ displayName }) => displayName),
    );
    for (const title of titles) expect(title).toBeEnabled();
    expect(calls.filter(([command]) => command === 'games')).toEqual([['games']]);
    expect(calls.filter(([command]) => ['register_game', 'config_bind_apply'].includes(command))).toEqual([]);
  });

  it.each(['Steam', 'native folder'] as const)('applies only the reviewed file-deploy %s pick', async (source) => {
    const { calls, user, button, choose, review, next } = await openSetup(async (command) => {
      if (command === 'scan_installations') return scan([steam]);
      if (command === 'pick_installation') return ok(folder);
      throw new Error(`Unexpected ${command}`);
    });
    await choose(files);
    const candidate = await screen.findByText(steam.label);
    if (source === 'Steam') await user.click(candidate);
    else await user.click(await button(/^Browse(?: game folder)?$/i));
    await user.click(next());
    const apply = await review(/^(?:Apply|Open workspace)$/);
    expect(screen.getByText(source === 'Steam' ? steam.label : folder.label)).toBeInTheDocument();
    expect(calls).toContainEqual(['scan_installations', { gameKey: files!.key }]);
    expect(calls.filter(([command]) => command === 'pick_installation')).toEqual(
      source === 'Steam' ? [] : [['pick_installation', { gameKey: 'skyrim_se' }]],
    );
    const configCommands = ['pick_game_config', 'config_bind_preview', 'config_bind_apply'];
    expect(calls.filter(([command]) => command === 'register_game' || configCommands.includes(command))).toEqual([]);

    await user.click(apply);
    await waitFor(() => expect(calls.filter(([command]) => command === 'register_game')).toEqual([
      ['register_game', { selectionId: source === 'Steam' ? '84' : '81', gameKey: 'skyrim_se' }],
    ]));
    expect(await screen.findByRole('button', { name: 'Game installation' })).toHaveTextContent(files!.displayName);
    expect(calls.some(([command]) => configCommands.includes(command))).toBe(false);
  });

  it.each([true, false])('reviews a config title’s folder and config together (binding succeeds: %s)', async (bindSucceeds) => {
    const pendingBind = deferred<unknown>();
    const { calls, user, button, choose, review, next, registered } = await openSetup(async (command) => {
      switch (command) {
        case 'scan_installations': return scan();
        case 'pick_installation': return ok(configFolder);
        case 'pick_game_config': return ok(configFile);
        case 'config_bind_preview': return ok(bindPlan);
        case 'config_bind_apply': return pendingBind.promise;
        default: throw new Error(`Unexpected ${command}`);
      }
    });
    await choose(config);
    await user.click(await button(/^Browse(?: game folder)?$/i));
    await user.click(next());
    await user.click(await button(/^(?:Choose|Browse)(?: for)? (?:a |the )?config(?: file)?$/i));
    await user.click(next());
    const apply = await review();
    expect(screen.getByText(configFolder.label)).toBeInTheDocument();
    expect(screen.getByText(configFile.label)).toBeInTheDocument();
    expect(calls).toContainEqual(['scan_installations', { gameKey: 'morrowind_openmw' }]);
    expect(calls).toContainEqual(['pick_installation', { gameKey: 'morrowind_openmw' }]);
    const effects = () => calls.filter(([command]) => command === 'register_game' || command.startsWith('config_bind'));
    expect(effects()).toEqual([]);

    await user.click(apply);
    await waitFor(() => expect(effects()).toEqual([
      ['register_game', { selectionId: '82', gameKey: 'morrowind_openmw' }],
      ['config_bind_preview', { installationId: registered().installation.id, selectionId: '83' }],
      ['config_bind_apply', { planId: '85' }],
    ]));
    expect(apply).toBeDisabled();
    const close = screen.getByRole('button', { name: 'Close setup' });
    expect(close).toBeDisabled();
    await user.click(close);
    expect(close).toBeInTheDocument();
    await act(async () => pendingBind.resolve(
      bindSucceeds ? ok(null) : { ok: false, error: { code: 'TargetUnavailable' } },
    ));
    if (!bindSucceeds) {
      const notice = await screen.findByText(
        /installation registered, but the game's config file was not bound/i,
      );
      expect(notice).toHaveTextContent(/bind it for this installation in settings/i);
      expect(notice).not.toHaveTextContent(/openmw\.cfg|OpenMW/i);
      expect(apply).toBeDisabled();
      expect(effects().filter(([command]) => command === 'register_game')).toHaveLength(1);
      const exit = screen.queryByRole('button', { name: 'Close setup' });
      if (exit !== null) await user.click(exit);
      expect(effects().filter(([command]) => command === 'register_game')).toHaveLength(1);
    }
    expect(await screen.findByRole('button', { name: 'Game installation' })).toHaveTextContent(config!.displayName);
  });

  it('ends a partially bound config setup without reopening the consumed handles', async () => {
    const { calls, user, button, choose, review, next } = await openSetup(async (command) => {
      switch (command) {
        case 'scan_installations': return scan();
        case 'pick_installation': return ok(configFolder);
        case 'pick_game_config': return ok(configFile);
        case 'config_bind_preview': return ok(bindPlan);
        case 'config_bind_apply': return { ok: false, error: { code: 'TargetUnavailable' } };
        default: throw new Error(`Unexpected ${command}`);
      }
    });
    await choose(config);
    await user.click(await button(/^Browse(?: game folder)?$/i));
    await user.click(next());
    await user.click(await button(/^(?:Choose|Browse)(?: for)? (?:a |the )?config(?: file)?$/i));
    await user.click(next());
    await user.click(await review());
    expect(
      await screen.findByText(/installation registered, but the game's config file was not bound/i),
    ).toBeInTheDocument();

    const registrations = () => calls.filter(([command]) => command === 'register_game');
    expect(registrations()).toHaveLength(1);

    // A consumed folder handle cannot be replayed, so no route back exists.
    const back = screen.getByRole('button', { name: 'Back' });
    expect(back).toBeDisabled();
    for (const step of [
      'Choose a game',
      'Confirm the game folder',
      'Set storage and profile',
      'Review setup',
    ]) {
      expect(screen.getByRole('button', { name: new RegExp(step) })).toBeDisabled();
    }

    await user.click(back);
    await user.click(screen.getByRole('button', { name: /Set storage and profile/ }));
    expect(
      screen.queryByRole('heading', { name: 'Set storage and profile' }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /config file/i })).not.toBeInTheDocument();
    expect(calls.filter(([command]) => command === 'pick_game_config')).toHaveLength(1);
    expect(registrations()).toHaveLength(1);

    expect(screen.getByRole('button', { name: 'Close setup' })).toBeEnabled();
  });

  it('does not review or register a config title when the config picker is cancelled', async () => {
    const { calls, user, button, choose, next } = await openSetup(async (command) => {
      switch (command) {
        case 'scan_installations': return scan();
        case 'pick_installation': return ok(configFolder);
        case 'pick_game_config': return ok(null);
        default: throw new Error(`Unexpected ${command}`);
      }
    });
    await choose(config);
    await user.click(await button(/^Browse(?: game folder)?$/i));
    await user.click(next());
    await user.click(await button(/^(?:Choose|Browse)(?: for)? (?:a |the )?config(?: file)?$/i));
    expect(calls).toContainEqual(['pick_game_config']);
    expect(screen.queryByRole('heading', { name: 'Review setup' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Apply' })).not.toBeInTheDocument();
    expect(calls.some(([command]) => command === 'register_game' || command.startsWith('config_bind'))).toBe(false);
  });

  it('clears a previous folder pick when the replacement picker is cancelled', async () => {
    let firstPick = true;
    const { calls, user, button, choose, next } = await openSetup(async (command) => {
      if (command === 'scan_installations') return scan();
      if (command === 'pick_installation') {
        const result = firstPick ? folder : null;
        firstPick = false;
        return ok(result);
      }
      throw new Error(`Unexpected ${command}`);
    });
    await choose(files);
    const browse = await button(/^Browse(?: game folder)?$/i);
    await user.click(browse);
    expect(next()).toBeEnabled();
    await user.click(browse);
    expect(next()).toBeDisabled();
    expect(calls.filter(([command]) => command === 'pick_installation')).toEqual([
      ['pick_installation', { gameKey: 'skyrim_se' }],
      ['pick_installation', { gameKey: 'skyrim_se' }],
    ]);
    expect(calls.some(([command]) => command === 'register_game')).toBe(false);
  });

  it('drops late Steam and folder picks after a title round trip', async () => {
    const oldScan = deferred<ReturnType<typeof scan>>();
    const oldFolder = deferred<ReturnType<typeof ok<typeof folder>>>();
    let firstScan = true;
    const { calls, user, button, choose, next } = await openSetup(async (command, args) => {
      if (command === 'pick_installation') return oldFolder.promise;
      if (command === 'scan_installations') {
        if (args?.gameKey === files!.key && firstScan) {
          firstScan = false;
          return oldScan.promise;
        }
        return scan();
      }
      throw new Error(`Unexpected ${command}`);
    });
    await choose(files);
    await user.click(await button(/^Browse(?: game folder)?$/i));
    await user.click(await button('Back'));
    await choose(config);
    await user.click(await button('Back'));
    await choose(files);
    await act(async () => {
      oldScan.resolve(scan([steam]));
      oldFolder.resolve(ok(folder));
    });

    const scans = calls.filter(([command]) => command === 'scan_installations');
    expect(scans).toEqual([
      ['scan_installations', { gameKey: 'skyrim_se' }],
      ['scan_installations', { gameKey: 'morrowind_openmw' }],
      ['scan_installations', { gameKey: 'skyrim_se' }],
    ]);
    expect(screen.queryByText(steam.label)).not.toBeInTheDocument();
    expect(screen.queryByText(folder.label)).not.toBeInTheDocument();
    expect(next()).toBeDisabled();
    expect(calls.some(([command]) => command === 'register_game')).toBe(false);
  });

  it('shows distinct labels for two Steam installs of the same title', async () => {
    const firstLabel = 'Skyrim Special Edition — SteamLibrary-A / Skyrim Special Edition';
    const secondLabel = 'Skyrim Special Edition — SteamLibrary-B / Skyrim Special Edition';
    const { choose } = await openSetup(async (command) => {
      if (command === 'scan_installations') {
        return ok({
          candidates: [
            { selectionId: '84', gameKey: files!.key, label: firstLabel },
            { selectionId: '86', gameKey: files!.key, label: secondLabel },
          ],
          issues: [],
        });
      }
      throw new Error(`Unexpected ${command}`);
    });
    await choose(files);
    expect(await screen.findByText(firstLabel)).toBeInTheDocument();
    expect(screen.getByText(secondLabel)).toBeInTheDocument();
  });

  it('offers no manual path entry when native pickers exist', async () => {
    const { choose } = await openSetup(async (command) => {
      if (command === 'scan_installations') return scan([steam]);
      throw new Error(`Unexpected ${command}`);
    });
    await choose(files);
    expect(screen.queryByLabelText('Game name')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Game folder path')).not.toBeInTheDocument();
  });

  it('keeps the manual name and path entry in demo data only', async () => {
    const user = userEvent.setup();
    render(<DesktopApp api={createDemoApi()} />);
    await user.click(await screen.findByRole('button', { name: 'Game installation' }));
    await user.click(screen.getByRole('menuitem', { name: 'Add installation' }));
    await user.click(await screen.findByRole('button', { name: /Add a game manually/i }));
    await user.click(screen.getByRole('button', { name: 'Continue' }));
    await user.type(screen.getByLabelText('Game name'), 'Custom Game');
    await user.type(screen.getByLabelText('Game folder path'), '/demo/custom-game');
    await user.click(screen.getByRole('button', { name: 'Continue' }));
    await user.click(screen.getByRole('button', { name: 'Continue' }));
    expect(await screen.findByRole('heading', { name: 'Review setup' })).toBeInTheDocument();
    expect(screen.getByText('/demo/custom-game')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Apply' }));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Game installation' })).toHaveTextContent(
        'Custom Game',
      ),
    );
  });
});
