import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  deployPlan,
  modLabel,
  modRows,
  type WorkspaceData,
} from '../../data/model';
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
  const [busy, setBusy] = useState(false);
  const profile = activeProfile(data);
  const plan = deployPlan(data);
  const rows = modRows(data);
  const enabled = rows.filter((row) => row.enabled);
  const disabled = rows.filter((row) => !row.enabled);
  const previous = data.profiles.find((entry) => entry.deployedAt !== null && entry.id !== profile?.id);

  async function apply() {
    if (profile === undefined || busy) {
      return;
    }
    setBusy(true);
    const next = await mutate(() => api.deploy(profile.id));
    setBusy(false);
    if (next !== null) {
      toast(`Deployed ${profile.name}. ${plan.filesAdded} files written.`);
      onDeployed(next);
    }
  }

  return (
    <Modal
      title="Review deployment"
      subtitle={`${enabled.length} mods, ${plan.filesAdded} files. Showing ${plan.conflicts.length} conflict winners.`}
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
            disabled={busy || plan.blockers.length > 0}
          >
            {busy ? 'Applying…' : 'Apply deployment'}
          </button>
        </>
      }
    >
      <div className="deploy-review">
        <dl className="deploy-counts">
          <div>
            <dt>Will add</dt>
            <dd>{plan.filesAdded} files</dd>
          </div>
          <div>
            <dt>Will replace</dt>
            <dd>{plan.filesReplaced} files</dd>
          </div>
          <div>
            <dt>Will retain originals</dt>
            <dd>{plan.originalsRetained} files</dd>
          </div>
        </dl>
        <p className="caption">
          Nothing is written to the game until you apply.
          {disabled.length > 0 && ` ${disabled.length} disabled mods are skipped.`}
          {previous !== undefined && ` The current deployment (${previous.name}) is replaced.`}
        </p>

        <hr className="sep" />

        <section className="stack" style={{ gap: 8 }}>
          <h3>Conflicts</h3>
          {plan.conflicts.length === 0 ? (
            <p className="caption">No overlapping files.</p>
          ) : (
            <div className="deploy-conflicts">
              {plan.conflicts.map((conflict) => (
                <div key={conflict.path} className="row row--between">
                  <code className="truncate">{conflict.path}</code>
                  <span className="caption">{modLabel(data, conflict.winnerId)} wins</span>
                </div>
              ))}
            </div>
          )}
        </section>

        <hr className="sep" />

        <section className="stack" style={{ gap: 8 }}>
          <h3>Blockers</h3>
          {plan.blockers.length === 0 ? (
            <p className="caption row" style={{ gap: 6 }}>
              <span className="dot dot--success" />
              None. Deployment can proceed.
            </p>
          ) : (
            <ul className="bullets">
              {plan.blockers.map((blocker) => (
                <li key={blocker}>{blocker}</li>
              ))}
            </ul>
          )}
          {data.settings.warnMissingMasters && plan.warnings.length > 0 && (
            <div className="callout">
              <strong style={{ color: 'var(--warning)' }}>Warnings</strong>
              <ul className="bullets" style={{ marginTop: 4 }}>
                {plan.warnings.map((warning) => (
                  <li key={warning}>{warning}</li>
                ))}
              </ul>
            </div>
          )}
          <p className="caption">
            If deployment is interrupted, Marduk checks on restart and shows you how to fix it
            before anything else is written.
          </p>
        </section>
      </div>
    </Modal>
  );
}
