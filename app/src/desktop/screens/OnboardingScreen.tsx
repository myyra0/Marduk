import { useEffect, useRef, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import type { WorkspaceData } from '../../data/model';
import type { GameCapabilities, InstallationCandidate, Selection } from '../../transport/wire';
import { Icon } from '../../ui/Icon';
import { gameConfigRefusal } from '../dialogs/gameConfigErrors';

const STEPS = ['Choose a game', 'Confirm the game folder', 'Set storage and profile', 'Review setup'];

const BIND_FAILED =
  "Installation registered, but the game's config file was not bound. Bind it for this installation in Settings before playing.";

export function OnboardingScreen({
  data,
  catalogueFailed,
  games,
  onClose,
  onFinished,
}: {
  data: WorkspaceData;
  catalogueFailed: boolean;
  games: GameCapabilities[] | null;
  onClose: () => void;
  onFinished: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [step, setStep] = useState(0);
  const [titleKey, setTitleKey] = useState<string | null>(null);
  const [custom, setCustom] = useState(false);
  const [gameName, setGameName] = useState('');
  const [gamePath, setGamePath] = useState('');
  const [folderPick, setFolderPick] = useState<Selection | null>(null);
  const [configPick, setConfigPick] = useState<Selection | null>(null);
  const [candidates, setCandidates] = useState<InstallationCandidate[]>([]);
  const [scanning, setScanning] = useState(false);
  const [profileName, setProfileName] = useState('Default');
  const [libraryPath] = useState(data.libraryPath);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // A consumed setup handle cannot be replayed, so a partial run ends here.
  const [attemptOver, setAttemptOver] = useState(false);
  // A title change must drop results from an older Steam scan or folder pick.
  const scanToken = useRef(0);
  const pickToken = useRef(0);

  // User rows are metadata only: only a built-in title may select an
  // installation or drive its setup workflow.
  const installable = games === null ? null : games.filter((entry) => entry.source === 'builtin');
  const title = installable?.find((entry) => entry.key === titleKey);
  // The browser preview has no native pickers, so it keeps the manual name/path
  // entry in its in-memory demo data. Production always provides the pickers,
  // so a renderer-supplied path is never accepted there.
  const manualSetup =
    api.scanInstallations === undefined &&
    api.pickInstallation === undefined &&
    api.registerInstallation === undefined;
  const configSelectionRequired = title?.deploy === 'config' && !manualSetup;
  const folderReady = manualSetup ? gamePath.trim() !== '' : folderPick !== null;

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
      ? title !== undefined || (manualSetup && custom)
      : step === 1
        ? folderReady && (!custom || gameName.trim() !== '')
        : step === 2
          ? profileName.trim() !== '' && (!configSelectionRequired || configPick !== null)
          : true;

  function selectTitle(key: string) {
    if (busy || attemptOver) {
      return;
    }
    const entry = installable?.find((candidate) => candidate.key === key);
    scanToken.current += 1;
    pickToken.current += 1;
    setTitleKey(key);
    setCustom(false);
    setGameName(entry?.displayName ?? '');
    setGamePath('');
    setFolderPick(null);
    setConfigPick(null);
    setCandidates([]);
    setScanning(false);
    setNotice(null);
  }

  function selectCustom() {
    if (busy || attemptOver) {
      return;
    }
    scanToken.current += 1;
    pickToken.current += 1;
    setTitleKey(null);
    setCustom(true);
    setGameName('');
    setGamePath('');
    setFolderPick(null);
    setConfigPick(null);
    setCandidates([]);
    setScanning(false);
    setNotice(null);
  }

  function selectCandidate(candidate: InstallationCandidate) {
    if (attemptOver) {
      return;
    }
    pickToken.current += 1;
    setFolderPick({ selectionId: candidate.selectionId, label: candidate.label });
  }

  async function browseFolder() {
    if (busy || attemptOver || title === undefined) {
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
    if (busy || attemptOver) {
      return;
    }
    const pick = api.pickGameConfig;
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

  function endAttempt(message: string) {
    setNotice(message);
    setAttemptOver(true);
  }

  async function applyManual() {
    if (gameName.trim() === '' || gamePath.trim() === '') {
      return;
    }
    setBusy(true);
    setNotice(null);
    try {
      const added = await mutate(() => api.addInstallation(gameName.trim(), gamePath.trim()));
      if (added === null) {
        return;
      }
      const finished = await mutate(() =>
        api.finishSetup(added.activeInstallationId, profileName),
      );
      if (finished !== null) {
        toast(`Workspace ready for ${gameName.trim()}.`);
        onFinished();
      } else {
        endAttempt('The game was added, but setup did not finish. Continue in Settings.');
      }
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    if (busy || attemptOver) {
      return;
    }
    if (manualSetup) {
      await applyManual();
      return;
    }
    if (title === undefined || titleKey === null || folderPick === null) {
      return;
    }
    if (configSelectionRequired && configPick === null) {
      return;
    }
    const register = api.registerInstallation;
    if (register === undefined) {
      setNotice('Adding a game is not available in this window; nothing was changed.');
      return;
    }
    setBusy(true);
    setNotice(null);
    let phase: 'register' | 'bind' | 'finish' = 'register';
    try {
      const registered = await mutate(() => register(folderPick.selectionId, title.key));
      if (registered === null) {
        return;
      }
      const installationId = registered.activeInstallationId;
      if (configSelectionRequired) {
        const previewBind = api.configBindPreview;
        const applyBind = api.configBindApply;
        const config = configPick;
        if (previewBind === undefined || applyBind === undefined || config === null) {
          endAttempt(`${BIND_FAILED} Config binding is not available in this window.`);
          return;
        }
        phase = 'bind';
        const review = await previewBind(installationId, config.selectionId);
        await applyBind(review.planId);
      }
      phase = 'finish';
      const finished = await mutate(() => api.finishSetup(installationId, profileName));
      if (finished === null) {
        endAttempt('The installation was added, but setup did not finish. Continue in Settings.');
        return;
      }
      toast(`Workspace ready for ${title.displayName}.`);
      onFinished();
    } catch (error) {
      if (phase === 'bind') {
        endAttempt(`${BIND_FAILED} ${gameConfigRefusal(error, 'bind the config file')}`);
      } else if (phase === 'finish') {
        endAttempt(
          `The installation was added, but setup did not finish. Continue in Settings. ${gameConfigRefusal(
            error,
            'finish setup',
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
    if (busy || attemptOver) {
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
                  disabled={index > step || busy || attemptOver}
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

          {data.catalogueIssues.length > 0 && (
            <div className="callout" role="status" aria-label="Game catalogue issues">
              <strong>Some game files could not be read and were skipped.</strong>
              <ul style={{ margin: '6px 0 0', paddingLeft: 18 }}>
                {data.catalogueIssues.map((issue, index) => (
                  <li key={`${issue.file}:${index}`}>
                    <span className="mono">{issue.file}</span>: {issue.reason}
                  </li>
                ))}
              </ul>
            </div>
          )}

          {step === 0 && (
            <>
              <p className="caption">
                Pick the game you want to manage. You’ll confirm its folder next.
              </p>
              {catalogueFailed ? (
                <p className="caption">
                  The game catalogue could not be read. Close setup and try again.
                </p>
              ) : installable === null ? (
                <p className="caption">Reading the game catalogue…</p>
              ) : installable.length === 0 ? (
                <p className="caption">No games are available in this window.</p>
              ) : (
                <div className="game-cards">
                  {installable.map((entry) => (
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
              {manualSetup && (
                <button
                  type="button"
                  className={custom ? 'game-card game-card--selected' : 'game-card'}
                  aria-pressed={custom}
                  onClick={selectCustom}
                  disabled={busy}
                >
                  <span className={custom ? 'radio radio--selected' : 'radio'} />
                  <span className="grow stack" style={{ gap: 2, textAlign: 'left' }}>
                    <span style={{ fontWeight: 500 }}>Add a game manually</span>
                    <span className="caption">Browser preview only</span>
                  </span>
                </button>
              )}
              <p className="caption">
                You can add another installation later in Settings.
              </p>
            </>
          )}

          {step === 1 && (
            <>
              <p className="caption">
                Point Marduk at the folder that contains{' '}
                {title?.displayName ?? (gameName || 'the game')} and its data.
                {manualSetup
                  ? ' Enter it below.'
                  : ' Choose a discovered folder or browse for it yourself.'}
              </p>
              {manualSetup ? (
                <>
                  <div className="field">
                    <label htmlFor="setup-game-name">Game name</label>
                    <input
                      id="setup-game-name"
                      className="input input--lg"
                      value={gameName}
                      onChange={(event) => setGameName(event.target.value)}
                      placeholder="Game name"
                      disabled={busy}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="setup-game-path">Game folder path</label>
                    <input
                      id="setup-game-path"
                      className="input input--lg mono"
                      value={gamePath}
                      onChange={(event) => setGamePath(event.target.value)}
                      placeholder="/path/to/game"
                      disabled={busy}
                    />
                  </div>
                  <p className="caption">
                    The browser preview keeps this game in demo data. The desktop app asks for
                    the folder with the native picker instead.
                  </p>
                </>
              ) : (
                <>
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
                </>
              )}
              <div className="checks">
                <span className="field-label">Checks</span>
                {['Game executable found', 'Data folder found', 'Folder is writable'].map((check) => (
                  <div key={check} className="checks__row">
                    <span className={folderReady ? 'dot dot--success' : 'dot'} />
                    <span>{check}</span>
                    {!folderReady && (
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
              {configSelectionRequired && (
                <div className="field">
                  <label htmlFor="setup-config">Config file</label>
                  <div className="row">
                    <input
                      id="setup-config"
                      className="input input--lg grow mono"
                      value={configPick?.label ?? ''}
                      readOnly
                      placeholder="The game's config file"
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
                <dd>{custom ? gameName || '—' : (title?.displayName ?? '—')}</dd>
                <dt>Folder</dt>
                <dd className="mono">
                  {manualSetup ? gamePath || '—' : (folderPick?.label ?? '—')}
                </dd>
                {configSelectionRequired && (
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
                  {folderReady ? (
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
              disabled={busy || attemptOver}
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
            disabled={!valid || busy || attemptOver}
          >
            {step === 3 ? (busy ? 'Applying…' : 'Apply') : 'Continue'}
          </button>
        </div>
      </div>
    </div>
  );
}
