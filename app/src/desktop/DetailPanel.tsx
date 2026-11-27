import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import type { WorkspaceApi } from '../data/api';
import { useWorkspace } from '../data/WorkspaceProvider';
import {
  activeProfile,
  modLabel,
  modRows,
  type ModRow,
  type WorkspaceData,
} from '../data/model';
import type {
  FileIndexRow,
  FileIndexView,
  FileMutation,
  FileOrigin,
  FileRequirement,
  FileTarget,
  ModFile,
} from '../transport/wire';
import { Icon } from '../ui/Icon';
import { StatusDot } from '../ui/Feedback';
import type { DetailTab } from './navigation';
import { ModInfoDialog } from './dialogs/ModInfoDialog';

const TABS: Array<{ id: DetailTab; label: string }> = [
  { id: 'plugins', label: 'Plugins' },
  { id: 'conflicts', label: 'Conflicts' },
  { id: 'data', label: 'Data' },
  { id: 'archives', label: 'Archives' },
  { id: 'saves', label: 'Saves' },
  { id: 'tools', label: 'Tools' },
];

type Props = {
  data: WorkspaceData;
  rows: ModRow[];
  selectedIds: string[];
  tab: DetailTab;
  onTab: (tab: DetailTab) => void;
};

type FileIndexState = {
  key: string;
  view: FileIndexView | null;
  error: string | null;
  loading: boolean;
};

function scopeKeyOf(installationId: string, profileId: string): string {
  return `${installationId}:${profileId}`;
}

function errorMessage(error: unknown): string {
  return error instanceof Error && error.message.length > 0
    ? error.message
    : 'The file index could not be read; nothing was changed.';
}

/**
 * One reviewed inventory snapshot per profile. Requests carry the profile they
 * started for, so a late reply never lands in the profile selected since.
 */
function useFileIndex(
  api: WorkspaceApi,
  installationId: string,
  profileId: string,
  active: boolean,
): { state: FileIndexState | null; refresh: () => void } {
  const [state, setState] = useState<FileIndexState | null>(null);
  const sequence = useRef(0);
  const keyRef = useRef<string | null>(null);
  const key = scopeKeyOf(installationId, profileId);
  const read = api.fileIndex;

  const load = useCallback(async () => {
    if (read === undefined) {
      return;
    }
    const expected = keyRef.current;
    if (expected === null) {
      return;
    }
    const request = ++sequence.current;
    setState({ key: expected, view: null, error: null, loading: true });
    try {
      const view = await read(installationId, profileId);
      if (request !== sequence.current || keyRef.current !== expected) {
        return;
      }
      if (scopeKeyOf(view.scope.installationId, view.scope.profileId) !== expected) {
        setState({
          key: expected,
          view: null,
          error: 'The file index names another profile; nothing was changed.',
          loading: false,
        });
        return;
      }
      setState({ key: expected, view, error: null, loading: false });
    } catch (error) {
      if (request !== sequence.current || keyRef.current !== expected) {
        return;
      }
      setState({ key: expected, view: null, error: errorMessage(error), loading: false });
    }
  }, [read, installationId, profileId]);

  useEffect(() => {
    if (!active || read === undefined || installationId === '' || profileId === '') {
      return;
    }
    keyRef.current = key;
    void load();
  }, [active, key, load, read, installationId, profileId]);

  const refresh = useCallback(() => {
    keyRef.current = key;
    void load();
  }, [key, load]);

  return { state, refresh };
}

function originMemberId(origin: FileOrigin): string | null {
  return origin.kind === 'captured_output' ? null : origin.memberId;
}

function originKey(origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return `mod:${origin.memberId}:${origin.modId}:${origin.source}`;
    case 'archive':
      return `archive:${origin.memberId}:${origin.modId}:${origin.archive.role}:${origin.archive.path}:${origin.entry}`;
    case 'captured_output':
      return `captured:${origin.profileId}:${origin.source}`;
  }
}

function originName(data: WorkspaceData, origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return modLabel(data, origin.memberId);
    case 'archive':
      return origin.archive.path;
    case 'captured_output':
      return 'Captured output';
  }
}

