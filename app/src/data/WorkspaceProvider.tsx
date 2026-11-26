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
  api: WorkspaceApi;
  busy: boolean;
  mutate: (action: () => Promise<WorkspaceData>) => Promise<WorkspaceData | null>;
  openFolder: (target: OpenFolderTarget, label: string) => Promise<void>;
  toasts: Toast[];
  toast: (message: string, tone?: Tone) => void;
  dismissToast: (id: number) => void;
};

const WorkspaceContext = createContext<WorkspaceContextValue | null>(null);

function applySettings(settings: Settings) {
  const root = document.documentElement;
  root.dataset.theme = settings.theme;
  root.dataset.accent = settings.accent;
  root.dataset.density = settings.density;
}

export { applySettings };

export function WorkspaceProvider({
  api,
  children,
}: {
  api: WorkspaceApi;
  children: ReactNode;
}) {
  const [data, setData] = useState<WorkspaceData | null>(null);
  const [busy, setBusy] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const nextToast = useRef(1);
  const timers = useRef<number[]>([]);

  useEffect(() => {
    let live = true;
    api
      .load()
      .then((loaded) => {
        if (live) {
          setData(loaded);
          applySettings(loaded.settings);
        }
      })
      .catch((error: unknown) => {
        if (live) {
          setToasts((current) => [
            ...current,
            {
              id: nextToast.current++,
              message: error instanceof Error ? error.message : 'Workspace could not be loaded.',
              tone: 'error',
            },
          ]);
        }
      });
    return () => {
      live = false;
    };
  }, [api]);

  useEffect(() => {
    if (data !== null) {
      applySettings(data.settings);
    }
  }, [data?.settings]);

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
    async (action: () => Promise<WorkspaceData>) => {
      setBusy(true);
      try {
        const next = await action();
        setData(next);
        return next;
      } catch (error) {
        toast(error instanceof Error ? error.message : 'The action failed.', 'error');
        return null;
      } finally {
        setBusy(false);
      }
    },
    [toast],
  );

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
    () => ({ data, api, busy, mutate, openFolder, toasts, toast, dismissToast }),
    [data, api, busy, mutate, openFolder, toasts, toast, dismissToast],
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
