import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createTransportApi } from '../../data/transportApi';
import { WorkspaceProvider } from '../../data/WorkspaceProvider';
import { createStubTransport } from '../../test/fixtureTransport';
import { createTauriTransport, type InvokeFn } from '../../transport/client';
import { SettingsDialog } from './SettingsDialog';

const scope = { installationId: '101', profileId: '102', configLabel: null };
const bound = { ...scope, configLabel: 'openmw.cfg' };
const counts = { data: 3, content: 5, groundcover: 2, fallbackArchives: 4 };
const cwd = '/test/a config directory';
const argv = ['/test/OpenMW ; &', '--replace', 'config', '--config', cwd];

type Reply = { ok: true; result: unknown } | { ok: false; error: { code: string; message?: string } };
const ok = (result: unknown): Reply => ({ ok: true, result });
type Call = [command: string, args?: Record<string, unknown>];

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

function native(respond: (command: string) => Reply | Promise<Reply>) {
  const calls: Call[] = [];
  return {
    calls,
    invoke: (async (command, args) => {
      calls.push(args === undefined ? [command] : [command, args]);
      return respond(command);
    }) satisfies InvokeFn,
  };
}

function reply(table: Record<string, Reply>, command: string): Reply {
  const result = table[command];
  if (result === undefined) throw new Error(`Unexpected command: ${command}`);
  return result;
}

const add = 'Add Morrowind (OpenMW)';
const chooseConfig = 'Choose openmw.cfg';
const writeConfig = 'Write profile config';
const chooseProgram = 'Choose OpenMW program';
const play = 'Play';

function review(name: string) {
  return within(screen.getByRole('region', { name }));
}

