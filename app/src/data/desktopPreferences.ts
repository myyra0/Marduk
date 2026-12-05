import type { Settings } from './model';

const KEY = 'marduk.desktop.preferences';
const THEMES = ['dark', 'light', 'catppuccin', 'dracula', 'nord'] as const;
export const ACCENTS = ['amber', 'sage', 'lavender', 'coral', 'blue'] as const;
export const INTERFACE_SCALE = { min: 80, max: 120, step: 5 };

export const DEFAULT_SETTINGS: Settings = {
  theme: 'dark',
  accent: 'amber',
  density: 'comfortable',
  interfaceScale: 100,
  showPlay: true,
  showDeploymentState: true,
  compactButtons: false,
  showStatusBar: true,
  deploySettingsFiles: false,
  confirmRestore: true,
  clearArchiveAfterInstall: false,
  importNewModsDisabled: false,
  defaultInstallName: 'mod-name',
  maxConcurrentDownloads: 4,
  speedLimit: 'unlimited',
  nexusServer: 'automatic',
  useNxm: false,
  maxExtractions: 2,
  cpuThreads: 'half',
  lowPriorityExtractions: false,
};

// Persist choices used by the installed desktop client, not demo controls.
function preferencesFrom(value: unknown) {
  const saved = typeof value === 'object' && value !== null
    ? value as Record<string, unknown>
    : {};
  const flag = (key: keyof Settings, fallback: boolean) => {
    const value = saved[key];
    return typeof value === 'boolean' ? value : fallback;
  };
  const density: Settings['density'] = saved.density === 'compact' ? 'compact' : 'comfortable';
  const scale = saved.interfaceScale;
  const { min, max, step } = INTERFACE_SCALE;
  const validScale = typeof scale === 'number' && scale >= min && scale <= max
    && (scale - min) % step === 0;

  return {
    theme: THEMES.find((theme) => theme === saved.theme) ?? DEFAULT_SETTINGS.theme,
    accent: ACCENTS.find((accent) => accent === saved.accent) ?? DEFAULT_SETTINGS.accent,
    density,
    interfaceScale: validScale ? scale : DEFAULT_SETTINGS.interfaceScale,
    showPlay: flag('showPlay', DEFAULT_SETTINGS.showPlay),
    showDeploymentState: flag('showDeploymentState', DEFAULT_SETTINGS.showDeploymentState),
    compactButtons: flag('compactButtons', DEFAULT_SETTINGS.compactButtons),
    showStatusBar: flag('showStatusBar', DEFAULT_SETTINGS.showStatusBar),
    deploySettingsFiles: flag('deploySettingsFiles', DEFAULT_SETTINGS.deploySettingsFiles),
    confirmRestore: flag('confirmRestore', DEFAULT_SETTINGS.confirmRestore),
  };
}

export function loadDesktopPreferences(): Settings {
  try {
    const saved = window.localStorage.getItem(KEY);
    if (saved !== null) {
      return { ...DEFAULT_SETTINGS, ...preferencesFrom(JSON.parse(saved)) };
    }
  } catch {
    // Unreadable preferences must not prevent the workspace from opening.
  }
  return { ...DEFAULT_SETTINGS };
}

export function saveDesktopPreferences(settings: Settings): Settings {
  const preferences = preferencesFrom(settings);
  try {
    window.localStorage.setItem(KEY, JSON.stringify(preferences));
  } catch {
    throw new Error('Desktop settings could not be saved. Your previous settings are still in effect.');
  }
  return { ...settings, ...preferences };
}
