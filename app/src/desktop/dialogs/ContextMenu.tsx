import { useCallback, useMemo, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { activeProfile, modRows, type WorkspaceData } from '../../data/model';
import { Icon } from '../../ui/Icon';
import { MenuItem, MenuSeparator, useDismiss } from '../../ui/Dropdown';
import { Modal } from '../../ui/Modal';

export function ContextMenu({
  data,
  modId,
  x,
  y,
  onClose,
  onInfo,
  onConflicts,
}: {
  data: WorkspaceData;
  modId: string;
  x: number;
  y: number;
  onClose: () => void;
  onInfo: () => void;
  onConflicts: () => void;
}) {
  const { api, mutate, openFolder, toast } = useWorkspace();
  const [categories, setCategories] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [editor, setEditor] = useState<'rename' | 'notes' | null>(null);
  const [value, setValue] = useState('');
  const row = modRows(data).find((entry) => entry.mod.id === modId);
  const close = useCallback(() => onClose(), [onClose]);
  const ref = useDismiss<HTMLDivElement>(editor === null, close);
  const list = useMemo(
    () =>
      [...new Set(data.library.map((mod) => mod.category))].filter(
        (category) => category !== '—',
      ),
    [data.library],
  );

  if (row === undefined) {
    return null;
  }

  const profile = activeProfile(data);
  const entryIds =
    profile?.entries.map((entry) => (entry.kind === 'mod' ? entry.modId : entry.id)) ?? [];
  const index = entryIds.indexOf(modId);

  function move(delta: number) {
    if (row === undefined || row.pinned) {
      return;
    }
    const target = index + delta;
    if (index < 0 || target < 0 || target >= entryIds.length) {
      return;
    }
    const targetEntry = profile?.entries[target];
    if (targetEntry?.kind === 'mod' && targetEntry.pinned) {
      return;
    }
    const ids = [...entryIds];
    const moved = ids[index];
    const displaced = ids[target];
    if (moved === undefined || displaced === undefined) {
      return;
    }
    ids[index] = displaced;
    ids[target] = moved;
    void mutate(() => api.reorderEntries(data.activeProfileId, ids)).then((next) => {
      if (next === null) {
        return;
      }
      toast(`Moved ${row.mod.name} ${delta < 0 ? 'up' : 'down'}.`);
      close();
    });
  }

  async function saveEditor() {
    const trimmed = value.trim();
    if (trimmed === '') {
      return;
    }
    const next = await mutate(() =>
      api.updateMods([modId], editor === 'rename' ? { name: trimmed } : { notes: trimmed }),
    );
    if (next === null) {
      return;
    }
    toast(editor === 'rename' ? 'Renamed mod.' : 'Notes saved.');
    setEditor(null);
    close();
  }

  const left = Math.max(8, Math.min(x, window.innerWidth - 268));
  const top = Math.max(8, Math.min(y, window.innerHeight - 400));

  return (
    <>
      <div
        className="menu menu--fixed"
        style={{ left, top, minWidth: 252 }}
        role="menu"
        aria-label={`${row.mod.name} actions`}
        ref={ref}
      >
        {!categories && (
          <>
            <MenuItem
              hint="Alt+Enter"
              onClick={() => {
                onInfo();
                close();
              }}
            >
              Information
            </MenuItem>
            <MenuItem
              disabled={row.pinned}
              onClick={() => {
                void openFolder({ kind: 'mod', modId: row.mod.modId }, 'the mod folder');
                close();
              }}
            >
              Open folder
            </MenuItem>
            <MenuSeparator />
            <MenuItem
              disabled={row.enabled}
              onClick={() => {
                void mutate(() => api.updateMods([modId], { enabled: true }));
                close();
              }}
            >
              Enable
            </MenuItem>
            <MenuItem
              disabled={!row.enabled}
              onClick={() => {
                void mutate(() => api.updateMods([modId], { enabled: false }));
                close();
              }}
            >
              Disable
            </MenuItem>
            <MenuItem
              onClick={() => {
                setValue(row.mod.name);
                setEditor('rename');
              }}
            >
              Rename
            </MenuItem>
            <MenuItem
              onClick={() => {
                setValue(row.mod.notes === 'No notes for this mod.' ? '' : row.mod.notes);
                setEditor('notes');
              }}
            >
              Notes
            </MenuItem>
            <MenuSeparator />
            <MenuItem disabled={row.pinned || index <= 0} onClick={() => move(-1)}>
              Move up
            </MenuItem>
            <MenuItem
              disabled={row.pinned || index < 0 || index >= entryIds.length - 1}
              onClick={() => move(1)}
            >
              Move down
            </MenuItem>
            <MenuSeparator />
            <MenuItem
              disabled={row.wins.length + row.loses.length === 0}
              onClick={() => {
                onConflicts();
                close();
              }}
            >
              Open file conflicts
            </MenuItem>
            <MenuItem
              onClick={() => {
                setCategories(true);
                setConfirmRemove(false);
              }}
            >
              <span className="row row--between" style={{ width: '100%' }}>
                Send to category
                <Icon name="chevron-right" size={12} />
              </span>
            </MenuItem>
            <MenuItem
              onClick={() => {
                toast(`Reinstall for ${row.mod.name} needs the original archive.`);
                close();
              }}
            >
              Reinstall from archive
            </MenuItem>
            <MenuSeparator />
            <MenuItem
              danger
              onClick={() => {
                if (!confirmRemove) {
                  setConfirmRemove(true);
                  return;
                }
                void mutate(() => api.removeMods([modId])).then((next) => {
                  if (next !== null) {
                    toast(`Removed ${row.mod.name} from the library.`);
                  }
                });
                close();
              }}
            >
              {confirmRemove ? 'Confirm remove' : 'Remove mod'}
            </MenuItem>
          </>
        )}

        {categories && (
          <>
            <div className="menu-label">Category</div>
            {list.map((category) => (
              <MenuItem
                key={category}
                onClick={() => {
                  void mutate(() => api.updateMods([modId], { category })).then((next) => {
                    if (next === null) {
                      return;
                    }
                    toast(`Moved ${row.mod.name} to ${category}.`);
                    close();
                  });
                }}
              >
                <span className="row row--between" style={{ width: '100%' }}>
                  {category}
                  {row.mod.category === category && <Icon name="check" size={12} />}
                </span>
              </MenuItem>
            ))}
          </>
        )}
      </div>

      {editor !== null && (
        <Modal
          title={editor === 'rename' ? 'Rename mod' : 'Notes'}
          onClose={() => setEditor(null)}
          narrow
          label={editor === 'rename' ? 'Rename mod' : 'Mod notes'}
          footer={
            <>
              <button type="button" className="btn" onClick={() => setEditor(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn--primary"
                disabled={value.trim() === ''}
                onClick={() => void saveEditor()}
              >
                Save
              </button>
            </>
          }
        >
          {editor === 'rename' ? (
            <div className="field">
              <label htmlFor="rename-mod">Name</label>
              <input
                id="rename-mod"
                className="input input--lg"
                value={value}
                onChange={(event) => setValue(event.target.value)}
                autoFocus
              />
            </div>
          ) : (
            <div className="field">
              <label htmlFor="mod-notes">Notes</label>
              <textarea
                id="mod-notes"
                className="input input--lg"
                value={value}
                onChange={(event) => setValue(event.target.value)}
                placeholder="Notes are shown in the mod information sheet."
                autoFocus
                style={{ height: 120, padding: 9, resize: 'vertical' }}
              />
            </div>
          )}
        </Modal>
      )}
    </>
  );
}
