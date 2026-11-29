import { WorkspaceRequestError } from '../../data/transportApi';

/** The retained-backup wording used when the backend sends no message. */
export const UNCERTAIN_CONFIG_WRITE =
  "could not confirm the write; a backup was retained next to the game's config file; check before retrying";

const UNCERTAIN_PREFIX = 'could not confirm the write; a backup was retained';
const CONFIG_WRITTEN_PREFIX = 'the profile config was written';

const REFUSAL_REMEDIES: Record<string, string> = {
  StalePlan: 'review the change again; nothing was applied',
  MissingPrerequisite:
    "check the installation, the game's config file and program, then retry",
  TargetUnavailable:
    "check that the installation and the game's config file still exist, then retry",
  UnsupportedTarget: 'choose a supported launch target',
  InvalidRequest: 'choose the value again with the native picker',
};

const IO_REMEDIES: Record<string, string> = {
  'bind openmw.cfg': 'the config binding was not changed',
  'bind the config file': 'the config binding was not changed',
  'write profile config': 'the profile config was not confirmed written',
  'launch OpenMW': 'OpenMW was not started',
  'start the game': 'the game was not started',
};

/**
 * The profile write reported that publication could not be confirmed; the
 * new bytes may already be in place and a backup was retained.
 */
export function isUncertainWrite(error: unknown): boolean {
  return (
    error instanceof WorkspaceRequestError &&
    error.code === 'Io' &&
    typeof error.backendMessage === 'string' &&
    error.backendMessage.startsWith(UNCERTAIN_PREFIX)
  );
}

/**
 * The combined Play confirmed publication and then failed to start the
 * process; the config must be reported as written.
 */
export function isConfigWritten(error: unknown): boolean {
  return (
    error instanceof WorkspaceRequestError &&
    typeof error.backendMessage === 'string' &&
    error.backendMessage.startsWith(CONFIG_WRITTEN_PREFIX)
  );
}

/**
 * Typed refusal with a path-free remedy; the stable code stays visible. The
 * backup warning belongs only to the uncertain-publication message; an
 * ordinary `Io` from binding, projecting or launching kept the previous state.
 */
export function openMwRefusal(error: unknown, action: string): string {
  if (error instanceof WorkspaceRequestError) {
    const code = error.code ?? 'Error';
    const remedy = isUncertainWrite(error)
      ? (error.backendMessage ?? UNCERTAIN_CONFIG_WRITE)
      : code !== 'Io'
        ? REFUSAL_REMEDIES[code] ?? error.backendMessage ?? error.message
        : IO_REMEDIES[action] ?? 'the operation could not be completed';
    return `${action}: ${code} — ${remedy}`;
  }
  return `${action}: ${error instanceof Error ? error.message : 'no result was received.'}`;
}
