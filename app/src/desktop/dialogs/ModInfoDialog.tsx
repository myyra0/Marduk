import { useEffect, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  modLabel,
  modRows,
  type WorkspaceData,
} from '../../data/model';
import type {
  FileIndexRow,
  FileIndexView,
  FileOrigin,
  FileTarget,
  ModFile,
} from '../../transport/wire';
import { Modal } from '../../ui/Modal';

type InfoTab = 'general' | 'files' | 'conflicts' | 'source';

const INFO_TABS: Array<{ id: InfoTab; label: string }> = [
  { id: 'general', label: 'General' },
  { id: 'files', label: 'Files' },
  { id: 'conflicts', label: 'Conflicts' },
  { id: 'source', label: 'Nexus' },
];

export function originMemberId(origin: FileOrigin): string | null {
  return origin.kind === 'captured_output' ? null : origin.memberId;
}

export function originKey(origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return `mod:${origin.memberId}:${origin.modId}:${origin.source}`;
    case 'archive':
      return `archive:${origin.memberId}:${origin.modId}:${origin.archive.role}:${origin.archive.path}:${origin.entry}`;
    case 'captured_output':
      return `captured:${origin.profileId}:${origin.source}`;
  }
}

export function originName(data: WorkspaceData, origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return modLabel(data, origin.memberId);
    case 'archive':
      return origin.archive.path;
    case 'captured_output':
      return 'Captured output';
  }
}

export function originSource(origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return origin.source;
    case 'archive':
      return origin.entry;
    case 'captured_output':
      return origin.source;
  }
}

export function modFileOf(origin: FileOrigin): ModFile | null {
  return origin.kind === 'mod'
    ? { memberId: origin.memberId, modId: origin.modId, source: origin.source }
    : null;
}

export function targetRoleLabel(target: FileTarget): string {
  switch (target.role) {
    case 'data':
      return 'Data';
    case 'plugin_settings':
      return 'Plugin settings';
    case 'game_ini':
      return 'Game INI';
  }
}

function originSummary(data: WorkspaceData, origin: FileOrigin): string {
  const name = originName(data, origin);
  const source = originSource(origin);
  return source === name ? name : `${name} — ${source}`;
}

export function FileRowFacts({ data, row }: { data: WorkspaceData; row: FileIndexRow }) {
  const winnerKey = originKey(row.winner);
  const candidates = row.candidates.some((candidate) => originKey(candidate) === winnerKey)
    ? row.candidates
    : [...row.candidates, row.winner];
  return (
    <>
      <div className="row row--between" style={{ alignItems: 'flex-start' }}>
        <code className="file-conflict__path">{row.target.path}</code>
        <span className="caption">{targetRoleLabel(row.target)}</span>
      </div>
      {candidates.map((candidate) => (
        <div key={originKey(candidate)} className="file-conflict__who">
          {originKey(candidate) === winnerKey ? 'winner: ' : 'loser: '}
          {originSummary(data, candidate)}
        </div>
      ))}
      {row.warningSuppressed && (
        <div className="caption">conflict warning suppressed</div>
      )}
    </>
  );
}

function conflictedRows(rows: FileIndexRow[], memberId: string): FileIndexRow[] {
  return rows.filter(
    (row) =>
      row.candidates.length > 1 &&
      row.candidates.some((candidate) => originMemberId(candidate) === memberId),
  );
}

function OwnerConflicts({
  data,
  modId,
  index,
}: {
  data: WorkspaceData;
  modId: string;
  index: FileIndexView;
}) {
  const loose = conflictedRows(index.loose, modId);
  const packed = conflictedRows(index.packed, modId);
  const count = loose.length + packed.length;

  return (
    <div className="stack stack--16">
      <p className="caption">
        {count === 0
          ? 'No conflicting files in this profile.'
          : `${count} ${count === 1 ? 'file is' : 'files are'} resolved by this profile's file index.`}
      </p>
      {count === 0 && <p className="caption">Enable mods with overlapping files to see them here.</p>}
      {loose.length > 0 && (
        <section className="stack" style={{ gap: 6 }} aria-label="Loose files">
          <h4>Loose files</h4>
          {loose.map((entry, position) => (
            <div key={`${originKey(entry.winner)}:${position}`} className="file-conflict">
              <FileRowFacts data={data} row={entry} />
            </div>
          ))}
        </section>
      )}
      {packed.length > 0 && (
        <section className="stack" style={{ gap: 6 }} aria-label="Packed files">
          <h4>Packed files</h4>
          {packed.map((entry, position) => (
            <div key={`${originKey(entry.winner)}:${position}`} className="file-conflict">
              <FileRowFacts data={data} row={entry} />
            </div>
          ))}
        </section>
      )}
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
  /** A snapshot the caller already reviewed; omit to read one for this dialog. */
  fileIndex?: FileIndexView | null;
  onClose: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [tab, setTab] = useState<InfoTab>(initialTab);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [readIndex, setReadIndex] = useState<FileIndexView | null>(null);
  const [indexError, setIndexError] = useState<string | null>(null);
  const row = modRows(data).find((entry) => entry.mod.id === modId);
  const profile = activeProfile(data);
  const supplied = fileIndex !== undefined;
  const shownIndex = supplied ? fileIndex : readIndex;
  const installationId = data.activeInstallationId;
  const profileId = data.activeProfileId;
  const read = api.fileIndex;

  useEffect(() => {
    if (supplied || tab !== 'conflicts') {
      return;
    }
    if (read === undefined) {
      setReadIndex(null);
      setIndexError('The reviewed file index is unavailable.');
      return;
    }
    if (installationId === '' || profileId === '') {
      setIndexError('No readable profile is selected.');
      return;
    }
    let live = true;
    setIndexError(null);
    read(installationId, profileId)
      .then((view) => {
        if (!live) {
          return;
        }
        if (view.scope.installationId !== installationId || view.scope.profileId !== profileId) {
          setReadIndex(null);
          setIndexError('The file index names another profile; nothing was changed.');
          return;
        }
        setReadIndex(view);
      })
      .catch((error: unknown) => {
        if (live) {
          setReadIndex(null);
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
  }, [supplied, tab, read, installationId, profileId]);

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
            {shownIndex !== null && shownIndex !== undefined ? (
              <OwnerConflicts data={data} modId={mod.id} index={shownIndex} />
            ) : indexError !== null ? (
              <div className="stack stack--16">
                <p className="caption">The reviewed file index is unavailable.</p>
                <div className="caption" role="alert">{indexError}</div>
              </div>
            ) : (
              <p className="caption">Reading resolved conflicts…</p>
            )}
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
