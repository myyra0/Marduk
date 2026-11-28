import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import type { WorkspaceApi } from '../data/api';
import { WorkspaceProvider, useWorkspace } from '../data/WorkspaceProvider';
import { activeProfile, modRows } from '../data/model';
import { Toasts } from '../ui/Feedback';
import { TopBar, type ShellActions } from './TopBar';
import { fileScopeKey, useInvalidOverride } from './fileConflicts';
import { Workspace } from './Workspace';
import { AddModDialog } from './dialogs/AddModDialog';
import { ContextMenu } from './dialogs/ContextMenu';
import { DeployReview } from './dialogs/DeployReview';
import { ModInfoDialog } from './dialogs/ModInfoDialog';
import { ReconfigureDialog } from './dialogs/ReconfigureDialog';
import { RestoreDialog } from './dialogs/SimpleDialogs';
import {
  SettingsDialog,
  type SettingsSection,
} from './dialogs/SettingsDialog';
import type { DetailTab, DialogKind, View } from './navigation';
import { BrowseScreen } from './screens/BrowseScreen';
import { CollectionsScreen } from './screens/CollectionsScreen';
import { DownloadsScreen } from './screens/DownloadsScreen';
import { OnboardingScreen } from './screens/OnboardingScreen';
import { OverwriteScreen } from './screens/OverwriteScreen';
import { ProfilesScreen } from './screens/ProfilesScreen';
import { RecoveryScreen } from './screens/RecoveryScreen';
import { SavesScreen } from './screens/SavesScreen';

type ContextState = { id: string; x: number; y: number } | null;

export function DesktopApp({ api }: { api: WorkspaceApi }) {
  return (
    <WorkspaceProvider api={api}>
      <DesktopShell />
    </WorkspaceProvider>
  );
}

