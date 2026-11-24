import { useState } from 'react';

import { useWorkspace } from '../../data/WorkspaceProvider';
import type { Collection, WorkspaceData } from '../../data/model';

export function CollectionsScreen({
  data,
}: {
  data: WorkspaceData;
}) {
  const { api, mutate, toast } = useWorkspace();
  const [provider, setProvider] = useState<'nexus' | 'wabbajack'>('nexus');
  const [selectedId, setSelectedId] = useState(data.collections[0]?.id ?? '');
  const selected = data.collections.find((collection) => collection.id === selectedId) ?? data.collections[0];

  async function installCollection(collection: Collection) {
    if (collection.installed) {
      return;
    }
    const next = await mutate(() => api.installCollection(collection.id));
    if (next !== null) {
      toast(`${collection.name} added to Downloads. Review the plan before installing.`);
    }
  }

  return (
    <main className="screen">
      <div className="screen__head">
        <div>
          <h1>Collections</h1>
        </div>
        <div className="row">
          <div className="segmented" role="group" aria-label="Collection provider">
            <button
              type="button"
              aria-pressed={provider === 'nexus'}
              onClick={() => setProvider('nexus')}
            >
              Nexus Collections
            </button>
            <button
              type="button"
              aria-pressed={provider === 'wabbajack'}
              onClick={() => setProvider('wabbajack')}
            >
              Wabbajack
            </button>
          </div>
        </div>
      </div>

      {provider === 'nexus' ? (
        <div className="collections">
          <div className="collections__list" role="table" aria-label="Collections">
            <div className="collection-head" role="row">
              <span role="columnheader">Name</span>
              <span role="columnheader">Author</span>
              <span role="columnheader">Mods</span>
              <span role="columnheader">Size</span>
              <span role="columnheader" aria-label="Action" />
            </div>
            {data.collections.map((collection) => (
              <div
                key={collection.id}
                role="row"
                className={
                  collection.id === selected?.id
                    ? 'collection-row collection-row--selected'
                    : 'collection-row'
                }
                onClick={() => setSelectedId(collection.id)}
              >
                <span className="truncate" style={{ fontWeight: 500 }}>
                  {collection.name}
                </span>
                <span className="caption truncate">{collection.author}</span>
                <span className="caption">{collection.mods}</span>
                <span className="caption">{collection.size}</span>
                <span>
                  <button
                    type="button"
                    className={collection.installed ? 'btn btn--sm' : 'btn btn--sm btn--primary'}
                    disabled={collection.installed}
                    onClick={(event) => {
                      event.stopPropagation();
                      setSelectedId(collection.id);
                      void installCollection(collection);
                    }}
                  >
                    {collection.installed ? 'Installed' : 'Install'}
                  </button>
                </span>
              </div>
            ))}
          </div>

          {selected !== undefined && (
            <aside className="collections__detail">
              <div className="collection-banner">
                <span className="collection-banner__title">{selected.name}</span>
                <span className="caption">{selected.summary}</span>
              </div>
              <div className="caption">
                {selected.mods} mods, {selected.size}
              </div>
              <div>
                <h2>{selected.name}</h2>
                <p className="caption">by {selected.author}</p>
              </div>
              <p className="caption">{selected.description}</p>
              <div className="row">
                <button
                  type="button"
                  className="btn btn--primary"
                  disabled={selected.installed}
                  onClick={() => void installCollection(selected)}
                >
                  {selected.installed ? 'Installed' : 'Review and install'}
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => toast('Opening collection pages is not wired yet.')}
                >
                  Open list
                </button>
              </div>
              <hr className="sep" />
              <h3>What installs</h3>
              <ul className="bullets">
                <li>{selected.mods} mod archives downloaded into the library</li>
                <li>A new profile</li>
                <li>A preflight report</li>
              </ul>
            </aside>
          )}
        </div>
      ) : (
        <div className="empty-hero" style={{ paddingTop: 90 }}>
          <h2>Open a Wabbajack list</h2>
          <p>
            Wabbajack lists are files. Open one to review its download plan before anything lands in
            the library.
          </p>
          <button
            type="button"
            className="btn btn--primary"
            onClick={() => toast('Wabbajack list selection is not wired yet.')}
          >
            Choose .wabbajack file
          </button>
        </div>
      )}
    </main>
  );
}
