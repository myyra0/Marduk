import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import type { WorkspaceData } from '../../data/model';
import type { View } from '../navigation';

export function OverwriteScreen({
  data,
  onNavigate,
}: {
  data: WorkspaceData;
  onNavigate: (view: View) => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [confirmDelete, setConfirmDelete] = useState(false);

  async function keep() {
    const next = await mutate(() => api.keepCaptured());
    if (next !== null) {
      toast('Captured files kept as a new mod.');
      onNavigate('workspace');
    }
  }

  async function remove() {
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    const next = await mutate(() => api.deleteCaptured());
    if (next !== null) {
      toast('Captured files discarded.');
      setConfirmDelete(false);
    }
  }

  return (
    <main className="screen screen--split">
      <div className="overwrite">
        <div className="screen__head">
          <div>
            <h1>Overwrite</h1>
            <p className="caption">Files written by tools or the game that no mod owns.</p>
          </div>
          <div className="row">
            <button
              type="button"
              className="btn btn--primary"
              onClick={() => void keep()}
              disabled={data.capturedFiles.length === 0}
            >
              Keep as new mod
            </button>
            <button
              type="button"
              className="btn btn--danger"
              onClick={() => void remove()}
              disabled={data.capturedFiles.length === 0}
            >
              {confirmDelete ? 'Confirm delete files' : 'Delete files'}
            </button>
          </div>
        </div>

        <div className="captured" role="table" aria-label="Captured files">
          <div className="captured-head" role="row">
            <span role="columnheader">File</span>
            <span role="columnheader">Written by</span>
            <span role="columnheader">Size</span>
            <span role="columnheader">Modified</span>
          </div>
          {data.capturedFiles.length === 0 ? (
            <div className="empty" style={{ margin: 16 }}>
              <h3>No captured files</h3>
              <p>Files a tool writes inside the game folder will appear here after it exits.</p>
            </div>
          ) : (
            data.capturedFiles.map((file) => (
              <div key={file.path} className="captured-row" role="row">
                <span className="mono truncate">{file.path}</span>
                <span className="caption truncate">{file.writer}</span>
                <span className="caption mono">{file.size}</span>
                <span className="caption">{file.modified}</span>
              </div>
            ))
          )}
        </div>
      </div>

      <aside className="overwrite__aside">
        <section className="stack" style={{ gap: 6 }}>
          <h3>What this is</h3>
          <p className="caption">
            Tools like DynDOLOD write into the game folder outside any mod. Marduk captures those
            files here instead of hiding them in the game directory.
          </p>
        </section>
        <hr className="sep" />
        <section className="stack" style={{ gap: 8 }}>
          <h3>Options</h3>
          <div>
            <p>Keep as a new mod</p>
            <p className="caption">Move captured files into the library.</p>
          </div>
          <div>
            <p>Delete captured files</p>
            <p className="caption">Discard output; the game folder is untouched otherwise.</p>
          </div>
        </section>
        <p className="caption" style={{ marginTop: 'auto' }}>
          Captured files are never deleted by Restore.
        </p>
      </aside>
    </main>
  );
}
