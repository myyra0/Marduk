import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';

import type { WorkspaceApi } from '../data/api';
import { WorkspaceProvider, useWorkspace } from '../data/WorkspaceProvider';
import { deriveActionState } from '../data/actionState';
import {
  activeProfile,
  gameCapability,
  installationTargetAvailable,
  modRows,
} from '../data/model';
import type { ConfigProjectReview, ExternalLaunchReview, GameCapabilities } from '../transport/wire';
import type { ArchiveDrop } from '../transport/client';
import { Toasts } from '../ui/Feedback';
import { isModalOpen } from '../ui/Modal';
import { TopBar, type ServedActions, type ShellActions } from './TopBar';
import { fileScopeKey, useInvalidOverride } from './fileConflicts';
import { Workspace } from './Workspace';
import { AddModDialog, type ImportDrop } from './dialogs/AddModDialog';
import { ContextMenu } from './dialogs/ContextMenu';
import { DeployReview } from './dialogs/DeployReview';
import { GameLaunchReview } from './dialogs/GameLaunchReview';
import { ModInfoDialog } from './dialogs/ModInfoDialog';
import { gameConfigRefusal } from './dialogs/gameConfigErrors';
import { ReconfigureDialog } from './dialogs/ReconfigureDialog';
import { RestoreDialog } from './dialogs/SimpleDialogs';
import {
  SettingsDialog,
  type SettingsSection,
} from './dialogs/SettingsDialog';
import type { DetailTab, DialogKind, View } from './navigation';
import { visibleDetailTabs } from './navigation';
import { BrowseScreen } from './screens/BrowseScreen';
import { CollectionsScreen } from './screens/CollectionsScreen';
import { DownloadsScreen } from './screens/DownloadsScreen';
import { OnboardingScreen } from './screens/OnboardingScreen';
import { OverwriteScreen } from './screens/OverwriteScreen';
import { ProfilesScreen } from './screens/ProfilesScreen';
import { RecoveryScreen } from './screens/RecoveryScreen';
import { SavesScreen } from './screens/SavesScreen';

type ContextState = { id: string; x: number; y: number } | null;

const TAB_KINDS: Partial<Record<DetailTab, string>> = {
  plugins: 'plugin lists',
  archives: 'archives',
  saves: 'saves',
};

/** A refused keyboard route names the action and why the title does not serve it. */
function tabRefusal(tab: DetailTab, title: string | undefined): string {
  const kind = TAB_KINDS[tab] ?? tab;
  return title === undefined
    ? `This installation declares no ${kind}; ${kind} are not available.`
    : `${title}: ${kind} are not supported for this title.`;
}

function deployRefusal(title: string | undefined, kind: GameCapabilities['deploy']): string {
  if (title === undefined) {
    return 'File deploy is not available for this installation; nothing was changed.';
  }
  return kind === 'config'
    ? `File deploy is not supported for ${title}; Play writes its config instead.`
    : `File deploy is not supported for ${title}; nothing was changed.`;
}

function restoreRefusal(title: string | undefined): string {
  return title === undefined
    ? 'Restore is not available for this installation; no deployment is recorded.'
    : `Restore is not available for ${title}; no deployment is recorded.`;
}

export function DesktopApp({ api }: { api: WorkspaceApi }) {
  return (
    <WorkspaceProvider api={api}>
      <DesktopShell />
    </WorkspaceProvider>
  );
}

