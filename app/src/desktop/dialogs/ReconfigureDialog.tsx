import { useRef, useState } from 'react';

import type { Installation } from '../../data/model';
import { WorkspaceRequestError } from '../../data/transportApi';
import { useWorkspace } from '../../data/WorkspaceProvider';
import type {
  ReconfigureDestination,
  ReconfigurePreview,
  ReconfigureResult,
  Selection,
} from '../../transport/wire';
import { Modal } from '../../ui/Modal';

type Mode = 'path' | 'relocate';

type Refusal = { code: string; message?: string };

const REMEDIES: Record<string, string> = {
  ActiveDeployment:
    'Use Recorded Restore to restore the active deployment, then retry.',
  Busy: 'Use Recover to finish or discard the unresolved launch, then retry.',
  StalePlan: 'Refresh the review to read the current binding.',
  TargetUnavailable:
    'Choose a different physical installation; Marduk will not guess a path.',
  TargetCollision: 'Choose a new location that does not exist yet.',
  UnsupportedTarget:
    'A Steam-managed installation cannot be relocated; move it through Steam, then add the new location.',
};

function refusalFrom(error: unknown): Refusal {
  if (error instanceof WorkspaceRequestError) {
    return {
      code: error.code ?? 'RequestFailed',
      message: error.message,
    };
  }
  return {
    code: 'RequestFailed',
    message:
      error instanceof Error
        ? error.message
        : 'The location change failed and nothing was written.',
  };
}

/**
 * Review and publish one installation rebind or relocation.
 *
 * Nothing is read or written until the user asks for a review and then
 * applies that exact reviewed plan.
 */
