import { useEffect, useRef, useState, type ReactNode } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { ACCENTS, INTERFACE_SCALE } from '../../data/desktopPreferences';
import {
  gameCapability,
  type Settings,
  type ThemeName,
  type WorkspaceData,
} from '../../data/model';
import { WorkspaceRequestError } from '../../data/transportApi';
import type {
  ConfigBindReview,
  GameCapabilities,
  SupportClearResult,
  SupportExportHistoryEntry,
  SupportExportPreview,
  SupportSnapshot,
} from '../../transport/wire';
import { Modal } from '../../ui/Modal';
import { gameConfigRefusal } from './gameConfigErrors';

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

/**
 * Refusals the workspace raises before it starts publishing an export. The
 * destination is untouched for these codes; every other apply failure is
 * uncertain because the write may already have happened.
 */
const PRE_WRITE_EXPORT_CODES: ReadonlySet<string> = new Set([
  'StalePlan',
  'InvalidRequest',
  'InvalidPath',
  'TargetCollision',
  'TargetUnavailable',
  'UnsupportedTarget',
  'MissingPrerequisite',
]);

const THEMES: Array<{ id: ThemeName; label: string; bg: string; fg: string; accent: string }> = [
  { id: 'light', label: 'Light', bg: '#f4f2ee', fg: '#1c2127', accent: '#b4762f' },
  { id: 'dark', label: 'Dark', bg: '#0f1217', fg: '#e6e9ed', accent: '#c08a4e' },
  { id: 'catppuccin', label: 'Catppuccin', bg: '#1e1e2e', fg: '#cdd6f4', accent: '#cba6f7' },
  { id: 'dracula', label: 'Dracula', bg: '#282a36', fg: '#f8f8f2', accent: '#bd93f9' },
  { id: 'nord', label: 'Nord', bg: '#2e3440', fg: '#eceff4', accent: '#88c0d0' },
];

