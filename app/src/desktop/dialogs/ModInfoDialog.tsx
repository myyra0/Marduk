import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  modLabel,
  modRows,
  type WorkspaceData,
} from '../../data/model';
import { Modal } from '../../ui/Modal';

type InfoTab = 'general' | 'files' | 'conflicts' | 'source';

const INFO_TABS: Array<{ id: InfoTab; label: string }> = [
  { id: 'general', label: 'General' },
  { id: 'files', label: 'Files' },
  { id: 'conflicts', label: 'Conflicts' },
  { id: 'source', label: 'Nexus' },
];

export function ModInfoDialog({
  data,
  modId,
  initialTab = 'general',
  focusFile,
  onClose,
}: {
  data: WorkspaceData;
  modId: string;
  initialTab?: InfoTab;
  focusFile?: string;
  onClose: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [tab, setTab] = useState<InfoTab>(initialTab);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const row = modRows(data).find((entry) => entry.mod.id === modId);
  const profile = activeProfile(data);

  if (row === undefined) {
    return null;
  }

  const mod = row.mod;
  const conflictCount = row.wins.length + row.loses.length;
  const files =
    focusFile === undefined || mod.files.includes(focusFile)
      ? mod.files
      : [focusFile, ...mod.files];

  async function toggle() {
    await mutate(() => api.updateMods([mod.id], { enabled: !row?.enabled }));
    toast(`${row?.enabled ? 'Disabled' : 'Enabled'} ${mod.name}.`);
  }

  async function remove() {
    if (!confirmRemove) {
      setConfirmRemove(true);
      return;
    }
    const next = await mutate(() => api.removeMods([mod.id]));
    if (next !== null) {
      toast(`Removed ${mod.name} from the library.`);
      onClose();
    }
  }

  return (
    <Modal
      title={mod.name}
      subtitle={`${mod.category}, version ${mod.version}`}
      onClose={onClose}
      className="sheet--info"
      label={`${mod.name} information`}
      footer={
        <button type="button" className="btn info-foot" onClick={onClose}>
          Close
        </button>
      }
    >
      <div className="tabs tabs--dialog" role="tablist" aria-label="Mod information">
        {INFO_TABS.map((entry) => (
          <button
            key={entry.id}
            type="button"
            role="tab"
            aria-selected={tab === entry.id}
            className="tab"
            id={`info-tab-${entry.id}`}
            aria-controls={`info-panel-${entry.id}`}
            onClick={() => setTab(entry.id)}
          >
            {entry.label}
          </button>
        ))}
      </div>
      <div
        className="info-body"
        role="tabpanel"
        id={`info-panel-${tab}`}
        aria-labelledby={`info-tab-${tab}`}
      >
        {tab === 'general' && (
          <>
            <dl className="kv">
              <dt>Source</dt>
              <dd>{mod.source}</dd>
              <dt>Author</dt>
              <dd>{mod.author}</dd>
              <dt>Installed</dt>
              <dd>{mod.installedAt}</dd>
              <dt>Size</dt>
              <dd>{mod.size}</dd>
              <dt>Priority</dt>
              <dd>
                {row.priority === null
                  ? 'Pinned'
                  : `${String(row.priority).padStart(2, '0')} of ${profile?.entries.filter((entry) => entry.kind === 'mod' && !entry.pinned).length ?? 0}`}
              </dd>
              <dt>Files</dt>
              <dd>{mod.files.length} files</dd>
              <dt>Conflicts</dt>
              <dd>
                {conflictCount === 0
                  ? 'None in this profile'
                  : `${conflictCount} ${conflictCount === 1 ? 'file' : 'files'} in this profile`}
              </dd>
            </dl>
            <hr className="sep" style={{ margin: '16px 0' }} />
            <h4>Notes</h4>
            <p className="caption" style={{ marginTop: 4 }}>
              {mod.notes}
            </p>
            {mod.missingMaster !== null && (
              <p className="caption" style={{ marginTop: 8, color: 'var(--warning)' }}>
                Missing master: {mod.missingMaster}
              </p>
            )}
            <hr className="sep" style={{ margin: '16px 0' }} />
            <h4>Actions</h4>
            <div className="stack" style={{ gap: 8, marginTop: 8, alignItems: 'flex-start' }}>
              <button type="button" className="text-action" onClick={() => void toggle()}>
                {row.enabled ? 'Disable' : 'Enable'}
              </button>
              <button
                type="button"
                className="text-action"
                onClick={() => toast(`Reinstall for ${mod.name} needs the original archive.`)}
              >
                Reinstall from archive
              </button>
              <button
                type="button"
                className="text-action"
                onClick={() => void remove()}
                style={{ color: 'var(--error)' }}
              >
                {confirmRemove ? 'Confirm remove from library' : 'Remove mod'}
              </button>
              {confirmRemove && (
                <button type="button" className="link-muted" onClick={() => setConfirmRemove(false)}>
                  Keep mod
                </button>
              )}
            </div>
          </>
        )}

        {tab === 'files' && (
          <div className="stack" style={{ gap: 6 }}>
            {files.length === 0 ? (
              <p className="caption">No files are recorded for this mod.</p>
            ) : (
              files.map((file) => (
                <code key={file} className="info-file">
                  {file}
                </code>
              ))
            )}
          </div>
        )}

        {tab === 'conflicts' && (
          <div className="stack stack--16">
            {conflictCount === 0 && <p className="caption">No conflicting files in this profile.</p>}
            {row.wins.length > 0 && (
              <section className="stack" style={{ gap: 6 }}>
                <h4>Wins</h4>
                {row.wins.map((file) => (
                  <div key={file.path} className="stack" style={{ gap: 1 }}>
                    <code>{file.path}</code>
                    <span className="caption">
                      over{' '}
                      {file.candidates
                        .filter((id) => id !== mod.id)
                        .map((id) => modLabel(data, id))
                        .join(', ')}
                    </span>
                  </div>
                ))}
              </section>
            )}
            {row.loses.length > 0 && (
              <section className="stack" style={{ gap: 6 }}>
                <h4>Loses to</h4>
                {row.loses.map((file) => (
                  <div key={file.path} className="stack" style={{ gap: 1 }}>
                    <code>{file.path}</code>
                    <span className="caption">by {modLabel(data, file.winnerId)}</span>
                  </div>
                ))}
              </section>
            )}
          </div>
        )}

        {tab === 'source' && (
          <div className="stack stack--16">
            <dl className="kv">
              <dt>Provider</dt>
              <dd>{mod.source}</dd>
              <dt>Author</dt>
              <dd>{mod.author}</dd>
              <dt>Version</dt>
              <dd>{mod.version}</dd>
            </dl>
          </div>
        )}
      </div>
    </Modal>
  );
}
