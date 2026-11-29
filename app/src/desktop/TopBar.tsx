import {
  useEffect,
  useRef,
  type FormEvent,
} from 'react';

import { useWorkspace } from '../data/WorkspaceProvider';
import {
  activeProfile,
  deployedProfile,
  installationTargetAvailable,
  profileModCount,
  type WorkspaceData,
} from '../data/model';
import { Dropdown, MenuItem, MenuLabel, MenuSeparator } from '../ui/Dropdown';
import { Icon } from '../ui/Icon';
import { isModalOpen } from '../ui/Modal';
import { useInvalidOverride, fileScopeKey } from './fileConflicts';
import type { SettingsSection } from './dialogs/SettingsDialog';
import type { View } from './navigation';

export type { View } from './navigation';

export type ShellActions = {
  navigate: (view: View) => void;
  addMod: () => void;
  play: () => void;
  deploy: () => void;
  restore: () => void;
  setup: () => void;
  openSettings: (section: SettingsSection) => void;
  enableSelected: (enabled: boolean) => void;
  selectAll: () => void;
  clearSelection: () => void;
};

/** The actions the selected title serves; an absent one is not rendered. */
export type ServedActions = {
  deploy: boolean;
  play: boolean;
  saves: boolean;
  restore: boolean;
};

type Props = {
  data: WorkspaceData;
  actions: ShellActions;
  served: ServedActions;
  search: string;
  onSearch: (value: string) => void;
  selectedCount: number;
  /** A dialog owns the keyboard; no shell shortcut may act behind it. */
  blocked: boolean;
};

