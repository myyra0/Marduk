import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { modRows, type WorkspaceData } from '../../data/model';
import type { OutputEntry, OverwriteAction, OverwritePreview } from '../../transport/wire';
import type { View } from '../navigation';

const receiptKey = (file: OutputEntry) => `${file.launchId}:${file.path}`;

export function OverwriteScreen({
  data,
  onNavigate,
}: {
  data: WorkspaceData;
  onNavigate: (view: View) => void;
}) {
  const { api, busy, mutate, toast } = useWorkspace();
  const [selected, setSelected] = useState<string[]>([]);
  const [target, setTarget] = useState('');
  const [name, setName] = useState('');
  const [reviewing, setReviewing] = useState(false);
  const [review, setReview] = useState<OverwritePreview | null>(null);
  const files = data.overwrite?.files ?? [];
  const checked = files.filter((file) => selected.includes(receiptKey(file)));
  const mods = modRows(data).filter((row) => !row.pinned);
  const mutating = busy || reviewing;

  async function preview(action: OverwriteAction, filesToReview = checked) {
    if (data.overwrite === null || filesToReview.length === 0) {
      return;
    }
    setReviewing(true);
    try {
      setReview(await api.previewOverwrite({
        installationId: data.activeInstallationId,
        profileId: data.activeProfileId,
        at: data.overwrite.at,
        files: filesToReview,
        action,
      }));
    } catch (error) {
      toast(error instanceof Error ? error.message : 'The review failed.', 'error');
    } finally {
      setReviewing(false);
    }
  }

  async function apply() {
    if (review === null) {
      return;
    }
    setReview(null);
    await mutate(async () => {
      const result = await api.applyOverwrite({
        installationId: data.activeInstallationId,
        planId: review.planId,
      });
      const applied = result.entries.filter((entry) => entry.status === 'applied');
      const pending = result.entries.length - applied.length;
      setSelected([]);
      if (applied.length > 0) {
        const verb = review.action.kind === 'move' ? 'Moved' : 'Deleted';
        toast(`${verb} ${applied.length} ${applied.length === 1 ? 'file' : 'files'}.`);
      }
      if (pending > 0) {
        toast(`Cleanup is pending for ${pending} ${pending === 1 ? 'file' : 'files'}. Restart Marduk to retry.`, 'error');
      }
      return api.load();
    });
  }

  return (
    <main className="screen screen--split">
      <div className="overwrite">
        <div className="screen__head">
          <div>
            <h1>Overwrite</h1>
            <p className="caption">Captured Data files take priority over this profile’s mods.</p>
          </div>
          <div className="row">
            <button type="button" className="btn" onClick={() => onNavigate('workspace')}>
              Back to mods
            </button>
            <button type="button" className="btn" disabled={mutating} onClick={() => {
              setReview(null);
              setSelected([]);
              void mutate(() => api.load());
            }}>
              Refresh
            </button>
          </div>
        </div>

        {data.overwriteError !== null ? (
          <p role="alert">{data.overwriteError}</p>
        ) : files.length === 0 ? (
          <div className="empty">
            <h3>No captured files</h3>
            <p>New Data files written during a managed launch appear here after cleanup.</p>
          </div>
        ) : (
          <div>
            <button
              type="button"
              className="btn btn--sm btn--ghost"
              disabled={mutating || review !== null}
              onClick={() => setSelected(checked.length === files.length ? [] : files.map(receiptKey))}
            >
              {checked.length === files.length ? 'Deselect all' : 'Select all'}
            </button>
            <ul className="captured" aria-label="Captured files">
              {files.map((file) => (
                <li key={receiptKey(file)} className="captured-row">
                  <label className="row">
                  <input
                    type="checkbox"
                    aria-label={`Select ${file.path}`}
                    checked={selected.includes(receiptKey(file))}
                    disabled={mutating || review !== null}
                    onChange={(event) => {
                      const key = receiptKey(file);
                      const isChecked = event.currentTarget.checked;
                      setSelected((keys) => isChecked
                        ? [...keys, key]
                        : keys.filter((entry) => entry !== key));
                    }}
                  />
                  <span className="mono">{file.path}</span>
                  </label>
                  <span className="caption">{file.len.toLocaleString()} bytes</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>

      <aside className="overwrite__aside">
        {review === null ? (
          <section className="stack">
            <h3>Move captured files</h3>
            <label className="stack">
              Destination
              <select className="input" value={target} onChange={(event) => setTarget(event.currentTarget.value)}>
                <option value="">New mod</option>
                {mods.map((row) => (
                  <option key={row.mod.id} value={row.mod.id}>{row.mod.name}</option>
                ))}
              </select>
            </label>
            {target === '' && (
              <label className="stack">
                New mod name
                <input className="input" type="text" value={name} onChange={(event) => setName(event.currentTarget.value)} />
              </label>
            )}
            <button
              type="button"
              className="btn btn--primary"
              disabled={mutating || checked.length === 0 || (target === '' && name.trim() === '')}
              onClick={() => void preview({
                kind: 'move',
                target: target === '' ? { kind: 'new', name } : { kind: 'existing', memberId: target },
              })}
            >
              Review move
            </button>
            <hr className="sep" />
            <button
              type="button"
              className="btn btn--danger"
              disabled={mutating || checked.length === 0}
              onClick={() => void preview({ kind: 'delete' })}
            >
              Review selected deletion
            </button>
            <button
              type="button"
              className="btn btn--danger"
              disabled={mutating || files.length === 0}
              onClick={() => void preview({ kind: 'delete' }, files)}
            >
              Review clear Overwrite
            </button>
          </section>
        ) : (
          <section className="stack" aria-label="Review Overwrite change">
            <h3>{review.action.kind === 'move' ? 'Review move' : 'Review deletion'}</h3>
            {review.action.kind === 'move' && (review.action.target.kind === 'new' ? (
              <p>{review.action.target.name} starts disabled. Enable it to use these files.</p>
            ) : (
              <p>Move to {mods.find((row) => row.mod.id === target)?.mod.name ?? 'the selected mod'}.</p>
            ))}
            <ul>
              {review.files.map((file) => <li key={file.path} className="mono">{file.path}</li>)}
            </ul>
            <div className="row">
              <button type="button" className="btn" onClick={() => setReview(null)}>Cancel</button>
              <button
                type="button"
                className={review.action.kind === 'move' ? 'btn btn--primary' : 'btn btn--danger'}
                disabled={mutating}
                onClick={() => void apply()}
              >
                {review.action.kind === 'move' ? 'Move reviewed files' : 'Delete reviewed files'}
              </button>
            </div>
          </section>
        )}
      </aside>
    </main>
  );
}
