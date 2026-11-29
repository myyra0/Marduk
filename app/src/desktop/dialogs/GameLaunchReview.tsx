import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import type { ConfigProjectReview, ExternalLaunchReview } from '../../transport/wire';
import { Modal } from '../../ui/Modal';
import { gameConfigRefusal, isConfigWritten, isUncertainWrite } from './gameConfigErrors';

/**
 * One external-program launch review: the profile write and the process start
 * are reviewed together. Nothing is written or started until Apply, and the
 * dialog cannot close while either request is in flight.
 */
export function GameLaunchReview({
  project,
  launch,
  onClose,
}: {
  project: ConfigProjectReview;
  launch: ExternalLaunchReview;
  onClose: () => void;
}) {
  const { api, toast } = useWorkspace();
  const [busy, setBusy] = useState(false);

  async function apply(): Promise<void> {
    if (busy) {
      return;
    }
    const applyPlay = api.gamePlayApply;
    if (applyPlay === undefined) {
      toast('Launching this game is not available in this window; nothing was started.', 'error');
      return;
    }
    setBusy(true);
    let failure: string | null = null;
    try {
      await applyPlay(project.planId, launch.planId);
      toast('Profile config written. Started the game.');
    } catch (error) {
      // The combined Apply rechecks both reviews before writing. An uncertain
      // publication may already have installed the new config; a confirmed
      // write followed by a spawn failure must say the config is in place.
      failure = `${
        isConfigWritten(error)
          ? 'The profile config was written, but the game did not start.'
          : isUncertainWrite(error)
            ? 'The game was not started.'
            : 'The profile config was not written and the game did not start.'
      } ${gameConfigRefusal(error, 'start the game')}`;
    } finally {
      setBusy(false);
    }
    if (failure !== null) {
      toast(failure, 'error');
    }
    onClose();
  }

  const close = () => {
    if (!busy) {
      onClose();
    }
  };

  return (
    <Modal
      title="Game launch review"
      subtitle="Review the profile config that will be written before the game starts."
      onClose={close}
      closeDisabled={busy}
      label="Game launch review"
      footer={
        <>
          <button type="button" className="btn" onClick={close} disabled={busy}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn--primary"
            onClick={() => void apply()}
            disabled={busy}
          >
            {busy ? 'Starting…' : 'Apply'}
          </button>
        </>
      }
    >
      <div className="stack stack--16">
        <section className="stack" style={{ gap: 4 }}>
          <h3>Profile config</h3>
          <p>Data: {project.counts.data}</p>
          <p>Content: {project.counts.content}</p>
          <p>Groundcover: {project.counts.groundcover}</p>
          <p>Fallback archives: {project.counts.fallbackArchives}</p>
        </section>

        <section className="stack" style={{ gap: 6 }}>
          <h3>Arguments</h3>
          <ul aria-label="Arguments" className="bullets">
            {launch.argv.map((argument, index) => (
              <li key={`${index}-${argument}`} className="mono">
                {argument}
              </li>
            ))}
          </ul>
          <p>Working directory: {launch.cwd}</p>
          {launch.encoding !== 'utf8' && (
            <p className="caption">
              Arguments and the working directory are shown as {launch.encoding} values.
            </p>
          )}
        </section>

        <p className="caption">Apply writes the profile config, then starts the game.</p>
      </div>
    </Modal>
  );
}