describe('OpenMW Settings', () => {
  it('disables dependent operations until the selected installation is registered', async () => {
    const { calls, invoke } = native((command) =>
      reply({ openmw_status: ok({ installationId: null, profileId: null, configLabel: null }) }, command),
    );
    const { button, group } = await openSettings(invoke);
    expect(await group().findByText('No OpenMW installation selected.')).toBeInTheDocument();
    expect(button(add)).toBeEnabled();
    for (const name of [chooseConfig, writeConfig, chooseProgram, play]) {
      expect(button(name)).toBeDisabled();
    }
    expect(group().queryByRole('textbox')).not.toBeInTheDocument();
    expect(calls).toEqual([['openmw_status']]);
  });

  it('registers only the opaque native folder pick and only after Apply', async () => {
    let registered = false;
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_register') registered = true;
      return reply({
        openmw_status: ok(registered ? scope : { installationId: null, profileId: null, configLabel: null }),
        pick_openmw_installation: ok({ selectionId: '81', label: 'Morrowind folder' }),
        openmw_register: ok(null),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('No OpenMW installation selected.');
    await user.click(button(add));
    const panel = review('OpenMW registration review');
    expect(panel.getByText('Morrowind folder')).toBeInTheDocument();
    expect(calls).toEqual([['openmw_status'], ['pick_openmw_installation']]);
    await user.click(panel.getByRole('button', { name: 'Apply' }));
    expect(await group().findByText('No openmw.cfg bound.')).toBeInTheDocument();
    expect(calls).toEqual([
      ['openmw_status'],
      ['pick_openmw_installation'],
      ['openmw_register', { selectionId: '81' }],
      ['openmw_status'],
    ]);
  });

  it('reviews the config label and byte count before binding an opaque plan', async () => {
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
    expect(button(chooseConfig)).toBeEnabled();
    expect(button(writeConfig)).toBeDisabled();
    expect(button(play)).toBeDisabled();
    await user.click(button(chooseConfig));
    const panel = review('OpenMW config binding review');
    expect(panel.getByText('openmw.cfg')).toBeInTheDocument();
    expect(panel.getByText('37 bytes')).toBeInTheDocument();
    expect(calls).toEqual([
      ['openmw_status'],
      ['pick_openmw_config'],
      ['openmw_bind_preview', { installationId: '101', selectionId: '82' }],
    ]);
    await user.click(panel.getByRole('button', { name: 'Apply' }));
    expect(await group().findByText('Bound config: openmw.cfg')).toBeInTheDocument();
    expect(button(writeConfig)).toBeEnabled();
    expect(calls.slice(3)).toEqual([['openmw_bind_apply', { planId: '83' }], ['openmw_status']]);
  });

  it('does not preview or bind a cancelled native file pick', async () => {
    const { calls, invoke } = native((command) =>
      reply({ openmw_status: ok(scope), pick_openmw_config: ok(null) }, command),
    );
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('No openmw.cfg bound.');
    await user.click(button(chooseConfig));
    expect(button(chooseConfig)).toBeEnabled();
    expect(button(writeConfig)).toBeDisabled();
    expect(group().queryByRole('button', { name: 'Apply' })).not.toBeInTheDocument();
    expect(calls).toEqual([['openmw_status'], ['pick_openmw_config']]);
  });

  it('projects only the selected profile and never applies a cancelled review', async () => {
    const { calls, invoke } = native((command) => reply({
      openmw_status: ok(bound),
      openmw_project_preview: ok({ planId: '84', counts }),
      openmw_project_apply: ok(counts),
    }, command));
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(writeConfig));
    const panel = review('OpenMW profile config review');
    for (const line of ['Data: 3', 'Content: 5', 'Groundcover: 2', 'Fallback archives: 4']) {
      expect(panel.getByText(line)).toBeInTheDocument();
    }
    const preview = ['openmw_project_preview', { installationId: '101', profileId: '102' }];
    expect(calls).toEqual([['openmw_status'], preview]);
    await user.click(panel.getByRole('button', { name: 'Cancel' }));
    expect(group().queryByRole('button', { name: 'Apply' })).not.toBeInTheDocument();
    expect(calls).toEqual([['openmw_status'], preview]);
    await user.click(button(writeConfig));
    await user.click(review('OpenMW profile config review').getByRole('button', { name: 'Apply' }));
    expect(await group().findByText('Profile config written.')).toBeInTheDocument();
    expect(calls).toEqual([
      ['openmw_status'], preview, preview, ['openmw_project_apply', { planId: '84' }],
    ]);
  });

  it('disables writes without a selected profile even when config is bound', async () => {
    const { invoke } = native((command) =>
      reply({ openmw_status: ok({ ...bound, profileId: null }) }, command),
    );
    const { group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    expect(button(writeConfig)).toBeDisabled();
    expect(button(chooseConfig)).toBeEnabled();
    expect(button(chooseProgram)).toBeEnabled();
    expect(button(play)).toBeDisabled();
  });

  it('shows each exact argv entry and cwd, then submits only the launch review ID', async () => {
    const { calls, invoke } = native((command) => reply({
      openmw_status: ok(bound),
      pick_openmw_program: ok({ selectionId: '85', label: 'OpenMW ; &' }),
      openmw_launch_preview: ok({ planId: '86', argv, cwd, encoding: 'utf8' }),
      openmw_launch_apply: ok({ pid: 4242 }),
    }, command));
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    expect(button(play)).toBeDisabled();
    await user.click(button(chooseProgram));
    expect(button(play)).toBeEnabled();
    expect(calls).toEqual([['openmw_status'], ['pick_openmw_program']]);
    await user.click(button(play));
    const panel = review('OpenMW launch review');
    const args = within(panel.getByRole('list', { name: 'Arguments' }));
    expect(args.getAllByRole('listitem').map((item) => item.textContent)).toEqual(argv);
    expect(panel.getByText(`Working directory: ${cwd}`)).toBeInTheDocument();
    expect(calls).toEqual([
      ['openmw_status'],
      ['pick_openmw_program'],
      ['openmw_launch_preview', { installationId: '101', selectionId: '85' }],
    ]);
    await user.click(panel.getByRole('button', { name: 'Apply' }));
    expect(await group().findByText('Started OpenMW (PID 4242).')).toBeInTheDocument();
    expect(calls.slice(3)).toEqual([['openmw_launch_apply', { planId: '86' }]]);
    expect(button(play)).toBeDisabled();
  });

  it('disables competing writes while Apply is pending and reports a typed refusal', async () => {
    let resolveApply: (reply: Reply) => void = () => {};
    const pendingApply = new Promise<Reply>((resolve) => { resolveApply = resolve; });
    const { calls, invoke } = native((command) => {
      if (command === 'openmw_project_apply') return pendingApply;
      return reply({
        openmw_status: ok(bound), openmw_project_preview: ok({ planId: '84', counts }),
      }, command);
    });
    const { user, group, button } = await openSettings(invoke);
    await group().findByText('Bound config: openmw.cfg');
    await user.click(button(writeConfig));
    const apply = review('OpenMW profile config review').getByRole('button', { name: 'Apply' });
    await user.click(apply);
    expect(apply).toBeDisabled();
    for (const name of [add, chooseConfig, writeConfig, chooseProgram, play]) {
      expect(button(name)).toBeDisabled();
    }
    resolveApply({ ok: false, error: { code: 'StalePlan' } });
    expect(await group().findByRole('alert')).toHaveTextContent('StalePlan');
    expect(group().queryByRole('button', { name: 'Apply' })).not.toBeInTheDocument();
    expect(button(writeConfig)).toBeEnabled();
    expect(calls).toEqual([
      ['openmw_status'],
      ['openmw_project_preview', { installationId: '101', profileId: '102' }],
      ['openmw_project_apply', { planId: '84' }],
    ]);
  });
});
