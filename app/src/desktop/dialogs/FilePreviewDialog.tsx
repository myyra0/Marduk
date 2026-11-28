import { Modal } from '../../ui/Modal';
import type {
  FileIndexScope,
  FileOrigin,
  ImagePreviewContent,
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

export function FilePreviewDialog({
  label,
  onClose,
}: {
  request: FilePreviewRequest;
  load: FilePreviewLoader;
  label: string;
  onClose: () => void;
}) {
  return (
    <Modal
      title={`Preview ${label}`}
      label={`Preview ${label}`}
      onClose={onClose}
      wide
      closeText="Close"
    >
      <p className="caption" role="status">
        Image previews are not wired yet. Nothing has been read or changed.
      </p>
    </Modal>
  );
}
