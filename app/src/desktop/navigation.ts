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
