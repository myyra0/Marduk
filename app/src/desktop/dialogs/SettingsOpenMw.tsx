import { useEffect, useRef, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { WorkspaceRequestError } from '../../data/transportApi';
import type {
  OpenMwBindReview,
  OpenMwLaunchReview,
  OpenMwProjectReview,
  OpenMwStatus,
  Selection,
} from '../../transport/wire';

type Notice = { tone: 'status' | 'alert'; text: string };

/** Both picks made by the add flow; Apply registers, then binds. */
type Setup = { folder: Selection; config: Selection };

/** One Play review: the profile write and the launch apply together. */
type Launch = { project: OpenMwProjectReview; review: OpenMwLaunchReview };

const UNCERTAIN_WRITE =
  'could not confirm the write; a backup was retained next to openmw.cfg; check before retrying';

const REFUSAL_REMEDIES: Record<string, string> = {
  StalePlan: 'review the change again; nothing was applied',
  MissingPrerequisite: 'check the installation, openmw.cfg and program, then retry',
  TargetUnavailable: 'check that the installation and openmw.cfg still exist, then retry',
  UnsupportedTarget: 'choose a supported OpenMW target',
  InvalidRequest: 'choose the value again with the native picker',
};

const IO_REMEDIES: Record<string, string> = {
  'bind openmw.cfg': 'the config binding was not changed',
  'write profile config': 'the profile config was not confirmed written',
  'launch OpenMW': 'OpenMW was not started',
};

/**
 * The profile write reported that publication could not be confirmed; the
 * new bytes may already be in place and a backup was retained.
 */
function isUncertainWrite(error: unknown): boolean {
  return (
    error instanceof WorkspaceRequestError &&
    error.code === 'Io' &&
    error.backendMessage === UNCERTAIN_WRITE
  );
}

/**
 * Typed refusal with a path-free remedy; the stable code stays visible. The
 * backup warning belongs only to the uncertain-publication message; an
 * ordinary `Io` from binding, projecting or launching kept the previous state.
 */
function refusal(error: unknown, action: string): string {
  if (error instanceof WorkspaceRequestError) {
    const code = error.code ?? 'Error';
    const remedy = isUncertainWrite(error)
      ? UNCERTAIN_WRITE
      : code !== 'Io'
        ? REFUSAL_REMEDIES[code] ?? error.backendMessage ?? error.message
        : IO_REMEDIES[action] ?? 'the operation could not be completed';
    return `${action}: ${code} — ${remedy}`;
  }
  return `${action}: ${error instanceof Error ? error.message : 'no result was received.'}`;
}

function countsLine(label: string, value: number): string {
  return `${label}: ${value}`;
}

/**
 * The OpenMW Settings section: add a folder and its openmw.cfg in one review,
 * or Play, which reviews the profile write and the launch together. Native
 * picks mint opaque handles in Rust; the renderer sees labels, review ids and
 * counts only. Nothing is written or started until Apply, and Cancel sends no
 * request.
 *
 * There is deliberately no standalone projection review: the profile write is
 * reviewed and applied only inside the launch review, so a projection cannot
 * be applied while a launch review waits to start the engine.
 */
export function OpenMwSettings({
  activeInstallationId,
  onPendingChange,
}: {
  activeInstallationId: string;
  /**
   * Reports every in-flight request. The Settings host blocks its own
   * navigation and close paths while pending, so this panel stays mounted and
   * the settled notice (including a retained-backup warning) is not lost.
   */
  onPendingChange?: (pending: boolean) => void;
}) {
  const { api, mutate } = useWorkspace();
  const [status, setStatus] = useState<OpenMwStatus | null>(null);
  const [busy, setBusyState] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [setup, setSetup] = useState<Setup | null>(null);
  const [binding, setBinding] = useState<OpenMwBindReview | null>(null);
  const [launch, setLaunch] = useState<Launch | null>(null);
  const lastInstallation = useRef<string | null>(null);

  function setBusy(pending: boolean): void {
    setBusyState(pending);
    onPendingChange?.(pending);
  }

  async function readStatus(): Promise<OpenMwStatus | null> {
    const read = api.openmwStatus;
    if (read === undefined) {
      setStatus(null);
      setNotice({
        tone: 'alert',
        text: 'OpenMW status is not available in this window; nothing was changed.',
      });
      return null;
    }
    try {
      const next = await read();
      setStatus(next);
      return next;
    } catch (error) {
      setStatus(null);
      setNotice({ tone: 'alert', text: refusal(error, 'read OpenMW status') });
      return null;
    }
  }

  function clearReviews(): void {
    setSetup(null);
    setBinding(null);
    setLaunch(null);
  }

  useEffect(() => {
    if (lastInstallation.current === activeInstallationId) {
      return;
    }
    lastInstallation.current = activeInstallationId;
    clearReviews();
    void readStatus();
    // The section reads once on entry and once per installation change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeInstallationId]);

  const installationId = status?.installationId ?? null;
  const hasInstallation = installationId !== null;
  const profileId = status?.profileId ?? null;
  const isBound = status !== null && status.configLabel !== null;
  const canPlay = hasInstallation && isBound && profileId !== null;

  async function addOpenMw(): Promise<void> {
    const pickFolder = api.pickOpenMwInstallation;
    const pickConfig = api.pickOpenMwConfig;
    if (pickFolder === undefined || pickConfig === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW installation selection is not available in this window.',
      });
      return;
    }
    setBusy(true);
    setNotice(null);
    clearReviews();
    let action = 'choose OpenMW installation';
    try {
      const folder = await pickFolder();
      if (folder === null) {
        setNotice({ tone: 'status', text: 'Selection cancelled. Nothing was registered.' });
        return;
      }
      action = 'choose openmw.cfg';
      const config = await pickConfig();
      if (config === null) {
        setNotice({ tone: 'status', text: 'Selection cancelled. Nothing was registered.' });
        return;
      }
      setSetup({ folder, config });
    } catch (error) {
      setNotice({ tone: 'alert', text: refusal(error, action) });
    } finally {
      setBusy(false);
    }
  }

  async function applySetup(): Promise<void> {
    if (setup === null) {
      return;
    }
    const register = api.openmwRegister;
    const preview = api.openmwBindPreview;
    const bind = api.openmwBindApply;
    if (register === undefined || preview === undefined || bind === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW setup is not available in this window; nothing was changed.',
      });
      return;
    }
    setBusy(true);
    setNotice(null);
    try {
      let failure: unknown = null;
      // Mutating through the provider replaces the workspace data, so the
      // Games tab lists the new installation immediately.
      const next = await mutate(async () => {
        try {
          return await register(setup.folder.selectionId);
        } catch (error) {
          failure = error;
          throw error;
        }
      });
      if (failure !== null) {
        setSetup(null);
        setNotice({ tone: 'alert', text: refusal(failure, 'register OpenMW installation') });
        return;
      }
      if (next === null) {
        setSetup(null);
        return;
      }
      const scope = await readStatus();
      const registered = scope?.installationId ?? null;
      if (registered === null) {
        setSetup(null);
        setNotice({
          tone: 'alert',
          text: 'Installation registered, but the config was not bound: the registered installation could not be read. Change openmw.cfg to retry.',
        });
        return;
      }
      const review = await preview(registered, setup.config.selectionId);
      await bind(review.planId);
      setSetup(null);
      setNotice({
        tone: 'status',
        text: 'Registered Morrowind (OpenMW) and bound openmw.cfg.',
      });
      await readStatus();
    } catch (error) {
      setSetup(null);
      setNotice({
        tone: 'alert',
        text: `Installation registered, but the config was not bound. ${refusal(
          error,
          'bind openmw.cfg',
        )}`,
      });
    } finally {
      setBusy(false);
    }
  }

  async function changeConfig(): Promise<void> {
    const pick = api.pickOpenMwConfig;
    const preview = api.openmwBindPreview;
    if (pick === undefined || preview === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW config binding is not available in this window.',
      });
      return;
    }
    if (installationId === null) {
      return;
    }
    setBusy(true);
    setNotice(null);
    setBinding(null);
    setLaunch(null);
    try {
      const selection = await pick();
      if (selection === null) {
        setNotice({ tone: 'status', text: 'Selection cancelled. Nothing was bound.' });
        return;
      }
      setBinding(await preview(installationId, selection.selectionId));
    } catch (error) {
      setNotice({ tone: 'alert', text: refusal(error, 'review openmw.cfg') });
    } finally {
      setBusy(false);
    }
  }

  async function applyBinding(): Promise<void> {
    if (binding === null) {
      return;
    }
    const apply = api.openmwBindApply;
    if (apply === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW config binding is not available in this window.',
      });
      return;
    }
    setBusy(true);
    try {
      await apply(binding.planId);
      setBinding(null);
      // A new binding supersedes any reviewed launch of the old config.
      setLaunch(null);
      setNotice({ tone: 'status', text: 'Bound openmw.cfg.' });
      await readStatus();
    } catch (error) {
      setBinding(null);
      setNotice({ tone: 'alert', text: refusal(error, 'bind openmw.cfg') });
    } finally {
      setBusy(false);
    }
  }

  async function play(): Promise<void> {
    const pickProgram = api.pickOpenMwProgram;
    const previewProject = api.openmwProjectPreview;
    const previewLaunch = api.openmwLaunchPreview;
    if (
      pickProgram === undefined ||
      previewProject === undefined ||
      previewLaunch === undefined
    ) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW launch is not available in this window; nothing was started.',
      });
      return;
    }
    if (installationId === null || profileId === null) {
      return;
    }
    const remembered = status?.programLabel ?? null;
    setBusy(true);
    setNotice(null);
    // Play reviews a fresh write and launch; nothing pending may survive it.
    clearReviews();
    try {
      let programId: string | undefined;
      if (remembered === null) {
        const selection = await pickProgram();
        if (selection === null) {
          setNotice({ tone: 'status', text: 'Selection cancelled. Nothing will start.' });
          return;
        }
        programId = selection.selectionId;
      }
      const project = await previewProject(installationId, profileId);
      const review = await previewLaunch(installationId, programId);
      setLaunch({ project, review });
      // The pick is remembered in Rust once it is reviewed; read it back so
      // the next Play press skips the picker.
      await readStatus();
    } catch (error) {
      // A replaced remembered program is cleared in Rust; refresh so the next
      // Play press asks for one again.
      await readStatus();
      setNotice({ tone: 'alert', text: refusal(error, 'review OpenMW launch') });
    } finally {
      setBusy(false);
    }
  }

  async function applyLaunch(): Promise<void> {
    if (launch === null) {
      return;
    }
    const applyProject = api.openmwProjectApply;
    const applyLaunchReview = api.openmwLaunchApply;
    if (applyProject === undefined || applyLaunchReview === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW launch is not available in this window; nothing was started.',
      });
      return;
    }
    setBusy(true);
    try {
      try {
        await applyProject(launch.project.planId);
      } catch (error) {
        setLaunch(null);
        // An uncertain publication may already have installed the new config;
        // claiming it was not written would contradict the retained backup.
        setNotice({
          tone: 'alert',
          text: `${
            isUncertainWrite(error)
              ? 'OpenMW did not start.'
              : 'The profile config was not written and OpenMW was not started.'
          } ${refusal(error, 'write profile config')}`,
        });
        return;
      }
      try {
        const started = await applyLaunchReview(launch.review.planId);
        setLaunch(null);
        setNotice({
          tone: 'status',
          text: `Profile config written. Started OpenMW (PID ${started.pid}).`,
        });
      } catch (error) {
        setLaunch(null);
        setNotice({
          tone: 'alert',
          text: `The profile config was written, but OpenMW did not start. ${refusal(
            error,
            'launch OpenMW',
          )}`,
        });
      }
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <div className="row">
        {hasInstallation ? (
          <>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void changeConfig()}
            >
              Change openmw.cfg
            </button>
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy || !canPlay}
              onClick={() => void play()}
            >
              Play
            </button>
          </>
        ) : (
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => void addOpenMw()}
          >
            Add Morrowind (OpenMW)
          </button>
        )}
      </div>

      {status !== null && status.installationId === null && (
        <p className="caption">No OpenMW installation selected.</p>
      )}
      {status !== null && status.installationId !== null && status.configLabel === null && (
        <p className="caption">No openmw.cfg bound.</p>
      )}
      {status !== null && status.configLabel !== null && (
        <p className="caption">Bound config: {status.configLabel}</p>
      )}

      {notice !== null && <p role={notice.tone}>{notice.text}</p>}

      {setup !== null && (
        <div role="region" aria-label="OpenMW setup review" className="stack">
          <p>{setup.folder.label}</p>
          <p>{setup.config.label}</p>
          <p className="caption">Apply registers the folder, then binds openmw.cfg.</p>
          <div className="row">
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void applySetup()}
            >
              Apply
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setSetup(null)}
            >
              Cancel
            </button>
          </div>
        </div>
      )}

      {binding !== null && (
        <div role="region" aria-label="OpenMW config binding review" className="stack">
          <p>{binding.label}</p>
          <p>{binding.bytes} bytes</p>
          <p className="caption">No config bytes change until Apply.</p>
          <div className="row">
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void applyBinding()}
            >
              Apply
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setBinding(null)}
            >
              Cancel
            </button>
          </div>
        </div>
      )}

      {launch !== null && (
        <div role="region" aria-label="OpenMW launch review" className="stack">
          <p>{countsLine('Data', launch.project.counts.data)}</p>
          <p>{countsLine('Content', launch.project.counts.content)}</p>
          <p>{countsLine('Groundcover', launch.project.counts.groundcover)}</p>
          <p>{countsLine('Fallback archives', launch.project.counts.fallbackArchives)}</p>
          <ul aria-label="Arguments">
            {launch.review.argv.map((argument, index) => (
              <li key={index} className="mono">
                {argument}
              </li>
            ))}
          </ul>
          <p>Working directory: {launch.review.cwd}</p>
          {launch.review.encoding !== 'utf8' && (
            <p className="caption">
              Arguments and the working directory are shown as {launch.review.encoding} values.
            </p>
          )}
          <p className="caption">Apply writes the profile config, then starts OpenMW.</p>
          <div className="row">
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void applyLaunch()}
            >
              Apply
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setLaunch(null)}
            >
              Cancel
            </button>
          </div>
        </div>
      )}
    </>
  );
}
