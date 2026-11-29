import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { createDemoApi } from '../../data/demoApi';
import { DesktopApp } from '../DesktopApp';

const mods = () => screen.queryByRole('listbox', { name: /mods, low priority to high priority/i });

async function openNewProfileSheet() {
  const user = userEvent.setup();
  render(<DesktopApp api={createDemoApi()} />);
  await screen.findByRole('listbox', { name: /mods, low priority to high priority/i });
  await user.click(screen.getByRole('button', { name: 'Active profile' }));
  await user.click(screen.getByRole('menuitem', { name: 'Manage profiles' }));
  await user.click(await screen.findByRole('button', { name: 'New profile' }));
  const sheet = screen.getByRole('dialog', { name: 'New profile' });
  return { user, sheet };
}

describe('ProfilesScreen', () => {
  it('keeps shell shortcuts from taking focus or navigating behind the New profile sheet', async () => {
    const { user, sheet } = await openNewProfileSheet();
    const name = within(sheet).getByRole('textbox', { name: 'Profile name' });
    const search = screen.getByRole('textbox', { name: 'Search mods' });
    expect(name).toHaveFocus();

    await user.keyboard('{Control>}k{/Control}');
    expect(search).not.toHaveFocus();
    expect(name).toHaveFocus();

    await user.keyboard('Draft profile');
    expect(name).toHaveValue('Draft profile');
    expect(search).toHaveValue('');
    expect(mods()).not.toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Profiles' })).toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: 'New profile' })).toHaveAttribute('open');
  });
});
