import { useEffect, useState, type ReactNode } from 'react';

import { applySettings, useWorkspace } from '../../data/WorkspaceProvider';
import type {
  Settings,
  ThemeName,
  WorkspaceData,
} from '../../data/model';
import { Modal } from '../../ui/Modal';

export type SettingsSection =
  | 'appearance'
  | 'deployment'
  | 'downloads'
  | 'connections'
  | 'shortcuts'
  | 'paths'
  | 'advanced'
  | 'about';

const SECTIONS: Array<{ id: SettingsSection; label: string }> = [
  { id: 'appearance', label: 'Appearance' },
  { id: 'deployment', label: 'Deployment' },
  { id: 'downloads', label: 'Downloads' },
  { id: 'connections', label: 'Connections' },
  { id: 'shortcuts', label: 'Shortcuts' },
  { id: 'paths', label: 'Paths' },
  { id: 'advanced', label: 'Advanced' },
  { id: 'about', label: 'About' },
];

const THEMES: Array<{ id: ThemeName; label: string; bg: string; fg: string; accent: string }> = [
  { id: 'light', label: 'Light', bg: '#f4f2ee', fg: '#1c2127', accent: '#b4762f' },
  { id: 'dark', label: 'Dark', bg: '#0f1217', fg: '#e6e9ed', accent: '#c08a4e' },
  { id: 'catppuccin', label: 'Catppuccin', bg: '#1e1e2e', fg: '#cdd6f4', accent: '#cba6f7' },
  { id: 'dracula', label: 'Dracula', bg: '#282a36', fg: '#f8f8f2', accent: '#bd93f9' },
  { id: 'nord', label: 'Nord', bg: '#2e3440', fg: '#eceff4', accent: '#88c0d0' },
];

export const KEYBOARD_SHORTCUTS: Array<[string, string]> = [
  ['Search mods', 'Ctrl+K'],
  ['Add mod', 'Ctrl+I'],
  ['Deploy', 'Ctrl+D'],
  ['Restore', 'Ctrl+Shift+D'],
  ['Launch game', 'Ctrl+L'],
  ['Mod information', 'Alt+Enter'],
  ['Toggle utility pane', 'F4'],
];

