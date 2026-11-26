import { useRef, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  activeProfile,
  profileModCount,
  resolvedConflictsFor,
  type WorkspaceData,
} from '../../data/model';
import type { GroupPreview, ProfileTransferPreview } from '../../transport/wire';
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
  const [approved, setApproved] = useState(false);
  const [reviewedName, setReviewedName] = useState('');
  const [publishedGroup, setPublishedGroup] = useState<string | null>(null);
  const [transferDraft, setTransferDraft] = useState<{
    sourceProfileId: string;
    sourceMemberId: string;
    rowName: string;
    targetProfileId: string;
  } | null>(null);
  const [transferPreview, setTransferPreview] =
    useState<ProfileTransferPreview | null>(null);
  const [ownerPrompt, setOwnerPrompt] = useState<{
    profileId: string;
    ownerName: string;
  } | null>(null);
  const previewRequest = useRef(0);
  const profile = activeProfile(data);
  const profileConflicts = profile === undefined ? [] : resolvedConflictsFor(data, profile);
  const conflictCount = profileConflicts.length;
  const conflictModCount = new Set(profileConflicts.flatMap((file) => file.candidates)).size;
  const canGroup = api.groupPreview !== undefined && api.groupApply !== undefined;
  const isGroup = profile?.kind === 'group';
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
    setApproved(false);
    setReviewedName('');
    setPublishedGroup(null);
    setTransferDraft(null);
    setTransferPreview(null);
    setOwnerPrompt(null);
    previewRequest.current += 1;
  }

  function changeGroupName(value: string) {
    setGroupName(value);
    setApproved(false);
    previewRequest.current += 1;
  }

  function toggleMember(profileId: string) {
    setGroupMembers((current) =>
      current.includes(profileId)
        ? current.filter((member) => member !== profileId)
        : [...current, profileId],
    );
    setApproved(false);
    previewRequest.current += 1;
  }

  function acceptPreview(result: GroupPreview, reviewed: string) {
    setGroupPreview(result);
    setApproved(true);
    setReviewedName(reviewed);
    setPublishedGroup(null);
    setTransferDraft(null);
    setTransferPreview(null);
    setOwnerPrompt(null);
  }

  async function previewGroup() {
    const preview = api.groupPreview;
    if (preview === undefined) {
      return;
    }
    const request = previewRequest.current + 1;
    previewRequest.current = request;
    try {
      const result = await preview({
        kind: 'create',
        name: groupName.trim(),
        members: groupMembers,
      });
      if (previewRequest.current !== request) {
        return;
      }
      acceptPreview(result, groupName.trim());
    } catch (error) {
      if (previewRequest.current === request) {
        toast(
          error instanceof Error ? error.message : 'The group could not be reviewed.',
          'error',
        );
      }
    }
  }

  async function reviewGroup() {
    const preview = api.groupPreview;
    if (preview === undefined || profile === undefined) {
      return;
    }
    const request = previewRequest.current + 1;
    previewRequest.current = request;
    try {
      const result = await preview({ kind: 'edit', profileId: profile.id });
      if (previewRequest.current !== request) {
        return;
      }
      setGrouping(false);
      acceptPreview(result, profile.name);
    } catch (error) {
      if (previewRequest.current === request) {
        toast(
          error instanceof Error ? error.message : 'The group could not be reviewed.',
          'error',
        );
      }
    }
  }

  async function applyGroup() {
    const apply = api.groupApply;
    if (apply === undefined || groupPreview === null || !approved || publishedGroup !== null) {
      return;
    }
    const next = await mutate(() => apply(groupPreview.planId));
    if (next === null) {
      setApproved(false);
      setGroupPreview(null);
      return;
    }
    toast(`Applied ${reviewedName || 'group'}.`);
    setPublishedGroup(reviewedName || 'Group');
    setGrouping(false);
  }

  async function previewTransfer() {
    const preview = api.profileTransferPreview;
    if (preview === undefined || transferDraft === null || transferDraft.targetProfileId === '') {
      return;
    }
    try {
      const result = await preview({
        sourceProfileId: transferDraft.sourceProfileId,
        sourceMemberId: transferDraft.sourceMemberId,
        targetProfileId: transferDraft.targetProfileId,
        action: { kind: 'link' },
      });
      setTransferPreview(result);
    } catch (error) {
      toast(
        error instanceof Error ? error.message : 'The transfer could not be reviewed.',
        'error',
      );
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
              {canGroup && isGroup && (
                <button type="button" className="btn btn--sm" onClick={() => void reviewGroup()}>
                  Review group
                </button>
              )}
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
              onChange={(event) => changeGroupName(event.target.value)}
              placeholder="e.g. Combined"
            />
          </div>
          <div className="stack" style={{ gap: 6 }}>
            {data.profiles
              .filter((entry) => entry.kind !== 'group')
              .map((entry) => (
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
                  <span>{row.ownerName}</span>{' '}
                  <span>{row.status}</span>
                </span>
                <div className="row">
                  <button
                    type="button"
                    className="btn btn--sm"
                    onClick={() => {
                      setTransferDraft({
                        sourceProfileId: row.owner.profileId,
                        sourceMemberId: row.owner.memberId,
                        rowName: row.name,
                        targetProfileId: '',
                      });
                      setTransferPreview(null);
                    }}
                  >
                    Transfer {row.name}
                  </button>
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
              </div>
            ))}
          </div>
          {groupPreview.winners.length > 0 && (
            <div>
              <h3>Effects</h3>
              <ul>
                {groupPreview.winners.map((winner) => {
                  const ownerName =
                    groupPreview.rows.find(
                      (row) =>
                        row.owner.profileId === winner.owner.profileId &&
                        row.owner.memberId === winner.owner.memberId,
                    )?.ownerName ?? winner.owner.profileId;
                  return (
                    <li key={`${winner.role}:${winner.path}`}>
                      {winner.path} — {ownerName}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
          {transferDraft !== null && (
            <div className="stack" style={{ gap: 6 }}>
              <h3>Transfer {transferDraft.rowName}</h3>
              <label htmlFor="transfer-target">Target profile</label>
              <select
                id="transfer-target"
                className="input"
                value={transferDraft.targetProfileId}
                onChange={(event) =>
                  setTransferDraft({ ...transferDraft, targetProfileId: event.target.value })
                }
              >
                <option value="">Choose a profile</option>
                {data.profiles
                  .filter(
                    (entry) =>
                      entry.id !== transferDraft.sourceProfileId &&
                      entry.kind !== 'group',
                  )
                  .map((entry) => (
                    <option key={entry.id} value={entry.id}>
                      {entry.name}
                    </option>
                  ))}
              </select>
              <button
                type="button"
                className="btn"
                disabled={transferDraft.targetProfileId === ''}
                onClick={() => void previewTransfer()}
              >
                Preview transfer
              </button>
              {transferPreview !== null && (
                <p className="caption">
                  Transfer reviewed for {transferPreview.targetProfileName}.
                </p>
              )}
            </div>
          )}
          <button
            type="button"
            className="btn btn--primary"
            disabled={
              !approved ||
              publishedGroup !== null ||
              groupPreview.counts.missingOwners > 0
            }
            onClick={() => void applyGroup()}
          >
            Apply group
          </button>
        </section>
      )}

      {publishedGroup !== null && (
        <section className="oc-box" aria-label="Group published">
          <h2>{publishedGroup}</h2>
          <p className="caption">Published. The selected profile did not change.</p>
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
