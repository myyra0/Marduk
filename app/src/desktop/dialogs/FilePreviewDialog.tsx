import { useEffect, useRef, useState } from 'react';

import { Modal } from '../../ui/Modal';
import type {
  FileIndexScope,
  FileOrigin,
  ImagePreviewContent,
  ImagePreviewReason,
} from '../../transport/wire';

/**
 * One read-only image preview bound to a reviewed file origin.
 *
 * `load` is the single host seam. It receives the exact request — scope,
 * generation and origin — and returns the normalized image or a typed
 * unavailable reason. The dialog never writes, never asks for a path and
 * never repairs a reply: a result for a superseded request must be dropped
 * so a late image cannot become current.
 *
 * Scale, pan and fit are presentation only. Image edits go through the
 * reviewed file-mutation route, not this dialog.
 */
export type FilePreviewRequest = {
  scope: FileIndexScope;
  generation: number;
  origin: FileOrigin;
};

export type FilePreviewLoader = (request: FilePreviewRequest) => Promise<ImagePreviewContent>;

type PreviewState =
  | { kind: 'loading' }
  | ImagePreviewContent;

/** The effect key: stable across parent renders that rebuild the request. */
function requestKey(request: FilePreviewRequest): string {
  return [
    request.scope.installationId,
    request.scope.profileId,
    request.scope.revision,
    request.scope.indexId,
    request.generation,
    request.origin.kind,
    JSON.stringify(request.origin),
  ].join('\u0000');
}

function reasonText(reason: ImagePreviewReason): string {
  switch (reason.reason) {
    case 'unsupported_format':
      return 'This image format is not supported.';
    case 'image_too_large':
      return `The image is too large (${reason.width} × ${reason.height} pixels).`;
    case 'limit_exceeded':
      return 'The image exceeds the preview limit.';
    case 'corrupt':
      return 'The image is damaged or could not be read.';
    case 'wrong_member':
      return 'The selected archive member is not available.';
    case 'missing':
      return 'The file is missing.';
  }
}

export function FilePreviewDialog({
  request,
  load,
  label,
  onClose,
}: {
  request: FilePreviewRequest;
  load: FilePreviewLoader;
  label: string;
  onClose: () => void;
}) {
  const [state, setState] = useState<PreviewState>({ kind: 'loading' });
  const current = useRef(0);
  const key = requestKey(request);

  useEffect(() => {
    const ticket = ++current.current;
    setState({ kind: 'loading' });
    let live = true;
    load(request).then(
      (content) => {
        if (live && current.current === ticket) {
          setState(content);
        }
      },
      () => {
        if (live && current.current === ticket) {
          setState({ kind: 'unavailable', reason: { reason: 'corrupt' } });
        }
      },
    );
    return () => {
      live = false;
    };
    // The key covers the exact request fields a host may rebuild on each render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, load]);

  return (
    <Modal
      title={`Preview ${label}`}
      label={`Preview ${label}`}
      onClose={onClose}
      wide
      closeText="Close"
    >
      {state.kind === 'loading' && (
        <p className="caption" role="status">
          Reading preview…
        </p>
      )}
      {state.kind === 'unavailable' && (
        <p className="caption" role="status">
          {reasonText(state.reason)}
        </p>
      )}
      {state.kind === 'image' && (
        <div className="stack" style={{ gap: 8 }}>
          <img
            alt={`${label} preview`}
            src={`data:${state.mime};base64,${state.bytes}`}
            width={state.width}
            height={state.height}
            style={{ maxWidth: '100%', height: 'auto' }}
          />
          <p className="caption">
            {state.width} × {state.height} pixels
          </p>
        </div>
      )}
    </Modal>
  );
}
