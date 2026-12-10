import { useEffect, useState } from 'react';

import { describeBlocker } from '../../format';
import type { DeployApplied, DeployReview as DeployReviewData } from '../../data/api';
import { activeProfile, type WorkspaceData } from '../../data/model';
import { useWorkspace } from '../../data/WorkspaceProvider';
import { Modal } from '../../ui/Modal';

export function DeployReview({
  data,
  onClose,
  onDeployed,
}: {
  data: WorkspaceData;
  onClose: () => void;
  onDeployed: (next: WorkspaceData) => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [review, setReview] = useState<DeployReviewData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const profile = activeProfile(data);
  const deploySettings = data.settings.deploySettingsFiles ? 'full' : 'assets_only';

  useEffect(() => {
    let live = true;
    setReview(null);
    setError(null);
    api
      .reviewDeploy(deploySettings)
      .then((next) => {
        if (live) setReview(next);
      })
      .catch((failure: unknown) => {
        if (live) {
          setError(
            failure instanceof Error ? failure.message : 'The deployment review failed.',
          );
        }
      });
    return () => {
      live = false;
    };
  }, [api, deploySettings]);

  async function apply() {
    if (review === null || busy) {
      return;
    }
    const planId = review.preview.id;
    if (planId == null) {
      return;
    }
    setBusy(true);
    const result: { current: DeployApplied | null } = { current: null };
    const next = await mutate(async () => {
      result.current = await api.applyDeploy(planId);
      return result.current.data;
    });
    setBusy(false);
    const applied = result.current;
    if (next === null || applied === null) {
      return;
    }
    const operation = applied.operation;
    if (operation.blocker != null) {
      toast(`Deployment blocked: ${describeBlocker(operation.blocker)}`, 'error');
      return;
    }
    if (operation.phase === 'completed') {
      const written = review.preview.files.length + (review.preview.overwriteFiles?.length ?? 0);
      toast(`Deployed ${profile?.name ?? 'the profile'}. ${written} files written.`);
    } else {
      toast(`Deployment ${operation.phase}.`);
    }
    onDeployed(next);
  }

  const preview = review?.preview ?? null;
  const conflicts =
    preview === null
      ? []
      : preview.files.filter((file) => file.candidates.length > 1);
  const overwrite = preview?.overwriteFiles ?? [];
  const enabled = (preview?.files.length ?? 0) + overwrite.length;

  return (
    <Modal
      title="Review deployment"
      subtitle={
        preview === null
          ? 'Reading the effective deployment plan…'
          : `${enabled} files, ${conflicts.length} conflict winners.`
      }
      onClose={onClose}
      label="Review deployment"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            Back
          </button>
          <button
            type="button"
            className="btn btn--primary"
            onClick={() => void apply()}
            disabled={busy || preview === null || preview.blockers.length > 0}
          >
            {busy ? 'Applying…' : 'Apply deployment'}
          </button>
        </>
      }
    >
      <div className="deploy-review">
        {error !== null ? (
          <div className="callout">
            <strong style={{ color: 'var(--error)' }}>Review failed</strong>
            <p style={{ marginTop: 4 }}>{error}</p>
          </div>
        ) : preview === null ? (
          <p className="caption">Reviewing the selected profile against the installation.</p>
        ) : (
          <>
            <dl className="deploy-counts">
              <div>
                <dt>Will write</dt>
                <dd>{enabled} files</dd>
              </div>
              <div>
                <dt>Plan</dt>
                <dd className="mono">#{preview.id ?? '—'}</dd>
              </div>
            </dl>
            <p className="caption">
              Nothing is written to the game until you apply. {preview.label} · {preview.mode} ·{' '}
              {preview.settings}.
            </p>

            <hr className="sep" />

            {overwrite.length > 0 && (
              <section className="stack" aria-label="Overwrite files">
                <h3>Overwrite</h3>
                <ul>
                  {overwrite.map((file) => <li key={file.path} className="mono">{file.path}</li>)}
                </ul>
              </section>
            )}

            <section className="stack" style={{ gap: 8 }}>
              <h3>Conflicts</h3>
              {conflicts.length === 0 ? (
                <p className="caption">No overlapping files.</p>
              ) : (
                <div className="deploy-conflicts">
                  {conflicts.map((conflict) => (
                    <div key={conflict.target.path} className="row row--between">
                      <code className="truncate">{conflict.target.path}</code>
                      <span className="caption">{conflict.winner} wins</span>
                    </div>
                  ))}
                </div>
              )}
            </section>

            <hr className="sep" />

            <section className="stack" style={{ gap: 8 }}>
              <h3>Blockers</h3>
              {preview.blockers.length === 0 ? (
                <p className="caption row" style={{ gap: 6 }}>
                  <span className="dot dot--success" />
                  None. Deployment can proceed.
                </p>
              ) : (
                <ul className="bullets">
                  {preview.blockers.map((blocker, index) => (
                    <li key={`${blocker.code}-${index}`}>{describeBlocker(blocker)}</li>
                  ))}
                </ul>
              )}
              <p className="caption">
                If deployment is interrupted, Marduk checks on restart and shows you how to fix it
                before anything else is written.
              </p>
            </section>
          </>
        )}
      </div>
    </Modal>
  );
}