function clearText(result: SupportClearResult): string {
  const removed = `${result.removed} old ${result.removed === 1 ? 'log' : 'logs'}`;
  const retained = `${result.retained} owned ${result.retained === 1 ? 'log' : 'logs'}`;
  return `Removed ${removed}; retained ${retained}. The active log is never removed.`;
}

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
  games,
  initialSection = 'appearance',
  onClose,
  onSetup,
  onReconfigure,
}: {
  data: WorkspaceData;
  games: readonly GameCapabilities[];
  initialSection?: SettingsSection;
  onClose: () => void;
  onSetup: () => void;
  onReconfigure: (installationId: string) => void;
}) {
  const { api, busy, mutate, setSettingsPreview, toast } = useWorkspace();
  const [section, setSection] = useState<SettingsSection>(initialSection);
  const [draft, setDraft] = useState<Settings>(data.settings);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [snapshot, setSnapshot] = useState<SupportSnapshot | null>(null);
  const [exportReview, setExportReview] = useState<SupportExportPreview | null>(null);
  const [exportHistory, setExportHistory] = useState<SupportExportHistoryEntry[] | null>(null);
  const [supportNotice, setSupportNotice] = useState<{
    tone: 'status' | 'alert';
    text: string;
  } | null>(null);
  const [supportBusy, setSupportBusy] = useState(false);
  const [configLabel, setConfigLabel] = useState<string | null>(null);
  const [bindReview, setBindReview] = useState<
    (ConfigBindReview & { installationId: string }) | null
  >(null);
  const [bindBusy, setBindBusy] = useState(false);

  const installation =
    data.installations.find((entry) => entry.id === data.activeInstallationId) ??
    data.installations[0];
  const configDeploy = gameCapability(games, installation?.gameKey)?.deploy === 'config';
  const installScope = useRef(installation?.id ?? '');
  installScope.current = installation?.id ?? '';

  useEffect(() => {
    setBindReview(null);
    setConfigLabel(null);
    if (section !== 'paths' || !configDeploy || installation === undefined) {
      return;
    }
    const read = api.gameConfigStatus;
    if (read === undefined) {
      return;
    }
    const scope = installation.id;
    let live = true;
    void read()
      .then((status) => {
        if (live) {
          setConfigLabel(
            status.installationId === scope ? (status.configLabel ?? null) : null,
          );
        }
      })
      .catch(() => {
        if (live) {
          setConfigLabel(null);
        }
      });
    return () => {
      live = false;
    };
    // The read is scoped to the installed title; `installation` is recreated
    // by every workspace load, so its id and the deploy kind are the stable keys.
  }, [api, configDeploy, installation?.id, section]);

  useEffect(() => {
    setBindReview(null);
  }, [installation?.id]);

  async function changeConfig() {
    const pick = api.pickGameConfig;
    const preview = api.configBindPreview;
    if (pick === undefined || preview === undefined || installation === undefined) {
      toast('Changing the game config file is not available in this window; nothing was changed.', 'error');
      return;
    }
    const scope = installation.id;
    try {
      const selection = await pick();
      if (selection === null || installScope.current !== scope) {
        return;
      }
      const review = await preview(scope, selection.selectionId);
      if (installScope.current !== scope) {
        return;
      }
      setBindReview({ ...review, installationId: scope });
    } catch (error) {
      toast(gameConfigRefusal(error, 'bind the config file'), 'error');
    }
  }

  async function applyConfigBind() {
    if (bindReview === null || bindBusy) {
      return;
    }
    const apply = api.configBindApply;
    if (apply === undefined) {
      toast('Binding the game config file is not available in this window; nothing was changed.', 'error');
      return;
    }
    setBindBusy(true);
    try {
      await apply(bindReview.planId);
      if (installScope.current === bindReview.installationId) {
        setConfigLabel(bindReview.label);
      }
      setBindReview(null);
    } catch (error) {
      toast(gameConfigRefusal(error, 'bind the config file'), 'error');
    } finally {
      setBindBusy(false);
    }
  }

  useEffect(() => () => setSettingsPreview(null), [setSettingsPreview]);

  function update<K extends keyof Settings>(key: K, value: Settings[K]) {
    if (busy) {
      return;
    }
    const next = { ...draft, [key]: value };
    setDraft(next);
    setSettingsPreview(next);
  }

  // The binding review can be cancelled in its own section, but the sheet
  // cannot be dismissed while the reviewed binding or a save is in flight.
  const settingsBlocked = busy || bindReview !== null || bindBusy;

  function close() {
    if (!settingsBlocked) {
      onClose();
    }
  }

  async function save() {
    if (settingsBlocked || draft === data.settings) {
      return;
    }
    setSaveError(null);
    const next = await mutate(() => api.saveSettings(draft), setSaveError);
    setSettingsPreview(null);
    if (next !== null) {
      onClose();
    }
  }

  function unavailable(domain: string) {
    setSupportNotice({
      tone: 'alert',
      text: `${domain} is not available in this window; nothing was changed.`,
    });
  }

  function exportRefusal(error: unknown, applyFailed = false): string {
    const remedy =
      error instanceof WorkspaceRequestError
        ? {
            StalePlan: 'Create a new snapshot, then review the export again.',
            UnsupportedTarget: 'Choose a regular file for the export destination.',
            TargetCollision:
              'Choose a regular file whose identity has not changed, then review again.',
            TargetUnavailable: 'Choose a different export destination.',
            InvalidPath: 'Choose a regular file for the export destination.',
          }[error.code ?? '']
        : undefined;
    const reason =
      remedy ??
      (error instanceof Error
        ? error.message
        : 'The export review could not be completed.');
    // Only a refusal known to occur before publication may claim nothing was
    // written. Anything else (a transport fault, an undecodable reply, an Io
    // failure, an unknown code) leaves the destination in an uncertain state.
    const refusedBeforeWrite =
      error instanceof WorkspaceRequestError &&
      error.code !== null &&
      PRE_WRITE_EXPORT_CODES.has(error.code);
    if (applyFailed && !refusedBeforeWrite) {
      return `${reason} The export may have been written; refresh the destination before trying again.`;
    }
    return `${reason} Nothing was written.`;
  }

  function clearNotice() {
    setSupportNotice(null);
  }

  async function createSnapshot() {
    const read = api.supportSnapshot;
    if (read === undefined) {
      unavailable('Local support diagnostics');
      return;
    }
    setSupportBusy(true);
    clearNotice();
    try {
      const next = await read();
      setSnapshot(next);
      setExportReview(null);
      setSupportNotice({
        tone: 'status',
        text: `Snapshot ready: ${next.bytes} bytes.`,
      });
    } catch (error) {
      setSupportNotice({
        tone: 'alert',
        text:
          error instanceof Error
            ? error.message
            : 'The support snapshot could not be created.',
      });
    } finally {
      setSupportBusy(false);
    }
  }

  async function copySnapshot() {
    if (snapshot === null) {
      return;
    }
    const clipboard = navigator.clipboard;
    try {
      if (clipboard === undefined || typeof clipboard.writeText !== 'function') {
        throw new Error('Clipboard access is unavailable.');
      }
      await clipboard.writeText(snapshot.text);
      setSupportNotice({ tone: 'status', text: 'Snapshot copied to the clipboard.' });
    } catch {
      setSupportNotice({
        tone: 'alert',
        text: 'The snapshot could not be copied. The reviewed text is unchanged.',
      });
    }
  }

  async function reviewExport() {
    if (snapshot === null) {
      return;
    }
    const pick = api.pickSupportExportDestination;
    const preview = api.supportExportPreview;
    if (pick === undefined || preview === undefined) {
      unavailable('Support export');
      return;
    }
    setSupportBusy(true);
    clearNotice();
    setExportReview(null);
    try {
      const destination = await pick();
      if (destination === null) {
        setSupportNotice({
          tone: 'status',
          text: 'Export cancelled. Nothing was written.',
        });
        return;
      }
      setExportReview(await preview(snapshot.snapshotId, destination));
    } catch (error) {
      setExportReview(null);
      setSupportNotice({ tone: 'alert', text: exportRefusal(error) });
    } finally {
      setSupportBusy(false);
    }
  }

  async function applyExport() {
    if (exportReview === null) {
      return;
    }
    const apply = api.supportExportApply;
    if (apply === undefined) {
      unavailable('Support export');
      return;
    }
    setSupportBusy(true);
    try {
      const exported = await apply(exportReview.planId);
      setExportReview(null);
      // The apply reply is the recorded outcome. Settle the visible row from it
      // so the status check is not needed to see `published`.
      setExportHistory((current) =>
        current === null
          ? current
          : current.map((entry) =>
              entry.planId === exported.planId
                ? {
                    ...entry,
                    destination: exported.destination,
                    bytes: exported.bytes,
                    sha256: exported.sha256,
                    state: 'published',
                  }
                : entry,
            ),
      );
      setSupportNotice({
        tone: 'status',
        text: `Exported ${exported.bytes} bytes to ${exported.destination}.`,
      });
    } catch (error) {
      setExportReview(null);
      setSupportNotice({ tone: 'alert', text: exportRefusal(error, true) });
    } finally {
      setSupportBusy(false);
    }
  }

  async function checkExportStatus() {
    const read = api.supportExports;
    if (read === undefined) {
      unavailable('Local support diagnostics');
      return;
    }
    setSupportBusy(true);
    try {
      const history = await read();
      setExportHistory(history.entries);
    } catch (error) {
      setSupportNotice({
        tone: 'alert',
        text:
          error instanceof Error
            ? error.message
            : 'The export history could not be read.',
      });
    } finally {
      setSupportBusy(false);
    }
  }

  async function clearLogs() {
    const clear = api.supportClear;
    if (clear === undefined) {
      unavailable('Support log clearing');
      return;
    }
    setSupportBusy(true);
    clearNotice();
    try {
      const result = await clear();
      setSupportNotice({
        tone: 'status',
        text: clearText(result),
      });
    } catch (error) {
      setSupportNotice({
        tone: 'alert',
        text:
          error instanceof Error ? error.message : 'The old logs could not be cleared.',
      });
    } finally {
      setSupportBusy(false);
    }
  }

  return (
    <Modal
      title="Settings"
      onClose={close}
      wide
      label="Settings"
      closeText="Close"
      closeDisabled={settingsBlocked}
      footer={
        <>
          {saveError !== null && <p className="caption grow" role="alert">{saveError}</p>}
          <button type="button" className="btn" disabled={settingsBlocked} onClick={close}>
            Discard changes
          </button>
          <button
            type="button"
            className="btn btn--primary"
            disabled={settingsBlocked || draft === data.settings}
            onClick={() => void save()}
          >
            Save settings
          </button>
        </>
      }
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
              disabled={bindBusy}
              onClick={() => setSection(entry.id)}
            >
              {entry.label}
            </button>
          ))}
        </div>

        <div className="settings-modal__body scroll" role="tabpanel" aria-label={section}>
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
                  <label className="settings-row__label" htmlFor="accent">Accent color</label>
                  <select
                    id="accent"
                    className="select"
                    value={draft.accent}
                    onChange={(event) => update('accent', event.target.value as Settings['accent'])}
                  >
                    {ACCENTS.map((accent) => (
                      <option key={accent} value={accent}>
                        {accent === 'amber' ? 'Theme default' : accent[0].toUpperCase() + accent.slice(1)}
                      </option>
                    ))}
                  </select>
                </div>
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
                      onClick={() => update('interfaceScale', Math.max(
                        INTERFACE_SCALE.min, draft.interfaceScale - INTERFACE_SCALE.step,
                      ))}
                    >
                      −
                    </button>
                    <input
                      type="range"
                      min={INTERFACE_SCALE.min}
                      max={INTERFACE_SCALE.max}
                      step={INTERFACE_SCALE.step}
                      value={draft.interfaceScale}
                      aria-label="Interface scale"
                      onChange={(event) => update('interfaceScale', Number(event.target.value))}
                    />
                    <button
                      type="button"
                      className="btn btn--icon btn--ghost"
                      aria-label="Increase interface scale"
                      onClick={() => update('interfaceScale', Math.min(
                        INTERFACE_SCALE.max, draft.interfaceScale + INTERFACE_SCALE.step,
                      ))}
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
                  label="Deploy settings files"
                  checked={draft.deploySettingsFiles}
                  onChange={(checked) => update('deploySettingsFiles', checked)}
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
                  label="Confirm before restoring"
                  checked={draft.confirmRestore}
                  onChange={(checked) => update('confirmRestore', checked)}
                />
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
                {data.installations.map((listed) => (
                  <div
                    key={listed.id}
                    className="path-row"
                    role="group"
                    aria-label={`${listed.label} installation`}
                  >
                    <span className="path-row__label">
                      {listed.label}
                      {listed.id === data.activeInstallationId && (
                        <span className="caption"> · Selected</span>
                      )}
                    </span>
                    <span className="path-row__value mono">
                      revision {listed.revision ?? '—'}
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      disabled={settingsBlocked}
                      onClick={() => onReconfigure(listed.id)}
                    >
                      Change location
                    </button>
                    {configDeploy && listed.id === installation?.id && (
                      <div className="path-row">
                        <span className="path-row__label">Game config</span>
                        <span className="path-row__value mono">{configLabel ?? '—'}</span>
                        <button
                          type="button"
                          className="btn btn--sm"
                          disabled={bindBusy}
                          onClick={() => void changeConfig()}
                        >
                          Change config file
                        </button>
                      </div>
                    )}
                  </div>
                ))}
                {bindReview !== null && (
                  <section
                    role="region"
                    aria-label="Config binding review"
                    className="stack"
                    style={{ gap: 6 }}
                  >
                    <h4 className="section-title">Config binding review</h4>
                    <p>
                      Bind <span className="mono">{bindReview.label}</span> ({bindReview.bytes}{' '}
                      bytes) for {installation?.label ?? 'this installation'}.
                    </p>
                    <div className="row" style={{ gap: 6 }}>
                      <button
                        type="button"
                        className="btn btn--sm"
                        disabled={bindBusy}
                        onClick={() => setBindReview(null)}
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        className="btn btn--sm btn--primary"
                        disabled={bindBusy}
                        onClick={() => void applyConfigBind()}
                      >
                        {bindBusy ? 'Applying…' : 'Apply'}
                      </button>
                    </div>
                  </section>
                )}
                <button
                  type="button"
                  className="btn"
                  disabled={settingsBlocked}
                  onClick={onSetup}
                >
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
                  <button
                    type="button"
                    className="btn"
                    disabled={supportBusy}
                    onClick={() => void createSnapshot()}
                  >
                    Create support snapshot
                  </button>
                  {snapshot !== null && (
                    <button
                      type="button"
                      className="btn"
                      disabled={supportBusy}
                      onClick={() => void createSnapshot()}
                    >
                      Refresh snapshot
                    </button>
                  )}
                  {snapshot !== null && (
                    <button
                      type="button"
                      className="btn"
                      disabled={supportBusy}
                      onClick={() => void copySnapshot()}
                    >
                      Copy snapshot
                    </button>
                  )}
                  {snapshot !== null && (
                    <button
                      type="button"
                      className="btn"
                      disabled={supportBusy}
                      onClick={() => void reviewExport()}
                    >
                      Export snapshot
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn"
                    disabled={supportBusy}
                    onClick={() => void clearLogs()}
                  >
                    Clear old logs
                  </button>
                  <button
                    type="button"
                    className="btn"
                    disabled={supportBusy}
                    onClick={() => void checkExportStatus()}
                  >
                    Check export status
                  </button>
                </div>
                {supportNotice !== null && (
                  <p className="caption" role={supportNotice.tone}>
                    {supportNotice.text}
                  </p>
                )}
                {snapshot !== null && (
                  <div role="region" aria-label="Support snapshot">
                    <pre>{snapshot.text}</pre>
                  </div>
                )}
                {exportReview !== null && (
                  <div role="region" aria-label="Export review" className="stack">
                    <p>
                      Destination: <span className="mono">{exportReview.destination}</span>
                    </p>
                    <p>Bytes: {exportReview.bytes}</p>
                    <p>
                      SHA-256: <span className="mono">{exportReview.sha256}</span>
                    </p>
                    <p>
                      {exportReview.replaces
                        ? 'This export replaces the reviewed file.'
                        : 'This export creates a new file.'}
                    </p>
                    <p>Nothing is written until Apply.</p>
                    <button
                      type="button"
                      className="btn"
                      disabled={supportBusy}
                      onClick={() => void applyExport()}
                    >
                      Apply export
                    </button>
                  </div>
                )}
                {exportHistory !== null && (
                  <div role="region" aria-label="Export history" className="stack">
                    {exportHistory.length === 0 ? (
                      <p className="caption">No export plans have been reviewed.</p>
                    ) : (
                      <ul>
                        {exportHistory.map((entry) => (
                          <li key={entry.planId}>
                            <span className="mono">{entry.destination}</span>
                            {' — '}
                            {entry.state}
                            {', '}
                            {entry.bytes} bytes
                            {', SHA-256 '}
                            <span className="mono">{entry.sha256}</span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                )}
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
                      Game discovery through Steam, local archive install, conflict reporting.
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
