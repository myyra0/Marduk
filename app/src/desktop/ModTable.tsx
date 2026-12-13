import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import { useWorkspace } from '../data/WorkspaceProvider';
import { modMatchesQuery, type ModRow, type TableEntry } from '../data/model';
import { Dropdown, MenuItem, MenuSeparator } from '../ui/Dropdown';
import { Icon } from '../ui/Icon';
import { Modal } from '../ui/Modal';

type Props = {
  entries: TableEntry[];
  search: string;
  selectedIds: string[];
  onSelectionChange: (ids: string[]) => void;
  onToggle: (id: string) => void;
  onOpen: (id: string) => void;
  onReorder: (orderedEntryIds: string[]) => void;
  onContextMenu: (id: string, x: number, y: number) => void;
  empty?: ReactNode;
};

type Section = {
  separator: Extract<TableEntry, { kind: 'separator' }> | null;
  rows: ModRow[];
  key: string;
};

function entryKey(entry: TableEntry): string {
  return entry.kind === 'mod' ? entry.row.mod.id : entry.id;
}

function buildSections(entries: TableEntry[], query: string): Array<Section & { visibleRows: ModRow[]; count: number; show: boolean }> {
  const needle = query.trim().toLowerCase();
  const matches = (row: ModRow) => modMatchesQuery(row, query);

  const sections: Section[] = [];
  let current: Section = { separator: null, rows: [], key: 'root' };
  for (const entry of entries) {
    if (entry.kind === 'separator') {
      sections.push(current);
      current = { separator: entry, rows: [], key: entry.id };
    } else {
      current.rows.push(entry.row);
    }
  }
  sections.push(current);

  return sections.map((section) => {
    const matching = needle === '' ? section.rows : section.rows.filter(matches);
    const showSeparator =
      section.separator !== null && (needle === '' || matching.length > 0);
    const collapsed = section.separator?.collapsed === true && needle === '';
    const visibleRows = collapsed ? [] : matching;
    const show = showSeparator || visibleRows.length > 0;
    const count = needle === '' ? (section.separator?.count ?? section.rows.length) : matching.length;
    return { ...section, visibleRows, count, show };
  });
}

