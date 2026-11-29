/**
 * The one derived action model for a catalogue entry and the selected
 * installation's availability.
 *
 * It reads declared kinds only: no key, display name, installation path or
 * pending selection state is consulted, so every client renders the same
 * actions for the same entry and availability.
 */

import type { Availability, GameCapabilities, WireError } from '../transport/wire';

export type ActionPresentation = {
  label: string;
  /** False when the installation is unavailable; the action stays visible. */
  enabled: boolean;
  blocker: WireError | null;
};

export type PlayPresentation = ActionPresentation & {
  /** Managed play prepares a view; external play binds the engine directly. */
  mode: 'managed' | 'external';
};

export type ActionState = {
  /** Whether the selected installation can be used at all. */
  installation: { available: boolean; blocker: WireError | null };
  /** Null when the title has no file or config deployment lane. */
  deploy: ActionPresentation | null;
  /** Null when the title declares no launch route. */
  play: PlayPresentation | null;
  /** Null when the title has no plugin format; Saves/Archives follow suit. */
  plugins: ActionPresentation | null;
  saves: ActionPresentation | null;
  archives: ActionPresentation | null;
};

function action(label: string, availability: Availability): ActionPresentation {
  return availability.available
    ? { label, enabled: true, blocker: null }
    : { label, enabled: false, blocker: availability.blocker };
}

function deployLabel(capability: GameCapabilities['deploy']): string | null {
  switch (capability) {
    case 'files':
      return 'Deploy';
    case 'config':
      return 'Write config';
    case 'none':
      return null;
  }
}

function playMode(capability: GameCapabilities['launch']): PlayPresentation['mode'] | null {
  switch (capability) {
    case 'in_root':
      return 'managed';
    case 'external_program':
      return 'external';
    case 'none':
      return null;
  }
}

function optional(
  visible: boolean,
  label: string,
  availability: Availability,
): ActionPresentation | null {
  return visible ? action(label, availability) : null;
}

export function deriveActionState(
  capabilities: GameCapabilities,
  availability: Availability,
): ActionState {
  const deploy = deployLabel(capabilities.deploy);
  const mode = playMode(capabilities.launch);
  return {
    installation: availability.available
      ? { available: true, blocker: null }
      : { available: false, blocker: availability.blocker },
    deploy: deploy === null ? null : action(deploy, availability),
    play: mode === null ? null : { ...action('Play', availability), mode },
    plugins: optional(capabilities.plugin !== 'none', 'Plugins', availability),
    saves: optional(capabilities.save !== 'none', 'Saves', availability),
    archives: optional(capabilities.archive !== 'none', 'Archives', availability),
  };
}
