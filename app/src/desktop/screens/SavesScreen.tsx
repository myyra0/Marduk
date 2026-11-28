import type { WorkspaceData } from '../../data/model';

export function SavesScreen({ data }: { data: WorkspaceData }) {
  const profile = data.profiles.find((entry) => entry.id === data.activeProfileId);
  return (
    <main className="screen">
      <div className="screen__head">
        <div>
          <h1>Saves</h1>
          <p className="caption">{profile?.name ?? 'No profile selected'}</p>
        </div>
      </div>
      <div className="empty">
        <h2>Save inspection is not wired yet</h2>
        <p>Nothing has been read or changed.</p>
      </div>
    </main>
  );
}
