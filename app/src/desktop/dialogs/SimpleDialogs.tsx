import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { deployedProfile, type WorkspaceData } from '../../data/model';
import { Modal } from '../../ui/Modal';

export function RestoreDialog({
  data,
  onClose,
  onRestored,
}: {
  data: WorkspaceData;
  onClose: () => void;
  onRestored: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [busy, setBusy] = useState(false);
  const deployed = deployedProfile(data);

  async function restore() {
    setBusy(true);
    const next = await mutate(() => api.restore());
    setBusy(false);
    if (next !== null) {
      toast('Restored the game folder. The deployed files were removed.');
      onRestored();
    }
  }

  return (
    <Modal
      title="Restore deployment?"
      subtitle={deployed === undefined ? 'Nothing is deployed.' : `${deployed.name} is deployed.`}
      onClose={onClose}
      narrow
      label="Restore deployment"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn--primary"
            onClick={() => void restore()}
            disabled={busy || deployed === undefined}
          >
            {busy ? 'Restoring…' : 'Restore deployment'}
          </button>
        </>
      }
    >
      <div className="stack stack--16">
        <p>
          Restore removes the files Marduk deployed and puts the retained originals back in the game
          folder. Mods stay in the library and keep their order.
        </p>
        <div className="callout">
          Captured files are kept. If restore is interrupted, Marduk finishes or rolls it back on
          the next start before anything else is written.
        </div>
      </div>
    </Modal>
  );
}
