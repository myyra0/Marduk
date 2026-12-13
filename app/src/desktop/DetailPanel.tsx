import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from 'react';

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
  ArchiveView,
  FileIndexView,
  FileMutation,
  FileRequirement,
} from '../transport/wire';
import { Icon } from '../ui/Icon';
import {
  ConflictSections,
  conflictedRows,
  FileRowFacts,
  fileScopeIdentity,
  fileScopeKey,
  modFileOf,
  originKey,
  originMemberId,
  originName,
  originSource,
  recordInvalidOverride,
  targetRoleLabel,
} from './fileConflicts';
import type { DetailTab, DetailTabEntry } from './navigation';
import { ModInfoDialog } from './dialogs/ModInfoDialog';
import { PluginContentActions } from './PluginContentActions';

type Props = {
  data: WorkspaceData;
  rows: ModRow[];
  selectedIds: string[];
  tabs: DetailTabEntry[];
  tab: DetailTab;
  onTab: (tab: DetailTab) => void;
};

type FileIndexState = {
  key: string;
  generation: string;
  view: FileIndexView | null;
  error: string | null;
  loading: boolean;
};

type ExcludedSource = {
  memberId: string;
  modId: string;
  source: string;
  label: string;
};

function errorMessage(error: unknown): string {
  return error instanceof Error && error.message.length > 0
    ? error.message
    : 'The file index could not be read; nothing was changed.';
}

/**
 * One reviewed inventory snapshot per profile and workspace generation. The
 * generation changes with the same-profile order or enablement, so a cached
 * snapshot is never shown against a revision it did not review. Requests carry
 * the scope they started for, so a late reply never lands in the selection
 * made since.
 */
function useFileIndex(
  api: WorkspaceApi,
  installationId: string,
  profileId: string,
  generation: string,
  active: boolean,
): { state: FileIndexState | null; refresh: () => void } {
  const [state, setState] = useState<FileIndexState | null>(null);
  const sequence = useRef(0);
  const key = fileScopeKey(installationId, profileId);
  const read = api.fileIndex;

  const load = useCallback(async () => {
    if (read === undefined) {
      return;
    }
    const request = ++sequence.current;
    setState({ key, generation, view: null, error: null, loading: true });
    try {
      const view = await read(installationId, profileId);
      if (request !== sequence.current) {
        return;
      }
      if (fileScopeKey(view.scope.installationId, view.scope.profileId) !== key) {
        setState({
          key,
          generation,
          view: null,
          error: 'The file index names another profile; nothing was changed.',
          loading: false,
        });
        return;
      }
      setState({ key, generation, view, error: null, loading: false });
    } catch (error) {
      if (request !== sequence.current) {
        return;
      }
      setState({ key, generation, view: null, error: errorMessage(error), loading: false });
    }
  }, [read, installationId, profileId, key, generation]);

  // Read during commit rather than after paint, so a refresh is not delayed
  // past the data update that caused it.
  useLayoutEffect(() => {
    if (!active || read === undefined || installationId === '' || profileId === '') {
      return;
    }
    if (state !== null && state.key === key && state.generation === generation) {
      return;
    }
    void load();
  }, [active, generation, installationId, key, load, profileId, read, state]);

  const refresh = useCallback(() => {
    void load();
  }, [load]);

  return { state, refresh };
}

