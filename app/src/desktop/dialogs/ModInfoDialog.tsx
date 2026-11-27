import { useEffect, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  modRows,
  type Profile,
  type WorkspaceData,
} from '../../data/model';
import type { FileIndexView } from '../../transport/wire';
import { Modal } from '../../ui/Modal';
import { ConflictSections, conflictedRows } from '../fileConflicts';

type InfoTab = 'general' | 'files' | 'conflicts' | 'source';

const INFO_TABS: Array<{ id: InfoTab; label: string }> = [
  { id: 'general', label: 'General' },
  { id: 'files', label: 'Files' },
  { id: 'conflicts', label: 'Conflicts' },
  { id: 'source', label: 'Nexus' },
];

/** Changes whenever the profile's order or enablement changes. */
function profileFingerprint(profile: Profile | undefined): string {
  return (
    profile?.entries
      .map((entry) =>
        entry.kind === 'mod'
          ? `m:${entry.modId}:${entry.enabled ? 1 : 0}`
          : `s:${entry.id}`,
      )
      .join('|') ?? ''
  );
}

function OwnerConflicts({
  data,
  memberId,
  index,
}: {
  data: WorkspaceData;
  memberId: string;
  index: FileIndexView;
}) {
  const loose = conflictedRows(index.loose, memberId);
  const packed = conflictedRows(index.packed, memberId);
  const count = loose.length + packed.length;

  return (
    <div className="stack stack--16">
      <p className="caption">
        {count === 0
          ? 'No conflicting files in this profile.'
          : `${count} ${count === 1 ? 'file is' : 'files are'} resolved by this profile's file index.`}
      </p>
      {count === 0 && <p className="caption">Enable mods with overlapping files to see them here.</p>}
      <ConflictSections data={data} loose={loose} packed={packed} />
    </div>
  );
}

export function ModInfoDialog({
  data,
  modId,
  initialTab = 'general',
  focusFile,
  fileIndex,
  onClose,
}: {
  data: WorkspaceData;
  modId: string;
  initialTab?: InfoTab;
  focusFile?: string;
  /**
   * A snapshot and read state the caller already owns; omit to read one for
   * this dialog.
   */
  fileIndex?: {
    view: FileIndexView | null;
    error: string | null;
    loading: boolean;
  };
  onClose: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [tab, setTab] = useState<InfoTab>(initialTab);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [snapshot, setSnapshot] = useState<{
    generation: string;
    view: FileIndexView;
  } | null>(null);
  const [indexError, setIndexError] = useState<string | null>(null);
  const row = modRows(data).find((entry) => entry.mod.id === modId);
  const profile = activeProfile(data);
  const generation = profileFingerprint(profile);
  const [readGeneration, setReadGeneration] = useState(generation);
  if (readGeneration !== generation) {
    // A read started for an older profile generation must not be shown once
    // the order or enablement changed, not even for the commit that changed it.
    setReadGeneration(generation);
    setSnapshot(null);
    setIndexError(null);
  }
  const supplied = fileIndex !== undefined;
  const shownIndex = supplied
    ? fileIndex.view
    : snapshot !== null && snapshot.generation === generation
      ? snapshot.view
      : null;
  const shownError = supplied ? fileIndex.error : indexError;
  const shownLoading = supplied
    ? fileIndex.loading
    : shownIndex === null && shownError === null;
  const installationId = data.activeInstallationId;
  const profileId = data.activeProfileId;
  const read = api.fileIndex;

  useEffect(() => {
    if (supplied) {
      return;
    }
    if (read === undefined) {
      setSnapshot(null);
      setIndexError('The reviewed file index is unavailable.');
      return;
    }
    if (installationId === '' || profileId === '') {
      setSnapshot(null);
      setIndexError('No readable profile is selected.');
      return;
    }
    let live = true;
    const requested = generation;
    read(installationId, profileId)
      .then((view) => {
        if (!live) {
          return;
        }
        if (view.scope.installationId !== installationId || view.scope.profileId !== profileId) {
          setSnapshot(null);
          setIndexError('The file index names another profile; nothing was changed.');
          return;
        }
        setSnapshot({ generation: requested, view });
        setIndexError(null);
      })
      .catch((error: unknown) => {
        if (live) {
          setSnapshot(null);
          setIndexError(
            error instanceof Error && error.message.length > 0
              ? error.message
              : 'The file index could not be read; nothing was changed.',
          );
        }
      });
    return () => {
      live = false;
    };
  }, [supplied, read, installationId, profileId, generation]);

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
          <>
            {shownIndex !== null ? (
              <OwnerConflicts data={data} memberId={mod.id} index={shownIndex} />
            ) : shownError !== null ? (
              <div className="stack stack--16">
                <p className="caption">The reviewed file index is unavailable.</p>
                <div className="caption" role="alert">{shownError}</div>
              </div>
            ) : shownLoading ? (
              <p className="caption">Reading resolved conflicts…</p>
            ) : null}
          </>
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
