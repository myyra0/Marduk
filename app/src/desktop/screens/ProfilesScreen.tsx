import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  profileModCount,
  resolvedConflictsFor,
  type WorkspaceData,
} from '../../data/model';
import type { GroupPreview } from '../../transport/wire';
import { Modal } from '../../ui/Modal';

export function ProfilesScreen({ data }: { data: WorkspaceData }) {
  const { api, mutate, openFolder, toast } = useWorkspace();
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [grouping, setGrouping] = useState(false);
  const [groupName, setGroupName] = useState('');
  const [groupMembers, setGroupMembers] = useState<string[]>([]);
  const [groupPreview, setGroupPreview] = useState<GroupPreview | null>(null);
  const [ownerPrompt, setOwnerPrompt] = useState<{
    profileId: string;
    ownerName: string;
  } | null>(null);
  const profile = activeProfile(data);
  const profileConflicts = profile === undefined ? [] : resolvedConflictsFor(data, profile);
  const conflictCount = profileConflicts.length;
  const conflictModCount = new Set(profileConflicts.flatMap((file) => file.candidates)).size;
  const canGroup = api.groupPreview !== undefined && api.groupApply !== undefined;
  const fileCount =
    profile?.entries.reduce((sum, entry) => {
      if (entry.kind !== 'mod') {
        return sum;
      }
      const mod = data.library.find((candidate) => candidate.id === entry.modId);
      return sum + (mod?.files.length ?? 0);
    }, 0) ?? 0;

  function openGrouping() {
    setGrouping(true);
    setGroupName('');
    setGroupMembers([]);
    setGroupPreview(null);
    setOwnerPrompt(null);
  }

  function toggleMember(profileId: string) {
    setGroupMembers((current) =>
      current.includes(profileId)
        ? current.filter((member) => member !== profileId)
        : [...current, profileId],
    );
  }

  async function previewGroup() {
    const preview = api.groupPreview;
    if (preview === undefined) {
      return;
    }
    try {
      const result = await preview({
        kind: 'create',
        name: groupName.trim(),
        members: groupMembers,
      });
      setGroupPreview(result);
      setOwnerPrompt(null);
    } catch (error) {
      toast(
        error instanceof Error ? error.message : 'The group could not be reviewed.',
        'error',
      );
    }
  }

  async function applyGroup() {
    const apply = api.groupApply;
    if (apply === undefined || groupPreview === null) {
      return;
    }
    const next = await mutate(() => apply(groupPreview.planId));
    if (next !== null) {
      toast(`Applied ${groupName.trim() || 'group'}.`);
      setGrouping(false);
    }
  }

  async function openOwner() {
    if (ownerPrompt === null) {
      return;
    }
    const next = await mutate(() => api.selectProfile(ownerPrompt.profileId));
    if (next !== null) {
      setOwnerPrompt(null);
      setGroupPreview(null);
    }
  }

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
        <div className="row">
          {canGroup && (
            <button type="button" className="btn" onClick={openGrouping}>
              New group
            </button>
          )}
          <button type="button" className="btn btn--primary" onClick={() => setCreating(true)}>
            New profile
          </button>
        </div>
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

      {grouping && (
        <section className="oc-box" aria-label="New group">
          <h2>New group</h2>
          <div className="field">
            <label htmlFor="group-name">Group name</label>
            <input
              id="group-name"
              className="input"
              value={groupName}
              onChange={(event) => setGroupName(event.target.value)}
              placeholder="e.g. Combined"
            />
          </div>
          <div className="stack" style={{ gap: 6 }}>
            {data.profiles.map((entry) => (
              <label key={entry.id} className="row" style={{ gap: 8 }}>
                <input
                  type="checkbox"
                  checked={groupMembers.includes(entry.id)}
                  onChange={() => toggleMember(entry.id)}
                />
                {entry.name}
              </label>
            ))}
          </div>
          <button
            type="button"
            className="btn"
            disabled={groupName.trim() === '' || groupMembers.length === 0}
            onClick={() => void previewGroup()}
          >
            Preview group
          </button>
        </section>
      )}

      {groupPreview !== null && (
        <section className="oc-box" role="region" aria-label="Group preview">
          <h2>Group preview</h2>
          <p className="caption">
            {groupPreview.counts.effectiveRows} effective rows,{' '}
            {groupPreview.counts.excludedRows} excluded,{' '}
            {groupPreview.counts.missingOwners} missing owners
          </p>
          <div className="stack" style={{ gap: 6 }}>
            {groupPreview.rows.map((row) => (
              <div
                key={`${row.owner.profileId}:${row.owner.memberId}`}
                className="row"
                style={{ justifyContent: 'space-between', gap: 8 }}
              >
                <span>
                  <span>{row.name}</span>{' '}
                  <span className="caption">{row.ownerName}</span>
                </span>
                <button
                  type="button"
                  className="btn btn--sm"
                  onClick={() =>
                    setOwnerPrompt({
                      profileId: row.owner.profileId,
                      ownerName: row.ownerName,
                    })
                  }
                >
                  Edit {row.name} in {row.ownerName}
                </button>
              </div>
            ))}
          </div>
          {groupPreview.winners.length > 0 && (
            <div>
              <h3>Effects</h3>
              <ul>
                {groupPreview.winners.map((winner) => (
                  <li key={`${winner.role}:${winner.path}`}>{winner.path}</li>
                ))}
              </ul>
            </div>
          )}
          <button type="button" className="btn btn--primary" onClick={() => void applyGroup()}>
            Apply group
          </button>
        </section>
      )}

      {ownerPrompt !== null && (
        <Modal
          title="Edit row owner"
          subtitle={`This row belongs to ${ownerPrompt.ownerName}. Editing it here would write to another profile.`}
          onClose={() => setOwnerPrompt(null)}
          narrow
        >
          <p className="caption">
            Open {ownerPrompt.ownerName} to edit the row in the profile that owns it.
          </p>
          <button type="button" className="btn btn--primary" onClick={() => void openOwner()}>
            Open {ownerPrompt.ownerName}
          </button>
        </Modal>
      )}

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
