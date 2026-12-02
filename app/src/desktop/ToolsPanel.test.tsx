import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { WorkspaceApi } from '../data/api';
import { initialWorkspace } from '../data/demo';
import { createDemoApi } from '../data/demoApi';
import type { Tool, WorkspaceData } from '../data/model';
import { WorkspaceProvider } from '../data/WorkspaceProvider';
import { ToolsPanel } from './DetailPanel';

const INSTALLATION = 'skyrim-se';

function tool(overrides: Partial<Tool> & Pick<Tool, 'id' | 'name'>): Tool {
  return {
    status: 'ready',
    note: 'Bundled with the game',
    lastRun: null,
    bundled: true,
    executable: `/game/${overrides.name}`,
    ...overrides,
  };
}

const TOOLS: Tool[] = [
  tool({ id: '1', name: 'SKSE', executable: '/game/skse64_loader.exe' }),
  tool({
    id: '9',
    name: 'Custom tool',
    bundled: false,
    note: 'Custom executable',
    executable: '/tools/custom.exe',
  }),
];

function workspace(patch: Partial<WorkspaceData> = {}): WorkspaceData {
  const seed = initialWorkspace();
  return {
    ...seed,
    activeInstallationId: INSTALLATION,
    installations: seed.installations.map((installation) => ({ ...installation })),
    tools: TOOLS.map((entry) => ({ ...entry })),
    toolActions: [],
    toolsError: null,
    ...patch,
  };
}

function apiWith(overrides: Partial<WorkspaceApi> = {}): WorkspaceApi {
  return {
    ...createDemoApi(initialWorkspace()),
    ...overrides,
  };
}

function renderPanel(data: WorkspaceData, api: WorkspaceApi) {
  return render(
    <WorkspaceProvider api={api}>
      <ToolsPanel data={data} />
    </WorkspaceProvider>,
  );
}

describe('tools panel', () => {
  it('lists discovered bundled and custom tools for the selected installation', () => {
    renderPanel(workspace(), apiWith());

    expect(screen.getByText('SKSE')).toBeInTheDocument();
    expect(screen.getByText('Custom tool')).toBeInTheDocument();
    expect(screen.getByText('Bundled')).toBeInTheDocument();
    expect(screen.getByText('Custom')).toBeInTheDocument();
  });

  it('runs the exact tool id through the workspace action', async () => {
    const user = userEvent.setup();
    const runTool = vi.fn(async () => workspace());
    renderPanel(workspace(), apiWith({ runTool }));

    await user.click(screen.getByRole('button', { name: 'Run SKSE' }));

    await waitFor(() => expect(runTool).toHaveBeenCalledWith('1'));
  });

  it('adds a custom executable from the native picker selection', async () => {
    const user = userEvent.setup();
    const pickToolExecutable = vi.fn(async () => ({
      selectionId: '41',
      label: 'custom.exe',
    }));
    const addTool = vi.fn(async () => workspace());
    renderPanel(workspace(), apiWith({ pickToolExecutable, addTool }));

    await user.click(screen.getByRole('button', { name: /add executable/i }));

    await waitFor(() =>
      expect(addTool).toHaveBeenCalledWith(INSTALLATION, '41', 'custom.exe'),
    );
    expect(pickToolExecutable).toHaveBeenCalledTimes(1);
  });

  it('blocks tool actions until an installation is selected', () => {
    renderPanel(
      workspace({ activeInstallationId: '', installations: [], tools: [] }),
      apiWith(),
    );

    expect(screen.getByText(/select an installation/i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /add executable/i })).toBeDisabled();
    expect(screen.queryByRole('button', { name: /^Run / })).not.toBeInTheDocument();
  });

  it('offers PAK restore only where the title declares it', async () => {
    const user = userEvent.setup();
    const rePakRestore = vi.fn(async () => workspace());
    const declared = renderPanel(
      workspace({ toolActions: ['re_pak_restore'] }),
      apiWith({ rePakRestore }),
    );

    await user.click(screen.getByRole('button', { name: /restore pak backups/i }));
    await waitFor(() => expect(rePakRestore).toHaveBeenCalledWith(INSTALLATION));

    declared.unmount();
    renderPanel(workspace({ toolActions: [] }), apiWith({ rePakRestore }));
    expect(
      screen.queryByRole('button', { name: /restore pak backups/i }),
    ).not.toBeInTheDocument();
  });
});
