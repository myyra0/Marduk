import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import { WorkspaceProvider } from '../../data/WorkspaceProvider';
import { createStubTransport } from '../../test/fixtureTransport';
import { createTauriTransport, type InvokeFn } from '../../transport/client';
import { SettingsDialog } from './SettingsDialog';

const empty = {
  installationId: null,
  profileId: null,
  configLabel: null,
  programLabel: null,
};
const scope = { installationId: '101', profileId: '102', configLabel: null, programLabel: null };
const bound = { ...scope, configLabel: 'openmw.cfg' };
const counts = { data: 3, content: 5, groundcover: 2, fallbackArchives: 4 };
const cwd = '/test/a config directory';
const argv = ['/test/OpenMW ; &', '--replace', 'config', '--config', cwd];

type Reply = { ok: true; result: unknown } | { ok: false; error: { code: string; message?: string } };
const ok = (result: unknown): Reply => ({ ok: true, result });
type Call = [command: string, args?: Record<string, unknown>];
type Status = {
  installationId: string | null;
  profileId: string | null;
  configLabel: string | null;
  programLabel: string | null;
};

async function openSettings(invoke: InvokeFn) {
  const user = userEvent.setup();
  const api = createTransportApi({
    ...createStubTransport().transport,
    // Keep workspace loading real through the fixture, but record real
    // OpenMW transport payloads at the native invoke boundary.
    ...Object.fromEntries(
      Object.entries(createTauriTransport(invoke)).filter(([method]) => /OpenMw|^openmw/.test(method)),
    ),
  });
  const data = await api.load();
  render(
    <WorkspaceProvider api={api}>
      <SettingsDialog data={data} onClose={() => {}} onSetup={() => {}} onReconfigure={() => {}} />
    </WorkspaceProvider>,
  );
  await user.click(screen.getByRole('tab', { name: 'OpenMW' }));
  const group = () => within(screen.getByRole('group', { name: 'OpenMW' }));
  const button = (name: string) => group().getByRole('button', { name });
  return { user, group, button };
}

function native(
  respond: (command: string, args: Record<string, unknown> | undefined) => Reply | Promise<Reply>,
) {
  const calls: Call[] = [];
  return {
    calls,
    invoke: (async (command, args) => {
      calls.push(args === undefined ? [command] : [command, args]);
      return respond(command, args);
    }) satisfies InvokeFn,
  };
}

function reply(table: Record<string, Reply>, command: string): Reply {
  const result = table[command];
  if (result === undefined) throw new Error(`Unexpected command: ${command}`);
  return result;
}

/** The command stream without the status reads that bracket each flow. */
function payloads(calls: Call[]): Call[] {
  return calls.filter(([command]) => command !== 'openmw_status');
}

const add = 'Add Morrowind (OpenMW)';
const changeConfig = 'Change openmw.cfg';
const play = 'Play';

function review(name: string) {
  return within(screen.getByRole('region', { name }));
}

