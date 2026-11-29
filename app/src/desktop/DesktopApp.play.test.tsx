import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../data/transportApi';
import { deferred, desktopCommands } from '../test/desktopCommands';
import {
  createStubTransport,
  fixtureInstallations,
  fixtureLaunchIntent,
  fixtureLaunchRecord,
  fixtureProfileViewTesting,
  fixtureStatus,
} from '../test/fixtureTransport';
import catalog from '../transport/fixtures/games.json';
import { DesktopApp } from './DesktopApp';

const base = fixtureStatus();
const managed = fixtureInstallations()[0]!;
const external = {
  ...managed,
  id: '101',
  gameKey: 'morrowind_openmw',
  label: 'External installation',
};
const firstProfile = base.profile!;
const secondProfile = fixtureProfileViewTesting().profile;
const counts = { data: 3, content: 5, groundcover: 2, fallbackArchives: 4 };
const cwd = '/test/config directory';
const argv = ['/test/Game engine ; &', '--replace', 'config', '--config', cwd, ' two spaces  '];
const project = { planId: '84', counts };
const launch = { planId: '86', argv, cwd, encoding: 'utf8' };
const program = { selectionId: '85', label: 'Game engine ; &' };
const ok = <T,>(result: T) => ({ ok: true, result });
const failed = { ok: false, error: { code: 'StalePlan' } };
// The exact remedy the combined Play command returns for an unconfirmed write.
const uncertainText =
  'could not confirm the write; a backup was retained beside the config file; check before retrying';
const uncertain = { ok: false, error: { code: 'Io', message: uncertainText } };
const started = { pid: 4242 };
const projectRequest = ['config_project_preview', { installationId: '101', profileId: firstProfile.id }];
const launchRequest = ['external_launch_preview', { installationId: '101' }];
const playRequest = ['game_play_apply', { projectPlanId: '84', launchPlanId: '86' }];

function renderPlay({
  installation = external,
  remembered = true,
  review = async (): Promise<unknown> => ok(launch),
  apply = async (): Promise<unknown> => ok(started),
  chooseProgram = async (): Promise<unknown> => ok(program),
  targetAvailable = true,
  games = catalog,
  gamesFailure = false,
} = {}) {
  const user = userEvent.setup();
  const catalogueReady = deferred<boolean>();
  let selectedInstallation = installation;
  let selectedProfile = firstProfile;
  const status = () => ({
    ...base,
    pending: null,
    installation: { id: selectedInstallation.id, label: selectedInstallation.label },
    profile: selectedProfile,
    availability: {
      ...base.availability,
      target: targetAvailable ? { available: true } as const
        : { available: false, blocker: { code: 'TargetUnavailable' } } as const,
    },
  });
  const native = desktopCommands([
    'games', 'gameConfigStatus', 'pickExternalProgram', 'configProjectPreview', 'externalLaunchPreview',
    'gamePlayApply', 'launchPreview', 'launchApply',
  ], async (command) => {
    switch (command) {
      case 'games':
        try {
          if (gamesFailure) throw new Error('catalogue unavailable');
          return games;
        } finally {
          catalogueReady.resolve(true);
        }
      case 'game_config_status': return ok({
        installationId: selectedInstallation.id,
        profileId: selectedProfile.id,
        configLabel: 'player.cfg',
        programLabel: remembered ? program.label : null,
      });
      case 'pick_external_program': return chooseProgram();
      case 'config_project_preview': return ok(project);
      case 'external_launch_preview': {
        const result = await review();
        remembered = true;
        return result;
      }
      case 'game_play_apply': return apply();
      case 'launch_preview': return ok(fixtureLaunchIntent());
      case 'launch_apply': return ok(fixtureLaunchRecord());
      default: throw new Error(`Unexpected ${command}`);
    }
  });
  const stub = createStubTransport({
    ...native.transport,
    async status() { return { ok: true, result: status() }; },
    async listInstallations() {
      return {
        ok: true,
        result: [managed, { ...external, gameKey: installation.id === external.id ? installation.gameKey : external.gameKey }].map((entry) => ({
          ...entry,
          selected: entry.id === selectedInstallation.id,
          target: status().availability.target,
        })),
      };
    },
    async selectInstallation(id) {
      if (id !== external.id && id !== managed.id) throw new Error(`Unexpected installation ${id}`);
      selectedInstallation = id === external.id ? external : managed;
      return { ok: true, result: status() };
    },
    async selectProfile(_installationId, id) {
      if (id !== firstProfile.id && id !== secondProfile.id) throw new Error(`Unexpected profile ${id}`);
      selectedProfile = id === firstProfile.id ? firstProfile : { ...firstProfile, ...secondProfile };
      return stub.transport.profileView(id);
    },
  });
  render(<DesktopApp api={createTransportApi(stub.transport)} />);
  const play = async () => user.click(await screen.findByRole('button', { name: 'Play' }));
  const panel = () => screen.queryByRole('dialog', { name: 'Game launch review' });
  const reviewed = () => waitFor(() => {
    const dialog = panel();
    expect(dialog, 'visible Game launch review dialog').toBeInTheDocument();
    expect(within(dialog!).queryByRole('button', { name: 'Apply' })).toBeEnabled();
    return within(dialog!);
  });
  const routeCalls = () => native.calls.filter(([command]) => !['game_config_status', 'games'].includes(command));
  return { user, play, panel, reviewed, routeCalls, catalogue: catalogueReady.promise };
}