export function DetailPanel({
  data,
  rows,
  selectedIds,
  tabs,
  tab,
  onTab,
}: Props) {
  const { api } = useWorkspace();
  const selected = rows.filter((row) => selectedIds.includes(row.mod.id));
  const profile = activeProfile(data);
  const selectionKey = fileScopeKey(data.activeInstallationId, data.activeProfileId);
  const profileFingerprint =
    profile?.entries
      .map((entry) =>
        entry.kind === 'mod'
          ? `m:${entry.modId}:${entry.enabled ? 1 : 0}`
          : `s:${entry.id}`,
      )
      .join('|') ?? '';
  const [selectionEpoch, setSelectionEpoch] = useState(0);
  const previousSelection = useRef(selectionKey);
  if (previousSelection.current !== selectionKey) {
    previousSelection.current = selectionKey;
    setSelectionEpoch((epoch) => epoch + 1);
  }
  const [excludedSources, setExcludedSources] = useState<ExcludedSource[]>([]);
  useEffect(() => {
    setExcludedSources([]);
  }, [selectionKey]);
  const generation = `${selectionEpoch}:${profileFingerprint}`;
  const fileIndexActive = tab === 'data' || tab === 'conflicts';
  const { state: fileState, refresh: refreshFileIndex } = useFileIndex(
    api,
    data.activeInstallationId,
    data.activeProfileId,
    generation,
    fileIndexActive,
  );
  const fileStateCurrent =
    fileState !== null &&
    fileState.key === selectionKey &&
    fileState.generation === generation
      ? fileState
      : null;
  const fileIndexSupported = api.fileIndex !== undefined;
  const fileLoading =
    fileIndexActive &&
    fileIndexSupported &&
    (fileStateCurrent === null || fileStateCurrent.loading);
  const currentView = fileStateCurrent?.view ?? null;
  // Only a completed read for the current scope may change the block; a
  // pending or failed read leaves the previous ruling in place.
  const confirmedInvalid =
    currentView === null ? null : (currentView.invalidRules ?? []).length > 0;
  useEffect(() => {
    if (confirmedInvalid !== null) {
      recordInvalidOverride(selectionKey, confirmedInvalid);
    }
  }, [confirmedInvalid, selectionKey]);

  return (
    <aside className="detail" aria-label="Mod details">
      <div className="tabs" role="tablist" aria-label="Detail views">
        {tabs.map((entry) => (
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
            loading={fileLoading}
            refresh={refreshFileIndex}
          />
        )}
        {tab === 'plugins' && <PluginsPanel data={data} />}
        {tab === 'data' && (
          <DataPanel
            data={data}
            index={fileStateCurrent?.view ?? null}
            indexError={fileStateCurrent?.error ?? null}
            loading={fileLoading}
            selectionKey={selectionKey}
            generation={generation}
            excludedSources={excludedSources}
            setExcludedSources={setExcludedSources}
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
  loading,
  refresh,
}: {
  data: WorkspaceData;
  row: ModRow | undefined;
  selected: ModRow[];
  profileName: string;
  index: FileIndexView | null;
  indexError: string | null;
  loading: boolean;
  refresh: () => void;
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
        <button type="button" className="btn btn--sm" onClick={refresh}>
          Retry
        </button>
      </div>
    );
  }

  if (loading) {
    return (
      <div className="stack stack--16">
        <div>
          <h2>{row.mod.name} conflicts</h2>
          <p className="caption">Reading resolved conflicts…</p>
        </div>
      </div>
    );
  }

  return <LegacyConflicts data={data} row={row} />;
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
  const loose = conflictedRows(index.loose, memberId);
  const packed = conflictedRows(index.packed, memberId);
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

      <ConflictSections data={data} loose={loose} packed={packed} />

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
      {!requirement.satisfied && (
        <span className="caption">
          {requirement.warning ? 'warning shown' : 'warning suppressed'}
        </span>
      )}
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
          {data.pluginError === null && (
            <>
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
            </>
          )}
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

      <PluginContentActions key={`${data.activeInstallationId}:${data.activeProfileId}`} data={data} />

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
  selectionKey: string;
  generation: string;
  excludedSources: ExcludedSource[];
  setExcludedSources: Dispatch<SetStateAction<ExcludedSource[]>>;
  refresh: () => void;
};

function profileNameOf(data: WorkspaceData, profileId: string): string {
  return data.profiles.find((profile) => profile.id === profileId)?.name ?? profileId;
}

function ReviewChange({ data, change }: { data: WorkspaceData; change: FileMutation }) {
  switch (change.kind) {
    case 'replace':
      return <div className="caption">Replace {change.origin.source}</div>;
    case 'set_exclusion':
      return (
        <div className="caption">
          {change.excluded ? 'Exclude' : 'Include'} {modLabel(data, change.origin.memberId)} —{' '}
          {change.origin.source}
        </div>
      );
    case 'set_override':
      return (
        <div className="stack" style={{ gap: 2 }}>
          <span className="caption">
            {change.origin == null ? 'Clear' : 'Override'} {targetRoleLabel(change.target)}{' '}
            <code>{change.target.path}</code>
          </span>
          {change.origin != null && (
            <span className="caption">
              Chosen origin: {modLabel(data, change.origin.memberId)} — {change.origin.source}
            </span>
          )}
        </div>
      );
    case 'set_blacklist':
      return (
        <div className="caption">
          {change.enabled ? 'Suppress' : 'Restore'} {change.rule} warnings for{' '}
          <code>{change.target.path}</code>
        </div>
      );
  }
}

function DataPanel({
  data,
  index,
  indexError,
  loading,
  selectionKey,
  generation,
  excludedSources,
  setExcludedSources,
  refresh,
}: DataPanelProps) {
  const { api, toast } = useWorkspace();
  const [sortPath, setSortPath] = useState<'asc' | 'desc' | null>(null);
  const [review, setReview] = useState<{
    planId: string;
    changes: FileMutation[];
    scope: string;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [mutationError, setMutationError] = useState<string | null>(null);
  const [editTarget, setEditTarget] = useState<{ memberId: string; source: string } | null>(null);
  const requestToken = useRef(0);
  const generationRef = useRef(generation);
  generationRef.current = generation;
  const selectionRef = useRef(selectionKey);
  selectionRef.current = selectionKey;
  const indexIdentity = index === null ? '' : fileScopeIdentity(index.scope);
  const identityRef = useRef(indexIdentity);
  identityRef.current = indexIdentity;

  useEffect(() => {
    requestToken.current += 1;
    setReview(null);
    setMutationError(null);
    setBusy(false);
  }, [generation]);

  useEffect(() => {
    requestToken.current += 1;
    setReview(null);
    setMutationError(null);
    setBusy(false);
  }, [selectionKey]);

  useEffect(() => {
    setReview((current) =>
      current !== null && current.scope === indexIdentity ? current : null,
    );
  }, [indexIdentity]);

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

  function rememberExclusions(changes: FileMutation[]) {
    setExcludedSources((current) => {
      let next = current;
      for (const change of changes) {
        if (change.kind !== 'set_exclusion') {
          continue;
        }
        const entry = {
          memberId: change.origin.memberId,
          modId: change.origin.modId,
          source: change.origin.source,
          label: modLabel(data, change.origin.memberId),
        };
        const same = (candidate: typeof entry) =>
          candidate.memberId === entry.memberId && candidate.source === entry.source;
        if (change.excluded) {
          if (!next.some(same)) {
            next = [...next, entry];
          }
        } else {
          next = next.filter((candidate) => !same(candidate));
        }
      }
      return next;
    });
  }

  async function previewChanges(changes: FileMutation[]) {
    const preview = api.fileMutationPreview;
    if (preview === undefined || index === null) {
      return;
    }
    const request = ++requestToken.current;
    const requestGeneration = generation;
    const requestSelection = selectionKey;
    const requestIdentity = indexIdentity;
    const requestProfile = profileNameOf(data, data.activeProfileId);
    const scope = index.scope;
    setBusy(true);
    setReview(null);
    setMutationError(null);
    try {
      const reviewed = await preview(scope, changes);
      if (request !== requestToken.current) {
        return;
      }
      if (
        generationRef.current !== requestGeneration ||
        selectionRef.current !== requestSelection ||
        identityRef.current !== requestIdentity
      ) {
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
      setReview({
        planId: reviewed.planId,
        changes: reviewed.changes,
        scope: fileScopeIdentity(reviewed.scope),
      });
    } catch (error) {
      const message = errorMessage(error);
      if (request !== requestToken.current || selectionRef.current !== requestSelection) {
        toast(`${requestProfile}: ${message}`, 'error');
        return;
      }
      setMutationError(message);
      refresh();
    } finally {
      if (request === requestToken.current) {
        setBusy(false);
      }
    }
  }

  async function applyReview() {
    const apply = api.fileMutationApply;
    if (apply === undefined || index === null || review === null) {
      return;
    }
    const request = ++requestToken.current;
    const requestSelection = selectionKey;
    const requestProfile = profileNameOf(data, data.activeProfileId);
    const installationId = index.scope.installationId;
    const changes = review.changes;
    setBusy(true);
    try {
      await apply(installationId, review.planId);
      if (request !== requestToken.current) {
        return;
      }
      if (selectionRef.current !== requestSelection) {
        return;
      }
      rememberExclusions(changes);
      setReview(null);
      refresh();
    } catch (error) {
      const message = errorMessage(error);
      if (request !== requestToken.current || selectionRef.current !== requestSelection) {
        toast(`${requestProfile}: ${message}`, 'error');
        return;
      }
      setReview(null);
      setMutationError(message);
      refresh();
    } finally {
      if (request === requestToken.current) {
        setBusy(false);
      }
    }
  }

  async function exportMap() {
    const exportFileMap = api.fileMapExport;
    if (exportFileMap === undefined || index === null) {
      return;
    }
    const request = ++requestToken.current;
    const requestGeneration = generation;
    const requestSelection = selectionKey;
    const requestIdentity = indexIdentity;
    const requestProfile = profileNameOf(data, data.activeProfileId);
    setBusy(true);
    setMutationError(null);
    try {
      const exported = await exportFileMap(index.scope);
      if (
        request !== requestToken.current ||
        selectionRef.current !== requestSelection
      ) {
        toast(`${requestProfile}: Exported the file map to ${exported.path}.`, 'info');
        return;
      }
      if (
        generationRef.current !== requestGeneration ||
        identityRef.current !== requestIdentity
      ) {
        toast(`${requestProfile}: Exported the file map to ${exported.path}.`, 'info');
        return;
      }
      toast(`Exported the file map to ${exported.path}.`);
    } catch (error) {
      const message = errorMessage(error);
      if (request !== requestToken.current || selectionRef.current !== requestSelection) {
        toast(`${requestProfile}: ${message}`, 'error');
        return;
      }
      setMutationError(message);
      refresh();
    } finally {
      if (request === requestToken.current) {
        setBusy(false);
      }
    }
  }

  // The dialog is a stable sibling in both branches, so a reread that clears
  // the snapshot does not remount it and lose its tab and focus. Its index
  // comes from this panel instead of a second read of its own.
  const editDialog =
    editTarget === null ? null : (
      <ModInfoDialog
        data={data}
        modId={editTarget.memberId}
        initialTab="files"
        focusFile={editTarget.source}
        fileIndex={{ view: index, error: indexError, loading }}
        onClose={() => setEditTarget(null)}
      />
    );

  if (index === null) {
    return (
      <>
        <div className="stack stack--16">
          <div>
            <h2>Data</h2>
          </div>
          {indexError !== null ? (
            <>
              <div className="caption" role="alert">{indexError}</div>
              <button type="button" className="btn btn--sm" onClick={refresh}>
                Retry
              </button>
            </>
          ) : loading ? (
            <p className="caption">Reading resolved files…</p>
          ) : (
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
          )}
        </div>
        {editDialog}
      </>
    );
  }

  return (
    <>
      <div className="stack stack--16">
        <div>
          <h2>Data</h2>
          <p className="caption">
            Candidates within a path follow priority; sorting only changes this view.
          </p>
        </div>

        <div className="row" style={{ gap: 6, flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn btn--sm"
            disabled={busy || (index.invalidRules ?? []).length > 0}
            onClick={() => void exportMap()}
          >
            Export file map
          </button>
          <button
            type="button"
            className="btn btn--sm btn--ghost"
            disabled={busy}
            onClick={() => {
              setReview(null);
              setMutationError(null);
              refresh();
            }}
          >
            Reread files
          </button>
        </div>

        {(index.invalidRules ?? []).length > 0 && (
          <div
            role="alert"
            className="stack"
            style={{ gap: 6, color: 'var(--warning)' }}
          >
            <strong>Invalid override</strong>
            {(index.invalidRules ?? []).map((rule) => (
              <div
                key={`${rule.target.role}:${rule.target.path}:${rule.origin.memberId}:${rule.origin.source}`}
                className="stack"
                style={{ gap: 4 }}
              >
                <span className="caption">
                  {modLabel(data, rule.origin.memberId)} no longer provides{' '}
                  <code>{rule.target.path}</code> ({targetRoleLabel(rule.target)}). Deploy, Play
                  and export stay blocked until it is cleared.
                </span>
                <button
                  type="button"
                  className="btn btn--sm"
                  disabled={busy}
                  onClick={() =>
                    void previewChanges([
                      { kind: 'set_override', target: rule.target, origin: null },
                    ])
                  }
                >
                  Clear override
                </button>
              </div>
            ))}
          </div>
        )}

        {mutationError !== null && (
          <div className="caption" role="alert" style={{ color: 'var(--error)' }}>
            {mutationError}
          </div>
        )}

        {review !== null && (
          <section role="region" aria-label="File change review" className="stack" style={{ gap: 6 }}>
            <h4 className="section-title">Review file changes</h4>
            {review.changes.map((change, position) => (
              <ReviewChange key={`${change.kind}:${position}`} data={data} change={change} />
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

        {excludedSources.length > 0 && (
          <section role="region" aria-label="Excluded sources" className="stack" style={{ gap: 6 }}>
            <h4 className="section-title">Excluded sources</h4>
            {excludedSources.map((entry) => (
              <div key={`${entry.memberId}:${entry.source}`} className="row row--between">
                <span className="caption truncate">
                  {entry.label} — {entry.source}
                </span>
                <button
                  type="button"
                  className="btn btn--sm"
                  disabled={busy}
                  onClick={() =>
                    void previewChanges([
                      {
                        kind: 'set_exclusion',
                        origin: {
                          memberId: entry.memberId,
                          modId: entry.modId,
                          source: entry.source,
                        },
                        excluded: false,
                      },
                    ])
                  }
                >
                  Include {entry.label} file
                </button>
              </div>
            ))}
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
                  {entry.winner.kind !== 'captured_output' && entry.candidates.length > 1 &&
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
      </div>

      {editDialog}
    </>
  );
}

function ArchivesPanel({ data }: { data: WorkspaceData }) {
  const { api } = useWorkspace();
  const [view, setView] = useState<{ data: WorkspaceData; result?: ArchiveView; error?: string }>();
  useEffect(() => {
    let live = true;
    if (api.archiveView === undefined) return;
    void api.archiveView(data.activeInstallationId, data.activeProfileId).then((result) => {
      if (live && result.installationId === data.activeInstallationId &&
          result.profileId === data.activeProfileId) setView({ data, result });
    }, (error: unknown) => {
      if (live) setView({ data, error: errorMessage(error) });
    });
    return () => { live = false; };
  }, [api, data]);
  const current = view?.data === data ? view : undefined;
  const rows = current?.result?.rows;
  const labels = { active: 'Active', inactive: 'Inactive', unknown: 'Unknown' };
  return (
    <div className="stack stack--16">
      <div>
        <h2>Archives</h2>
      </div>
      {api.archiveView === undefined && <p className="caption">Game archives are unavailable.</p>}
      {api.archiveView !== undefined && current === undefined && <p role="status">Reading game archives…</p>}
      {current?.error !== undefined && <p role="alert">Could not read game archives: {current.error}</p>}
      {rows?.length === 0 && <p className="caption">No game archives in this profile.</p>}
      <div className="list">
        {rows?.map((archive) => (
          <div key={archive.name} className="list-row">
            <span className="grow truncate">{archive.name}</span>
            <span className="caption truncate">{archive.owner}</span>
            <span className="caption" title={archive.reason}>{labels[archive.state]}</span>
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

export function ToolsPanel({ data }: { data: WorkspaceData }) {
  const { api, mutate, toast } = useWorkspace();
  const blocked = data.activeInstallationId === '';

  async function addExecutable() {
    if (api.addTool === undefined) return;
    try {
      const selection = await api.pickToolExecutable?.();
      if (selection == null) return;
      const next = await mutate(() =>
        api.addTool!(data.activeInstallationId, selection.selectionId, selection.label),
      );
      if (next !== null) {
        toast(`${selection.label} added.`);
      }
    } catch (error) {
      toast(
        error instanceof Error ? error.message : 'The executable could not be added.',
        'error',
      );
    }
  }

  return (
    <div className="stack stack--16">
      <div>
        <h2>Tools</h2>
        {blocked ? (
          <p className="caption">Select an installation to use tools.</p>
        ) : (
          <p className="caption">Tools run inside the game's managed view.</p>
        )}
      </div>
      {data.toolsError !== null && <div role="alert">{data.toolsError}</div>}
      {!blocked && data.tools.length === 0 && (
        <p className="caption">No tools were found for this installation.</p>
      )}
      <div className="list">
        {data.tools.map((tool) => (
          <div key={tool.id} className="tool-row">
            <span className="grow truncate">{tool.name}</span>
            <span className="caption">{tool.bundled ? 'Bundled' : 'Custom'}</span>
            <button
              type="button"
              className="btn btn--sm"
              aria-label={`Run ${tool.name}`}
              disabled={blocked || tool.status !== 'ready'}
              onClick={() => {
                void mutate(() => api.runTool(tool.id)).then((next) => {
                  if (next !== null) {
                    toast(`${tool.name} launched.`);
                  }
                });
              }}
            >
              Run
            </button>
          </div>
        ))}
      </div>
      <div className="row" style={{ gap: 8 }}>
        <button
          type="button"
          className="btn btn--sm"
          disabled={
            blocked ||
            api.addTool === undefined ||
            api.pickToolExecutable === undefined
          }
          onClick={() => {
            void addExecutable();
          }}
        >
          Add executable…
        </button>
        {data.toolActions.includes('re_pak_restore') && api.rePakRestore !== undefined && (
          <button
            type="button"
            className="btn btn--sm"
            disabled={blocked}
            onClick={() => {
              void mutate(() => api.rePakRestore!(data.activeInstallationId)).then(
                (next) => {
                  if (next !== null) {
                    toast('PAK backups checked.');
                  }
                },
              );
            }}
          >
            Restore PAK backups
          </button>
        )}
      </div>
    </div>
  );
}