function DesktopShell() {
  const { data, api, mutate, toast, toasts, dismissToast } = useWorkspace();
  const [view, setView] = useState<View>('workspace');
  const [tab, setTab] = useState<DetailTab>('conflicts');
  const [dialog, setDialog] = useState<DialogKind>('none');
  const [settingsSection, setSettingsSection] = useState<SettingsSection | null>(null);
  const [reconfigureId, setReconfigureId] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [context, setContext] = useState<ContextState>(null);
  const [infoId, setInfoId] = useState<string | null>(null);
  const [paneVisible, setPaneVisible] = useState(true);
  const initializedProfile = useRef<string | null>(null);

  const profile = data === null ? undefined : activeProfile(data);
  const rows = useMemo(() => (data === null ? [] : modRows(data)), [data]);
  // The block outlives the detail pane, so Deploy and Play check it here too,
  // not only through the disabled controls.
  const invalidOverride = useInvalidOverride(
    data === null ? '' : fileScopeKey(data.activeInstallationId, data.activeProfileId),
  );

  useEffect(() => {
    setSelectedIds((current) => current.filter((id) => rows.some((row) => row.mod.id === id)));
  }, [rows]);

  // Land on a mod with something to inspect so the detail panel is useful.
  useEffect(() => {
    if (data === null || initializedProfile.current === data.activeProfileId) {
      return;
    }
    initializedProfile.current = data.activeProfileId;
    const available = modRows(data);
    const first =
      available.find((row) => row.wins.length > 0 && row.loses.length > 0) ??
      available.find((row) => row.mod.missingMaster !== null) ??
      available.find((row) => row.wins.length > 0 || row.loses.length > 0) ??
      available[0];
    setSelectedIds(first === undefined ? [] : [first.mod.id]);
  }, [data]);

  useEffect(() => {
    if (data === null) {
      return;
    }
    document.documentElement.style.zoom = `${data.settings.interfaceScale}%`;
  }, [data]);

  const setSelectedEnabled = useCallback(
    (enabled: boolean) => {
      if (selectedIds.length === 0) {
        return;
      }
      void mutate(() => api.updateMods(selectedIds, { enabled }));
    },
    [api, mutate, selectedIds],
  );

  const toggle = useCallback(
    (id: string) => {
      const row = rows.find((entry) => entry.mod.id === id);
      if (row !== undefined) {
        void mutate(() => api.updateMods([id], { enabled: !row.enabled }));
      }
    },
    [api, mutate, rows],
  );

  const reorder = useCallback(
    (orderedEntryIds: string[]) => {
      if (profile !== undefined) {
        void mutate(() => api.reorderEntries(profile.id, orderedEntryIds));
      }
    },
    [api, mutate, profile],
  );

  const openInfo = useCallback((id: string) => {
    setInfoId(id);
    setDialog('info');
  }, []);

  const openMod = useCallback(
    (id: string) => {
      const row = rows.find((entry) => entry.mod.id === id);
      if (row?.pinned && row.mod.name === 'Overwrite') {
        setView('overwrite');
        return;
      }
      openInfo(id);
    },
    [openInfo, rows],
  );

  const navigate = useCallback((next: View) => {
    setView(next);
    setContext(null);
    setDialog('none');
    setSettingsSection(null);
    setReconfigureId(null);
  }, []);

  const openSettings = useCallback((section: SettingsSection) => {
    setSettingsSection(section);
    setContext(null);
  }, []);

  const play = useCallback(() => {
    if (invalidOverride) {
      return;
    }
    if (profile === undefined) {
      toast('No active profile is selected.', 'error');
      return;
    }
    if (data?.managedMode != null) {
      void mutate(() => api.launch()).then((next) => {
        if (next !== null) {
          toast(`Starting ${profile.name}.`);
        }
      });
      return;
    }
    if (profile.deployedAt === null) {
      toast(`Deploy ${profile.name} before launching.`, 'error');
      return;
    }
    toast(`Prepared a launch for ${profile.name}. Managed launch is unavailable on this platform.`);
  }, [api, data?.managedMode, invalidOverride, mutate, profile, toast]);

  const restore = useCallback(() => {
    if (data !== null && !data.settings.confirmRestore) {
      void mutate(() => api.restore()).then((next) => {
        if (next !== null) {
          toast('Restored the game folder.');
        }
      });
      return;
    }
    setDialog('restore');
  }, [api, data, mutate, toast]);

  const actions = useMemo<ShellActions>(
    () => ({
      navigate,
      addMod: () => setDialog('add-mod'),
      play,
      deploy: () => {
        if (!invalidOverride) {
          setDialog('deploy');
        }
      },
      restore,
      setup: () => navigate('onboarding'),
      openSettings,
      enableSelected: (enabled) => setSelectedEnabled(enabled),
      selectAll: () => setSelectedIds(rows.map((row) => row.mod.id)),
      clearSelection: () => setSelectedIds([]),
    }),
    [invalidOverride, navigate, openSettings, play, restore, rows, selectedIds, setSelectedEnabled],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (dialog !== 'none' || settingsSection !== null) {
        return;
      }
      const target = event.target as HTMLElement;
      if (target.closest('input, textarea, select, [contenteditable="true"]') !== null) {
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'i') {
        event.preventDefault();
        setDialog('add-mod');
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'd') {
        event.preventDefault();
        if (event.shiftKey) {
          restore();
        } else if (!invalidOverride) {
          setDialog('deploy');
        }
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'l') {
        event.preventDefault();
        play();
      } else if (event.altKey && event.key === 'Enter') {
        event.preventDefault();
        const id = selectedIds[0];
        if (id !== undefined) {
          openMod(id);
        }
      } else if (event.key === 'F4') {
        event.preventDefault();
        setPaneVisible((value) => !value);
      } else if (event.key === '?') {
        event.preventDefault();
        setSettingsSection('shortcuts');
      } else if ((event.ctrlKey || event.metaKey) && event.key === ',') {
        event.preventDefault();
        setSettingsSection('appearance');
      } else if ((event.ctrlKey || event.metaKey) && /^[1-6]$/.test(event.key)) {
        const next = (['plugins', 'conflicts', 'data', 'archives', 'saves', 'tools'] as DetailTab[])[
          Number(event.key) - 1
        ];
        if (next !== undefined) {
          event.preventDefault();
          setView('workspace');
          setTab(next);
          setPaneVisible(true);
        }
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [dialog, invalidOverride, openMod, play, restore, selectedIds, settingsSection]);

  if (data === null) {
    return (
      <div className="loading">
        <span className="brand-mark">M</span>
        <p className="caption">Loading workspace…</p>
      </div>
    );
  }

  if (view === 'onboarding') {
    return (
      <OnboardingScreen
        data={data}
        onClose={() => setView('workspace')}
        onFinished={() => setView('workspace')}
      />
    );
  }

  if (data.pendingRecovery !== null) {
    return (
      <RecoveryScreen
        recovery={data.pendingRecovery}
        preview={false}
        onRetry={() => {
          void mutate(() => api.recover());
        }}
      />
    );
  }

  const installation =
    data.installations.find((entry) => entry.id === data.activeInstallationId) ??
    data.installations[0];
  return (
    <div className="app">
      <TopBar
        data={data}
        actions={actions}
        search={search}
        onSearch={(value) => {
          setSearch(value);
          if (value !== '' && view !== 'workspace') {
            setView('workspace');
          }
        }}
        selectedCount={selectedIds.length}
      />

      <div className="app__body">
        <>
            {view === 'workspace' && (
              <Workspace
                data={data}
                search={search}
                onClearSearch={() => setSearch('')}
                selectedIds={selectedIds}
                onSelectionChange={setSelectedIds}
                tab={tab}
                onTab={setTab}
                onToggle={toggle}
                onReorder={reorder}
                onOpenInfo={openMod}
                onContextMenu={(id, x, y) => setContext({ id, x, y })}
                setSelectedEnabled={setSelectedEnabled}
                showDetail={paneVisible}
              />
            )}
            {view === 'downloads' && (
              <DownloadsScreen
                data={data}
                onNavigate={navigate}
                onAddMod={() => setDialog('add-mod')}
              />
            )}
            {view === 'browse' && <BrowseScreen data={data} />}
            {view === 'collections' && <CollectionsScreen data={data} />}
            {view === 'profiles' && <ProfilesScreen data={data} />}
            {view === 'saves' && <SavesScreen data={data} />}
            {view === 'overwrite' && <OverwriteScreen data={data} onNavigate={navigate} />}
        </>
      </div>

      {data.settings.showStatusBar && (
        <footer className="statusbar">
          <span className="truncate">
            {installation?.label ?? 'No installation'},{' '}
            <span className="mono">{installation?.path ?? '—'}</span>
          </span>
        </footer>
      )}

      {settingsSection !== null && (
        <SettingsDialog
          key={settingsSection}
          data={data}
          initialSection={settingsSection}
          onClose={() => setSettingsSection(null)}
          onSetup={() => {
            setSettingsSection(null);
            navigate('onboarding');
          }}
          onReconfigure={(installationId) => {
            setSettingsSection(null);
            setReconfigureId(installationId);
          }}
        />
      )}

      {reconfigureId !== null &&
        (() => {
          const installation = data.installations.find((entry) => entry.id === reconfigureId);
          return installation === undefined ? null : (
            <ReconfigureDialog
              key={installation.id}
              installation={installation}
              onClose={() => setReconfigureId(null)}
            />
          );
        })()}

      {dialog === 'deploy' && (
        <DeployReview
          data={data}
          onClose={() => setDialog('none')}
          onDeployed={() => setDialog('none')}
        />
      )}
      {dialog === 'restore' && (
        <RestoreDialog
          data={data}
          onClose={() => setDialog('none')}
          onRestored={() => setDialog('none')}
        />
      )}
      {dialog === 'add-mod' && <AddModDialog onClose={() => setDialog('none')} />}
      {dialog === 'info' && infoId !== null && (
        <ModInfoDialog
          key={infoId}
          data={data}
          modId={infoId}
          onClose={() => {
            setDialog('none');
            setInfoId(null);
          }}
        />
      )}
      {context !== null && (
        <ContextMenu
          data={data}
          modId={context.id}
          x={context.x}
          y={context.y}
          onClose={() => setContext(null)}
          onInfo={() => openInfo(context.id)}
          onConflicts={() => {
            setView('workspace');
            setPaneVisible(true);
            setTab('conflicts');
          }}
        />
      )}

      <Toasts toasts={toasts} onDismiss={dismissToast} />
    </div>
  );
}
