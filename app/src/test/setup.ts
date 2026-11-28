import '@testing-library/jest-dom/vitest';
import userEvent from '@testing-library/user-event';

// `userEvent.setup()` always replaces `navigator.clipboard` with its own stub,
// even when a test installed a clipboard first. Restore an explicitly provided
// clipboard so product clipboard code writes through the object the test owns.
const setup = userEvent.setup.bind(userEvent);
Object.defineProperty(userEvent, 'setup', {
  configurable: true,
  value: (...args: Parameters<typeof setup>) => {
    const clipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    const api = setup(...args);
    if (clipboard !== undefined) {
      Object.defineProperty(navigator, 'clipboard', clipboard);
    }
    return api;
  },
});
