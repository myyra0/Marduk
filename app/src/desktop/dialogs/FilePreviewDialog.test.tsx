import { act, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type {
  FileIndexScope,
  FileOrigin,
  ImagePreviewContent,
} from '../../transport/wire';
import {
  FilePreviewDialog,
  type FilePreviewLoader,
  type FilePreviewRequest,
} from './FilePreviewDialog';

// A 1x1 PNG; the DTO, not the bytes, names the dimensions under test.
const PNG_BASE64 =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';

const SCOPE: FileIndexScope = {
  installationId: '1',
  profileId: '2',
  revision: 'a'.repeat(64),
  indexId: 'index-1',
};

const ORIGIN: FileOrigin = {
  kind: 'mod',
  memberId: '10',
  modId: '11',
  source: 'textures/preview/pixel.png',
};

const REQUEST: FilePreviewRequest = { scope: SCOPE, generation: 1, origin: ORIGIN };

const IMAGE: ImagePreviewContent = {
  kind: 'image',
  mime: 'image/png',
  width: 1,
  height: 1,
  bytes: PNG_BASE64,
};

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => {
    resolve = settle;
  });
  return { promise, resolve };
}

function renderDialog(
  overrides: {
    request?: FilePreviewRequest;
    load?: FilePreviewLoader;
    label?: string;
    onClose?: () => void;
  } = {},
) {
  const load = overrides.load ?? vi.fn(async () => IMAGE);
  render(
    <FilePreviewDialog
      request={overrides.request ?? REQUEST}
      load={load}
      label={overrides.label ?? 'pixel.png'}
      onClose={overrides.onClose ?? (() => {})}
    />,
  );
  return { load };
}

describe('FilePreviewDialog', () => {
  it('asks for the exact bound origin and renders the normalized image', async () => {
    const load = vi.fn<FilePreviewLoader>(async () => IMAGE);
    renderDialog({ load });

    const dialog = await screen.findByRole('dialog', { name: 'Preview pixel.png' });
    expect(load).toHaveBeenCalledTimes(1);
    expect(load).toHaveBeenCalledWith(REQUEST);
    const request = load.mock.calls[0]![0];
    expect(Object.keys(request)).toEqual(['scope', 'generation', 'origin']);
    expect(request.origin).not.toHaveProperty('path');
    expect(request.generation).toBe(1);
    expect(request.scope.indexId).toBe(SCOPE.indexId);

    const image = await within(dialog).findByRole('img', { name: 'pixel.png preview' });
    expect(image).toHaveAttribute('src', `data:image/png;base64,${PNG_BASE64}`);
    expect(image).toHaveAttribute('width', '1');
    expect(image).toHaveAttribute('height', '1');
    expect(within(dialog).getByText('1 × 1 pixels')).toBeInTheDocument();
  });

  it('drops a superseded reply instead of making it current', async () => {
    const first = deferred<ImagePreviewContent>();
    const second = deferred<ImagePreviewContent>();
    const load = vi.fn((request: FilePreviewRequest) =>
      request.generation === 1 ? first.promise : second.promise,
    );

    const { rerender } = render(
      <FilePreviewDialog
        request={REQUEST}
        load={load}
        label="pixel.png"
        onClose={() => {}}
      />,
    );
    rerender(
      <FilePreviewDialog
        request={{ ...REQUEST, generation: 2, origin: { ...ORIGIN, source: 'textures/other.png' } }}
        load={load}
        label="other.png"
        onClose={() => {}}
      />,
    );
    expect(load).toHaveBeenCalledTimes(2);

    await act(async () => {
      second.resolve({ ...IMAGE, width: 8, height: 8 });
    });
    expect(await screen.findByText('8 × 8 pixels')).toBeInTheDocument();

    await act(async () => {
      first.resolve({ ...IMAGE, width: 4, height: 4 });
    });
    await waitFor(() => expect(screen.queryByText('4 × 4 pixels')).toBeNull());
    expect(screen.getAllByRole('img')).toHaveLength(1);
    expect(screen.getByText('8 × 8 pixels')).toBeInTheDocument();
  });

  it.each([
    ['unsupported format', { reason: 'unsupported_format' } as const, /not supported/i],
    [
      'oversized image',
      { reason: 'image_too_large', width: 100_000, height: 100_000 } as const,
      /too large/i,
    ],
    ['byte limit', { reason: 'limit_exceeded', kind: 'ImageBytes' } as const, /limit/i],
    ['corrupt bytes', { reason: 'corrupt' } as const, /damaged|could not be read/i],
  ])('shows the typed %s reason without an image', async (_name, reason, message) => {
    renderDialog({
      load: vi.fn(async (): Promise<ImagePreviewContent> => ({ kind: 'unavailable', reason })),
    });

    const dialog = await screen.findByRole('dialog', { name: 'Preview pixel.png' });
    const status = await within(dialog).findByRole('status');
    expect(status).toHaveTextContent(message);
    expect(within(dialog).queryByRole('img')).toBeNull();
  });

  it('offers no write or export action', async () => {
    renderDialog();

    const dialog = await screen.findByRole('dialog', { name: 'Preview pixel.png' });
    expect(await within(dialog).findByRole('img')).toBeInTheDocument();
    expect(
      within(dialog).queryByRole('button', {
        name: /save|apply|export|write|overwrite|replace|upload/i,
      }),
    ).toBeNull();
  });

  it('closes without letting a pending read land', async () => {
    const pending = deferred<ImagePreviewContent>();
    const load = vi.fn(() => pending.promise);
    const onClose = vi.fn();

    const { unmount } = render(
      <FilePreviewDialog
        request={REQUEST}
        load={load}
        label="pixel.png"
        onClose={onClose}
      />,
    );
    await waitFor(() => expect(load).toHaveBeenCalledTimes(1));
    unmount();

    await act(async () => {
      pending.resolve(IMAGE);
    });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(load).toHaveBeenCalledTimes(1);
  });
});
