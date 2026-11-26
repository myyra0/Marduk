import { useMemo, useState } from 'react';

import { useWorkspace } from '../data/WorkspaceProvider';
import {
  activeProfile,
  modLabel,
  modRows,
  type ModRow,
  type WorkspaceData,
} from '../data/model';
import { Icon } from '../ui/Icon';
import { StatusDot } from '../ui/Feedback';
import type { DetailTab } from './navigation';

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

export function DetailPanel({
  data,
  rows,
  selectedIds,
  tab,
  onTab,
}: Props) {
  const selected = rows.filter((row) => selectedIds.includes(row.mod.id));
  const profile = activeProfile(data);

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
          <ConflictsPanel data={data} row={selected.length === 1 ? selected[0] : undefined} selected={selected} profileName={profile?.name ?? ''} />
        )}
        {tab === 'plugins' && <PluginsPanel data={data} />}
        {tab === 'data' && <DataPanel data={data} />}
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
}: {
  data: WorkspaceData;
  row: ModRow | undefined;
  selected: ModRow[];
  profileName: string;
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

function DataPanel({ data }: { data: WorkspaceData }) {
  return (
    <div className="stack stack--16">
      <div>
        <h2>Data</h2>
      </div>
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
