import { useEffect, useRef, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import type { WorkspaceData } from '../../data/model';
import type { GameCapabilities, InstallationCandidate, Selection } from '../../transport/wire';
import { Icon } from '../../ui/Icon';
import { openMwRefusal } from '../dialogs/openmwErrors';

const STEPS = ['Choose a game', 'Confirm the game folder', 'Set storage and profile', 'Review setup'];

export function OnboardingScreen({
  data,
  games,
  onClose,
  onFinished,
}: {
  data: WorkspaceData;
  games: GameCapabilities[] | null;
  onClose: () => void;
  onFinished: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [step, setStep] = useState(0);
  const [titleKey, setTitleKey] = useState<string | null>(null);
  const [folderPick, setFolderPick] = useState<Selection | null>(null);
  const [configPick, setConfigPick] = useState<Selection | null>(null);
  const [candidates, setCandidates] = useState<InstallationCandidate[]>([]);
  const [scanning, setScanning] = useState(false);
  const [profileName, setProfileName] = useState('Default');
  const [libraryPath] = useState(data.libraryPath);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // A title change must drop results from an older Steam scan or folder pick.
  const scanToken = useRef(0);
  const pickToken = useRef(0);

  const title = games?.find((entry) => entry.key === titleKey);
  const configDeploy = title?.deploy === 'config';

  useEffect(() => {
    if (step !== 1 || titleKey === null) {
      return;
    }
    const scan = api.scanInstallations;
    if (scan === undefined) {
      return;
    }
    const token = ++scanToken.current;
    setScanning(true);
    setCandidates([]);
    scan(titleKey)
      .then((outcome) => {
        if (token === scanToken.current) {
          setCandidates(outcome.candidates);
        }
      })
      .catch((error: unknown) => {
        if (token === scanToken.current) {
          setNotice(error instanceof Error ? error.message : 'The Steam scan failed.');
        }
      })
      .finally(() => {
        if (token === scanToken.current) {
          setScanning(false);
        }
      });
  }, [api, step, titleKey]);

  const valid =
    step === 0
      ? title !== undefined
      : step === 1
        ? folderPick !== null
        : step === 2
          ? profileName.trim() !== '' && (!configDeploy || configPick !== null)
          : true;

  function selectTitle(key: string) {
    if (busy) {
      return;
    }
    scanToken.current += 1;
    pickToken.current += 1;
    setTitleKey(key);
    setFolderPick(null);
    setConfigPick(null);
    setCandidates([]);
    setScanning(false);
    setNotice(null);
  }

  function selectCandidate(candidate: InstallationCandidate) {
    pickToken.current += 1;
    setFolderPick({ selectionId: candidate.selectionId, label: candidate.label });
  }

  async function browseFolder() {
    if (busy || title === undefined) {
      return;
    }
    const pick = api.pickInstallation;
    if (pick === undefined) {
      setNotice('Folder selection is not available in this window.');
      return;
    }
    const token = ++pickToken.current;
    // A replacement pick starts empty, so a cancelled native dialog cannot
    // leave the previous folder looking chosen.
    setFolderPick(null);
    setNotice(null);
    try {
      const selection = await pick(title.key);
      if (token !== pickToken.current) {
        return;
      }
      if (selection !== null) {
        setFolderPick(selection);
      }
    } catch (error) {
      if (token === pickToken.current) {
        setNotice(error instanceof Error ? error.message : 'The folder could not be selected.');
      }
    }
  }

  async function chooseConfig() {
    if (busy) {
      return;
    }
    const pick = api.pickOpenMwConfig;
    if (pick === undefined) {
      setNotice('Config selection is not available in this window.');
      return;
    }
    const token = ++pickToken.current;
    setConfigPick(null);
    setNotice(null);
    try {
      const selection = await pick();
      if (token !== pickToken.current) {
        return;
      }
      if (selection !== null) {
        setConfigPick(selection);
      }
    } catch (error) {
      if (token === pickToken.current) {
        setNotice(error instanceof Error ? error.message : 'The config could not be selected.');
      }
    }
  }

  async function apply() {
    if (busy || title === undefined || titleKey === null || folderPick === null) {
      return;
    }
    if (configDeploy && configPick === null) {
      return;
    }
    const register = api.registerInstallation;
    if (register === undefined) {
      setNotice('Adding a game is not available in this window; nothing was changed.');
      return;
    }
    setBusy(true);
    setNotice(null);
    let phase: 'register' | 'bind' = 'register';
    try {
      const registered = await mutate(() => register(folderPick.selectionId, title.key));
      if (registered === null) {
        return;
      }
      const installationId = registered.activeInstallationId;
      if (configDeploy) {
        const previewBind = api.openmwBindPreview;
        const applyBind = api.openmwBindApply;
        const config = configPick;
        if (previewBind === undefined || applyBind === undefined || config === null) {
          setNotice(
            'Installation registered, but the config was not bound: config binding is not available in this window.',
          );
          return;
        }
        phase = 'bind';
        const review = await previewBind(installationId, config.selectionId);
        await applyBind(review.planId);
      }
      const finished = await mutate(() => api.finishSetup(installationId, profileName));
      if (finished !== null) {
        toast(`Workspace ready for ${title.displayName}.`);
        onFinished();
      }
    } catch (error) {
      if (phase === 'bind') {
        setNotice(
          `Installation registered, but the config was not bound. ${openMwRefusal(
            error,
            'bind openmw.cfg',
          )}`,
        );
      } else {
        toast(error instanceof Error ? error.message : 'The game was not added.', 'error');
      }
    } finally {
      setBusy(false);
    }
  }

  function next() {
    if (busy) {
      return;
    }
    if (step === 3) {
      void apply();
      return;
    }
    setStep((current) => Math.min(current + 1, 3));
  }

  return (
    <div className="onboarding">
      <button
        type="button"
        className="link-muted onboarding__close"
        onClick={onClose}
        disabled={busy}
      >
        Close setup
      </button>

      <div className="onboarding__intro">
        <div className="onboarding__brand">Marduk</div>
        <div className="onboarding__intro-body">
          <h1>Set up your workspace</h1>
          <p className="caption" style={{ fontSize: 13, lineHeight: '18px' }}>
            Choose the game and where Marduk should keep your mods.
          </p>
          <ol className="steps">
            {STEPS.map((label, index) => (
              <li
                key={label}
                className={
                  index === step
                    ? 'steps__item steps__item--active'
                    : index < step
                      ? 'steps__item steps__item--done'
                      : 'steps__item steps__item--todo'
                }
              >
                <button
                  type="button"
                  className="steps__button"
                  disabled={index > step || busy}
                  onClick={() => setStep(index)}
                  aria-current={index === step ? 'step' : undefined}
                >
                  <span className="steps__number">{index + 1}</span>
                  <span>{label}</span>
                </button>
              </li>
            ))}
          </ol>
        </div>
      </div>

      <div className="onboarding__step">
        <div className="onboarding__step-body">
          <div className="caption">Step {step + 1} of 4</div>
          <h2>{STEPS[step] === 'Choose a game' ? 'Choose your game' : STEPS[step]}</h2>

          {step === 0 && (
            <>
              <p className="caption">
                Pick the game you want to manage. You’ll confirm its folder next.
              </p>
              {games === null ? (
                <p className="caption">Reading the game catalogue…</p>
              ) : games.length === 0 ? (
                <p className="caption">No games are available in this window.</p>
              ) : (
                <div className="game-cards">
                  {games.map((entry) => (
                    <button
                      key={entry.key}
                      type="button"
                      aria-label={entry.displayName}
                      className={
                        titleKey === entry.key
                          ? 'game-card game-card--selected'
                          : 'game-card'
                      }
                      aria-pressed={titleKey === entry.key}
                      onClick={() => selectTitle(entry.key)}
                      disabled={busy}
                    >
                      <span
                        className={
                          titleKey === entry.key ? 'radio radio--selected' : 'radio'
                        }
                      />
                      <span className="grow stack" style={{ gap: 2, textAlign: 'left' }}>
                        <span style={{ fontWeight: 500 }}>{entry.displayName}</span>
                        <span className="caption">
                          {entry.deploy === 'config'
                            ? 'Config deployment'
                            : entry.deploy === 'files'
                              ? 'File deployment'
                              : 'No deployment'}
                        </span>
                      </span>
                    </button>
                  ))}
                </div>
              )}
              <p className="caption">
                You can add another installation later in Settings.
              </p>
            </>
          )}

          {step === 1 && (
            <>
              <p className="caption">
                Point Marduk at the folder that contains {title?.displayName ?? 'the game'} and
                its data. Choose a discovered folder or browse for it yourself.
              </p>
              <div className="field">
                <label htmlFor="setup-folder">Game folder</label>
                <div className="row">
                  <input
                    id="setup-folder"
                    className="input input--lg grow mono"
                    value={folderPick?.label ?? ''}
                    readOnly
                    placeholder="Choose a folder"
                  />
                  <button
                    type="button"
                    className="btn btn--lg"
                    onClick={() => void browseFolder()}
                    disabled={busy}
                  >
                    Browse
                  </button>
                </div>
              </div>
              {scanning && <p className="caption">Looking for Steam installations…</p>}
              {candidates.length > 0 && (
                <div className="game-cards">
                  {candidates.map((candidate) => (
                    <button
                      key={candidate.selectionId}
                      type="button"
                      className={
                        folderPick?.selectionId === candidate.selectionId
                          ? 'game-card game-card--selected'
                          : 'game-card'
                      }
                      aria-pressed={folderPick?.selectionId === candidate.selectionId}
                      onClick={() => selectCandidate(candidate)}
                      disabled={busy}
                    >
                      <span className="monogram monogram--ghost">
                        <Icon name="folder" size={14} />
                      </span>
                      <span className="grow stack" style={{ gap: 2, textAlign: 'left' }}>
                        <span style={{ fontWeight: 500 }}>{candidate.label}</span>
                        <span className="caption">Found in Steam</span>
                      </span>
                    </button>
                  ))}
                </div>
              )}
              <div className="checks">
                <span className="field-label">Checks</span>
                {['Game executable found', 'Data folder found', 'Folder is writable'].map((check) => (
                  <div key={check} className="checks__row">
                    <span className={folderPick !== null ? 'dot dot--success' : 'dot'} />
                    <span>{check}</span>
                    {folderPick === null && (
                      <span className="caption">runs when a folder is chosen</span>
                    )}
                  </div>
                ))}
              </div>
            </>
          )}

          {step === 2 && (
            <>
              <p className="caption">
                Where Marduk keeps its library, and the name of your first profile.
              </p>
              {configDeploy && (
                <div className="field">
                  <label htmlFor="setup-config">Config file</label>
                  <div className="row">
                    <input
                      id="setup-config"
                      className="input input--lg grow mono"
                      value={configPick?.label ?? ''}
                      readOnly
                      placeholder="openmw.cfg"
                    />
                    <button
                      type="button"
                      className="btn btn--lg"
                      onClick={() => void chooseConfig()}
                      disabled={busy}
                    >
                      Choose config file
                    </button>
                  </div>
                  <span className="caption">
                    Marduk binds this file to the installation; nothing is written until Apply.
                  </span>
                </div>
              )}
              <div className="field">
                <label htmlFor="setup-library">Library</label>
                <div className="row">
                  <input
                    id="setup-library"
                    className="input input--lg grow mono"
                    value={libraryPath}
                    readOnly
                  />
                  <button
                    type="button"
                    className="btn btn--lg"
                    onClick={() => toast('Library folder selection is provided by the desktop shell.')}
                  >
                    Change
                  </button>
                </div>
              </div>
              <div className="field">
                <label htmlFor="setup-profile">Profile name</label>
                <input
                  id="setup-profile"
                  className="input input--lg"
                  value={profileName}
                  onChange={(event) => setProfileName(event.target.value)}
                  placeholder="Default"
                  style={{ maxWidth: 400 }}
                />
                <span className="caption">Profiles share one mod library and keep their own order.</span>
              </div>
            </>
          )}

          {step === 3 && (
            <>
              <p className="caption">Review the summary. You can change any of this later in Settings.</p>
              <dl className="kv setup-summary">
                <dt>Game</dt>
                <dd>{title?.displayName ?? '—'}</dd>
                <dt>Folder</dt>
                <dd className="mono">{folderPick?.label ?? '—'}</dd>
                {configDeploy && (
                  <>
                    <dt>Config</dt>
                    <dd className="mono">{configPick?.label ?? '—'}</dd>
                  </>
                )}
                <dt>Profile</dt>
                <dd>{profileName || '—'}</dd>
                <dt>Library</dt>
                <dd className="mono">{libraryPath || '—'}</dd>
                <dt>Checks</dt>
                <dd>
                  {folderPick !== null ? (
                    <span className="row" style={{ gap: 6 }}>
                      <span className="dot dot--success" />
                      Passed
                    </span>
                  ) : (
                    <span className="row" style={{ gap: 6 }}>
                      <span className="dot dot--warning" />
                      Waiting for a folder
                    </span>
                  )}
                </dd>
              </dl>
            </>
          )}

          {notice !== null && (
            <p role="alert" className="caption">
              {notice}
            </p>
          )}
        </div>

        <div className="onboarding__foot">
          {step > 0 ? (
            <button
              type="button"
              className="btn btn--lg"
              onClick={() => setStep((current) => Math.max(0, current - 1))}
              disabled={busy}
            >
              Back
            </button>
          ) : (
            <span />
          )}
          <button
            type="button"
            className="btn btn--primary btn--lg"
            onClick={next}
            disabled={!valid || busy}
          >
            {step === 3 ? (busy ? 'Applying…' : 'Apply') : 'Continue'}
          </button>
        </div>
      </div>
    </div>
  );
}
