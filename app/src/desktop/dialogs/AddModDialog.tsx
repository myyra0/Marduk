import { useEffect, useRef, useState, type FormEvent } from 'react';

import { WorkspaceRequestError } from '../../data/transportApi';
import { useWorkspace } from '../../data/WorkspaceProvider';
import type { Prepared, Selection } from '../../transport/wire';
import { Modal } from '../../ui/Modal';

export type ImportDrop = { batchId: string; beforeMemberId?: string };

export function AddModDialog({ drop, onClose }: { drop?: ImportDrop; onClose: () => void }) {
  const { api, mutate, toast } = useWorkspace();
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(drop !== undefined);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [review, setReview] = useState<Prepared | null>(null);
  const held = useRef<Prepared | null>(null);
  const live = useRef(false);
  const started = useRef(false);

  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
      const pending = held.current;
      if (pending !== null) {
        held.current = null;
        void api.discardArchive?.(pending.id).catch(() => {});
      }
    };
  }, [api]);

  function showError(error: unknown) {
    toast(error instanceof Error ? error.message : 'Could not read the archive.', 'error');
  }

  async function advance() {
    if (drop === undefined) {
      onClose();
      return;
    }
    setBusy(true);
    try {
      while (live.current) {
        let next: Selection | null | undefined;
        try {
          next = await api.nextDroppedArchive?.(drop.batchId);
        } catch (error) {
          if (!(error instanceof WorkspaceRequestError) || error.code !== 'InvalidPath') throw error;
          if (live.current) showError(error);
          continue;
        }
        if (!live.current) return;
        if (next == null) {
          onClose();
          return;
        }
        setSelection(next);
        setName(next.label.replace(/\.(?:tar\.(?:gz|bz2|xz)|zip|7z|rar|tar|tgz|tbz2|txz)$/i, ''));
        return;
      }
    } catch (error) {
      if (live.current) {
        showError(error);
        await api.cancelArchiveDrop?.(drop.batchId).catch(showError);
        onClose();
      }
    } finally {
      if (live.current) setBusy(false);
    }
  }

  useEffect(() => {
    if (drop !== undefined && !started.current) {
      started.current = true;
      void advance();
    }
  }, [drop]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (name.trim() === '' || busy) {
      return;
    }
    setBusy(true);
    if (api.previewArchive === undefined) {
      const next = await mutate(() => api.addMod(name));
      setBusy(false);
      if (next !== null) onClose();
      return;
    }
    try {
      const next = await api.previewArchive(name, selection?.selectionId, drop?.beforeMemberId);
      if (!live.current) {
        if (next !== null) await api.discardArchive?.(next.id);
        return;
      }
      held.current = next;
      setReview(next);
    } catch (error) {
      if (live.current) {
        showError(error);
        if (drop !== undefined) {
          await advance();
          return;
        }
      }
    }
    if (live.current) setBusy(false);
  }

  async function discard() {
    if (held.current !== null) {
      await api.discardArchive?.(held.current.id);
      held.current = null;
      setReview(null);
    }
  }

  async function cancel(skip: boolean) {
    if (busy) return;
    setBusy(true);
    try {
      await discard();
      if (skip) return await advance();
      if (drop !== undefined) await api.cancelArchiveDrop?.(drop.batchId);
      onClose();
    } catch (error) {
      showError(error);
      setBusy(false);
    }
  }

  async function apply() {
    if (review === null || api.applyArchive === undefined || busy) return;
    setBusy(true);
    const { applyArchive } = api;
    const next = await mutate(() => applyArchive(review.id));
    if (next === null) {
      try {
        await discard();
      } catch (error) {
        showError(error);
      }
      if (live.current) setBusy(false);
      return;
    }
    held.current = null;
    if (!live.current) return;
    setReview(null);
    toast(`Added ${name.trim()} to the library.`);
    await advance();
  }

  return (
    <Modal
      title="Import archive"
      onClose={() => void cancel(false)}
      narrow
      label="Import archive"
      footer={
        <>
          <button type="button" className="btn" disabled={busy} onClick={() => void cancel(false)}>
            Cancel
          </button>
          {drop !== undefined && (
            <button type="button" className="btn" disabled={busy} onClick={() => void cancel(true)}>
              Skip archive
            </button>
          )}
          {review !== null ? (
            <button type="button" className="btn btn--primary" disabled={busy} onClick={() => void apply()}>
              Apply import
            </button>
          ) : <button
            type="submit"
            form="add-mod-form"
            className="btn btn--primary"
            disabled={name.trim() === '' || busy}
          >
            {busy ? 'Importing…' : 'Import archive'}
          </button>}
        </>
      }
    >
      {review !== null ? (
        <div className="stack stack--16">
          <p><strong>{name.trim()}</strong> · {review.files.length} files</p>
          <p className="caption">Layout: {review.mapping.replaceAll('_', ' ')}.</p>
          <p className="caption">{drop?.beforeMemberId === undefined ? 'Add at highest priority.' : 'Insert at the drop position.'}</p>
          <ul>{review.files.slice(0, 10).map((file) => <li key={`${file.role}:${file.path}`}>{file.path}</li>)}</ul>
          {review.files.length > 10 && <p className="caption">And {review.files.length - 10} more.</p>}
        </div>
      ) : <form id="add-mod-form" className="stack stack--16" onSubmit={submit}>
        <p className="caption">
          {selection?.label ?? (drop === undefined ? 'Choose an archive to review before adding it.' : 'Opening dropped archive…')}
        </p>
        <div className="field">
          <label htmlFor="add-mod-name">Mod name</label>
          <input
            id="add-mod-name"
            className="input input--lg"
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder="e.g. Static Mesh Improvement Mod"
            autoComplete="off"
            autoFocus
          />
        </div>
      </form>}
    </Modal>
  );
}