describe('OpenMW Settings', () => {
  it('offers only Add until the selected installation is registered', async () => {
    const { calls, invoke } = native(() => ok(empty));
    const { button, group } = await openSettings(invoke);
    expect(await group().findByText('No OpenMW installation selected.')).toBeInTheDocument();
    expect(button(add)).toBeEnabled();
    for (const name of [changeConfig, play]) {
      expect(group().queryByRole('button', { name })).not.toBeInTheDocument();
    }
    expect(group().queryByRole('textbox')).not.toBeInTheDocument();
    expect(calls).toEqual([['openmw_status']]);
  });

  it('composes the folder pick, the config pick and one review into one Apply', async () => {
    let registered = false;
    let bound = false;
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_register') registered = true;
      if (command === 'openmw_bind_apply') bound = true;
      const status: Status = registered ? { ...scope, configLabel: bound ? 'openmw.cfg' : null } : empty;
      return reply({
        openmw_status: ok(status),
        pick_openmw_installation: ok({ selectionId: '81', label: 'Morrowind folder' }),
        pick_openmw_config: ok({ selectionId: '82', label: 'openmw.cfg' }),
        openmw_register: ok(null),
        openmw_bind_preview: ok({ planId: '83', label: 'openmw.cfg', bytes: 37 }),
        openmw_bind_apply: ok(null),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('No OpenMW installation selected.');

    await user.click(button(add));
    const setup = review('OpenMW setup review');
    expect(await setup.findByText('Morrowind folder')).toBeInTheDocument();
    expect(setup.getByText('openmw.cfg')).toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_installation'],
      ['pick_openmw_config'],
    ]);

    await user.click(setup.getByRole('button', { name: 'Apply' }));
    expect(
      await group().findByText('Registered Morrowind (OpenMW) and bound openmw.cfg.'),
    ).toBeInTheDocument();
    expect(group().queryByRole('region', { name: 'OpenMW setup review' })).not.toBeInTheDocument();
    expect(group().getByText('Bound config: openmw.cfg')).toBeInTheDocument();
    expect(button(play)).toBeEnabled();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_installation'],
      ['pick_openmw_config'],
      ['openmw_register', { selectionId: '81' }],
      ['openmw_bind_preview', { installationId: '101', selectionId: '82' }],
      ['openmw_bind_apply', { planId: '83' }],
    ]);
  });

  it('reports a binding failure after registration without losing the installation', async () => {
    let registered = false;
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_register') registered = true;
      return reply({
        openmw_status: ok(registered ? scope : empty),
        pick_openmw_installation: ok({ selectionId: '81', label: 'Morrowind folder' }),
        pick_openmw_config: ok({ selectionId: '82', label: 'openmw.cfg' }),
        openmw_register: ok(null),
        openmw_bind_preview: { ok: false, error: { code: 'TargetUnavailable' } },
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('No OpenMW installation selected.');
    await user.click(button(add));
    const first = review('OpenMW setup review');
    expect(await first.findByText('Morrowind folder')).toBeInTheDocument();
    await user.click(first.getByRole('button', { name: 'Apply' }));

    const alert = await group().findByRole('alert');
    expect(alert).toHaveTextContent(
      'Installation registered, but the config was not bound.',
    );
    expect(alert).toHaveTextContent('TargetUnavailable');
    expect(group().getByText('No openmw.cfg bound.')).toBeInTheDocument();
    expect(group().getByRole('button', { name: changeConfig })).toBeEnabled();
    expect(group().getByRole('button', { name: play })).toBeDisabled();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_installation'],
      ['pick_openmw_config'],
      ['openmw_register', { selectionId: '81' }],
      ['openmw_bind_preview', { installationId: '101', selectionId: '82' }],
    ]);
  });

  it('cancels an add without registering when either picker is cancelled', async () => {
    const { calls, invoke } = native((command) =>
      reply({
        openmw_status: ok(empty),
        pick_openmw_installation: ok({ selectionId: '81', label: 'Morrowind folder' }),
        pick_openmw_config: ok(null),
      }, command),
    );
    const { user, group } = await openSettings(invoke);
    await group().findByText('No OpenMW installation selected.');
    await user.click(group().getByRole('button', { name: add }));
    expect(
      await group().findByText('Selection cancelled. Nothing was registered.'),
    ).toBeInTheDocument();
    expect(group().queryByRole('region', { name: 'OpenMW setup review' })).not.toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_installation'],
      ['pick_openmw_config'],
    ]);
  });

  it('clears the setup review on Cancel without a request', async () => {
    const { calls, invoke } = native((command) =>
      reply({
        openmw_status: ok(empty),
        pick_openmw_installation: ok({ selectionId: '81', label: 'Morrowind folder' }),
        pick_openmw_config: ok({ selectionId: '82', label: 'openmw.cfg' }),
      }, command),
    );
    const { user, group } = await openSettings(invoke);
    await group().findByText('No OpenMW installation selected.');
    await user.click(group().getByRole('button', { name: add }));
    const setup = review('OpenMW setup review');
    await user.click(await setup.findByRole('button', { name: 'Cancel' }));
    expect(group().queryByRole('region', { name: 'OpenMW setup review' })).not.toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_installation'],
      ['pick_openmw_config'],
    ]);
  });

  it('rebinds a changed config through the picker and its review', async () => {
    let applied = false;
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_bind_apply') applied = true;
      return reply({
        openmw_status: ok(applied ? bound : scope),
        pick_openmw_config: ok({ selectionId: '82', label: 'openmw.cfg' }),
        openmw_bind_preview: ok({ planId: '83', label: 'openmw.cfg', bytes: 37 }),
        openmw_bind_apply: ok(null),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('No openmw.cfg bound.');
    await user.click(button(changeConfig));
    const panel = review('OpenMW config binding review');
    expect(await panel.findByText('openmw.cfg')).toBeInTheDocument();
    expect(panel.getByText('37 bytes')).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'Apply' }));
    expect(await group().findByText('Bound openmw.cfg.')).toBeInTheDocument();
    expect(group().getByText('Bound config: openmw.cfg')).toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_config'],
      ['openmw_bind_preview', { installationId: '101', selectionId: '82' }],
      ['openmw_bind_apply', { planId: '83' }],
    ]);
  });

  it('does not bind a cancelled config pick', async () => {
    const { calls, invoke } = native((command) =>
      reply({ openmw_status: ok(bound), pick_openmw_config: ok(null) }, command),
    );
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(changeConfig));
    expect(
      await group().findByText('Selection cancelled. Nothing was bound.'),
    ).toBeInTheDocument();
    expect(group().queryByRole('button', { name: 'Apply' })).not.toBeInTheDocument();
    expect(payloads(calls)).toEqual([['pick_openmw_config']]);
  });

  it('plays only after a profile exists and the config is bound', async () => {
    const { invoke } = native((command) =>
      reply({ openmw_status: ok({ ...bound, profileId: null }) }, command),
    );
    const { group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    expect(button(changeConfig)).toBeEnabled();
    expect(button(play)).toBeDisabled();
  });

  it('picks one program, reviews counts and exact argv, and applies nothing before Apply', async () => {
    let remembered = false;
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_launch_preview') remembered = true;
      return reply({
        openmw_status: ok(remembered ? { ...bound, programLabel: 'OpenMW ; &' } : bound),
        pick_openmw_program: ok({ selectionId: '85', label: 'OpenMW ; &' }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
        openmw_project_apply: ok(counts),
        openmw_launch_apply: ok({ pid: 4242 }),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    expect(button(play)).toBeEnabled();
    await user.click(button(play));

    const panel = review('OpenMW launch review');
    for (const line of ['Data: 3', 'Content: 5', 'Groundcover: 2', 'Fallback archives: 4']) {
      expect(await panel.findByText(line)).toBeInTheDocument();
    }
    const args = within(panel.getByRole('list', { name: 'Arguments' }));
    expect(args.getAllByRole('listitem').map((item) => item.textContent)).toEqual(argv);
    expect(panel.getByText(`Working directory: ${cwd}`)).toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_program'],
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101', selectionId: '85' }],
    ]);
    expect(
      group().queryByText('Profile config written. Started OpenMW (PID 4242).'),
    ).not.toBeInTheDocument();

    await user.click(panel.getByRole('button', { name: 'Apply' }));
    expect(
      await group().findByText('Profile config written. Started OpenMW (PID 4242).'),
    ).toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_program'],
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101', selectionId: '85' }],
      ['openmw_project_apply', { planId: '84' }],
      ['openmw_launch_apply', { planId: '86' }],
    ]);
    expect(group().getByText('Bound config: openmw.cfg')).toBeInTheDocument();
  });

  it('reuses the remembered program and drops a pending binding review', async () => {
    const { calls, invoke } = native((command) =>
      reply({
        openmw_status: ok({ ...bound, programLabel: 'OpenMW ; &' }),
        pick_openmw_config: ok({ selectionId: '82', label: 'openmw.cfg' }),
        openmw_bind_preview: ok({ planId: '83', label: 'openmw.cfg', bytes: 37 }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
      }, command),
    );
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(changeConfig));
    expect(await screen.findByRole('region', { name: 'OpenMW config binding review' })).toBeInTheDocument();

    await user.click(button(play));
    expect(
      await screen.findByRole('region', { name: 'OpenMW launch review' }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole('region', { name: 'OpenMW config binding review' }),
    ).not.toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['pick_openmw_config'],
      ['openmw_bind_preview', { installationId: '101', selectionId: '82' }],
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101' }],
    ]);
  });

  it('starts nothing when the profile write fails', async () => {
    const { calls, invoke } = native((command) =>
      reply({
        openmw_status: ok({ ...bound, programLabel: 'OpenMW ; &' }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
        openmw_project_apply: { ok: false, error: { code: 'StalePlan' } },
        openmw_launch_apply: ok({ pid: 4242 }),
      }, command),
    );
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(play));
    const panel = review('OpenMW launch review');
    await user.click(await panel.findByRole('button', { name: 'Apply' }));

    const alert = await group().findByRole('alert');
    expect(alert).toHaveTextContent('The profile config was not written and OpenMW was not started.');
    expect(alert).toHaveTextContent('StalePlan');
    expect(group().queryByRole('region', { name: 'OpenMW launch review' })).not.toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101' }],
      ['openmw_project_apply', { planId: '84' }],
    ]);
    expect(button(play)).toBeEnabled();
  });

  it('describes an uncertain profile write without claiming it was not written', async () => {
    const uncertain =
      'could not confirm the write; a backup was retained next to openmw.cfg; check before retrying';
    const { calls, invoke } = native((command) =>
      reply({
        openmw_status: ok({ ...bound, programLabel: 'OpenMW ; &' }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
        openmw_project_apply: { ok: false, error: { code: 'Io', message: uncertain } },
        openmw_launch_apply: ok({ pid: 4242 }),
      }, command),
    );
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(play));
    const panel = review('OpenMW launch review');
    await user.click(await panel.findByRole('button', { name: 'Apply' }));

    const alert = await group().findByRole('alert');
    expect(alert).toHaveTextContent('OpenMW did not start.');
    expect(alert).toHaveTextContent(uncertain);
    expect(alert).not.toHaveTextContent('was not written');
    expect(group().queryByRole('region', { name: 'OpenMW launch review' })).not.toBeInTheDocument();
    expect(payloads(calls)).toEqual([
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101' }],
      ['openmw_project_apply', { planId: '84' }],
    ]);
    expect(button(play)).toBeEnabled();
  });

  it('reports a launch failure after the profile write', async () => {
    const { calls, invoke } = native((command) =>
      reply({
        openmw_status: ok({ ...bound, programLabel: 'OpenMW ; &' }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
        openmw_project_apply: ok(counts),
        openmw_launch_apply: { ok: false, error: { code: 'Io' } },
      }, command),
    );
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(play));
    const panel = review('OpenMW launch review');
    await user.click(await panel.findByRole('button', { name: 'Apply' }));

    const alert = await group().findByRole('alert');
    expect(alert).toHaveTextContent('The profile config was written, but OpenMW did not start.');
    expect(alert).toHaveTextContent('OpenMW was not started');
    expect(payloads(calls)).toEqual([
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101' }],
      ['openmw_project_apply', { planId: '84' }],
      ['openmw_launch_apply', { planId: '86' }],
    ]);
  });

  it('disables competing actions while Apply is pending and reports a typed refusal', async () => {
    let resolveApply: (reply: Reply) => void = () => {};
    const pendingApply = new Promise<Reply>((resolve) => {
      resolveApply = resolve;
    });
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_project_apply') return pendingApply;
      return reply({
        openmw_status: ok({ ...bound, programLabel: 'OpenMW ; &' }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(play));
    const panel = review('OpenMW launch review');
    const apply = await panel.findByRole('button', { name: 'Apply' });
    await user.click(apply);
    expect(apply).toBeDisabled();
    for (const name of [changeConfig, play]) {
      expect(button(name)).toBeDisabled();
    }
    expect(panel.getByRole('button', { name: 'Cancel' })).toBeDisabled();

    resolveApply({ ok: false, error: { code: 'StalePlan' } });
    expect(await group().findByRole('alert')).toHaveTextContent('StalePlan');
    expect(group().queryByRole('region', { name: 'OpenMW launch review' })).not.toBeInTheDocument();
    expect(button(changeConfig)).toBeEnabled();
    expect(button(play)).toBeEnabled();
    expect(payloads(calls)).toEqual([
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_launch_preview', { installationId: '101' }],
      ['openmw_project_apply', { planId: '84' }],
    ]);
  });

  it('blocks tab changes and close until the OpenMW apply settles', async () => {
    const uncertain =
      'could not confirm the write; a backup was retained next to openmw.cfg; check before retrying';
    let resolveApply: (reply: Reply) => void = () => {};
    const pendingApply = new Promise<Reply>((resolve) => {
      resolveApply = resolve;
    });
    const { invoke } = native((command) => {
      if (command === 'openmw_project_apply') return pendingApply;
      return reply({
        openmw_status: ok({ ...bound, programLabel: 'OpenMW ; &' }),
        openmw_project_preview: ok({ planId: '84', counts }),
        openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(play));
    const panel = review('OpenMW launch review');
    await user.click(await panel.findByRole('button', { name: 'Apply' }));

    const openmwTab = screen.getByRole('tab', { name: 'OpenMW' });
    const otherTab = screen.getByRole('tab', { name: 'Appearance' });
    expect(otherTab).toBeDisabled();
    await user.click(otherTab);
    expect(openmwTab).toHaveAttribute('aria-selected', 'true');
    expect(group().getByText('Bound config: openmw.cfg')).toBeInTheDocument();
    expect(button(play)).toBeDisabled();

    const close = screen.getByRole('button', { name: 'Close' });
    expect(close).toBeDisabled();
    await user.click(close);
    await user.keyboard('{Escape}');
    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeInTheDocument();

    resolveApply({ ok: false, error: { code: 'Io', message: uncertain } });
    expect(await group().findByRole('alert')).toHaveTextContent(uncertain);
    expect(otherTab).toBeEnabled();
    await user.click(otherTab);
    expect(screen.getByRole('tab', { name: 'Appearance' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('group', { name: 'OpenMW' })).not.toBeInTheDocument();
  });
});
