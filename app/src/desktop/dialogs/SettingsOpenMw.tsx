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

const UNCERTAIN_WRITE =
  'could not confirm the write; a backup was retained next to openmw.cfg; check before retrying';

const REFUSAL_REMEDIES: Record<string, string> = {
  StalePlan: 'review the change again; nothing was applied',
  MissingPrerequisite: 'choose the installation and openmw.cfg again, then retry',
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
 * Typed refusal with a path-free remedy; the stable code stays visible. The
 * backup warning belongs only to the uncertain-publication message; an
 * ordinary `Io` from binding, projecting or launching kept the previous state.
 */
function refusal(error: unknown, action: string): string {
  if (error instanceof WorkspaceRequestError) {
    const code = error.code ?? 'Error';
    const remedy =
      code !== 'Io'
        ? REFUSAL_REMEDIES[code] ?? error.backendMessage ?? error.message
        : error.backendMessage === UNCERTAIN_WRITE
          ? UNCERTAIN_WRITE
          : IO_REMEDIES[action] ?? 'the operation could not be completed';
    return `${action}: ${code} — ${remedy}`;
  }
  return `${action}: ${error instanceof Error ? error.message : 'no result was received.'}`;
}

function countsLine(label: string, value: number): string {
  return `${label}: ${value}`;
}

/**
 * The OpenMW Settings section. Native picks mint opaque handles in Rust; the
 * renderer sees labels, review ids and counts only. Nothing is written or
 * started until Apply, and a Cancel sends no request.
 */
export function OpenMwSettings({ activeInstallationId }: { activeInstallationId: string }) {
  const { api, mutate } = useWorkspace();
  const [status, setStatus] = useState<OpenMwStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [registration, setRegistration] = useState<Selection | null>(null);
  const [binding, setBinding] = useState<OpenMwBindReview | null>(null);
  const [projection, setProjection] = useState<OpenMwProjectReview | null>(null);
  const [program, setProgram] = useState<Selection | null>(null);
  const [launch, setLaunch] = useState<OpenMwLaunchReview | null>(null);
  const lastInstallation = useRef<string | null>(null);

  async function readStatus(): Promise<void> {
    const read = api.openmwStatus;
    if (read === undefined) {
      setStatus(null);
      setNotice({
        tone: 'alert',
        text: 'OpenMW status is not available in this window; nothing was changed.',
      });
      return;
    }
    try {
      setStatus(await read());
    } catch (error) {
      setStatus(null);
      setNotice({ tone: 'alert', text: refusal(error, 'read OpenMW status') });
    }
  }

  function clearReviews(): void {
    setRegistration(null);
    setBinding(null);
    setProjection(null);
    setProgram(null);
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

  async function refreshStatus(): Promise<void> {
    lastInstallation.current = activeInstallationId;
    await readStatus();
  }

  const installationId = status?.installationId ?? null;
  const hasInstallation = installationId !== null;
  const canWrite =
    hasInstallation && status?.profileId !== null && status?.configLabel !== null;
  const canPlay = hasInstallation && status?.configLabel !== null && program !== null;

  async function pickInstallation(): Promise<void> {
    const pick = api.pickOpenMwInstallation;
    if (pick === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW installation selection is not available in this window.',
      });
      return;
    }
    setBusy(true);
    setNotice(null);
    clearReviews();
    try {
      const selection = await pick();
      if (selection === null) {
        setNotice({ tone: 'status', text: 'Selection cancelled. Nothing was registered.' });
        return;
      }
      setRegistration(selection);
    } catch (error) {
      setNotice({ tone: 'alert', text: refusal(error, 'choose OpenMW installation') });
    } finally {
      setBusy(false);
    }
  }

  async function applyRegistration(): Promise<void> {
    if (registration === null) {
      return;
    }
    const register = api.openmwRegister;
    if (register === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW registration is not available in this window.',
      });
      return;
    }
    let failure: unknown = null;
    setBusy(true);
    // Mutating through the provider replaces the workspace data, so the
    // Games tab lists the new installation immediately.
    const next = await mutate(async () => {
      try {
        await register(registration.selectionId);
      } catch (error) {
        failure = error;
        throw error;
      }
      return api.load();
    });
    setBusy(false);
    setRegistration(null);
    if (failure !== null) {
      setNotice({ tone: 'alert', text: refusal(failure, 'register OpenMW installation') });
      return;
    }
    if (next === null) {
      return;
    }
    clearReviews();
    setNotice({ tone: 'status', text: 'Registered Morrowind (OpenMW).' });
    await refreshStatus();
  }

  async function pickConfig(): Promise<void> {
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
    setProjection(null);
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
      setProjection(null);
      setLaunch(null);
      setNotice({ tone: 'status', text: 'Bound openmw.cfg.' });
      await refreshStatus();
    } catch (error) {
      setBinding(null);
      setNotice({ tone: 'alert', text: refusal(error, 'bind openmw.cfg') });
    } finally {
      setBusy(false);
    }
  }

  async function reviewProjection(): Promise<void> {
    const preview = api.openmwProjectPreview;
    if (preview === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW profile projection is not available in this window.',
      });
      return;
    }
    if (installationId === null || status?.profileId === null || status?.profileId === undefined) {
      return;
    }
    setBusy(true);
    setNotice(null);
    setProjection(null);
    setLaunch(null);
    try {
      setProjection(await preview(installationId, status.profileId));
    } catch (error) {
      setNotice({ tone: 'alert', text: refusal(error, 'review profile config') });
    } finally {
      setBusy(false);
    }
  }

  async function applyProjection(): Promise<void> {
    if (projection === null) {
      return;
    }
    const apply = api.openmwProjectApply;
    if (apply === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW profile projection is not available in this window.',
      });
      return;
    }
    setBusy(true);
    try {
      await apply(projection.planId);
      setProjection(null);
      setNotice({ tone: 'status', text: 'Profile config written.' });
    } catch (error) {
      setProjection(null);
      setNotice({ tone: 'alert', text: refusal(error, 'write profile config') });
    } finally {
      setBusy(false);
    }
  }

  async function pickProgram(): Promise<void> {
    const pick = api.pickOpenMwProgram;
    if (pick === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW program selection is not available in this window.',
      });
      return;
    }
    setBusy(true);
    setNotice(null);
    setProgram(null);
    setLaunch(null);
    try {
      const selection = await pick();
      if (selection === null) {
        setNotice({ tone: 'status', text: 'Selection cancelled. Nothing will start.' });
        return;
      }
      setProgram(selection);
    } catch (error) {
      setNotice({ tone: 'alert', text: refusal(error, 'choose OpenMW program') });
    } finally {
      setBusy(false);
    }
  }

  async function reviewLaunch(): Promise<void> {
    const preview = api.openmwLaunchPreview;
    if (preview === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW launch is not available in this window.',
      });
      return;
    }
    if (installationId === null || program === null) {
      return;
    }
    setBusy(true);
    setNotice(null);
    setLaunch(null);
    try {
      setLaunch(await preview(installationId, program.selectionId));
      // The program pick was consumed by the review; another Play needs
      // another pick.
      setProgram(null);
    } catch (error) {
      setProgram(null);
      setNotice({ tone: 'alert', text: refusal(error, 'review OpenMW launch') });
    } finally {
      setBusy(false);
    }
  }

  async function applyLaunch(): Promise<void> {
    if (launch === null) {
      return;
    }
    const apply = api.openmwLaunchApply;
    if (apply === undefined) {
      setNotice({
        tone: 'alert',
        text: 'OpenMW launch is not available in this window.',
      });
      return;
    }
    setBusy(true);
    try {
      const started = await apply(launch.planId);
      setLaunch(null);
      setNotice({ tone: 'status', text: `Started OpenMW (PID ${started.pid}).` });
    } catch (error) {
      setLaunch(null);
      setNotice({ tone: 'alert', text: refusal(error, 'launch OpenMW') });
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <div className="row">
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => void pickInstallation()}
        >
          Add Morrowind (OpenMW)
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy || !hasInstallation}
          onClick={() => void pickConfig()}
        >
          Choose openmw.cfg
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy || !canWrite}
          onClick={() => void reviewProjection()}
        >
          Write profile config
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy || !hasInstallation}
          onClick={() => void pickProgram()}
        >
          Choose OpenMW program
        </button>
        <button
          type="button"
          className="btn"
          disabled={busy || !canPlay}
          onClick={() => void reviewLaunch()}
        >
          Play
        </button>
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

      {registration !== null && (
        <div role="region" aria-label="OpenMW registration review" className="stack">
          <p>{registration.label}</p>
          <p className="caption">Registration binds this folder as Morrowind (OpenMW).</p>
          <div className="row">
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void applyRegistration()}
            >
              Apply
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setRegistration(null)}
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

      {projection !== null && (
        <div role="region" aria-label="OpenMW profile config review" className="stack">
          <p>{countsLine('Data', projection.counts.data)}</p>
          <p>{countsLine('Content', projection.counts.content)}</p>
          <p>{countsLine('Groundcover', projection.counts.groundcover)}</p>
          <p>{countsLine('Fallback archives', projection.counts.fallbackArchives)}</p>
          <p className="caption">Nothing is written until Apply.</p>
          <div className="row">
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => void applyProjection()}
            >
              Apply
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => setProjection(null)}
            >
              Cancel
            </button>
          </div>
        </div>
      )}

      {launch !== null && (
        <div role="region" aria-label="OpenMW launch review" className="stack">
          <ul aria-label="Arguments">
            {launch.argv.map((argument, index) => (
              <li key={index} className="mono">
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
          <p className="caption">Nothing starts until Apply.</p>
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
