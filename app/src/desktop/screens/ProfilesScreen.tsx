import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  profileModCount,
  resolvedConflictsFor,
  type WorkspaceData,
} from '../../data/model';
import { Modal } from '../../ui/Modal';

export function ProfilesScreen({ data }: { data: WorkspaceData }) {
  const { api, mutate, openFolder, toast } = useWorkspace();
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const profile = activeProfile(data);
  const profileConflicts = profile === undefined ? [] : resolvedConflictsFor(data, profile);
  const conflictCount = profileConflicts.length;
  const conflictModCount = new Set(profileConflicts.flatMap((file) => file.candidates)).size;
  const fileCount =
    profile?.entries.reduce((sum, entry) => {
      if (entry.kind !== 'mod') {
        return sum;
      }
      const mod = data.library.find((candidate) => candidate.id === entry.modId);
      return sum + (mod?.files.length ?? 0);
    }, 0) ?? 0;

  async function create() {
    if (name.trim() === '') {
      return;
    }
    const next = await mutate(() => api.createProfile(name));
    if (next !== null) {
      toast(`Created ${name.trim()}.`);
      setName('');
      setCreating(false);
    }
  }

  async function clone() {
    if (profile === undefined) {
      return;
    }
    const next = await mutate(() => api.createProfile(`${profile.name} copy`, profile.id));
    if (next !== null) {
      toast(`Cloned ${profile.name}.`);
    }
  }

  async function remove() {
    if (profile === undefined) {
      return;
    }
    if (profile.deployedAt !== null) {
      toast('Restore this profile before deleting it.', 'error');
      return;
    }
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    const next = await mutate(() => api.deleteProfile(profile.id));
    if (next !== null) {
      toast(`Deleted ${profile.name}.`);
      setConfirmDelete(false);
    }
  }

  return (
    <main className="screen">
      <div className="screen__head">
        <div>
          <h1>Profiles</h1>
        </div>
        <button type="button" className="btn btn--primary" onClick={() => setCreating(true)}>
          New profile
        </button>
      </div>

      <div className="profiles">
        <div className="profiles__list" role="list">
          {data.profiles.map((entry) => {
            const active = entry.id === profile?.id;
            const deployed = entry.deployedAt !== null;
            return (
              <button
                key={entry.id}
                type="button"
                role="listitem"
                className={active ? 'profile-row profile-row--active' : 'profile-row'}
                onClick={() => {
                  void mutate(() => api.selectProfile(entry.id));
                  setConfirmDelete(false);
                }}
              >
                <span className="grow stack" style={{ gap: 2, textAlign: 'left' }}>
                  <span style={{ fontWeight: 500 }}>{entry.name}</span>
                  <span className="caption">
                    {profileModCount(entry)} mods, {deployed ? 'deployed' : 'not deployed'}
                  </span>
                </span>
                {active && <span className="caption">Active</span>}
              </button>
            );
          })}
        </div>

        {profile !== undefined && (
          <aside className="profiles__detail">
            <div>
              <h2>{profile.name}</h2>
              <p className="caption">
                {profile.deployedAt !== null ? 'Active profile, deployed' : 'Active profile, not deployed'}
              </p>
            </div>
            <dl className="kv kv--narrow">
              <dt>Members</dt>
              <dd>
                {profileModCount(profile)} mods, {fileCount} files
              </dd>
              <dt>Conflicts</dt>
              <dd>
                {conflictCount} files across {conflictModCount} mods
              </dd>
              <dt>Deployment</dt>
              <dd>{profile.deployedAt !== null ? 'Deployed' : 'Not deployed'}</dd>
            </dl>
            <hr className="sep" />
            <h3>Actions</h3>
            <div className="row">
              <button type="button" className="btn btn--sm" onClick={() => void clone()}>
                Clone
              </button>
              <button
                type="button"
                className="btn btn--sm"
                onClick={() =>
                  void openFolder(
                    {
                      kind: 'profile',
                      profileId: profile.id,
                      installationId: data.activeInstallationId || undefined,
                    },
                    'the profile folder',
                  )
                }
              >
                Open profile folder
              </button>
              <button
                type="button"
                className="btn btn--sm"
                onClick={() => toast('Profile export is not wired yet.')}
              >
                Export
              </button>
            </div>
            <div className="stack" style={{ gap: 6, alignItems: 'flex-start' }}>
              <button
                type="button"
                className="text-action"
                style={{ color: 'var(--error)' }}
                onClick={() => void remove()}
                disabled={data.profiles.length <= 1}
              >
                {confirmDelete ? 'Confirm delete profile' : 'Delete profile'}
              </button>
              {confirmDelete && (
                <button type="button" className="link-muted" onClick={() => setConfirmDelete(false)}>
                  Keep profile
                </button>
              )}
            </div>
          </aside>
        )}
      </div>

      {creating && (
        <Modal
          title="New profile"
          subtitle="Profiles share the mod library and keep their own order."
          onClose={() => setCreating(false)}
          narrow
          label="New profile"
          footer={
            <>
              <button type="button" className="btn" onClick={() => setCreating(false)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn--primary"
                disabled={name.trim() === ''}
                onClick={() => void create()}
              >
                Create profile
              </button>
            </>
          }
        >
          <div className="field">
            <label htmlFor="new-profile-name">Profile name</label>
            <input
              id="new-profile-name"
              className="input input--lg"
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="e.g. Testing"
              autoFocus
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  void create();
                }
              }}
            />
          </div>
        </Modal>
      )}
    </main>
  );
}
