import { useSyncExternalStore } from 'react';

import { modLabel, type WorkspaceData } from '../data/model';
import type {
  FileIndexRow,
  FileIndexScope,
  FileOrigin,
  FileTarget,
  ModFile,
} from '../transport/wire';

export function fileScopeKey(installationId: string, profileId: string): string {
  return `${installationId}:${profileId}`;
}

export function fileScopeIdentity(scope: FileIndexScope): string {
  return `${scope.installationId}:${scope.profileId}:${scope.revision}:${scope.indexId}`;
}

export function originMemberId(origin: FileOrigin): string | null {
  return origin.kind === 'captured_output' ? null : origin.memberId;
}

export function originKey(origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return `mod:${origin.memberId}:${origin.modId}:${origin.source}`;
    case 'archive':
      return `archive:${origin.memberId}:${origin.modId}:${origin.archive.role}:${origin.archive.path}:${origin.entry}`;
    case 'captured_output':
      return `captured:${origin.profileId}:${origin.source}`;
  }
}

export function originName(data: WorkspaceData, origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return modLabel(data, origin.memberId);
    case 'archive':
      return origin.archive.path;
    case 'captured_output':
      return 'Captured output';
  }
}

export function originSource(origin: FileOrigin): string {
  switch (origin.kind) {
    case 'mod':
      return origin.source;
    case 'archive':
      return origin.entry;
    case 'captured_output':
      return origin.source;
  }
}

export function modFileOf(origin: FileOrigin): ModFile | null {
  return origin.kind === 'mod'
    ? { memberId: origin.memberId, modId: origin.modId, source: origin.source }
    : null;
}

export function targetRoleLabel(target: FileTarget): string {
  switch (target.role) {
    case 'data':
      return 'Data';
    case 'game_root':
      return 'Game root';
    case 'plugin_settings':
      return 'Plugin settings';
    case 'game_ini':
      return 'Game INI';
    case 'user_data':
      return 'User data';
  }
}

function originSummary(data: WorkspaceData, origin: FileOrigin): string {
  const name = originName(data, origin);
  const source = originSource(origin);
  return source === name ? name : `${name} — ${source}`;
}

export function FileRowFacts({ data, row }: { data: WorkspaceData; row: FileIndexRow }) {
  const winnerKey = originKey(row.winner);
  const candidates = row.candidates.some((candidate) => originKey(candidate) === winnerKey)
    ? row.candidates
    : [...row.candidates, row.winner];
  return (
    <>
      <div className="row row--between" style={{ alignItems: 'flex-start' }}>
        <code className="file-conflict__path">{row.target.path}</code>
        <span className="caption">{targetRoleLabel(row.target)}</span>
      </div>
      {candidates.map((candidate) => (
        <div key={originKey(candidate)} className="file-conflict__who">
          {originKey(candidate) === winnerKey ? 'winner: ' : 'loser: '}
          {originSummary(data, candidate)}
        </div>
      ))}
      {row.warningSuppressed && (
        <div className="caption">conflict warning suppressed</div>
      )}
    </>
  );
}

export function conflictedRows(rows: FileIndexRow[], memberId: string): FileIndexRow[] {
  return rows.filter(
    (row) =>
      row.candidates.length > 1 &&
      row.candidates.some((candidate) => originMemberId(candidate) === memberId),
  );
}

export function ConflictSections({
  data,
  loose,
  packed,
}: {
  data: WorkspaceData;
  loose: FileIndexRow[];
  packed: FileIndexRow[];
}) {
  return (
    <>
      {loose.length > 0 && (
        <section role="region" aria-label="Loose files" className="conflict-section conflict-section--win">
          <h4 className="section-title">Loose files</h4>
          {loose.map((entry, position) => (
            <div
              key={`${entry.target.role}:${entry.target.path}:${position}`}
              className="file-conflict file-conflict--win"
            >
              <FileRowFacts data={data} row={entry} />
            </div>
          ))}
        </section>
      )}
      {packed.length > 0 && (
        <section role="region" aria-label="Packed files" className="conflict-section">
          <h4 className="section-title">Packed files</h4>
          {packed.map((entry, position) => (
            <div
              key={`${entry.target.role}:${entry.target.path}:${position}`}
              className="file-conflict"
            >
              <FileRowFacts data={data} row={entry} />
            </div>
          ))}
        </section>
      )}
    </>
  );
}

/**
 * Profiles whose last completed file-index read reported an invalid override.
 * The record outlives the detail pane: only a successful read of the same
 * scope that reports no invalid rules clears it, so a hidden pane, a failed
 * reread or a pending one keeps Deploy and Play blocked. The backend refuses
 * the same actions, so a stale value can only allow an attempt that is
 * rejected.
 */
const blockedScopes = new Set<string>();
const listeners = new Set<() => void>();

function emit(): void {
  for (const listener of listeners) {
    listener();
  }
}

export function recordInvalidOverride(scope: string, invalid: boolean): void {
  if (invalid === blockedScopes.has(scope)) {
    return;
  }
  if (invalid) {
    blockedScopes.add(scope);
  } else {
    blockedScopes.delete(scope);
  }
  emit();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useInvalidOverride(scope: string): boolean {
  return useSyncExternalStore(
    subscribe,
    () => blockedScopes.has(scope),
    () => false,
  );
}