export function ModTable({
  entries,
  search,
  selectedIds,
  onSelectionChange,
  onToggle,
  onOpen,
  onReorder,
  onContextMenu,
  empty,
}: Props) {
  const { api, mutate, toast } = useWorkspace();
  const list = useRef<HTMLDivElement>(null);
  const anchor = useRef<string | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);

  const sections = buildSections(entries, search);
  const visibleRows = sections.flatMap((section) => (section.show ? section.visibleRows : []));
  const allCollapsed =
    search.trim() === '' &&
    visibleRows.length === 0 &&
    entries.some((entry) => entry.kind === 'mod');
  const selected = visibleRows.filter((row) => selectedIds.includes(row.mod.id));
  const active = selected[0]?.mod.id ?? visibleRows[0]?.mod.id ?? null;
  const allEntryIds = entries.map(entryKey);

  useEffect(() => {
    if (selectedIds.length > 0 && !visibleRows.some((row) => selectedIds.includes(row.mod.id))) {
      onSelectionChange([]);
    }
  }, [onSelectionChange, selectedIds, visibleRows]);

  const select = useCallback(
    (id: string, mode: 'single' | 'toggle' | 'range') => {
      if (mode === 'range' && anchor.current !== null) {
        const from = visibleRows.findIndex((row) => row.mod.id === anchor.current);
        const to = visibleRows.findIndex((row) => row.mod.id === id);
        if (from >= 0 && to >= 0) {
          const [start, end] = from < to ? [from, to] : [to, from];
          onSelectionChange(visibleRows.slice(start, end + 1).map((row) => row.mod.id));
          return;
        }
      }
      if (mode === 'toggle') {
        onSelectionChange(
          selectedIds.includes(id)
            ? selectedIds.filter((entry) => entry !== id)
            : [...selectedIds, id],
        );
        anchor.current = id;
        return;
      }
      onSelectionChange([id]);
      anchor.current = id;
    },
    [onSelectionChange, selectedIds, visibleRows],
  );

  function moveSelection(delta: number) {
    if (visibleRows.length === 0) {
      return;
    }
    const index = active === null ? -1 : visibleRows.findIndex((row) => row.mod.id === active);
    const next = Math.min(Math.max(index + delta, 0), visibleRows.length - 1);
    const target = visibleRows[next];
    if (target !== undefined) {
      onSelectionChange([target.mod.id]);
      anchor.current = target.mod.id;
    }
  }

  function moveRow(delta: number) {
    if (selected.length !== 1) {
      return;
    }
    const row = selected[0];
    if (row === undefined || row.pinned) {
      return;
    }
    const index = allEntryIds.indexOf(row.mod.id);
    const target = index + delta;
    if (index < 0 || target < 0 || target >= allEntryIds.length) {
      return;
    }
    const targetId = allEntryIds[target];
    const targetEntry = entries[target];
    if (targetId === undefined || targetEntry?.kind === 'mod' && targetEntry.row.pinned) {
      return;
    }
    const ids = [...allEntryIds];
    const moved = ids[index];
    const displaced = ids[target];
    if (moved === undefined || displaced === undefined) {
      return;
    }
    ids[index] = displaced;
    ids[target] = moved;
    onReorder(ids);
  }

  function onKeyDown(event: React.KeyboardEvent<HTMLDivElement>) {
    const target = event.target as HTMLElement;
    if (target.closest('input, textarea') !== null) {
      return;
    }
    if (target !== event.currentTarget && target.closest('button, [role="checkbox"]') !== null) {
      return;
    }
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const delta = event.key === 'ArrowDown' ? 1 : -1;
      if (event.altKey) {
        moveRow(delta);
      } else {
        moveSelection(delta);
      }
    } else if (event.key === 'Home') {
      event.preventDefault();
      moveSelection(-visibleRows.length);
    } else if (event.key === 'End') {
      event.preventDefault();
      moveSelection(visibleRows.length);
    } else if (event.key === ' ' && active !== null) {
      event.preventDefault();
      onToggle(active);
    } else if (event.key === 'Enter' && active !== null) {
      event.preventDefault();
      onOpen(active);
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a') {
      event.preventDefault();
      anchor.current = visibleRows[0]?.mod.id ?? null;
      onSelectionChange(visibleRows.map((row) => row.mod.id));
    }
  }

  function dropBefore(targetId: string) {
    if (dragging === null || dragging === targetId) {
      setDragging(null);
      setDropTarget(null);
      return;
    }
    const ids = allEntryIds.filter((id) => id !== dragging);
    const targetIndex = ids.indexOf(targetId);
    if (targetIndex >= 0) {
      ids.splice(targetIndex, 0, dragging);
      onReorder(ids);
    }
    setDragging(null);
    setDropTarget(null);
  }

  async function saveSeparator() {
    if (renaming === null) {
      return;
    }
    const name = renaming.name.trim();
    if (name === '') {
      return;
    }
    const next = await mutate(() => api.renameSeparator(renaming.id, name));
    if (next !== null) {
      setRenaming(null);
    }
  }

  return (
    <div className="mod-table" data-archive-drop-surface ref={list}>
      <div className="mod-head">
        <span />
        <span>Mods</span>
        <span>Flags</span>
        <span>Version</span>
        <span>Category</span>
        <span>Priority</span>
      </div>
      <div
        className="mod-table__scroll scroll"
        role="listbox"
        aria-label="Mods, low priority to high priority"
        aria-multiselectable="true"
        aria-activedescendant={active === null ? undefined : `mod-row-${active}`}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        {sections.map((section) => (
          <div key={section.key} className="mod-section" role="presentation">
            {section.separator !== null && section.show && (
              <div
                className="mod-separator"
                data-archive-before={section.separator.id}
                draggable
                onDragStart={(event) => {
                  setDragging(section.separator?.id ?? null);
                  event.dataTransfer.effectAllowed = 'move';
                  event.dataTransfer.setData('text/plain', section.separator?.id ?? '');
                }}
                onDragOver={(event) => {
                  if (dragging !== null) {
                    event.preventDefault();
                    setDropTarget(section.separator?.id ?? null);
                  }
                }}
                onDragLeave={() =>
                  setDropTarget((current) =>
                    current === section.separator?.id ? null : current,
                  )
                }
                onDrop={(event) => {
                  event.preventDefault();
                  if (section.separator !== null) {
                    dropBefore(section.separator.id);
                  }
                }}
                onDragEnd={() => {
                  setDragging(null);
                  setDropTarget(null);
                }}
              >
                <button
                  type="button"
                  className="mod-separator__toggle"
                  aria-expanded={!section.separator.collapsed}
                  onClick={() => {
                    if (section.separator !== null) {
                      void mutate(() =>
                        api.setSeparatorCollapsed(
                          section.separator?.id ?? '',
                          !section.separator?.collapsed,
                        ),
                      );
                    }
                  }}
                >
                  <Icon
                    name={section.separator.collapsed ? 'chevron-right' : 'chevron-down'}
                    size={11}
                  />
                  {section.separator.name} ({section.count})
                </button>
                <Dropdown
                  label={`${section.separator.name} actions`}
                  align="right"
                  trigger={(props) => (
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost mod-separator__more"
                      aria-label={`${section.separator?.name ?? 'Separator'} actions`}
                      {...props}
                    >
                      <Icon name="more" size={13} />
                    </button>
                  )}
                >
                  {(close) => (
                    <>
                      <MenuItem
                        onClick={() => {
                          if (section.separator !== null) {
                            setRenaming({
                              id: section.separator.id,
                              name: section.separator.name,
                            });
                          }
                          close();
                        }}
                      >
                        Rename separator
                      </MenuItem>
                      <MenuSeparator />
                      <MenuItem
                        danger
                        onClick={() => {
                          if (section.separator !== null) {
                            void mutate(() =>
                              api.removeSeparator(section.separator?.id ?? ''),
                            ).then((next) => {
                              if (next !== null) {
                                toast('Separator removed.');
                              }
                            });
                          }
                          close();
                        }}
                      >
                        Remove separator
                      </MenuItem>
                    </>
                  )}
                </Dropdown>
              </div>
            )}
            {section.show &&
              section.visibleRows.map((row) => {
                const selectedRow = selectedIds.includes(row.mod.id);
                const flags: string[] = [];
                if (row.loses.length > 0) {
                  flags.push(
                    `Loses ${row.loses.length} conflicting ${row.loses.length === 1 ? 'file' : 'files'}`,
                  );
                }
                if (row.wins.length > 0) {
                  flags.push(
                    `Wins ${row.wins.length} conflicting ${row.wins.length === 1 ? 'file' : 'files'}`,
                  );
                }
                if (row.mod.missingMaster !== null) {
                  flags.push(`Missing master: ${row.mod.missingMaster}`);
                }
                return (
                  <div
                    key={row.mod.id}
                    id={`mod-row-${row.mod.id}`}
                    role="option"
                    aria-selected={selectedRow}
                    aria-disabled={!row.enabled}
                    data-archive-before={row.pinned ? undefined : row.mod.id}
                    className={[
                      'mod-row',
                      selectedRow ? 'mod-row--selected' : '',
                      row.enabled ? '' : 'mod-row--disabled',
                      row.loses.length > 0 ? 'mod-row--loses' : '',
                      row.wins.length > 0 ? 'mod-row--wins' : '',
                      row.pinned ? 'mod-row--pinned' : '',
                      dropTarget === row.mod.id ? 'mod-row--drop' : '',
                    ]
                      .filter(Boolean)
                      .join(' ')}
                    onClick={(event) => {
                      if (event.ctrlKey || event.metaKey) {
                        select(row.mod.id, 'toggle');
                      } else if (event.shiftKey) {
                        select(row.mod.id, 'range');
                      } else {
                        select(row.mod.id, 'single');
                      }
                      list.current?.querySelector<HTMLElement>('.mod-table__scroll')?.focus();
                    }}
                    onDoubleClick={() => onOpen(row.mod.id)}
                    onContextMenu={(event) => {
                      event.preventDefault();
                      if (!selectedIds.includes(row.mod.id)) {
                        select(row.mod.id, 'single');
                      }
                      onContextMenu(row.mod.id, event.clientX, event.clientY);
                    }}
                    draggable={!row.pinned}
                    onDragStart={(event) => {
                      setDragging(row.mod.id);
                      event.dataTransfer.effectAllowed = 'move';
                      event.dataTransfer.setData('text/plain', row.mod.id);
                    }}
                    onDragOver={(event) => {
                      if (dragging !== null && !row.pinned) {
                        event.preventDefault();
                        event.dataTransfer.dropEffect = 'move';
                        setDropTarget(row.mod.id);
                      }
                    }}
                    onDragLeave={() =>
                      setDropTarget((current) => (current === row.mod.id ? null : current))
                    }
                    onDrop={(event) => {
                      event.preventDefault();
                      dropBefore(row.mod.id);
                    }}
                    onDragEnd={() => {
                      setDragging(null);
                      setDropTarget(null);
                    }}
                  >
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={row.enabled}
                      aria-label={`${row.enabled ? 'Disable' : 'Enable'} ${row.mod.name}`}
                      tabIndex={-1}
                      className="checkbox"
                      onClick={(event) => {
                        event.stopPropagation();
                        onToggle(row.mod.id);
                      }}
                    >
                      {row.enabled && <Icon name="check" size={10} strokeWidth={2.4} />}
                    </button>
                    <span className="mod-row__name truncate">{row.mod.name}</span>
                    <span className="mod-row__flags" aria-label={flags.join('. ') || 'No flags'}>
                      {row.loses.length > 0 && (
                        <span className="flag flag--lose" title={flags[0]}>
                          <Icon name="bolt" size={12} />
                        </span>
                      )}
                      {row.wins.length > 0 && (
                        <span
                          className="flag flag--win"
                          title={flags.find((flag) => flag.startsWith('Wins'))}
                        >
                          <Icon name="bolt" size={12} />
                        </span>
                      )}
                      {row.mod.missingMaster !== null && (
                        <span
                          className="flag flag--warning"
                          title={`Missing master: ${row.mod.missingMaster}`}
                        >
                          <Icon name="warning" size={12} />
                        </span>
                      )}
                    </span>
                    <span className="mod-row__meta truncate">{row.mod.version}</span>
                    <span className="mod-row__meta truncate">{row.mod.category}</span>
                    <span className="mod-row__priority">
                      {row.priority === null ? '—' : String(row.priority).padStart(2, '0')}
                    </span>
                  </div>
                );
              })}
          </div>
        ))}
        {allCollapsed && (
          <div className="mod-empty">
            <div className="empty-hero">
              <h2>All sections are collapsed</h2>
              <p>Open a separator above to see its mods.</p>
            </div>
          </div>
        )}
        {!allCollapsed && visibleRows.length === 0 && empty !== undefined && (
          <div className="mod-empty">{empty}</div>
        )}
      </div>

      {renaming !== null && (
        <Modal
          title="Rename separator"
          onClose={() => setRenaming(null)}
          narrow
          label="Rename separator"
          footer={
            <>
              <button type="button" className="btn" onClick={() => setRenaming(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn--primary"
                disabled={renaming.name.trim() === ''}
                onClick={() => void saveSeparator()}
              >
                Save
              </button>
            </>
          }
        >
          <div className="field">
            <label htmlFor="rename-separator">Name</label>
            <input
              id="rename-separator"
              className="input input--lg"
              value={renaming.name}
              onChange={(event) =>
                setRenaming((current) =>
                  current === null ? current : { ...current, name: event.target.value },
                )
              }
              autoFocus
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  void saveSeparator();
                }
              }}
            />
          </div>
        </Modal>
      )}
    </div>
  );
}
