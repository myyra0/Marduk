import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import type { WorkspaceApi } from './api';
import type { Settings, WorkspaceData } from './model';
import type { OpenFolderTarget } from '../transport/wire';

type Tone = 'info' | 'error';

export type Toast = {
  id: number;
  message: string;
  tone: Tone;
};

type WorkspaceContextValue = {
  data: WorkspaceData | null;
  loadError: string | null;
  api: WorkspaceApi;
  busy: boolean;
  setSettingsPreview: (settings: Settings | null) => void;
  mutate: (
    action: () => Promise<WorkspaceData>,
    onError?: (message: string) => void,
  ) => Promise<WorkspaceData | null>;
  openFolder: (target: OpenFolderTarget, label: string) => Promise<void>;
  toasts: Toast[];
  toast: (message: string, tone?: Tone) => void;
  dismissToast: (id: number) => void;
};

const WorkspaceContext = createContext<WorkspaceContextValue | null>(null);

export function WorkspaceProvider({
  api,
  children,
}: {
  api: WorkspaceApi;
  children: ReactNode;
}) {
  const [data, setData] = useState<WorkspaceData | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [settingsPreview, setSettingsPreview] = useState<Settings | null>(null);
  const [busy, setBusy] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const nextToast = useRef(1);
  const timers = useRef<number[]>([]);

  useEffect(() => {
    let live = true;
    setLoadError(null);
    api
      .load()
      .then((loaded) => {
        if (live) {
          setData(loaded);
        }
      })
      .catch((error: unknown) => {
        if (live) {
          setLoadError(error instanceof Error ? error.message : 'Workspace could not be loaded.');
        }
      });
    return () => {
      live = false;
    };
  }, [api]);

  const appearance = settingsPreview ?? data?.settings;
  useEffect(() => {
    if (appearance !== undefined) {
      const root = document.documentElement;
      root.dataset.theme = appearance.theme;
      root.dataset.accent = appearance.accent;
      root.dataset.density = appearance.density;
      root.style.zoom = `${appearance.interfaceScale}%`;
    }
  }, [appearance]);

  useEffect(
    () => () => {
      for (const timer of timers.current) {
        window.clearTimeout(timer);
      }
    },
    [],
  );

  const dismissToast = useCallback((id: number) => {
    setToasts((current) => current.filter((toast) => toast.id !== id));
  }, []);

  const toast = useCallback(
    (message: string, tone: Tone = 'info') => {
      const id = nextToast.current++;
      setToasts((current) => [...current, { id, message, tone }]);
      timers.current.push(window.setTimeout(() => dismissToast(id), 4200));
    },
    [dismissToast],
  );

  const mutate = useCallback(
    async (action: () => Promise<WorkspaceData>, onError?: (message: string) => void) => {
      setBusy(true);
      try {
        const next = await action();
        setData(next);
        return next;
      } catch (error) {
        const message = error instanceof Error ? error.message : 'The action failed.';
        if (onError === undefined) {
          toast(message, 'error');
        } else {
          onError(message);
        }
        return null;
      } finally {
        setBusy(false);
      }
    },
    [toast],
  );

  const launches = data?.unresolvedLaunches;
  useEffect(() => {
    const cleanupLaunch = api.launchCleanup;
    if (cleanupLaunch === undefined || busy || launches === undefined) {
      return;
    }
    const active = launches.filter(({ launch, cleanup }) =>
      launch === 'running' || (launch === 'exited' && cleanup === 'pending'));
    if (active.length === 0) {
      return;
    }
    let stopped = false;
    let timer: number | undefined;
    async function check(cleanup: NonNullable<WorkspaceApi['launchCleanup']>) {
      try {
        const records = await Promise.all(active.map(({ launchId }) => cleanup(launchId)));
        if (stopped) {
          return;
        }
        if (records.some(({ launch, cleanup }) =>
          launch.state !== 'running' && cleanup.reason !== 'live_child')) {
          if (records.some(({ launch }) => launch.state === 'capture_failed')) {
            toast('Overwrite capture failed. The launch files were kept for cleanup.', 'error');
          }
          await mutate(() => api.load());
        } else {
          timer = window.setTimeout(() => void check(cleanup), 1500);
        }
      } catch (error) {
        if (!stopped) {
          toast(error instanceof Error ? error.message : 'Launch cleanup could not be checked.', 'error');
        }
      }
    }
    timer = window.setTimeout(() => void check(cleanupLaunch), 1500);
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [api, busy, launches, mutate, toast]);

  const openFolder = useCallback(
    async (target: OpenFolderTarget, label: string) => {
      try {
        await api.openFolder(target);
        toast(`Opened ${label}.`);
      } catch (error) {
        toast(
          error instanceof Error ? error.message : 'The folder could not be opened.',
          'error',
        );
      }
    },
    [api, toast],
  );

  const value = useMemo(
    () => ({ data, loadError, api, busy, setSettingsPreview, mutate, openFolder, toasts, toast, dismissToast }),
    [data, loadError, api, busy, mutate, openFolder, toasts, toast, dismissToast],
  );

  return <WorkspaceContext.Provider value={value}>{children}</WorkspaceContext.Provider>;
}

export function useWorkspace(): WorkspaceContextValue {
  const value = useContext(WorkspaceContext);
  if (value === null) {
    throw new Error('useWorkspace must be used inside WorkspaceProvider.');
  }
  return value;
}