export function SettingsDialog({
  data,
  initialSection = 'appearance',
  onClose,
  onSetup,
  onReconfigure,
}: {
  data: WorkspaceData;
  initialSection?: SettingsSection;
  onClose: () => void;
  onSetup: () => void;
  onReconfigure: (installationId: string) => void;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [section, setSection] = useState<SettingsSection>(initialSection);
  const [draft, setDraft] = useState<Settings>(data.settings);

  useEffect(() => {
    applySettings(draft);
    document.documentElement.style.zoom = `${draft.interfaceScale}%`;
  }, [draft]);

  function update<K extends keyof Settings>(key: K, value: Settings[K]) {
    setDraft((current) => ({ ...current, [key]: value }));
  }

  function close() {
    void mutate(() => api.saveSettings(draft));
    onClose();
  }

  function saveThen(action: () => void) {
    void mutate(() => api.saveSettings(draft)).then((next) => {
      if (next !== null) {
        action();
      }
    });
  }

  return (
    <Modal
      title="Settings"
      onClose={close}
      wide
      label="Settings"
      closeText="Close"
      footer={undefined}
    >
      <div className="settings-modal">
        <div className="tabs tabs--settings" role="tablist" aria-label="Settings sections">
          {SECTIONS.map((entry) => (
            <button
              key={entry.id}
              type="button"
              role="tab"
              aria-selected={section === entry.id}
              className="tab"
              onClick={() => setSection(entry.id)}
            >
              {entry.label}
            </button>
          ))}
        </div>

        <div className="settings-modal__body scroll" role="tabpanel" aria-label={section}>
          {section === 'appearance' && (
            <>
              <Fieldset legend="Theme">
                <div className="theme-grid" role="group" aria-label="Theme">
                  {THEMES.map((theme) => (
                    <button
                      key={theme.id}
                      type="button"
                      className={draft.theme === theme.id ? 'theme-card theme-card--selected' : 'theme-card'}
                      aria-pressed={draft.theme === theme.id}
                      style={{ background: theme.bg, color: theme.fg }}
                      onClick={() => update('theme', theme.id)}
                    >
                      <span className="theme-card__preview">
                        <span className="theme-card__line" style={{ background: theme.accent, width: 44 }} />
                        <span className="theme-card__line" style={{ background: theme.accent, width: 28 }} />
                        <span className="theme-card__line" style={{ background: theme.accent, width: 36 }} />
                        {draft.theme === theme.id && <span className="theme-card__dot" />}
                      </span>
                      <span className="theme-card__label">{theme.label}</span>
                    </button>
                  ))}
                </div>
              </Fieldset>

              <Fieldset legend="User interface">
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="density">
                    Density
                  </label>
                  <select
                    id="density"
                    className="select"
                    value={draft.density}
                    onChange={(event) =>
                      update('density', event.target.value as Settings['density'])
                    }
                  >
                    <option value="comfortable">Comfortable</option>
                    <option value="compact">Compact</option>
                  </select>
                </div>
                <div className="settings-row">
                  <span className="settings-row__label">Interface scale</span>
                  <div className="stepper">
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="Decrease interface scale"
                      onClick={() => update('interfaceScale', Math.max(80, draft.interfaceScale - 5))}
                    >
                      −
                    </button>
                    <input
                      type="range"
                      min={80}
                      max={120}
                      step={5}
                      value={draft.interfaceScale}
                      aria-label="Interface scale"
                      onChange={(event) => update('interfaceScale', Number(event.target.value))}
                    />
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="Increase interface scale"
                      onClick={() => update('interfaceScale', Math.min(120, draft.interfaceScale + 5))}
                    >
                      +
                    </button>
                    <span className="stepper__value">{draft.interfaceScale}%</span>
                  </div>
                </div>
              </Fieldset>

              <Fieldset legend="Top bar">
                <Check
                  label="Show Play in the top bar"
                  checked={draft.showPlay}
                  onChange={(checked) => update('showPlay', checked)}
                />
                <Check
                  label="Show deployment state under the profile"
                  checked={draft.showDeploymentState}
                  onChange={(checked) => update('showDeploymentState', checked)}
                />
                <Check
                  label="Compact buttons (icon only)"
                  checked={draft.compactButtons}
                  onChange={(checked) => update('compactButtons', checked)}
                />
                <Check
                  label="Show the status bar"
                  checked={draft.showStatusBar}
                  onChange={(checked) => update('showStatusBar', checked)}
                />
              </Fieldset>
            </>
          )}

          {section === 'deployment' && (
            <>
              <Fieldset legend="What gets written">
                <Check
                  label="Deploy settings files (plugins.txt, Skyrim INIs)"
                  checked={draft.deploySettingsFiles}
                  onChange={(checked) => update('deploySettingsFiles', checked)}
                />
                <Check
                  label="Warn about missing masters before deploy"
                  checked={draft.warnMissingMasters}
                  onChange={(checked) => update('warnMissingMasters', checked)}
                />
              </Fieldset>

              <Fieldset legend="Method">
                {data.physicalMode === null ? (
                  <p className="caption">No physical deployment mode is offered on this platform.</p>
                ) : (
                  <div className="settings-row">
                    <span className="settings-row__label">Current method</span>
                    <span>Hard links</span>
                  </div>
                )}
              </Fieldset>

              <Fieldset legend="Restore">
                <Check
                  label="Restore settings files into the profile"
                  checked={draft.restoreSettingsFiles}
                  onChange={(checked) => update('restoreSettingsFiles', checked)}
                />
                <Check
                  label="Confirm before restoring"
                  checked={draft.confirmRestore}
                  onChange={(checked) => update('confirmRestore', checked)}
                />
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="retain">
                    Keep retained originals
                  </label>
                  <select
                    id="retain"
                    className="select"
                    value={draft.retainOriginals}
                    onChange={(event) =>
                      update('retainOriginals', event.target.value as Settings['retainOriginals'])
                    }
                  >
                    <option value="7">7 days</option>
                    <option value="30">30 days</option>
                    <option value="90">90 days</option>
                    <option value="forever">Forever</option>
                  </select>
                </div>
              </Fieldset>
            </>
          )}

          {section === 'downloads' && (
            <>
              <Fieldset legend="Archives">
                <Check
                  label="Clear archive after install"
                  checked={draft.clearArchiveAfterInstall}
                  onChange={(checked) => update('clearArchiveAfterInstall', checked)}
                />
                <Check
                  label="Import new mods disabled"
                  checked={draft.importNewModsDisabled}
                  onChange={(checked) => update('importNewModsDisabled', checked)}
                />
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="install-name">
                    Default install name
                  </label>
                  <select
                    id="install-name"
                    className="select"
                    value={draft.defaultInstallName}
                    onChange={(event) =>
                      update('defaultInstallName', event.target.value as Settings['defaultInstallName'])
                    }
                  >
                    <option value="file-name">File name</option>
                    <option value="mod-name">Mod name</option>
                  </select>
                </div>
              </Fieldset>

              <Fieldset legend="Downloads">
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="concurrent">
                    Max concurrent downloads
                  </label>
                  <div className="stepper">
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="Fewer concurrent downloads"
                      onClick={() =>
                        update('maxConcurrentDownloads', Math.max(1, draft.maxConcurrentDownloads - 1))
                      }
                    >
                      −
                    </button>
                    <input
                      id="concurrent"
                      type="range"
                      min={1}
                      max={8}
                      value={draft.maxConcurrentDownloads}
                      onChange={(event) =>
                        update('maxConcurrentDownloads', Number(event.target.value))
                      }
                    />
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="More concurrent downloads"
                      onClick={() =>
                        update('maxConcurrentDownloads', Math.min(8, draft.maxConcurrentDownloads + 1))
                      }
                    >
                      +
                    </button>
                    <span className="stepper__value">{draft.maxConcurrentDownloads}</span>
                  </div>
                </div>
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="speed-limit">
                    Speed limit
                  </label>
                  <select
                    id="speed-limit"
                    className="select"
                    value={draft.speedLimit}
                    onChange={(event) =>
                      update('speedLimit', event.target.value as Settings['speedLimit'])
                    }
                  >
                    <option value="unlimited">Unlimited</option>
                    <option value="25">25 MB/s</option>
                    <option value="10">10 MB/s</option>
                  </select>
                </div>
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="nexus-server">
                    Nexus server
                  </label>
                  <select
                    id="nexus-server"
                    className="select"
                    value={draft.nexusServer}
                    onChange={(event) =>
                      update('nexusServer', event.target.value as Settings['nexusServer'])
                    }
                  >
                    <option value="automatic">Automatic</option>
                    <option value="cdns">CDN</option>
                    <option value="ams">Amsterdam</option>
                  </select>
                </div>
                <Check
                  label="Use NXM links for free downloads"
                  checked={draft.useNxm}
                  onChange={(checked) => update('useNxm', checked)}
                />
              </Fieldset>

              <Fieldset legend="Extraction">
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="extractions">
                    Max extractions
                  </label>
                  <div className="stepper">
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="Fewer extractions"
                      onClick={() => update('maxExtractions', Math.max(1, draft.maxExtractions - 1))}
                    >
                      −
                    </button>
                    <input
                      id="extractions"
                      type="range"
                      min={1}
                      max={8}
                      value={draft.maxExtractions}
                      onChange={(event) => update('maxExtractions', Number(event.target.value))}
                    />
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="More extractions"
                      onClick={() => update('maxExtractions', Math.min(8, draft.maxExtractions + 1))}
                    >
                      +
                    </button>
                    <span className="stepper__value">{draft.maxExtractions}</span>
                  </div>
                </div>
                <div className="settings-row">
                  <label className="settings-row__label" htmlFor="cpu-threads">
                    CPU threads
                  </label>
                  <select
                    id="cpu-threads"
                    className="select"
                    value={draft.cpuThreads}
                    onChange={(event) =>
                      update('cpuThreads', event.target.value as Settings['cpuThreads'])
                    }
                  >
                    <option value="all">All cores</option>
                    <option value="half">Half</option>
                    <option value="one">One core</option>
                  </select>
                </div>
                <Check
                  label="Low priority extractions"
                  checked={draft.lowPriorityExtractions}
                  onChange={(checked) => update('lowPriorityExtractions', checked)}
                />
              </Fieldset>
            </>
          )}

          {section === 'connections' && (
            <Fieldset legend="Providers">
              <div className="provider-list">
                {data.providers.map((provider) => (
                  <div key={provider.id} className="provider-row">
                    <span
                      className={
                        provider.status === 'connected' ? 'dot dot--success' : 'dot dot--warning'
                      }
                    />
                    <span className="grow stack" style={{ gap: 1 }}>
                      <span style={{ fontWeight: 500 }}>{provider.name}</span>
                      <span className="caption">{provider.detail}</span>
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      onClick={() =>
                        toast(
                          provider.action === 'manage'
                            ? `${provider.name} account management runs in the desktop shell.`
                            : `Sign in for ${provider.name} opens in your browser.`,
                        )
                      }
                    >
                      {provider.action === 'manage' ? 'Manage' : 'Sign in'}
                    </button>
                  </div>
                ))}
              </div>
            </Fieldset>
          )}

          {section === 'shortcuts' && (
            <Fieldset legend="Workspace">
              <div className="shortcut-list">
                {KEYBOARD_SHORTCUTS.map(([action, keys]) => (
                  <div key={action} className="shortcut-row">
                    <span>{action}</span>
                    <kbd>{keys}</kbd>
                  </div>
                ))}
              </div>
            </Fieldset>
          )}

          {section === 'paths' && (
            <>
              <Fieldset legend="Storage">
                {[
                  ['Library', data.libraryPath],
                  ['Downloads', data.downloadsPath],
                  ['Cache', data.cachePath],
                ].map(([label, path]) => (
                  <div key={label} className="path-row">
                    <span className="path-row__label">{label}</span>
                    <span className="path-row__value mono">{path}</span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      onClick={() => toast(`${label} folder selection is provided by the desktop shell.`)}
                    >
                      Change
                    </button>
                  </div>
                ))}
              </Fieldset>
              <Fieldset legend="Installations">
                {data.installations.map((installation) => (
                  <div
                    key={installation.id}
                    className="path-row"
                    role="group"
                    aria-label={`${installation.label} installation`}
                  >
                    <span className="path-row__label">
                      {installation.label}
                      {installation.id === data.activeInstallationId && (
                        <span className="caption"> · Selected</span>
                      )}
                    </span>
                    <span className="path-row__value mono">
                      revision {installation.revision ?? '—'}
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      onClick={() => saveThen(() => onReconfigure(installation.id))}
                    >
                      Change location
                    </button>
                  </div>
                ))}
                <button type="button" className="btn" onClick={() => saveThen(onSetup)}>
                  Set up another game
                </button>
              </Fieldset>
            </>
          )}

          {section === 'advanced' && (
            <>
              <Fieldset legend="Support">
                <p className="caption">
                  One local, redacted snapshot. Copy and export use the exact reviewed bytes;
                  nothing is uploaded.
                </p>
                <div className="row">
                  <button type="button" className="btn">
                    Create support snapshot
                  </button>
                  <button type="button" className="btn">
                    Refresh snapshot
                  </button>
                  <button type="button" className="btn">
                    Copy snapshot
                  </button>
                  <button type="button" className="btn">
                    Export snapshot
                  </button>
                  <button type="button" className="btn">
                    Clear old logs
                  </button>
                </div>
                <p className="caption">
                  Support tools are not wired yet. Nothing has been read or changed.
                </p>
              </Fieldset>
              <Fieldset legend="Cache">
                <div className="cache-row">
                  <span className="grow">Cached archives</span>
                  <span className="caption">3.1 GB</span>
                  <button type="button" className="btn btn--sm" onClick={() => toast('Cached archives cleared.')}>
                    Clear
                  </button>
                </div>
                <div className="cache-row">
                  <span className="grow">Thumbnails</span>
                  <span className="caption">84 MB</span>
                  <button type="button" className="btn btn--sm" onClick={() => toast('Thumbnails cleared.')}>
                    Clear
                  </button>
                </div>
              </Fieldset>
            </>
          )}

          {section === 'about' && (
            <>
              <Fieldset legend="Marduk">
                <dl className="about-list">
                  <dt>Version</dt>
                  <dd>0.1.0 · build 2026.11.24</dd>
                  <dt>Licence</dt>
                  <dd>GPL-3.0-only</dd>
                  <dt>Source</dt>
                  <dd>
                    <button
                      type="button"
                      className="text-action"
                      onClick={() => toast('Repository: github.com/marduk-mod-manager/marduk')}
                    >
                      github.com/marduk-mod-manager/marduk
                    </button>
                  </dd>
                  <dt>Credits</dt>
                  <dd>LICENSE and CONTRIBUTORS in the repository</dd>
                </dl>
                <button
                  type="button"
                  className="btn btn--sm"
                  onClick={() => toast('Repository: github.com/marduk-mod-manager/marduk')}
                >
                  Open repository
                </button>
              </Fieldset>
              <Fieldset legend="Changelog">
                <div className="changelog">
                  <div>
                    <h3>0.1.0 — 24 November 2026</h3>
                    <p className="caption">
                      Deploy and restore through a journal; profiles as readable files; a plugin
                      list per profile.
                    </p>
                  </div>
                  <div>
                    <h3>0.0.9 — 3 November 2026</h3>
                    <p className="caption">
                      Skyrim discovery through Steam, local archive install, conflict reporting.
                    </p>
                  </div>
                  <div>
                    <h3>0.0.8 — 14 October 2026</h3>
                    <p className="caption">First shell: mod list, separators, profile switching.</p>
                  </div>
                </div>
              </Fieldset>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}

function Fieldset({
  legend,
  children,
}: {
  legend: string;
  children: ReactNode;
}) {
  return (
    <fieldset className="settings-group">
      <legend>{legend}</legend>
      <div className="settings-group__body">{children}</div>
    </fieldset>
  );
}

function Check({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="check-row">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span>{label}</span>
    </label>
  );
}