export function ReconfigureDialog({
  installation,
  onClose,
}: {
  installation: Installation;
  onClose: () => void;
}) {
  const { api, mutate } = useWorkspace();
  const [mode, setMode] = useState<Mode>('path');
  const [selection, setSelection] = useState<Selection | null>(null);
  const [relocatePath, setRelocatePath] = useState<string | null>(null);
  const [preview, setPreview] = useState<ReconfigurePreview | null>(null);
  const [applied, setApplied] = useState<ReconfigureResult | null>(null);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const [busy, setBusy] = useState(false);
  // Bumped whenever the reviewed destination is abandoned, so a preview that
  // resolves afterwards cannot re-render a plan for another mode or path.
  const reviewEpoch = useRef(0);

  function invalidateReview() {
    reviewEpoch.current += 1;
    setPreview(null);
    setApplied(null);
    setRefusal(null);
  }

  function chooseMode(next: Mode) {
    if (next === mode) {
      return;
    }
    setMode(next);
    invalidateReview();
  }

  async function chooseExistingFolder() {
    const pick = api.pickInstallation;
    if (pick === undefined) {
      return;
    }
    setBusy(true);
    try {
      const next = await pick();
      if (next !== null) {
        setSelection(next);
        invalidateReview();
      }
    } catch (error) {
      setRefusal(refusalFrom(error));
    } finally {
      setBusy(false);
    }
  }

  async function chooseNewLocation() {
    const pick = api.pickRelocateDestination;
    if (pick === undefined) {
      return;
    }
    setBusy(true);
    try {
      const next = await pick();
      if (next !== null) {
        setRelocatePath(next);
        invalidateReview();
      }
    } catch (error) {
      setRefusal(refusalFrom(error));
    } finally {
      setBusy(false);
    }
  }

  const destination: ReconfigureDestination | null =
    mode === 'path'
      ? selection === null
        ? null
        : { kind: 'rebind', selectionId: selection.selectionId }
      : relocatePath === null
        ? null
        : { kind: 'relocate', gameDir: relocatePath };

  const revision = installation.revision;

  async function review() {
    const reviewChange = api.reconfigurePreview;
    if (reviewChange === undefined || destination === null || revision === undefined || busy) {
      return;
    }
    const request = reviewEpoch.current + 1;
    reviewEpoch.current = request;
    setPreview(null);
    setApplied(null);
    setRefusal(null);
    setBusy(true);
    try {
      const next = await reviewChange(installation.id, revision, destination);
      if (reviewEpoch.current !== request) {
        return;
      }
      setPreview(next);
    } catch (error) {
      if (reviewEpoch.current !== request) {
        return;
      }
      setRefusal(refusalFrom(error));
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    const applyChange = api.reconfigureApply;
    if (applyChange === undefined || preview === null || busy) {
      return;
    }
    const planId = preview.id;
    let failure: unknown = null;
    const published: { current: ReconfigureResult | null } = { current: null };
    setRefusal(null);
    setBusy(true);
    const next = await mutate(async () => {
      try {
        const result = await applyChange(installation.id, planId);
        published.current = result.result;
        return result.data;
      } catch (error) {
        failure = error;
        throw error;
      }
    });
    setBusy(false);
    if (failure !== null) {
      // The backend consumes a plan before validating it, so any refusal
      // leaves the reviewed plan unusable; offer a fresh review instead.
      setPreview(null);
      setApplied(null);
      setRefusal(refusalFrom(failure));
      return;
    }
    if (next === null || published.current === null) {
      return;
    }
    setPreview(null);
    setApplied(published.current);
  }

  function refreshReview() {
    setRefusal(null);
    setPreview(null);
  }

  const canReview = !busy && destination !== null && revision !== undefined;

  return (
    <Modal
      title="Change game location"
      onClose={onClose}
      label="Change game location"
      closeText="Close"
      footer={undefined}
    >
      <div className="stack stack--16">
        <section aria-label="Current installation">
          <dl className="kv">
            <dt>Installation</dt>
            <dd>{installation.label}</dd>
            <dt>Revision</dt>
            <dd className="mono">{revision ?? '—'}</dd>
          </dl>
        </section>

        <section className="stack stack--8" aria-label="Location change mode">
          <div className="row" role="radiogroup" aria-label="Location change">
            <label className="row" style={{ gap: 6 }}>
              <input
                type="radio"
                name="reconfigure-mode"
                checked={mode === 'path'}
                onChange={() => chooseMode('path')}
              />
              Path
            </label>
            <label className="row" style={{ gap: 6 }}>
              <input
                type="radio"
                name="reconfigure-mode"
                checked={mode === 'relocate'}
                onChange={() => chooseMode('relocate')}
              />
              Relocate
            </label>
          </div>

          {mode === 'path' ? (
            <div className="stack stack--8">
              <p className="caption">
                Use an existing folder that already holds this game. Nothing moves.
              </p>
              <button
                type="button"
                className="btn"
                onClick={() => void chooseExistingFolder()}
                disabled={busy}
              >
                Choose existing folder
              </button>
              {selection !== null && <p className="caption">{selection.label}</p>}
            </div>
          ) : (
            <div className="stack stack--8">
              <p className="caption">
                The new location does not exist yet; Marduk creates it and copies the game during
                Apply. The current folder is kept.
              </p>
              <button
                type="button"
                className="btn"
                onClick={() => void chooseNewLocation()}
                disabled={busy}
              >
                Choose new location
              </button>
              {relocatePath !== null && <p className="caption mono">{relocatePath}</p>}
            </div>
          )}

          <button
            type="button"
            className="btn"
            onClick={() => void review()}
            disabled={!canReview}
          >
            Review change
          </button>
        </section>

        {refusal !== null && (
          <div className="callout" role="alert">
            <strong>{refusal.code}</strong>
            {refusal.message !== undefined && <p style={{ marginTop: 4 }}>{refusal.message}</p>}
            {REMEDIES[refusal.code] !== undefined && (
              <p style={{ marginTop: 4 }}>{REMEDIES[refusal.code]}</p>
            )}
            {refusal.code === 'StalePlan' && (
              <button
                type="button"
                className="btn btn--sm"
                style={{ marginTop: 8 }}
                onClick={refreshReview}
              >
                Refresh review
              </button>
            )}
          </div>
        )}

        {preview !== null && (
          <section className="stack stack--8" aria-label="Location change review">
            <h3>Location change review</h3>
            <dl className="kv">
              <dt>Current</dt>
              <dd>{preview.currentLabel}</dd>
              <dt>Destination</dt>
              <dd>{preview.destinationLabel}</dd>
              <dt>Change</dt>
              <dd>{preview.kind === 'relocate' ? 'Relocate' : 'Path'}</dd>
              <dt>Reviewed revision</dt>
              <dd className="mono">{preview.at}</dd>
              <dt>Source</dt>
              <dd>{preview.sourceKept ? 'source kept' : 'source removed'}</dd>
              {preview.manifest !== undefined && (
                <>
                  <dt>Manifest files</dt>
                  <dd>{preview.manifest.files}</dd>
                  <dt>Manifest bytes</dt>
                  <dd>{preview.manifest.bytes}</dd>
                  <dt>Manifest SHA-256</dt>
                  <dd className="mono">{preview.manifest.sha256}</dd>
                </>
              )}
            </dl>
            <p className="caption">Nothing is written until you apply this reviewed plan.</p>
            <button
              type="button"
              className="btn btn--primary"
              onClick={() => void apply()}
              disabled={busy}
            >
              Apply location change
            </button>
          </section>
        )}

        {applied !== null && (
          <section className="stack stack--8" aria-label="Location changed">
            <h3>Location changed</h3>
            <dl className="kv">
              <dt>Installation</dt>
              <dd>{applied.label}</dd>
              <dt>Revision</dt>
              <dd className="mono">{applied.at}</dd>
              <dt>Change</dt>
              <dd>{applied.kind === 'relocate' ? 'Relocate' : 'Path'}</dd>
              <dt>Source</dt>
              <dd>{applied.sourceKept ? 'source kept' : 'source removed'}</dd>
              {applied.manifest !== undefined && (
                <>
                  <dt>Manifest files</dt>
                  <dd>{applied.manifest.files}</dd>
                  <dt>Manifest bytes</dt>
                  <dd>{applied.manifest.bytes}</dd>
                  <dt>Manifest SHA-256</dt>
                  <dd className="mono">{applied.manifest.sha256}</dd>
                </>
              )}
            </dl>
          </section>
        )}

      </div>
    </Modal>
  );
}
