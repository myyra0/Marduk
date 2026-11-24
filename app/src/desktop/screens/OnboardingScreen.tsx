import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import type { WorkspaceData } from '../../data/model';
import { Icon } from '../../ui/Icon';

const STEPS = ['Choose a game', 'Confirm the game folder', 'Set storage and profile', 'Review setup'];

export function OnboardingScreen({
  data,
  onClose,
  onFinished,
}: {
  data: WorkspaceData;
  onClose: () => void;
  onFinished: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [step, setStep] = useState(0);
  const [installationId, setInstallationId] = useState<string | null>(
    data.activeInstallationId || data.installations[0]?.id || null,
  );
  const [custom, setCustom] = useState(false);
  const [gameName, setGameName] = useState('');
  const [gamePath, setGamePath] = useState('');
  const [profileName, setProfileName] = useState('Default');
  const [libraryPath] = useState(data.libraryPath);
  const [busy, setBusy] = useState(false);

  const installation = data.installations.find((entry) => entry.id === installationId);
  const folder = custom ? gamePath : (installation?.path ?? '');
  const checksPass = custom ? gamePath.trim() !== '' : installation !== undefined;

  const valid =
    step === 0
      ? installationId !== null || custom
      : step === 1
        ? folder.trim() !== '' && (!custom || gameName.trim() !== '')
        : step === 2
          ? profileName.trim() !== ''
          : true;

  async function finish() {
    if (busy) {
      return;
    }
    setBusy(true);
    let targetId = installationId;
    if (custom) {
      const added = await mutate(() => api.addInstallation(gameName.trim(), gamePath.trim()));
      targetId = added?.activeInstallationId ?? null;
    }
    if (targetId !== null) {
      const next = await mutate(() => api.finishSetup(targetId, profileName));
      if (next !== null) {
        toast(`Workspace ready for ${custom ? gameName.trim() : (installation?.label ?? 'the game')}.`);
        onFinished();
      }
    }
    setBusy(false);
  }

  function next() {
    if (step === 3) {
      void finish();
      return;
    }
    setStep((current) => Math.min(current + 1, 3));
  }

  return (
    <div className="onboarding">
      <button type="button" className="link-muted onboarding__close" onClick={onClose}>
        Close setup
      </button>

      <div className="onboarding__intro">
        <div className="onboarding__brand">Marduk</div>
        <div className="onboarding__intro-body">
          <h1>Set up your workspace</h1>
          <p className="caption" style={{ fontSize: 13, lineHeight: '18px' }}>
            Choose the installation and where Marduk should keep your mods.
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
                  disabled={index > step}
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
              <p className="caption">Pick the game you want to manage. You’ll confirm its folder next.</p>
              <div className="game-cards">
                {data.installations.map((entry) => (
                  <button
                    key={entry.id}
                    type="button"
                    className={
                      !custom && installationId === entry.id
                        ? 'game-card game-card--selected'
                        : 'game-card'
                    }
                    aria-pressed={!custom && installationId === entry.id}
                    onClick={() => {
                      setInstallationId(entry.id);
                      setCustom(false);
                    }}
                  >
                    <span
                      className={
                        !custom && installationId === entry.id
                          ? 'radio radio--selected'
                          : 'radio'
                      }
                    />
                    <span className="grow stack" style={{ gap: 2, textAlign: 'left' }}>
                      <span style={{ fontWeight: 500 }}>{entry.label}</span>
                      <code style={{ color: 'var(--muted)' }}>{entry.path}</code>
                      <span className="caption">Found in {entry.source}</span>
                    </span>
                  </button>
                ))}
                <button
                  type="button"
                  className={custom ? 'game-card game-card--selected' : 'game-card'}
                  aria-pressed={custom}
                  onClick={() => setCustom(true)}
                >
                  <span className="monogram monogram--ghost">
                    <Icon name="plus" size={14} />
                  </span>
                  <span className="grow stack" style={{ gap: 2, textAlign: 'left' }}>
                    <span style={{ fontWeight: 500 }}>Add custom game</span>
                    <span className="caption">Point Marduk at a game it doesn’t list yet.</span>
                  </span>
                  <Icon name="chevron-right" size={14} style={{ color: 'var(--faint)' }} />
                </button>
              </div>
              <p className="caption">
                {data.installations.length} installations found. You can add more later in Settings.
              </p>
            </>
          )}

          {step === 1 && (
            <>
              <p className="caption">
                {custom
                  ? 'Point Marduk at the folder that holds the game executable and its Data folder.'
                  : `Point Marduk at the folder that contains ${installation?.label ?? 'the game'} and Data.`}
              </p>
              {custom && (
                <div className="field">
                  <label htmlFor="setup-game-name">Game name</label>
                  <input
                    id="setup-game-name"
                    className="input input--lg"
                    value={gameName}
                    onChange={(event) => setGameName(event.target.value)}
                    placeholder="e.g. Enderal"
                  />
                </div>
              )}
              <div className="field">
                <label htmlFor="setup-folder">Game folder</label>
                <div className="row">
                  <input
                    id="setup-folder"
                    className="input input--lg grow mono"
                    value={folder}
                    readOnly={!custom}
                    onChange={(event) => setGamePath(event.target.value)}
                    placeholder="/path/to/game"
                  />
                  <button
                    type="button"
                    className="btn btn--lg"
                    onClick={() => toast('Folder selection is provided by the desktop shell.')}
                  >
                    Browse
                  </button>
                </div>
              </div>
              <div className="checks">
                <span className="field-label">Checks</span>
                {['Game executable found', 'Data folder found', 'Folder is writable'].map((check) => (
                  <div key={check} className="checks__row">
                    <span className={checksPass ? 'dot dot--success' : 'dot'} />
                    <span>{check}</span>
                    {!checksPass && <span className="caption">runs when setup opens</span>}
                  </div>
                ))}
              </div>
            </>
          )}

          {step === 2 && (
            <>
              <p className="caption">Where Marduk keeps its library, and the name of your first profile.</p>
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
                <dd>{custom ? gameName || 'Custom game' : (installation?.label ?? '—')}</dd>
                <dt>Folder</dt>
                <dd className="mono">{folder || '—'}</dd>
                <dt>Profile</dt>
                <dd>{profileName || '—'}</dd>
                <dt>Library</dt>
                <dd className="mono">{libraryPath}</dd>
                <dt>Checks</dt>
                <dd>
                  {checksPass ? (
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
            {step === 3 ? (busy ? 'Opening…' : 'Open workspace') : 'Continue'}
          </button>
        </div>
      </div>
    </div>
  );
}
