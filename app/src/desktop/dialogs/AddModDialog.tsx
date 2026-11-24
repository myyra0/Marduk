import { useRef, useState, type FormEvent } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { Icon } from '../../ui/Icon';
import { Modal } from '../../ui/Modal';

export function AddModDialog({ onClose }: { onClose: () => void }) {
  const { api, mutate, toast } = useWorkspace();
  const [name, setName] = useState('');
  const [file, setFile] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const picker = useRef<HTMLInputElement>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (name.trim() === '' || busy) {
      return;
    }
    setBusy(true);
    const next = await mutate(() => api.addMod(name, file ?? undefined));
    setBusy(false);
    if (next !== null) {
      toast(`Added ${name.trim()} to the library.`);
      onClose();
    }
  }

  return (
    <Modal
      title="Add mod"
      onClose={onClose}
      narrow
      label="Add mod"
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
            {busy ? 'Adding…' : 'Add mod'}
          </button>
        </>
      }
    >
      <form id="add-mod-form" className="stack stack--16" onSubmit={submit}>
        <div className="stack" style={{ gap: 6 }}>
          <span className="field-label">Archive</span>
          <button
            type="button"
            className="dropzone"
            onClick={() => picker.current?.click()}
          >
            <Icon name="folder" size={18} />
            <span className="stack" style={{ gap: 2, alignItems: 'center' }}>
              <span>{file ?? 'Choose a ZIP archive'}</span>
            </span>
          </button>
          <input
            ref={picker}
            type="file"
            accept=".zip,application/zip"
            className="sr-only"
            aria-label="Mod archive"
            onChange={(event) => {
              const chosen = event.target.files?.[0];
              if (chosen === undefined) {
                return;
              }
              setFile(chosen.name);
              if (name.trim() === '') {
                setName(chosen.name.replace(/\.zip$/i, '').replace(/[-_]+/g, ' '));
              }
            }}
          />
        </div>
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