function originSource(origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return origin.source;
    case 'archive':
      return origin.entry;
    case 'captured_output':
      return origin.source;
  }
}

function modFileOf(origin: FileOrigin): ModFile | null {
  return origin.kind === 'mod'
    ? { memberId: origin.memberId, modId: origin.modId, source: origin.source }
    : null;
}

function targetRoleLabel(target: FileTarget): string {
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

export function DetailPanel({
  data,
  rows,
  selectedIds,
  tab,
  onTab,
}: Props) {
  const { api } = useWorkspace();
  const selected = rows.filter((row) => selectedIds.includes(row.mod.id));
  const profile = activeProfile(data);
  const scopeKey = scopeKeyOf(data.activeInstallationId, data.activeProfileId);
  const fileIndexActive = tab === 'data' || tab === 'conflicts';
  const { state: fileState, refresh: refreshFileIndex } = useFileIndex(
    api,
    data.activeInstallationId,
    data.activeProfileId,
    fileIndexActive,
  );
  const currentKey = useRef(scopeKey);
  currentKey.current = scopeKey;
  const getCurrentKey = useCallback(() => currentKey.current, []);
  const fileStateCurrent = fileState !== null && fileState.key === scopeKey ? fileState : null;

  return (
    <aside className="detail" aria-label="Mod details">
      <div className="tabs" role="tablist" aria-label="Detail views">
        {TABS.map((entry) => (
          <button
            key={entry.id}
            type="button"
            role="tab"
            id={`tab-${entry.id}`}
            aria-selected={tab === entry.id}
            aria-controls={`panel-${entry.id}`}
            className="tab"
            onClick={() => onTab(entry.id)}
          >
            {entry.label}
          </button>
        ))}
      </div>
      <div
        className="detail__body scroll"
        role="tabpanel"
        id={`panel-${tab}`}
        aria-labelledby={`tab-${tab}`}
        tabIndex={0}
      >
        {tab === 'conflicts' && (
          <ConflictsPanel
            data={data}
            row={selected.length === 1 ? selected[0] : undefined}
            selected={selected}
            profileName={profile?.name ?? ''}
            index={fileStateCurrent?.view ?? null}
            indexError={fileStateCurrent?.error ?? null}
          />
        )}
        {tab === 'plugins' && <PluginsPanel data={data} />}
        {tab === 'data' && (
          <DataPanel
            data={data}
            index={fileStateCurrent?.view ?? null}
            indexError={fileStateCurrent?.error ?? null}
            loading={fileStateCurrent?.loading ?? false}
            scopeKey={scopeKey}
            getCurrentKey={getCurrentKey}
            refresh={refreshFileIndex}
          />
        )}
        {tab === 'archives' && <ArchivesPanel data={data} />}
        {tab === 'saves' && <SavesPanel data={data} />}
        {tab === 'tools' && <ToolsPanel data={data} />}
      </div>
    </aside>
  );
}

function ConflictsPanel({
  data,
  row,
  selected,
  profileName,
  index,
  indexError,
}: {
  data: WorkspaceData;
  row: ModRow | undefined;
  selected: ModRow[];
  profileName: string;
  index: FileIndexView | null;
  indexError: string | null;
}) {
  if (selected.length > 1) {
    return (
      <div className="stack stack--16">
        <div>
          <h2>Selected mods</h2>
          <p className="caption">
            {selected.length} selected in {profileName}
          </p>
        </div>
        <div className="selected-mods">
          {selected.map((entry) => (
            <div key={entry.mod.id} className="selected-mods__row">
              <span className="truncate">{entry.mod.name}</span>
              {entry.mod.missingMaster !== null && (
                <Icon name="warning" size={12} style={{ color: 'var(--warning)' }} />
              )}
            </div>
          ))}
        </div>
      </div>
    );
  }

  if (row === undefined) {
    return (
      <div className="stack stack--16">
        <div>
          <h2>Conflicts</h2>
          <p className="caption">No mods selected.</p>
        </div>
      </div>
    );
  }

  if (index !== null) {
    return <IndexedConflicts data={data} row={row} index={index} />;
  }

  if (indexError !== null) {
    return (
      <div className="stack stack--16">
        <div>
          <h2>{row.mod.name} conflicts</h2>
          <p className="caption">The reviewed file index is unavailable.</p>
        </div>
        <div className="caption" role="alert">{indexError}</div>
      </div>
    );
  }

  return <LegacyConflicts data={data} row={row} />;
}

function FileRowFacts({ data, row }: { data: WorkspaceData; row: FileIndexRow }) {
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

function IndexedConflicts({
  data,
  row,
  index,
}: {
  data: WorkspaceData;
  row: ModRow;
  index: FileIndexView;
}) {
  const memberId = row.mod.id;
  const involves = (entry: FileIndexRow) =>
    entry.candidates.some((candidate) => originMemberId(candidate) === memberId);
  const loose = index.loose.filter(involves);
  const packed = index.packed.filter(involves);
  const requirements = index.requirements.filter(
    (requirement) => requirement.ownerModId === row.mod.modId,
  );
  const conflicts = loose.length + packed.length;

  return (
    <div className="stack stack--16">
      <div>
        <h2>{row.mod.name} conflicts</h2>
        <p className="caption">
          {conflicts === 0
            ? 'No conflicting files.'
            : `${conflicts} ${conflicts === 1 ? 'file is' : 'files are'} resolved by this profile's file index.`}
        </p>
      </div>

      {conflicts === 0 && (
        <div className="empty">
          <h3>No conflicts</h3>
          <p>Enable mods with overlapping files to see them here.</p>
        </div>
      )}

      {loose.length > 0 && (
        <section role="region" aria-label="Loose files" className="conflict-section conflict-section--win">
          <h4 className="section-title">Loose files</h4>
          {loose.map((entry, position) => (
            <div key={`${entry.target.role}:${entry.target.path}:${position}`} className="file-conflict file-conflict--win">
              <FileRowFacts data={data} row={entry} />
            </div>
          ))}
        </section>
      )}

      {packed.length > 0 && (
        <section role="region" aria-label="Packed files" className="conflict-section">
          <h4 className="section-title">Packed files</h4>
          {packed.map((entry, position) => (
            <div key={`${entry.target.role}:${entry.target.path}:${position}`} className="file-conflict">
              <FileRowFacts data={data} row={entry} />
            </div>
          ))}
        </section>
      )}

      {requirements.length > 0 && (
        <section role="region" aria-label="Requirements and warnings" className="stack" style={{ gap: 6 }}>
          <h4 className="section-title">Requirements</h4>
          {requirements.map((requirement) => (
            <RequirementRow key={`${requirement.ownerModId}:${requirement.requiredModId}`} requirement={requirement} />
          ))}
        </section>
      )}
    </div>
  );
}

function RequirementRow({ requirement }: { requirement: FileRequirement }) {
  return (
    <div className="row row--between" style={{ gap: 8, alignItems: 'flex-start' }}>
      <span className="truncate">
        {requirement.satisfied ? 'Met' : 'Missing'} required mod{' '}
        <code>{requirement.requiredModId}</code>
      </span>
      <span className="caption">
        {requirement.warning ? 'warning shown' : 'warning suppressed'}
      </span>
    </div>
  );
}

function LegacyConflicts({
  data,
  row,
}: {
  data: WorkspaceData;
  row: ModRow;
}) {
  const wins = row.wins;
  const loses = row.loses;
  const priorities = new Map(modRows(data).map((entry) => [entry.mod.id, entry.priority]));
  const priorityOf = (id: string) => priorities.get(id) ?? null;
  const priorityLabel = (id: string) => {
    const priority = priorityOf(id);
    return priority === null ? '—' : String(priority).padStart(2, '0');
  };
  const phrases: string[] = [];
  if (wins.length > 0) {
    phrases.push(`${wins.length} ${wins.length === 1 ? 'file overwrites' : 'files overwrite'} a mod above`);
  }
  if (loses.length > 0) {
    phrases.push(
      `${loses.length} ${loses.length === 1 ? 'is' : 'are'} overwritten by mods below`,
    );
  }

  return (
    <div className="stack stack--16">
      <div>
        <h2>{row.mod.name} conflicts</h2>
        <p className="caption">{phrases.length === 0 ? 'No conflicting files.' : `${phrases.join(', ')}.`}</p>
      </div>

      {wins.length === 0 && loses.length === 0 && (
        <div className="empty">
          <h3>No conflicts</h3>
          <p>Enable mods with overlapping files to see them here.</p>
        </div>
      )}

      {wins.length > 0 && (
        <section className="conflict-section conflict-section--win">
          <h4 className="section-title">{row.mod.name} overwrites</h4>
          {wins.map((file) => {
            const others = file.candidates.filter((id) => id !== row.mod.id);
            return (
              <div key={file.path} className="file-conflict file-conflict--win">
                <div className="row row--between" style={{ alignItems: 'flex-start' }}>
                  <code className="file-conflict__path">{file.path}</code>
                  <span className="caption file-priority file-priority--win">{priorityLabel(row.mod.id)}</span>
                </div>
                <div className="file-conflict__who truncate">
                  over {others.map((id) => modLabel(data, id)).join(', ')}
                </div>
              </div>
            );
          })}
        </section>
      )}

      {loses.length > 0 && (
        <section className="conflict-section conflict-section--lose">
          <h4 className="section-title">{row.mod.name} is overwritten by</h4>
          {loses.map((file) => (
            <div key={file.path} className="file-conflict file-conflict--lose">
              <div className="row row--between" style={{ alignItems: 'flex-start' }}>
                <code className="file-conflict__path">{file.path}</code>
                <span className="caption file-priority file-priority--lose">{priorityLabel(file.winnerId)}</span>
              </div>
              <div className="file-conflict__who truncate">by {modLabel(data, file.winnerId)}</div>
            </div>
          ))}
        </section>
      )}
    </div>
  );
}

function PluginsPanel({ data }: { data: WorkspaceData }) {
  const { api, mutate, openFolder, toast } = useWorkspace();
  const [selectedId, setSelectedId] = useState<string | null>(data.plugins[0]?.id ?? null);
  const selected = data.plugins.find((plugin) => plugin.id === selectedId) ?? data.plugins[0];
  const warnings = data.plugins.filter((plugin) => plugin.missingMaster !== null).length;
  // No backend source supplies master checks yet; keep the warning UI behind a
  // real value rather than showing a count that can never move.
  const warningsKnown = data.plugins.some((plugin) => plugin.missingMaster !== null);
  const warningPlugin =
    selected?.missingMaster != null
      ? selected
      : data.plugins.find((plugin) => plugin.missingMaster !== null);
  const managed = data.plugins.filter((plugin) => !plugin.implicit);
  const managedIndex =
    selected === undefined || selected.implicit
      ? -1
      : managed.findIndex((plugin) => plugin.id === selected.id);
  const canMove = (delta: number) => {
    const target = managedIndex + delta;
    return managedIndex >= 0 && target >= 0 && target < managed.length;
  };

  function move(delta: number) {
    if (!canMove(delta)) {
      return;
    }
    // Only managed rows move; implicit rows are the game's and keep their
    // place in the display and in every `plugin_edit` request.
    const ids = managed.map((plugin) => plugin.id);
    const target = managedIndex + delta;
    const moved = ids[managedIndex];
    const displaced = ids[target];
    if (moved === undefined || displaced === undefined) {
      return;
    }
    ids[managedIndex] = displaced;
    ids[target] = moved;
    void mutate(() => api.reorderPlugins(ids));
  }

  return (
    <div className="stack stack--16">
      <div className="row row--between">
        <div>
          <h2>Plugins</h2>
          <p className="caption">
            {data.plugins.length} shown
            {warningsKnown
              ? `, ${warnings} warning${warnings === 1 ? '' : 's'}`
              : ''}
          </p>
        </div>
        <div className="row" style={{ gap: 2 }}>
          <button
            type="button"
            className="btn btn--icon btn--ghost"
            aria-label="Open settings folder"
            disabled={data.activeInstallationId === '' || data.activeProfileId === ''}
            onClick={() =>
              void openFolder(
                {
                  kind: 'settings',
                  installationId: data.activeInstallationId,
                  profileId: data.activeProfileId,
                },
                'the settings folder',
              )
            }
          >
            <Icon name="folder" size={12} />
          </button>
          <button
            type="button"
            className="btn btn--icon btn--ghost"
            aria-label="Refresh plugins"
            onClick={() => {
              void mutate(() => api.load());
            }}
          >
            <Icon name="refresh" size={12} />
          </button>
          <button
            type="button"
            className="btn btn--icon btn--ghost"
            aria-label="Move plugin up"
            disabled={!canMove(-1)}
            onClick={() => move(-1)}
          >
            <Icon name="arrow-up" size={12} />
          </button>
          <button
            type="button"
            className="btn btn--icon btn--ghost"
            aria-label="Move plugin down"
            disabled={!canMove(1)}
            onClick={() => move(1)}
          >
            <Icon name="arrow-down" size={12} />
          </button>
        </div>
      </div>

      {data.plugins.length === 0 ? (
        <div className="empty">
          <h3>{data.pluginError === null ? 'No plugins' : 'Plugins unavailable'}</h3>
          <p>{data.pluginError ?? 'The selected profile has no plugin rows.'}</p>
        </div>
      ) : (
        <div className="plugin-table" role="table" aria-label="Plugins">
          <div className="plugin-head" role="row">
            <span role="columnheader"> </span>
            <span role="columnheader">Order</span>
            <span role="columnheader">Plugin</span>
            <span role="columnheader">Origin</span>
          </div>
          <div className="plugin-rows">
            {data.plugins.map((plugin, index) => (
              <div
                key={plugin.id}
                role="row"
                className={
                  plugin.id === selected?.id
                    ? 'plugin-row plugin-row--selected'
                    : plugin.enabled
                      ? 'plugin-row'
                      : 'plugin-row plugin-row--disabled'
                }
                onClick={() => setSelectedId(plugin.id)}
              >
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={plugin.enabled}
                  aria-label={`${plugin.enabled ? 'Disable' : 'Enable'} ${plugin.name}`}
                  className="checkbox"
                  disabled={plugin.implicit}
                  onClick={(event) => {
                    event.stopPropagation();
                    void mutate(() => api.setPluginEnabled(plugin.id, !plugin.enabled));
                  }}
                >
                  {plugin.enabled && <Icon name="check" size={10} strokeWidth={2.4} />}
                </button>
                <span className="mono" style={{ color: 'var(--faint)' }}>
                  {String(index).padStart(2, '0')}
                </span>
                <span className="plugin-row__name truncate" title={plugin.name}>
                  {plugin.name}
                </span>
                <span className="plugin-row__origin">
                  <span className="caption truncate">{plugin.origin}</span>
                  <span className="caption">
                    {plugin.liveEnabled === null
                      ? 'Live: absent'
                      : plugin.liveEnabled
                        ? 'Live: on'
                        : 'Live: off'}
                  </span>
                  {plugin.missingMaster !== null && (
                    <Icon name="warning" size={11} style={{ color: 'var(--warning)', flex: 'none' }} />
                  )}
                </span>
              </div>
            ))}
          </div>
        </div>
      )}

      {warningPlugin?.missingMaster != null && (
        <div className="missing-master">
          <h4>Missing master</h4>
          <code>{warningPlugin.missingMaster}</code>
          <p className="caption">
            {warningPlugin.name} requires this file. It isn’t in the active profile. Add the mod
            that provides it, or disable the plugin.
          </p>
          <div className="row">
            <button
              type="button"
              className="btn btn--sm"
              onClick={() => {
                void mutate(() => api.setPluginEnabled(warningPlugin.id, false)).then((next) => {
                  if (next !== null) {
                    toast(`Disabled ${warningPlugin.name}`);
                  }
                });
              }}
            >
              Disable plugin
            </button>
            {data.libraryPath !== '' && (
              <button
                type="button"
                className="btn btn--sm"
                onClick={() =>
                  toast(`Mod folder: ${data.libraryPath}/${warningPlugin.origin}`)
                }
              >
                Open mod folder
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

type DataPanelProps = {
  data: WorkspaceData;
  index: FileIndexView | null;
  indexError: string | null;
  loading: boolean;
  scopeKey: string;
  getCurrentKey: () => string;
  refresh: () => void;
};

function changeSummary(change: FileMutation): string {
  switch (change.kind) {
    case 'replace':
      return `Replace ${change.origin.source}`;
    case 'set_exclusion':
      return `${change.excluded ? 'Exclude' : 'Include'} ${change.origin.source}`;
    case 'set_override':
      return `Override ${change.target.path}`;
    case 'set_blacklist':
      return `${change.enabled ? 'Suppress' : 'Restore'} ${change.rule} warnings`;
  }
}

function DataPanel({
  data,
  index,
  indexError,
  loading,
  scopeKey,
  getCurrentKey,
  refresh,
}: DataPanelProps) {
  const { api, toast } = useWorkspace();
  const [sortPath, setSortPath] = useState<'asc' | 'desc' | null>(null);
  const [review, setReview] = useState<{ planId: string; changes: FileMutation[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [mutationError, setMutationError] = useState<string | null>(null);
  const [editTarget, setEditTarget] = useState<{ memberId: string; source: string } | null>(null);

  useEffect(() => {
    setReview(null);
    setMutationError(null);
    setBusy(false);
  }, [scopeKey]);

  const loose = useMemo(() => {
    const rows = [...(index?.loose ?? [])];
    if (sortPath !== null) {
      rows.sort((left, right) => {
        const order = left.target.path.localeCompare(right.target.path);
        return sortPath === 'desc' ? -order : order;
      });
    }
    return rows;
  }, [index, sortPath]);

  async function previewChanges(changes: FileMutation[]) {
    const preview = api.fileMutationPreview;
    if (preview === undefined || index === null) {
      return;
    }
    const requestKey = scopeKey;
    const scope = index.scope;
    setBusy(true);
    setReview(null);
    setMutationError(null);
    try {
      const reviewed = await preview(scope, changes);
      if (getCurrentKey() !== requestKey) {
        return;
      }
      if (
        reviewed.scope.installationId !== scope.installationId ||
        reviewed.scope.profileId !== scope.profileId ||
        reviewed.scope.revision !== scope.revision ||
        reviewed.scope.indexId !== scope.indexId
      ) {
        setMutationError('The file review names a different index; review the current files again.');
        refresh();
        return;
      }
      setReview({ planId: reviewed.planId, changes: reviewed.changes });
    } catch (error) {
      setMutationError(errorMessage(error));
      if (getCurrentKey() === requestKey) {
        refresh();
      }
    } finally {
      setBusy(false);
    }
  }

  async function applyReview() {
    const apply = api.fileMutationApply;
    if (apply === undefined || index === null || review === null) {
      return;
    }
    const requestKey = scopeKey;
    const installationId = index.scope.installationId;
    setBusy(true);
    try {
      await apply(installationId, review.planId);
      setReview(null);
      if (getCurrentKey() === requestKey) {
        refresh();
      }
    } catch (error) {
      setReview(null);
      setMutationError(errorMessage(error));
      if (getCurrentKey() === requestKey) {
        refresh();
      }
    } finally {
      setBusy(false);
    }
  }

  async function exportMap() {
    const exportFileMap = api.fileMapExport;
    if (exportFileMap === undefined || index === null) {
      return;
    }
    const requestKey = scopeKey;
    setBusy(true);
    setMutationError(null);
    try {
      const exported = await exportFileMap(index.scope);
      if (getCurrentKey() === requestKey) {
        toast(`Exported the file map to ${exported.path}.`);
      }
    } catch (error) {
      setMutationError(errorMessage(error));
      if (getCurrentKey() === requestKey) {
        refresh();
      }
    } finally {
      setBusy(false);
    }
  }

  if (index === null) {
    return (
      <div className="stack stack--16">
        <div>
          <h2>Data</h2>
        </div>
        {indexError !== null ? (
          <div className="caption" role="alert">{indexError}</div>
        ) : (
          <>
            {loading && <p className="caption">Reading resolved files…</p>}
            <div className="data-list">
              {data.dataEntries.map((entry) => (
                <div key={entry.path} className={`data-row data-row--${entry.kind}`}>
                  <span className="data-row__path" style={{ paddingLeft: entry.depth * 14 }}>
                    {entry.kind === 'folder' ? (
                      <Icon name="chevron-down" size={10} style={{ color: 'var(--faint)' }} />
                    ) : (
                      <span className="data-row__spacer" />
                    )}
                    <code>{entry.path}</code>
                  </span>
                  <span className="caption truncate">
                    {entry.winner === null ? '' : modLabel(data, entry.winner)}
                  </span>
                </div>
              ))}
            </div>
          </>
        )}
      </div>
    );
  }

  return (
    <div className="stack stack--16">
      <div>
        <h2>Data</h2>
        <p className="caption">
          Loose file order follows priority; sorting only changes this view.
        </p>
      </div>

      <div className="row" style={{ gap: 6, flexWrap: 'wrap' }}>
        <button
          type="button"
          className="btn btn--sm"
          disabled={busy}
          onClick={() => void exportMap()}
        >
          Export file map
        </button>
      </div>

      {mutationError !== null && (
        <div className="caption" role="alert" style={{ color: 'var(--error)' }}>
          {mutationError}
        </div>
      )}

      {review !== null && (
        <section role="region" aria-label="File change review" className="stack" style={{ gap: 6 }}>
          <h4 className="section-title">Review file changes</h4>
          {review.changes.map((change, position) => (
            <div key={`${change.kind}:${position}`} className="caption">
              {changeSummary(change)}
            </div>
          ))}
          <div className="row" style={{ gap: 6 }}>
            <button
              type="button"
              className="btn btn--sm"
              disabled={busy}
              onClick={() => void applyReview()}
            >
              Apply file changes
            </button>
            <button
              type="button"
              className="btn btn--sm btn--ghost"
              disabled={busy}
              onClick={() => setReview(null)}
            >
              Discard review
            </button>
          </div>
        </section>
      )}

      <section role="region" aria-label="Loose files" className="conflict-section conflict-section--win">
        <div className="row row--between">
          <h3 className="section-title">Loose files</h3>
          <button
            type="button"
            className="btn btn--sm"
            onClick={() => setSortPath((current) => (current === 'asc' ? 'desc' : 'asc'))}
          >
            Sort by path
          </button>
        </div>
        {loose.length === 0 && <p className="caption">No loose files in this profile.</p>}
        {loose.map((entry, position) => {
          const losers = entry.candidates.filter(
            (candidate) => originKey(candidate) !== originKey(entry.winner),
          );
          return (
            <div
              key={`${entry.target.role}:${entry.target.path}:${position}`}
              className="file-conflict file-conflict--win"
            >
              <FileRowFacts data={data} row={entry} />
              <div className="row" style={{ gap: 6, flexWrap: 'wrap', marginTop: 6 }}>
                {entry.candidates.length > 1 &&
                  entry.candidates.map((candidate) => {
                    const memberId = originMemberId(candidate);
                    return memberId === null ? null : (
                      <button
                        key={`edit:${originKey(candidate)}`}
                        type="button"
                        className="btn btn--sm btn--ghost"
                        onClick={() =>
                          setEditTarget({ memberId, source: originSource(candidate) })
                        }
                      >
                        Edit {originName(data, candidate)}
                      </button>
                    );
                  })}
                {entry.candidates.length > 1 &&
                  losers.map((candidate) => {
                    const file = modFileOf(candidate);
                    if (file === null) {
                      return null;
                    }
                    return (
                      <button
                        key={`override:${originKey(candidate)}`}
                        type="button"
                        className="btn btn--sm"
                        disabled={busy}
                        onClick={() =>
                          void previewChanges([
                            { kind: 'set_override', target: entry.target, origin: file },
                          ])
                        }
                      >
                        Use {originName(data, candidate)} as winner
                      </button>
                    );
                  })}
                {entry.candidates.length > 1 &&
                  losers.map((candidate) => {
                    const file = modFileOf(candidate);
                    if (file === null) {
                      return null;
                    }
                    return (
                      <button
                        key={`exclude:${originKey(candidate)}`}
                        type="button"
                        className="btn btn--sm"
                        disabled={busy}
                        onClick={() =>
                          void previewChanges([
                            { kind: 'set_exclusion', origin: file, excluded: true },
                          ])
                        }
                      >
                        Exclude {originName(data, candidate)} file
                      </button>
                    );
                  })}
                {entry.candidates.length > 1 && (
                  <button
                    type="button"
                    className="btn btn--sm"
                    disabled={busy}
                    onClick={() =>
                      void previewChanges([
                        {
                          kind: 'set_blacklist',
                          target: entry.target,
                          rule: 'conflict_warning',
                          matches: 'file',
                          enabled: true,
                        },
                      ])
                    }
                  >
                    Suppress conflict warning
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </section>

      <section role="region" aria-label="Packed files" className="conflict-section">
        <h3 className="section-title">Packed files</h3>
        {index.packed.length === 0 && <p className="caption">No packed files in this profile.</p>}
        {index.packed.map((entry, position) => (
          <div
            key={`${entry.target.role}:${entry.target.path}:${position}`}
            className="file-conflict"
          >
            <FileRowFacts data={data} row={entry} />
          </div>
        ))}
      </section>

      {editTarget !== null && (
        <ModInfoDialog
          data={data}
          modId={editTarget.memberId}
          initialTab="files"
          focusFile={editTarget.source}
          onClose={() => setEditTarget(null)}
        />
      )}
    </div>
  );
}

function ArchivesPanel({ data }: { data: WorkspaceData }) {
  const { api, mutate } = useWorkspace();
  return (
    <div className="stack stack--16">
      <div>
        <h2>Archives</h2>
      </div>
      <div className="list">
        {data.archives.map((archive) => (
          <div key={archive.id} className="list-row">
            <button
              type="button"
              role="checkbox"
              aria-checked={archive.enabled}
              aria-label={`${archive.enabled ? 'Disable' : 'Enable'} ${archive.name}`}
              className="checkbox"
              onClick={() => {
                void mutate(() => api.setArchiveEnabled(archive.id, !archive.enabled));
              }}
            >
              {archive.enabled && <Icon name="check" size={10} strokeWidth={2.4} />}
            </button>
            <span className="grow truncate">{archive.name}</span>
            <span className="caption truncate">{archive.owner}</span>
            <span className="caption mono">{archive.size}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function SavesPanel({ data }: { data: WorkspaceData }) {
  const total = data.saves.reduce((sum, save) => sum + save.count, 0);
  return (
    <div className="stack stack--16">
      <div>
        <h2>Saves</h2>
        <p className="caption">
          {data.saves.length} characters, {total} saves
        </p>
      </div>
      <div className="list">
        {data.saves.map((save) => (
          <div key={save.id} className="save-row">
            <div className="grow stack" style={{ gap: 2 }}>
              <span className="row" style={{ gap: 6 }}>
                <strong style={{ fontWeight: 500 }}>{save.character}</strong>
                <span className="caption">Level {save.level}</span>
              </span>
              <span className="caption">
                {save.location}, {save.when}
              </span>
            </div>
            <span className="caption">{save.count} saves</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function ToolsPanel({ data }: { data: WorkspaceData }) {
  const { api, mutate, toast } = useWorkspace();
  const status = useMemo(
    () => ({
      ready: { label: 'Ready', tone: 'success' as const },
      'needs-python': { label: 'Needs Python', tone: 'warning' as const },
      'needs-resources': { label: 'Needs resources', tone: 'warning' as const },
    }),
    [],
  );

  return (
    <div className="stack stack--16">
      <div>
        <h2>Tools</h2>
      </div>
      <div className="list">
        {data.tools.map((tool) => (
          <div key={tool.id} className="tool-row">
            <span className="grow truncate">{tool.name}</span>
            <StatusDot tone={status[tool.status].tone}>{status[tool.status].label}</StatusDot>
            <button
              type="button"
              className="btn btn--sm"
              disabled={tool.status !== 'ready'}
              onClick={() => {
                void mutate(() => api.runTool(tool.id)).then((next) => {
                  if (next !== null) {
                    toast(`${tool.name} finished.`);
                  }
                });
              }}
            >
              Run
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
