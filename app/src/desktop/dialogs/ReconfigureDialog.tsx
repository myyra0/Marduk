import { useEffect, useRef, useState } from 'react';

import type { Installation } from '../../data/model';
import { WorkspaceRequestError } from '../../data/transportApi';
import { useWorkspace } from '../../data/WorkspaceProvider';
import type {
  ReconfigureDestination,
  ReconfigurePreview,
  ReconfigureResult,
  Selection,
  UnresolvedLaunch,
} from '../../transport/wire';
import { Modal } from '../../ui/Modal';

type Mode = 'path' | 'relocate' | 'replace';

type RefusalPhase = 'preview' | 'apply';

type Refusal = {
  code: string;
  message?: string;
  // Only an apply-time destination-permission refusal may replace the code's
  // remedy with the backend reason; the same code at preview still describes a
  // Steam-managed installation and keeps the Steam remedy.
  overrideRemedy?: boolean;
};

function changeLabel(kind: 'rebind' | 'relocate' | 'replace'): string {
  return kind === 'relocate' ? 'Relocate' : kind === 'replace' ? 'Replace' : 'Path';
}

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

function refusalFrom(error: unknown, phase: RefusalPhase): Refusal {
  if (error instanceof WorkspaceRequestError) {
    const backendMessage = error.backendMessage;
    const permissionRefusal =
      phase === 'apply' && error.code === 'UnsupportedTarget' && backendMessage !== undefined;
    return {
      code: error.code ?? 'RequestFailed',
      // The destination-permission refusal replaces the Steam remedy, so show
      // the backend's reason directly; every other refusal keeps the composed
      // action context.
      message: permissionRefusal ? backendMessage : error.message,
      overrideRemedy: permissionRefusal,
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
  const { api, mutate, toast } = useWorkspace();
  const [mode, setMode] = useState<Mode>('path');
  const [selection, setSelection] = useState<Selection | null>(null);
  const [relocateSelection, setRelocateSelection] = useState<Selection | null>(null);
  const [preview, setPreview] = useState<ReconfigurePreview | null>(null);
  const [applied, setApplied] = useState<ReconfigureResult | null>(null);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const [busy, setBusy] = useState(false);
  // The launches this installation owns, read by installation id rather than
  // from the selected installation's status projection.
  const [launches, setLaunches] = useState<readonly UnresolvedLaunch[]>([]);
  // Bumped whenever the reviewed destination is abandoned, so a preview that
  // resolves afterwards cannot re-render a plan for another mode or path.
  const reviewEpoch = useRef(0);

  useEffect(() => {
    const list = api.launchList;
    if (list === undefined) {
      setLaunches([]);
      return;
    }
    let cancelled = false;
    void list(installation.id)
      .then((entries) => {
        if (!cancelled) {
          setLaunches(entries);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setLaunches([]);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [api, installation.id]);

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
    // Both handles were minted for the abandoned choice; a mode switch makes
    // every one of them unusable, so neither may survive into the new mode.
    setSelection(null);
    setRelocateSelection(null);
    invalidateReview();
  }

  async function chooseExistingFolder() {
    const pick = api.pickInstallation;
    if (pick === undefined) {
      return;
    }
    const epoch = reviewEpoch.current;
    setBusy(true);
    try {
      const next = await pick();
      if (reviewEpoch.current !== epoch) {
        return;
      }
      if (next !== null) {
        setSelection(next);
        invalidateReview();
      }
    } catch (error) {
      if (reviewEpoch.current === epoch) {
        setRefusal(refusalFrom(error, 'preview'));
      }
    } finally {
      setBusy(false);
    }
  }

  async function chooseNewLocation() {
    const pick = api.pickRelocateDestination;
    if (pick === undefined) {
      return;
    }
    const epoch = reviewEpoch.current;
    setBusy(true);
    try {
      const next = await pick();
      if (reviewEpoch.current !== epoch) {
        return;
      }
      if (next !== null) {
        setRelocateSelection(next);
        invalidateReview();
      }
    } catch (error) {
      if (reviewEpoch.current === epoch) {
        setRefusal(refusalFrom(error, 'preview'));
      }
    } finally {
      setBusy(false);
    }
  }

  const canReplace = !installation.detected;
  // A refresh can make the row available while Replace is selected. That mode
  // has no visible control then, so it must not build a destination until the
  // effect below clears the abandoned replacement selection.
  const replaceBlocked = mode === 'replace' && !canReplace;
  const shownMode: Mode = replaceBlocked ? 'path' : mode;

  useEffect(() => {
    if (!replaceBlocked) {
      return;
    }
    reviewEpoch.current += 1;
    setMode('path');
    setSelection(null);
    setRelocateSelection(null);
    setPreview(null);
  }, [replaceBlocked]);

  const destination: ReconfigureDestination | null =
    replaceBlocked
      ? null
      : mode === 'relocate'
        ? relocateSelection === null
          ? null
          : { kind: 'relocate', selectionId: relocateSelection.selectionId }
        : selection === null
          ? null
          : {
              kind: mode === 'replace' ? 'replace' : 'rebind',
              selectionId: selection.selectionId,
            };

  const revision = installation.revision;

  async function review() {
    const reviewChange = api.reconfigurePreview;
    if (reviewChange === undefined || destination === null || revision === undefined || busy) {
      return;
    }
    const submitted = destination;
    const clearSubmitted = () => {
      if (submitted.kind === 'relocate') {
        setRelocateSelection(null);
      } else {
        setSelection(null);
      }
    };
    const request = reviewEpoch.current + 1;
    reviewEpoch.current = request;
    setPreview(null);
    setApplied(null);
    setRefusal(null);
    setBusy(true);
    try {
      const next = await reviewChange(installation.id, revision, submitted);
      // The review consumed the one-use handle; clear it before deciding
      // whether a later epoch still wants this response.
      clearSubmitted();
      if (reviewEpoch.current !== request) {
        return;
      }
      setPreview(next);
    } catch (error) {
      const refusal = refusalFrom(error, 'preview');
      // A revision mismatch and the work-state guard both refuse before the
      // backend consumes the handle, so a retry can reuse it. Every other
      // refusal may have consumed the handle and requires a fresh pick. A mode
      // switch always clears it.
      const preserved = refusal.code === 'StalePlan' || refusal.code === 'Busy';
      if (reviewEpoch.current !== request || !preserved) {
        clearSubmitted();
      }
      if (reviewEpoch.current !== request) {
        return;
      }
      setRefusal(refusal);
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
      setRefusal(refusalFrom(failure, 'apply'));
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

  const unresolved = launches;

  async function discardLaunch(launchId: string) {
    const discard = api.launchDiscard;
    if (discard === undefined) {
      return;
    }
    setBusy(true);
    try {
      const result = await discard(launchId);
      // A refused or unfinished discard keeps the row and its retry action.
      if (result.discarded) {
        setLaunches((current) => current.filter((entry) => entry.launchId !== launchId));
      }
    } catch (error) {
      toast(error instanceof Error ? error.message : 'The launch could not be discarded.', 'error');
    } finally {
      setBusy(false);
    }
  }

  async function cleanupLaunch(launchId: string) {
    const cleanup = api.launchCleanup;
    if (cleanup === undefined) {
      return;
    }
    setBusy(true);
    try {
      const record = await cleanup(launchId);
      // Only a `complete` cleanup removes the row; any other returned state is
      // shown as-is and keeps the retry action.
      setLaunches((current) =>
        current
          .map((entry) =>
            entry.launchId === launchId
              ? {
                  ...entry,
                  launch: record.launch.state,
                  cleanup: record.cleanup.state,
                }
              : entry,
          )
          .filter((entry) => entry.cleanup !== 'complete'),
      );
    } catch (error) {
      toast(error instanceof Error ? error.message : 'The launch cleanup failed.', 'error');
    } finally {
      setBusy(false);
    }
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
                checked={shownMode === 'path'}
                onChange={() => chooseMode('path')}
              />
              Path
            </label>
            <label className="row" style={{ gap: 6 }}>
              <input
                type="radio"
                name="reconfigure-mode"
                checked={shownMode === 'relocate'}
                onChange={() => chooseMode('relocate')}
              />
              Relocate
            </label>
            {canReplace && (
              <label className="row" style={{ gap: 6 }}>
                <input
                  type="radio"
                  name="reconfigure-mode"
                  checked={shownMode === 'replace'}
                  onChange={() => chooseMode('replace')}
                />
                Replace moved folder
              </label>
            )}
          </div>

          {shownMode === 'relocate' ? (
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
              {relocateSelection !== null && (
                <p className="caption mono">{relocateSelection.label}</p>
              )}
            </div>
          ) : (
            <div className="stack stack--8">
              <p className="caption">
                {shownMode === 'replace'
                  ? 'Nothing is copied. Pick the folder Steam already moved this installation to; it must already hold the same Steam game. The old folder is not removed.'
                  : 'Use an existing folder that already holds this game. Nothing moves.'}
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
            {REMEDIES[refusal.code] !== undefined && refusal.overrideRemedy !== true && (
              <p style={{ marginTop: 4 }}>{REMEDIES[refusal.code]}</p>
            )}
            {refusal.code === 'Busy' && unresolved.length > 0 && (
              <ul
                className="stack stack--8"
                aria-label="Unresolved launches"
                style={{ marginTop: 8 }}
              >
                {unresolved.map((entry) => (
                  <li
                    key={entry.launchId}
                    className="row"
                    style={{ gap: 8, alignItems: 'center' }}
                  >
                    <span className="mono">Launch {entry.launchId}</span>
                    <span className="caption">
                      {entry.launch} · cleanup {entry.cleanup}
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      onClick={() => void discardLaunch(entry.launchId)}
                      disabled={busy}
                    >
                      Discard launch {entry.launchId}
                    </button>
                    <button
                      type="button"
                      className="btn btn--sm"
                      onClick={() => void cleanupLaunch(entry.launchId)}
                      disabled={busy}
                    >
                      Cleanup launch {entry.launchId}
                    </button>
                  </li>
                ))}
              </ul>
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
              <dd>{changeLabel(preview.kind)}</dd>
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
              <dd>{changeLabel(applied.kind)}</dd>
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
