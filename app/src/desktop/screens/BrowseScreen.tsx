import { useMemo, useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import { activeProfile, type WorkspaceData } from '../../data/model';
import { Icon } from '../../ui/Icon';

export function BrowseScreen({
  data,
}: {
  data: WorkspaceData;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState('endorsed');
  const [selectedId, setSelectedId] = useState(data.browse[0]?.id ?? '');
  const profile = activeProfile(data);

  const results = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const filtered = data.browse.filter((mod) =>
      `${mod.name} ${mod.author} ${mod.category}`.toLowerCase().includes(needle),
    );
    if (sort === 'name') {
      return [...filtered].sort((a, b) => a.name.localeCompare(b.name));
    }
    return filtered;
  }, [data.browse, query, sort]);

  const selected = results.find((mod) => mod.id === selectedId) ?? results[0];
  const installed = (name: string) => data.library.some((mod) => mod.name === name);

  async function install(name: string) {
    if (installed(name)) {
      toast(`${name} is already in the library.`);
      return;
    }
    const next = await mutate(() => api.addMod(name));
    if (next !== null) {
      toast(`Added ${name} to ${profile?.name ?? 'the profile'}. Review it in Mods.`);
    }
  }

  return (
    <main className="screen">
      <div className="screen__head browse-head">
        <div>
          <h1>Browse mods</h1>
          <p className="caption">Nexus Mods, Skyrim Special Edition</p>
        </div>
        <div className="browse-toolbar">
          <select className="select" aria-label="Mod source" defaultValue="nexus">
            <option value="nexus">Nexus Mods</option>
          </select>
          <label className="search search--wide">
            <Icon name="search" size={13} style={{ color: 'var(--faint)', flex: 'none' }} />
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search mods, authors, tags"
              aria-label="Search mods, authors, tags"
            />
          </label>
          <select
            className="select"
            aria-label="Sort results"
            value={sort}
            onChange={(event) => setSort(event.target.value)}
            style={{ width: 150 }}
          >
            <option value="endorsed">Most endorsed</option>
            <option value="name">Name</option>
          </select>
        </div>
      </div>

      <div className="browse">
        <div className="browse__list">
          {results.length === 0 && (
            <div className="empty" style={{ margin: 16 }}>
              <h3>No results</h3>
              <p>Try a different name, author or tag.</p>
            </div>
          )}
          {results.map((mod) => (
            <div
              key={mod.id}
              className={
                mod.id === selected?.id ? 'browse-row browse-row--selected' : 'browse-row'
              }
            >
              <button
                type="button"
                className="browse-row__select"
                onClick={() => setSelectedId(mod.id)}
                aria-pressed={mod.id === selected?.id}
              >
                <span className="grow stack" style={{ gap: 2, minWidth: 0, textAlign: 'left' }}>
                  <span className="truncate" style={{ fontWeight: 500 }}>
                    {mod.name}
                  </span>
                  <span className="caption truncate">
                    {mod.author}, {mod.category}
                  </span>
                  <span className="caption">{mod.downloads} downloads</span>
                </span>
              </button>
              <span className="caption">{mod.version}</span>
              <button
                type="button"
                className="btn btn--primary btn--sm"
                disabled={installed(mod.name)}
                onClick={() => void install(mod.name)}
              >
                {installed(mod.name) ? 'Installed' : 'Install'}
              </button>
            </div>
          ))}
        </div>

        {selected !== undefined && (
          <aside className="browse__detail">
            <div>
              <h2>{selected.name}</h2>
              <p className="caption">
                by {selected.author}, {selected.category}
              </p>
            </div>
            <p className="caption">{selected.summary}</p>
            <hr className="sep" />
            <h3>Details</h3>
            <dl className="kv kv--narrow">
              <dt>Version</dt>
              <dd>{selected.version}</dd>
              <dt>Updated</dt>
              <dd>{selected.updated}</dd>
              <dt>Downloads</dt>
              <dd>{selected.downloads}</dd>
              <dt>Requirements</dt>
              <dd>{selected.requirements}</dd>
              <dt>Size</dt>
              <dd>{selected.size}</dd>
            </dl>
            <hr className="sep" />
            <h3>Files</h3>
            <div className="browse__file">
              <span className="grow caption">
                {selected.name} {selected.version}, {selected.size}
              </span>
              <button
                type="button"
                className="btn btn--primary btn--sm"
                disabled={installed(selected.name)}
                onClick={() => void install(selected.name)}
              >
                {installed(selected.name) ? 'Installed' : 'Install'}
              </button>
            </div>
          </aside>
        )}
      </div>
    </main>
  );
}
