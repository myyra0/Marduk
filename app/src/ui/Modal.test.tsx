import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { isModalOpen, Modal } from './Modal';

function Sheet({ onClose }: { onClose: () => void }) {
  return (
    <Modal title="Example" label="Example" onClose={onClose}>
      <p>Body</p>
    </Modal>
  );
}

describe('Modal', () => {
  it('marks the sheet open while mounted and clears it on unmount', () => {
    const onClose = vi.fn();
    const { unmount } = render(<Sheet onClose={onClose} />);

    expect(screen.getByRole('dialog', { name: 'Example' })).toHaveAttribute('open');
    expect(isModalOpen()).toBe(true);

    unmount();

    expect(isModalOpen()).toBe(false);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('closes on Escape', async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Sheet onClose={onClose} />);

    await user.keyboard('{Escape}');

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('keeps the native dialog open when the owner refuses the close', async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<Sheet onClose={onClose} />);
    const seen: boolean[] = [];
    const watch = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        seen.push(event.defaultPrevented);
      }
    };
    document.addEventListener('keydown', watch);

    try {
      await user.keyboard('{Escape}');
    } finally {
      document.removeEventListener('keydown', watch);
    }

    expect(seen).toEqual([true]);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('dialog', { name: 'Example' })).toHaveAttribute('open');
    expect(isModalOpen()).toBe(true);
  });
});