function DesktopShell() {
  const { data, loadError, api, busy, mutate, toast, toasts, dismissToast } = useWorkspace();
  const [view, setView] = useState<View>('workspace');
  const [tab, setTab] = useState<DetailTab>('conflicts');
  const [dialog, setDialog] = useState<DialogKind>('none');
  const [archiveDrop, setArchiveDrop] = useState<ImportDrop>();
  const [settingsSection, setSettingsSection] = useState<SettingsSection | null>(null);
  const [reconfigureId, setReconfigureId] = useState<string | null>(null);
  const [search, setSearch] = useState('');
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [context, setContext] = useState<ContextState>(null);
  const [infoId, setInfoId] = useState<string | null>(null);
  const [paneVisible, setPaneVisible] = useState(true);
  const [games, setGames] = useState<GameCapabilities[] | null>(null);
  const [catalogueFailed, setCatalogueFailed] = useState(false);
  const [playReview, setPlayReview] = useState<{
    project: ConfigProjectReview;
    launch: ExternalLaunchReview;
  } | null>(null);
  const scopeGeneration = useRef(0);
  const scopeKey = useRef<string | null>(null);
  const programRemembered = useRef(false);
  const initializedProfile = useRef<string | null>(null);
  // Any open sheet owns the keyboard and focus; the shell behind it is inert.
  const modalOpen =
    dialog !== 'none' ||
    settingsSection !== null ||
    playReview !== null ||
    reconfigureId !== null;

  useEffect(() => {
    let live = true;
    api
      .games()
      .then((catalogue) => {
        if (live) setGames(catalogue);
      })
      .catch(() => {
        if (live) {
          setGames([]);
          setCatalogueFailed(true);
        }
      });
    return () => {
      live = false;
    };
  }, [api]);

  const profile = data === null ? undefined : activeProfile(data);
  const rows = useMemo(() => (data === null ? [] : modRows(data)), [data]);
  // The block outlives the detail pane, so Deploy and Play check it here too,
  // not only through the disabled controls.
  const invalidOverride = useInvalidOverride(
    data === null ? '' : fileScopeKey(data.activeInstallationId, data.activeProfileId),
  );

  // One capability read drives every detail, menu and keyboard route below.
  const installation =
    data?.installations.find((entry) => entry.id === data.activeInstallationId) ??
    data?.installations[0];
  const capability = gameCapability(games, installation?.gameKey);
  const actionState = useMemo(
    () =>
      capability === undefined
        ? null
        : deriveActionState(capability, installation?.targetAvailability ?? { available: true }),
    [capability, installation?.targetAvailability],
  );
  const tabs = useMemo(() => visibleDetailTabs(actionState), [actionState]);
  const savesServed = actionState?.saves != null;
  // A recorded active deployment is the only thing Restore can undo; the
  // capability alone does not prove one exists.
  const restoreServed = data?.lastDeployedAt != null;
  // A pane the current title does not serve is closed during render, so a
  // switch can never leave the previous title's pane selected.
  const activeTab = tabs.some((entry) => entry.id === tab) ? tab : 'conflicts';

  useEffect(() => {
    if (activeTab !== tab) {
      setTab(activeTab);
    }
  }, [activeTab, tab]);

  // The toolbar Saves screen outlives the detail pane; leave it when the
  // selected title stops serving saves so it cannot keep reading old scopes.
  useEffect(() => {
    if (view === 'saves' && !savesServed) {
      setView('workspace');
    }
  }, [savesServed, view]);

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

  // A profile or installation change invalidates every pending launch review.
  // Round-tripping A → B → A must still invalidate, so a generation counter is
  // used instead of comparing the current scope only.
  useEffect(() => {
    if (data === null) {
      return;
    }
    const next = `${data.activeInstallationId}:${data.activeProfileId}`;
    if (scopeKey.current === next) {
      return;
    }
    const first = scopeKey.current === null;
    scopeKey.current = next;
    if (!first) {
      scopeGeneration.current += 1;
      setPlayReview(null);
      if (dialog === 'add-mod') {
        if (archiveDrop !== undefined) {
          void api.cancelArchiveDrop?.(archiveDrop.batchId).catch(() => {});
        }
        setArchiveDrop(undefined);
        setDialog('none');
      }
    }
  }, [api, archiveDrop, data, dialog]);

  const onArchiveDrop = useEffectEvent(({ batchId, x, y }: ArchiveDrop) => {
    const hit = document.elementFromPoint(x, y);
    if (busy || modalOpen || view !== 'workspace' || data?.activeProfileId == null ||
        !hit?.closest('[data-archive-drop-surface]')) {
      void api.cancelArchiveDrop?.(batchId).catch(() => {});
      return;
    }
    const beforeMemberId = search.trim() === ''
      ? hit.closest<HTMLElement>('[data-archive-before]')?.dataset.archiveBefore
      : undefined;
    setArchiveDrop({ batchId, beforeMemberId });
    setDialog('add-mod');
  });

  useEffect(() => {
    if (api.watchArchiveDrop === undefined) return;
    let live = true;
    let stop: (() => void) | undefined;
    void api.watchArchiveDrop((event) => {
      if (live) onArchiveDrop(event);
    }).then((unsubscribe) => {
      if (live) stop = unsubscribe;
      else unsubscribe();
    }).catch(() => {
      if (live) toast('Native archive drop could not be enabled.', 'error');
    });
    return () => {
      live = false;
      stop?.();
    };
  }, [api, toast]);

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

  const reviewExternalLaunch = useCallback(
    async (installationId: string, profileId: string) => {
      const readStatus = api.gameConfigStatus;
      const pickProgram = api.pickExternalProgram;
      const previewProject = api.configProjectPreview;
      const previewLaunch = api.externalLaunchPreview;
      if (pickProgram === undefined || previewProject === undefined || previewLaunch === undefined) {
        toast('Launching this game is not available in this window; nothing was started.', 'error');
        return;
      }
      const generation = scopeGeneration.current;
      try {
        const status = readStatus === undefined ? null : await readStatus();
        const remembered = programRemembered.current || status?.programLabel != null;
        if (remembered) {
          programRemembered.current = true;
        }
        let programId: string | undefined;
        if (!remembered) {
          const selection = await pickProgram();
          if (generation !== scopeGeneration.current) {
            return;
          }
          if (selection === null) {
            return;
          }
          programId = selection.selectionId;
        }
        const project = await previewProject(installationId, profileId);
        if (generation !== scopeGeneration.current) {
          return;
        }
        const launch = await previewLaunch(installationId, programId);
        if (generation !== scopeGeneration.current) {
          return;
        }
        // The reviewed program is remembered in Rust; keep the session flag so
        // the next Play press skips the picker even before status catches up.
        programRemembered.current = true;
        setPlayReview({ project, launch });
      } catch (error) {
        if (generation !== scopeGeneration.current) {
          return;
        }
        // A replaced or missing program is cleared in Rust; ask again next time.
        programRemembered.current = false;
        toast(gameConfigRefusal(error, 'review the launch'), 'error');
      }
    },
    [api, toast],
  );

  const play = useCallback(() => {
    if (invalidOverride) {
      return;
    }
    if (profile === undefined) {
      toast('No active profile is selected.', 'error');
      return;
    }
    const installation = data?.installations.find(
      (entry) => entry.id === data.activeInstallationId,
    );
    if (installation === undefined) {
      toast('No game installation is selected.', 'error');
      return;
    }
    if (!installationTargetAvailable(installation)) {
      return;
    }
    if (games === null) {
      toast('The game catalogue is still loading; nothing was started.', 'error');
      return;
    }
    if (catalogueFailed) {
      toast('The game catalogue could not be read; nothing was started.', 'error');
      return;
    }
    const capability = gameCapability(games, installation.gameKey);
    if (capability === undefined) {
      toast(
        'This installation is not in the game catalogue; nothing was started.',
        'error',
      );
      return;
    }
    if (capability.launch === 'external_program') {
      void reviewExternalLaunch(installation.id, profile.id);
      return;
    }
    if (capability.launch !== 'in_root') {
      toast(`Starting ${capability.displayName} is not supported; nothing was started.`, 'error');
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
  }, [
    api,
    catalogueFailed,
    data,
    games,
    invalidOverride,
    mutate,
    profile,
    reviewExternalLaunch,
    toast,
  ]);

  const deploy = useCallback(() => {
    if (invalidOverride) {
      return;
    }
    if (games === null) {
      toast('The game catalogue is still loading; nothing was changed.', 'error');
      return;
    }
    if (catalogueFailed) {
      toast('The game catalogue could not be read; nothing was changed.', 'error');
      return;
    }
    const current =
      data?.installations.find((entry) => entry.id === data.activeInstallationId) ??
      data?.installations[0];
    const deployed = gameCapability(games, current?.gameKey);
    if (deployed === undefined) {
      toast('This installation is not in the game catalogue; nothing was changed.', 'error');
      return;
    }
    if (deployed.deploy !== 'files') {
      toast(deployRefusal(deployed.displayName, deployed.deploy), 'error');
      return;
    }
    setDialog('deploy');
  }, [catalogueFailed, data, games, invalidOverride, toast]);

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
      deploy,
      restore,
      setup: () => navigate('onboarding'),
      openSettings,
      enableSelected: (enabled) => setSelectedEnabled(enabled),
      selectAll: () => setSelectedIds(rows.map((row) => row.mod.id)),
      clearSelection: () => setSelectedIds([]),
    }),
    [deploy, invalidOverride, navigate, openSettings, play, restore, rows, selectedIds, setSelectedEnabled],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (modalOpen || isModalOpen()) {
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
          if (!restoreServed) {
            toast(restoreRefusal(capability?.displayName), 'error');
            return;
          }
          restore();
        } else {
          deploy();
        }
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'l') {
        event.preventDefault();
        play();
      } else if (event.altKey && event.key === 'Enter') {
        event.preventDefault();
        const id = selectedIds[0];
        if (id !== undefined) {
          openInfo(id);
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
          if (!tabs.some((entry) => entry.id === next)) {
            toast(tabRefusal(next, capability?.displayName), 'error');
            return;
          }
          setView('workspace');
          setTab(next);
          setPaneVisible(true);
        }
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [
    capability?.displayName,
    deploy,
    modalOpen,
    openInfo,
    play,
    restore,
    restoreServed,
    selectedIds,
    tabs,
    toast,
  ]);

  if (data === null || games === null) {
    return (
      <div className="loading">
        <span className="brand-mark">M</span>
        {loadError === null ? (
          <p className="caption">Loading workspace…</p>
        ) : (
          <p className="callout" role="alert">{loadError}</p>
        )}
      </div>
    );
  }

  if (view === 'onboarding') {
    return (
      <OnboardingScreen
        data={data}
        catalogueFailed={catalogueFailed}
        games={games}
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

  const served: ServedActions = {
    deploy: capability?.deploy === 'files',
    play: actionState?.play != null,
    saves: savesServed,
    restore: restoreServed,
  };
  return (
    <div className="app">
      <div className="app__shell" inert={modalOpen}>
        <TopBar
          data={data}
          actions={actions}
          served={served}
          search={search}
          onSearch={(value) => {
            setSearch(value);
            if (value !== '' && view !== 'workspace') {
              setView('workspace');
            }
          }}
          selectedCount={selectedIds.length}
          blocked={modalOpen}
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
                  tabs={tabs}
                  tab={activeTab}
                  onTab={setTab}
                  onToggle={toggle}
                  onReorder={reorder}
                  onOpenInfo={openInfo}
                  onOpenOverwrite={() => navigate('overwrite')}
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
              {view === 'saves' && savesServed && <SavesScreen data={data} />}
              {view === 'overwrite' && (
                <OverwriteScreen
                  key={`${data.activeInstallationId}/${data.activeProfileId}`}
                  data={data}
                  onNavigate={navigate}
                />
              )}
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
      </div>

      {settingsSection !== null && (
        <SettingsDialog
          key={settingsSection}
          data={data}
          games={games}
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
      {dialog === 'add-mod' && <AddModDialog drop={archiveDrop} onClose={() => {
        setArchiveDrop(undefined);
        setDialog('none');
      }} />}
      {playReview !== null && (
        <GameLaunchReview
          project={playReview.project}
          launch={playReview.launch}
          onClose={() => setPlayReview(null)}
        />
      )}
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
