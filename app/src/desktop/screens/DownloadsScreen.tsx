import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  downloadSummary,
  type Download,
  type WorkspaceData,
} from '../../data/model';
import type { View } from '../navigation';

function statusLabel(download: Download): string {
  switch (download.status) {
    case 'downloading':
      return 'Downloading';
    case 'queued':
      return 'Queued';
    case 'paused':
      return 'Paused';
    case 'installed':
      return 'Installed';
  }
}

export function DownloadsScreen({
  data,
  onNavigate,
  onAddMod,
}: {
  data: WorkspaceData;
  onNavigate: (view: View) => void;
  onAddMod: () => void;
}) {
  const { api, mutate, toast } = useWorkspace();

  function action(download: Download) {
    if (download.status === 'installed') {
      void mutate(() => api.installDownload(download.id)).then((next) => {
        if (next !== null) {
          toast(`${download.name} added to the library.`);
        }
      });
      return;
    }
    if (download.status === 'downloading') {
      void mutate(() => api.setDownloadStatus(download.id, 'paused'));
      return;
    }
    void mutate(() => api.setDownloadStatus(download.id, 'downloading'));
  }

  return (
    <main className="screen">
      <div className="screen__head">
        <div>
          <h1>Downloads</h1>
          <p className="caption">{downloadSummary(data.downloads)}</p>
        </div>
        <div className="row">
          <button type="button" className="btn" onClick={onAddMod}>
            Import archive
          </button>
          <button
            type="button"
            className="btn btn--primary"
            onClick={() => onNavigate('browse')}
          >
            Add from Nexus
          </button>
        </div>
      </div>

      <div className="downloads" role="table" aria-label="Downloads">
        <div className="download-head" role="row">
          <span role="columnheader">Mod</span>
          <span role="columnheader">Source</span>
          <span role="columnheader">Size</span>
          <span role="columnheader">Progress</span>
          <span role="columnheader">Status</span>
          <span role="columnheader" aria-label="Action" />
        </div>
        {data.downloads.length === 0 && (
          <div className="empty" style={{ margin: 16 }}>
            <h3>Nothing in the queue</h3>
            <p>Downloads you start from a source appear here until you install them.</p>
          </div>
        )}
        {data.downloads.map((download) => (
          <div key={download.id} className="download-row" role="row">
            <span className="truncate">{download.name}</span>
            <span className="caption truncate">{download.source}</span>
            <span className="caption mono">{download.size}</span>
            <span className="download-progress">
              {download.status === 'downloading' ? (
                <>
                  <span className="progress" aria-hidden="true">
                    <span className="progress__fill" style={{ width: `${download.progress}%` }} />
                  </span>
                  <span className="caption">
                    {download.speed ?? ''}
                    {download.eta === null ? '' : `, ${download.eta}`}
                  </span>
                </>
              ) : (
                <span className="caption">—</span>
              )}
            </span>
            <span
              className={
                download.status === 'paused'
                  ? 'download-status download-status--warning'
                  : download.status === 'installed'
                    ? 'download-status download-status--success'
                    : download.status === 'queued'
                      ? 'download-status download-status--muted'
                      : 'download-status'
              }
            >
              {statusLabel(download)}
            </span>
            <button
              type="button"
              className="text-action"
              onClick={() => action(download)}
            >
              {download.status === 'downloading'
                ? 'Pause'
                : download.status === 'installed'
                  ? 'Install'
                  : 'Start'}
            </button>
          </div>
        ))}
      </div>
    </main>
  );
}
