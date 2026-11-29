import type { ActionState } from '../data/actionState';

export type View =
  | 'workspace'
  | 'downloads'
  | 'browse'
  | 'collections'
  | 'profiles'
  | 'saves'
  | 'overwrite'
  | 'onboarding';

export type DetailTab = 'plugins' | 'conflicts' | 'data' | 'archives' | 'saves' | 'tools';

export type DialogKind =
  | 'none'
  | 'deploy'
  | 'restore'
  | 'info'
  | 'add-mod';

export type DetailTabEntry = { id: DetailTab; label: string };

const DETAIL_TABS: ReadonlyArray<DetailTabEntry & {
  served?: 'plugins' | 'saves' | 'archives';
}> = [
  { id: 'plugins', label: 'Plugins', served: 'plugins' },
  { id: 'conflicts', label: 'Conflicts' },
  { id: 'data', label: 'Data' },
  { id: 'archives', label: 'Archives', served: 'archives' },
  { id: 'saves', label: 'Saves', served: 'saves' },
  { id: 'tools', label: 'Tools' },
];

/**
 * The detail panes a title declares. A pane without a served action is absent
 * rather than empty, so an undeclared or unknown title keeps only the panes
 * every title has.
 */
export function visibleDetailTabs(state: ActionState | null): DetailTabEntry[] {
  return DETAIL_TABS.filter((entry) =>
    entry.served === undefined ? true : state?.[entry.served] != null,
  ).map(({ id, label }) => ({ id, label }));
}
