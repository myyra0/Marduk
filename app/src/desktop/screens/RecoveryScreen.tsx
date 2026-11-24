import { useState } from 'react';

import type { PendingRecovery } from '../../data/model';

export function RecoveryScreen({
  recovery,
  preview,
  onRetry,
}: {
  recovery: PendingRecovery;
  preview: boolean;
  onRetry: () => void;
}) {
  const [details, setDetails] = useState(false);

  return (
    <main className="screen screen--centered">
      <div className="recovery">
        <div className="row" style={{ gap: 8, alignItems: 'center' }}>
          <span className="dot dot--warning" style={{ width: 8, height: 8 }} />
          <h1>{recovery.blocker}</h1>
        </div>
        <p className="caption" style={{ color: 'var(--muted)', fontSize: 13, lineHeight: '18px' }}>
          Recovery stopped because Marduk couldn’t access the game folder. Reconnect the drive or
          return the folder to its original location, then retry.
        </p>

        <dl className="kv recovery__kv">
          <dt>Operation</dt>
          <dd>
            {recovery.kind}, #{recovery.operationId}
          </dd>
          <dt>Recorded phase</dt>
          <dd>
            {recovery.phase}, {recovery.progress}
          </dd>
          <dt>Target</dt>
          <dd className="mono">{recovery.target}</dd>
          <dt>Started</dt>
          <dd>{recovery.started}</dd>
        </dl>

        <hr className="sep" />

        <div className="stack" style={{ gap: 8 }}>
          <h3>When recovery can run</h3>
          <ul className="bullets bullets--loose">
            <li>Restores the originals that were replaced</li>
            <li>Removes only files this deployment added</li>
            <li>Keeps the retained bytes for inspection</li>
            <li>Marks the operation rolled back</li>
          </ul>
        </div>

        {details && (
          <div className="callout">
            <p>
              Operation {recovery.operationId} recorded phase {recovery.phase} before exit. The
              retained originals are the rollback source; nothing is retried automatically.
            </p>
            <p style={{ marginTop: 6 }}>
              If the drive stays unavailable, restore the folder path and reopen Marduk. Dependent
              deployment stays blocked until this operation settles.
            </p>
          </div>
        )}

        {preview && (
          <div className="callout">
            Preview with sample data. No game files are read or changed.
          </div>
        )}

        <div className="row" style={{ marginTop: 8 }}>
          <button type="button" className="btn btn--primary btn--lg" onClick={onRetry}>
            Retry recovery
          </button>
          <button type="button" className="btn btn--lg" onClick={() => setDetails((value) => !value)}>
            {details ? 'Hide details' : 'Show details'}
          </button>
        </div>

        <p className="caption">Confirm that the original location is accessible before retrying.</p>
      </div>
    </main>
  );
}

export function BlockedScreen({
  onQuit,
  onRetry,
  preview,
}: {
  onQuit: () => void;
  onRetry: () => void;
  preview: boolean;
}) {
  return (
    <div className="blocked">
      <div className="blocked__card">
        <div className="row" style={{ gap: 8 }}>
          <span className="dot dot--warning" style={{ width: 8, height: 8 }} />
          <h2 style={{ fontSize: 21, lineHeight: '27px' }}>Marduk is already running</h2>
        </div>
        <p>
          Another Marduk client holds this catalog. Only one client may run at a time. Close the
          other window or finish the CLI command, then open Marduk again.
        </p>
        <hr className="sep" />
        <div className="row">
          <button type="button" className="btn btn--primary" onClick={onQuit}>
            Quit
          </button>
          <button type="button" className="btn" onClick={onRetry}>
            Retry connection
          </button>
        </div>
        {preview && (
          <p className="caption">Preview with sample data. No catalog lock is held.</p>
        )}
      </div>
    </div>
  );
}
