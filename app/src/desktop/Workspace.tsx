import { useMemo } from 'react';

import {
  activeProfile,
  modMatchesQuery,
  modRows,
  tableEntries,
  type WorkspaceData,
} from '../data/model';
import { DetailPanel } from './DetailPanel';
import { ModTable } from './ModTable';
import type { DetailTab, DetailTabEntry } from './navigation';

type Props = {
  data: WorkspaceData;
  search: string;
  onClearSearch: () => void;
  selectedIds: string[];
  onSelectionChange: (ids: string[]) => void;
  tabs: DetailTabEntry[];
  tab: DetailTab;
  onTab: (tab: DetailTab) => void;
  onToggle: (id: string) => void;
  onReorder: (entryIds: string[]) => void;
  onOpenInfo: (id: string) => void;
  onOpenOverwrite: () => void;
  onContextMenu: (id: string, x: number, y: number) => void;
  setSelectedEnabled: (enabled: boolean) => void;
  showDetail: boolean;
};

export function Workspace({
  data,
  search,
  onClearSearch,
  selectedIds,
  onSelectionChange,
  tabs,
  tab,
  onTab,
  onToggle,
  onReorder,
  onOpenInfo,
  onOpenOverwrite,
  onContextMenu,
  setSelectedEnabled,
  showDetail,
}: Props) {
  const profile = activeProfile(data);
  const allRows = useMemo(() => modRows(data), [data]);
  const entries = useMemo(() => tableEntries(data), [data]);
  const matchingRows = useMemo(
    () => allRows.filter((row) => modMatchesQuery(row, search)),
    [allRows, search],
  );

  const selected = allRows.filter((row) => selectedIds.includes(row.mod.id));
  const allEnabled = selected.length > 0 && selected.every((row) => row.enabled);

  const empty =
    allRows.length === 0 ? (
      <div className="empty-hero">
        <h2>No mods yet</h2>
        <p>Use Add mod to import a ZIP. Nothing is written to the game until you review and deploy.</p>
      </div>
    ) : (
      <div className="empty-hero">
        <h2>No mods match</h2>
        <p>Nothing in {profile?.name ?? 'this profile'} matches the search.</p>
        <button type="button" className="btn" onClick={onClearSearch}>
          Clear search
        </button>
      </div>
    );

  return (
    <div className={showDetail ? 'workspace' : 'workspace workspace--no-detail'}>
      <section className="mods" aria-label="Mods">
        <div className="mods__head">
          <h1>Mods</h1>
          <span className="mod-count" aria-label={`${matchingRows.length} mods shown`}>
            {matchingRows.length}
          </span>
        </div>

        {selected.length > 1 && (
          <div className="selection-bar">
            <strong>{selected.length} selected</strong>
            <button
              type="button"
              className="btn btn--sm"
              onClick={() => setSelectedEnabled(!allEnabled)}
            >
              {allEnabled ? 'Disable' : 'Enable'} {selected.length}
            </button>
            <button type="button" className="btn btn--sm" onClick={() => onSelectionChange([])}>
              Clear selection
            </button>
          </div>
        )}

        <ModTable
          entries={entries}
          search={search}
          selectedIds={selectedIds}
          onSelectionChange={onSelectionChange}
          onToggle={onToggle}
          onOpen={onOpenInfo}
          onReorder={onReorder}
          onContextMenu={onContextMenu}
          empty={empty}
        />
        {profile !== undefined && (
          <button
            type="button"
            className="btn btn--ghost"
            aria-label="Open Overwrite"
            onClick={onOpenOverwrite}
          >
            Overwrite
            <span className="caption">
              {data.overwrite === null ? 'Unavailable' : `${data.overwrite.files.length} files`}
            </span>
          </button>
        )}
      </section>

      {showDetail && (
        <DetailPanel
          data={data}
          rows={allRows}
          selectedIds={selectedIds}
          tabs={tabs}
          tab={tab}
          onTab={onTab}
        />
      )}
    </div>
  );
}