describe('desktop Play', () => {
  it('keeps the managed Play path unchanged and adds no external review', async () => {
    const { play, panel, routeCalls } = renderPlay({ installation: managed });
    await play();
    await waitFor(() => expect(routeCalls()).toEqual([
      ['launch_preview', {
        installationId: '9007199254740993',
        atRevision: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
        executableKind: 'game',
        executableId: undefined,
      }],
      ['launch_apply', { launchId: '9007199254742001' }],
    ]));
    expect(panel()).not.toBeInTheDocument();
  });

  it('picks a program, reviews exact counts and argv/cwd, then applies once', async () => {
    const pendingApply = deferred<unknown>();
    const { user, play, panel, reviewed, routeCalls } = renderPlay({
      remembered: false, apply: () => pendingApply.promise,
    });
    await play();
    const dialog = await reviewed();
    for (const line of ['Data: 3', 'Content: 5', 'Groundcover: 2', 'Fallback archives: 4']) {
      expect(dialog.getByText(line)).toBeInTheDocument();
    }
    expect(panel()).not.toHaveTextContent(/OpenMW|Skyrim/i);
    const args = within(dialog.getByRole('list', { name: 'Arguments' }));
    expect(args.getAllByRole('listitem').map((arg) => arg.textContent)).toEqual(argv);
    expect(dialog.getByText(`Working directory: ${cwd}`)).toBeInTheDocument();
    const previews = [
      ['pick_external_program'],
      projectRequest,
      ['external_launch_preview', { installationId: '101', selectionId: '85' }],
    ];
    expect(routeCalls()).toEqual(previews);

    const apply = dialog.getByRole('button', { name: 'Apply' });
    await user.click(apply);
    expect(apply).toBeDisabled();
    expect(dialog.getByRole('button', { name: 'Close' })).toBeDisabled();
    expect(dialog.getByRole('button', { name: 'Cancel' })).toBeDisabled();
    await user.keyboard('{Escape}');
    expect(panel()).toBeInTheDocument();
    expect(routeCalls()).toEqual([...previews, playRequest]);

    await act(async () => pendingApply.resolve(ok(started)));
    await waitFor(() => expect(routeCalls()).toEqual([...previews, playRequest]));
    await waitFor(() => expect(panel()).not.toBeInTheDocument());
  });

  it('reuses the contributed program after closing its review, without reusing the launch plan', async () => {
    const { user, play, panel, reviewed, routeCalls } = renderPlay({ remembered: false });
    await play();
    await user.click((await reviewed()).getByRole('button', { name: 'Cancel' }));
    expect(panel()).not.toBeInTheDocument();
    await play();
    await reviewed();
    expect(routeCalls()).toEqual([
      ['pick_external_program'],
      projectRequest,
      ['external_launch_preview', { installationId: '101', selectionId: '85' }],
      projectRequest,
      launchRequest,
    ]);
  });

  it.each([
    { label: 'refused', reply: failed, message: /profile config was not written/i },
    { label: 'unconfirmed', reply: uncertain, message: /could not confirm the write/i },
  ])('does not start the game after the $label config write', async ({ label, reply, message }) => {
    const { user, play, reviewed, routeCalls } = renderPlay({ apply: async () => reply });
    await play();
    await user.click((await reviewed()).getByRole('button', { name: 'Apply' }));
    const notice = await screen.findByText(message);
    expect(notice).toHaveTextContent(/game (?:did not start|was not started)/i);
    expect(notice).not.toHaveTextContent(/OpenMW|openmw\.cfg/i);
    if (label === 'unconfirmed') {
      // The combined Play remedy comes from the backend verbatim, not a UI copy.
      expect(notice).toHaveTextContent(uncertainText);
      expect(notice).not.toHaveTextContent(/was not written/i);
    }
    expect(routeCalls()).toEqual([projectRequest, launchRequest, playRequest]);
  });

  it('reports the written config when process launch subsequently fails', async () => {
    const { user, play, reviewed, routeCalls } = renderPlay({
      apply: async () => ({
        ok: false,
        error: {
          code: 'Io',
          message: 'the profile config was written, but the game did not start',
        },
      }),
    });
    await play();
    await user.click((await reviewed()).getByRole('button', { name: 'Apply' }));
    expect(await screen.findByText(/profile config was written, but the game did not start/i)).toBeInTheDocument();
    expect(routeCalls()).toEqual([projectRequest, launchRequest, playRequest]);
  });

  it('starts no review when the program picker is cancelled', async () => {
    const { play, panel, routeCalls } = renderPlay({
      remembered: false, chooseProgram: async () => ok(null),
    });
    await play();
    await waitFor(() => expect(routeCalls()).toEqual([['pick_external_program']]));
    expect(panel()).not.toBeInTheDocument();
  });

  it.each(['profile round trip', 'title change'] as const)('discards a late review after a %s', async (change) => {
    const pendingReview = deferred<unknown>();
    const { user, play, panel, routeCalls } = renderPlay({ review: () => pendingReview.promise });
    await play();
    await waitFor(() => expect(routeCalls()).toEqual([projectRequest, launchRequest]));

    const select = async (trigger: string, label: string | RegExp) => {
      await user.click(screen.getByRole('button', { name: trigger }));
      await user.click(screen.getByRole('menuitem', { name: label }));
      await waitFor(() => expect(screen.getByRole('button', { name: trigger })).toHaveTextContent(label));
    };
    if (change === 'profile round trip') {
      await select('Active profile', new RegExp(secondProfile.name));
      await select('Active profile', /Default/);
    } else {
      await select('Game installation', /Skyrim Special Edition/);
    }

    await act(async () => pendingReview.resolve(ok(launch)));
    expect(panel()).not.toBeInTheDocument();
    expect(routeCalls()).toEqual([projectRequest, launchRequest]);
  });

  it.each([
    { title: 'files + in-root', installation: managed },
    { title: 'config + external program', installation: external },
  ])('blocks Play for an unavailable $title installation across entry points', async ({ installation }) => {
    const { user, panel, routeCalls } = renderPlay({ installation, targetAvailable: false });
    const play = await screen.findByRole('button', { name: 'Play' });
    await waitFor(() => expect(play).toBeDisabled());
    await user.click(screen.getByRole('button', { name: 'Tools' }));
    expect(screen.getByRole('menuitem', { name: 'Launch game' })).toBeDisabled();
    await user.keyboard('{Escape}');
    fireEvent.keyDown(document.body, { key: 'l', ctrlKey: true });
    expect(panel()).not.toBeInTheDocument();
    expect(routeCalls()).toEqual([]);
  });

  it('uses the declared launch kind for an unfamiliar title key', async () => {
    const key = 'fixture_external';
    const { play, reviewed, routeCalls } = renderPlay({
      installation: { ...external, gameKey: key },
      games: {
        ...catalog,
        result: catalog.result.map((entry) => entry.key === external.gameKey ? { ...entry, key } : entry),
      },
    });
    await play();
    await reviewed();
    expect(routeCalls()).toEqual([projectRequest, launchRequest]);
  });

  it('starts nothing when the catalogue cannot be read', async () => {
    const { user, panel, routeCalls, catalogue } = renderPlay({ gamesFailure: true });
    await act(async () => {
      await catalogue;
    });
    await screen.findByRole('button', { name: 'Game installation' });
    await user.keyboard('{Control>}l{/Control}');
    expect(
      await screen.findByText(/game catalogue could not be read; nothing was started/i),
    ).toBeInTheDocument();
    expect(panel()).not.toBeInTheDocument();
    expect(routeCalls()).toEqual([]);
  });

  it.each([
    {
      label: 'an unknown title key',
      gameKey: 'fixture_unknown',
      games: catalog,
      report: /not in the game catalogue; nothing was started/i,
    },
    {
      label: 'a declared none launch kind',
      gameKey: external.gameKey,
      games: {
        ...catalog,
        result: catalog.result.map((entry) =>
          entry.key === external.gameKey ? { ...entry, launch: 'none' } : entry,
        ),
      },
      report: /not supported; nothing was started/i,
    },
  ])('starts nothing and reports $label', async ({ gameKey, games, report }) => {
    const { user, panel, routeCalls, catalogue } = renderPlay({
      installation: { ...external, gameKey },
      games,
    });
    await act(async () => {
      await catalogue;
    });
    await screen.findByRole('button', { name: 'Game installation' });
    await user.keyboard('{Control>}l{/Control}');
    expect(await screen.findByText(report)).toBeInTheDocument();
    expect(panel()).not.toBeInTheDocument();
    expect(routeCalls()).toEqual([]);
  });
});