export function TopBar({
  data,
  actions,
  served,
  search,
  onSearch,
  selectedCount,
  blocked,
}: Props) {
  const { api, mutate, openFolder, toast } = useWorkspace();
  const searchInput = useRef<HTMLInputElement>(null);
  const installation =
    data.installations.find((entry) => entry.id === data.activeInstallationId) ??
    data.installations[0];
  const gameInstallation = data.installations.find(
    (entry) => entry.id === data.activeInstallationId,
  );
  const profile = activeProfile(data);
  const deployed = deployedProfile(data);
  const settings = data.settings;
  const compact = settings.compactButtons;
  const invalidOverride = useInvalidOverride(
    fileScopeKey(data.activeInstallationId, data.activeProfileId),
  );
  const launchBlocked = invalidOverride || !installationTargetAvailable(gameInstallation);
  const isLinux =
    typeof navigator !== 'undefined' &&
    /Linux/i.test(`${navigator.userAgent} ${navigator.platform}`);

  useEffect(() => {
    if (blocked) {
      return;
    }
    const onKey = (event: KeyboardEvent) => {
      if (isModalOpen()) {
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        searchInput.current?.focus();
        searchInput.current?.select();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [blocked]);

  function submitSearch(event: FormEvent) {
    event.preventDefault();
  }

  return (
    <header className="topbar">
      <div className="topbar__brand">Marduk</div>

      <nav className="topbar__menus" aria-label="Application menu">
        <button
          type="button"
          className="menubar__item"
          onClick={() => actions.openSettings('appearance')}
        >
          Settings
        </button>

        <Dropdown
          label="Edit"
          trigger={(props) => (
            <button type="button" className="menubar__item" {...props}>
              Edit
            </button>
          )}
        >
          {(close) => {
            const run = (action: () => void) => {
              action();
              close();
            };
            return (
              <>
                <MenuItem
                  onClick={() =>
                    run(() => void openFolder({ kind: 'library' }, 'the library folder'))
                  }
                >
                  Open library folder
                </MenuItem>
                <MenuItem
                  disabled={gameInstallation === undefined}
                  onClick={() =>
                    run(() =>
                      void openFolder(
                        {
                          kind: 'game',
                          installationId: gameInstallation?.id,
                        },
                        'the game folder',
                      ),
                    )
                  }
                >
                  Open game folder
                </MenuItem>
                <MenuSeparator />
                <MenuItem
                  onClick={() =>
                    run(() => {
                      void mutate(() => api.addMod('New mod')).then((next) => {
                        if (next !== null) {
                          toast('Created an empty mod.');
                        }
                      });
                    })
                  }
                >
                  Create empty mod
                </MenuItem>
                <MenuItem
                  onClick={() =>
                    run(() => {
                      void mutate(() => api.createSeparator()).then((next) => {
                        if (next !== null) {
                          toast('Created separator.');
                        }
                      });
                    })
                  }
                >
                  Create separator
                </MenuItem>
                {isLinux && (
                  <MenuItem
                    onClick={() =>
                      run(() =>
                        toast('Proton settings are available when a Proton build is detected.'),
                      )
                    }
                  >
                    Proton settings
                  </MenuItem>
                )}
                <MenuSeparator />
                <MenuItem
                  disabled={selectedCount === 0}
                  onClick={() => {
                    actions.enableSelected(true);
                    close();
                  }}
                >
                  Enable selected
                </MenuItem>
                <MenuItem
                  disabled={selectedCount === 0}
                  onClick={() => {
                    actions.enableSelected(false);
                    close();
                  }}
                >
                  Disable selected
                </MenuItem>
                <MenuItem
                  onClick={() => {
                    actions.selectAll();
                    close();
                  }}
                >
                  Select all mods
                </MenuItem>
                <MenuItem
                  disabled={selectedCount === 0}
                  onClick={() => {
                    actions.clearSelection();
                    close();
                  }}
                >
                  Clear selection
                </MenuItem>
              </>
            );
          }}
        </Dropdown>

        <Dropdown
          label="Tools"
          trigger={(props) => (
            <button type="button" className="menubar__item" {...props}>
              Tools
            </button>
          )}
        >
          {(close) => {
            const run = (action: () => void) => {
              action();
              close();
            };
            return (
              <>
                {served.deploy && (
                  <MenuItem disabled={invalidOverride} onClick={() => run(actions.deploy)}>
                    Deploy
                  </MenuItem>
                )}
                {served.restore && (
                  <MenuItem onClick={() => run(actions.restore)}>Restore deployment</MenuItem>
                )}
                {served.play && (
                  <MenuItem disabled={launchBlocked} onClick={() => run(actions.play)}>
                    Launch game
                  </MenuItem>
                )}
                <MenuItem
                  onClick={() =>
                    run(() => toast('Installing external tools is not wired yet.'))
                  }
                >
                  Install external tools
                </MenuItem>
                <MenuSeparator />
                <MenuItem onClick={() => run(() => actions.openSettings('advanced'))}>
                  <span className="row row--between" style={{ width: '100%' }}>
                    Diagnostics
                    <Icon name="chevron-right" size={12} />
                  </span>
                </MenuItem>
              </>
            );
          }}
        </Dropdown>

        <Dropdown
          label="Help"
          trigger={(props) => (
            <button type="button" className="menubar__item" {...props}>
              Help
            </button>
          )}
        >
          {(close) => {
            const run = (action: () => void) => {
              action();
              close();
            };
            return (
              <>
                <MenuItem onClick={() => run(() => actions.openSettings('shortcuts'))}>
                  Keyboard shortcuts
                </MenuItem>
                <MenuItem onClick={() => run(() => toast('Documentation is not bundled yet.'))}>
                  Documentation
                </MenuItem>
                <MenuItem onClick={() => run(() => toast('Report a problem from the repository.'))}>
                  Report a problem
                </MenuItem>
                <MenuItem onClick={() => run(() => actions.openSettings('about'))}>
                  About Marduk
                </MenuItem>
              </>
            );
          }}
        </Dropdown>
      </nav>

      <div className="sep sep--v topbar__rule" />

      <Dropdown
        label="Game installation"
        className="game-switch-wrap"
        trigger={(props) => (
          <button type="button" className="game-switch" aria-label="Game installation" {...props}>
            <span className="monogram">{installation?.monogram ?? '—'}</span>
            <span className="grow stack" style={{ gap: 0, minWidth: 0 }}>
              <span className="game-switch__name truncate">{installation?.label ?? 'No game'}</span>
              <span className="caption truncate">
                {installation === undefined
                  ? 'Choose a game'
                  : `${installation.source} · ${installation.version}`}
              </span>
            </span>
            <Icon name="chevron-down" size={12} />
          </button>
        )}
      >
        {(close) => (
          <>
            <MenuLabel>Installations</MenuLabel>
            {data.installations.map((entry) => (
              <button
                key={entry.id}
                type="button"
                role="menuitem"
                className="game-menu__item"
                onClick={() => {
                  void mutate(() => api.selectInstallation(entry.id));
                  actions.clearSelection();
                  close();
                }}
              >
                <span className="monogram monogram--sm">{entry.monogram}</span>
                <span className="grow stack" style={{ gap: 1, minWidth: 0 }}>
                  <span className="row" style={{ gap: 8 }}>
                    <span className="truncate">{entry.label}</span>
                    {entry.id === data.activeInstallationId && (
                      <span className="caption" style={{ color: 'var(--accent)' }}>
                        Current
                      </span>
                    )}
                  </span>
                  <span className="caption truncate">{entry.path}</span>
                </span>
              </button>
            ))}
            <MenuSeparator />
            <MenuItem onClick={actions.setup}>
              <span className="row" style={{ gap: 8 }}>
                <Icon name="plus" size={13} />
                Add installation
              </span>
            </MenuItem>
            <MenuItem
              onClick={() => {
                actions.openSettings('paths');
                close();
              }}
            >
              Manage games in Settings
            </MenuItem>
          </>
        )}
      </Dropdown>

      <Dropdown
        label="Profile"
        trigger={(props) => (
          <button
            type="button"
            className={settings.showDeploymentState ? 'profile-select profile-select--state' : 'profile-select'}
            aria-label="Active profile"
            {...props}
          >
            <span className="grow stack" style={{ gap: 0, minWidth: 0, textAlign: 'left' }}>
              <span className="truncate">{profile?.name ?? 'No profile'}</span>
              {settings.showDeploymentState && (
                <span className={deployed === undefined ? 'caption' : 'caption deploy-caption'}>
                  {deployed === undefined ? 'Not deployed' : `Deployed · ${deployed.name}`}
                </span>
              )}
            </span>
            <Icon name="chevron-down" size={12} />
          </button>
        )}
      >
        {(close) => (
          <>
            <MenuLabel>Profiles</MenuLabel>
            {data.profiles.map((entry) => (
              <button
                key={entry.id}
                type="button"
                role="menuitem"
                className="menu-item"
                onClick={() => {
                  void mutate(() => api.selectProfile(entry.id));
                  actions.clearSelection();
                  close();
                }}
              >
                <span>{entry.name}</span>
                <span className="caption">
                  {entry.id === data.activeProfileId ? 'Active' : `${profileModCount(entry)} mods`}
                </span>
              </button>
            ))}
            <MenuSeparator />
            <MenuItem
              onClick={() => {
                actions.navigate('profiles');
                close();
              }}
            >
              Manage profiles
            </MenuItem>
          </>
        )}
      </Dropdown>

      <form className="search" role="search" onSubmit={submitSearch}>
        <Icon name="search" size={13} style={{ color: 'var(--faint)', flex: 'none' }} />
        <input
          ref={searchInput}
          value={search}
          onChange={(event) => onSearch(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Escape') {
              onSearch('');
              event.currentTarget.blur();
            }
          }}
          placeholder="Search"
          aria-label="Search mods"
        />
        {search === '' ? (
          <kbd>Ctrl K</kbd>
        ) : (
          <button
            type="button"
            className="close"
            aria-label="Clear search"
            onClick={() => onSearch('')}
          >
            <Icon name="close" size={11} />
          </button>
        )}
      </form>

      <div className="topbar__actions">
        <Dropdown
          label="Add mod"
          align="right"
          trigger={(props) => (
            <button
              type="button"
              className={compact ? 'btn btn--icon' : 'btn'}
              aria-label={compact ? 'Add mod' : undefined}
              {...props}
            >
              {compact ? <Icon name="plus" size={13} /> : 'Add mod'}
            </button>
          )}
        >
          {(close) => {
            const go = (action: () => void) => {
              action();
              close();
            };
            return (
              <>
                <MenuItem onClick={() => go(actions.addMod)}>Import archive</MenuItem>
                <MenuItem onClick={() => go(() => actions.navigate('browse'))}>Browse mods</MenuItem>
                <MenuItem onClick={() => go(() => actions.navigate('collections'))}>
                  Install collection
                </MenuItem>
              </>
            );
          }}
        </Dropdown>

        <button
          type="button"
          className={compact ? 'btn btn--ghost btn--icon' : 'btn btn--ghost'}
          aria-label={compact ? 'Downloads' : undefined}
          onClick={() => actions.navigate('downloads')}
        >
          {compact ? <Icon name="download" size={13} /> : 'Downloads'}
        </button>

        {served.saves && (
          <button
            type="button"
            className={compact ? 'btn btn--ghost btn--icon' : 'btn btn--ghost'}
            aria-label={compact ? 'Saves' : undefined}
            onClick={() => actions.navigate('saves')}
          >
            {compact ? <Icon name="folder" size={13} /> : 'Saves'}
          </button>
        )}

        {settings.showPlay && served.play && (
          <button
            type="button"
            className="btn btn--primary"
            aria-label={compact ? 'Play' : undefined}
            disabled={launchBlocked}
            onClick={actions.play}
          >
            {compact ? <Icon name="play" size={11} /> : 'Play'}
          </button>
        )}
      </div>

    </header>
  );
}
