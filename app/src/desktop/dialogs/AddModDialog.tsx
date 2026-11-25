import { useState, type FormEvent } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { Modal } from '../../ui/Modal';

export function AddModDialog({ onClose }: { onClose: () => void }) {
  const { api, mutate, toast } = useWorkspace();
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (name.trim() === '' || busy) {
      return;
    }
    setBusy(true);
    const next = await mutate(() => api.addMod(name, 'archive'));
    setBusy(false);
    if (next !== null) {
      toast(`Added ${name.trim()} to the library.`);
      onClose();
    }
  }

  return (
    <Modal
      title="Import archive"
      onClose={onClose}
      narrow
      label="Import archive"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="submit"
            form="add-mod-form"
            className="btn btn--primary"
            disabled={name.trim() === '' || busy}
          >
            {busy ? 'Importing…' : 'Import archive'}
          </button>
        </>
      }
    >
      <form id="add-mod-form" className="stack stack--16" onSubmit={submit}>
        <p className="caption">
          The native file picker opens after you continue. Cancelling it adds nothing.
        </p>
        <div className="field">
          <label htmlFor="add-mod-name">Mod name</label>
          <input
            id="add-mod-name"
            className="input input--lg"
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder="e.g. Static Mesh Improvement Mod"
            autoComplete="off"
            autoFocus
          />
        </div>
      </form>
    </Modal>
  );
}
