import { useEffect, useRef, useState } from 'react';

import type { WorkspaceData } from '../data/model';
import { useWorkspace } from '../data/WorkspaceProvider';
import type { ContentEditItem, ContentEditPreview, GroundcoverPanel } from '../transport/wire';

const skipLabels: Record<string, string> = {
  already_light: 'Already light',
  already_regular: 'Already regular',
  content_owner: 'No eligible mod owns this plugin',
  eligibility_unavailable: 'Light compatibility could not be verified',
  not_plugin: 'Not an ESP or ESM plugin',
  shared: 'Used by another profile',
  unreadable_header: 'Unreadable plugin header',
  unsupported_flag: 'Unsupported flag',
};

export function PluginContentActions({ data }: { data: WorkspaceData }) {
  const { api } = useWorkspace();
  if (data.contentEditing === 'esl' && api.previewLightFlags && api.applyLightFlags) {
    return <LightFlagActions data={data} />;
  }
  if (data.contentEditing === 'groundcover' && api.groundcoverView && api.editGroundcover) {
    return <GroundcoverActions data={data} />;
  }
  return null;
}

function LightFlagActions({ data }: { data: WorkspaceData }) {
  const { api, mutate } = useWorkspace();
  const [names, setNames] = useState<string[]>([]);
  const [review, setReview] = useState<{ data: WorkspaceData; plan: ContentEditPreview }>();
  const [applied, setApplied] = useState<ContentEditItem[]>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const latest = useRef(data);
  latest.current = data;
  const plugins = data.plugins.filter((plugin) => !plugin.implicit && /\.(esp|esm)$/i.test(plugin.name));
  const selected = names.filter((name) => plugins.some((plugin) => plugin.name === name));
  const current = review?.data === data ? review.plan : undefined;
  const items = current?.items ?? applied;

  async function preview(enabled: boolean) {
    if (api.previewLightFlags === undefined || selected.length === 0 || busy) return;
    setReview(undefined);
    setApplied(undefined);
    setError('');
    setBusy(true);
    try {
      const plan = await api.previewLightFlags(data.activeInstallationId, data.activeProfileId, selected, enabled);
      if (latest.current === data && plan.scope.installationId === data.activeInstallationId &&
          plan.scope.profileId === data.activeProfileId) {
        setReview({ data, plan });
      }
    } catch (cause) {
      if (latest.current === data) setError(cause instanceof Error ? cause.message : 'Could not review the selected plugins.');
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    const edit = api.applyLightFlags;
    if (edit === undefined || busy || current === undefined ||
        !current.items.some((item) => item.disposition.kind === 'would_edit')) return;
    setBusy(true);
    setReview(undefined);
    setError('');
    try {
      const result = await edit(current.scope.installationId, current.planId);
      if (latest.current === data) {
        setApplied(result.items);
        await mutate(() => api.load());
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : 'Could not edit the selected plugins.');
    } finally {
      setBusy(false);
    }
  }

  if (plugins.length === 0) return null;
  return (
    <section className="stack stack--8" aria-label="Plugin light flags">
      <h3>Plugin light flags</h3>
      <label className="field">
        <span>Plugins to edit</span>
        <select multiple className="input" disabled={busy || current !== undefined} value={selected}
          onChange={(event) => setNames(Array.from(event.currentTarget.selectedOptions, (option) => option.value))}>
          {plugins.map((plugin) => <option key={plugin.id} value={plugin.name}>{plugin.name}</option>)}
        </select>
      </label>
      {current === undefined ? (
        <div className="row">
          <button type="button" className="btn btn--sm" disabled={busy || selected.length === 0} onClick={() => void preview(true)}>Mark as Light (ESL)</button>
          <button type="button" className="btn btn--sm" disabled={busy || selected.length === 0} onClick={() => void preview(false)}>Remove ESL flag</button>
        </div>
      ) : (
        <div className="row">
          <button type="button" className="btn btn--sm" onClick={() => setReview(undefined)}>Cancel review</button>
          <button type="button" className="btn btn--sm btn--primary"
            disabled={busy || !current.items.some((item) => item.disposition.kind === 'would_edit')}
            onClick={() => void apply()}>Apply flag changes</button>
        </div>
      )}
      {error !== '' && <p role="alert">{error}</p>}
      {items !== undefined && (
        <ul aria-label={current === undefined ? 'Flag change results' : 'Flag change review'}>
          {items.map(({ plugin, disposition }) => (
            <li key={plugin}>{plugin}: {disposition.kind === 'would_edit'
              ? current === undefined ? 'Changed' : 'Will change'
              : `Skipped — ${skipLabels[disposition.reason] ?? disposition.reason}`}</li>
          ))}
        </ul>
      )}
    </section>
  );
}

function GroundcoverActions({ data }: { data: WorkspaceData }) {
  const { api } = useWorkspace();
  const [view, setView] = useState<{ data: WorkspaceData; panel: GroundcoverPanel }>();
  const [names, setNames] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [attempt, setAttempt] = useState(0);
  const latest = useRef(data);
  latest.current = data;
  const panel = view?.data === data ? view.panel : undefined;
  const selected = names.filter((name) => panel?.eligible.includes(name));
  const installation = data.activeInstallationId;
  const profile = data.activeProfileId;

  useEffect(() => {
    let live = true;
    if (api.groundcoverView === undefined) return;
    void api.groundcoverView(installation, profile).then((next) => {
      if (live && next.selection.profileId === profile) setView({ data, panel: next });
    }, (cause: unknown) => {
      if (live) setError(cause instanceof Error ? cause.message : 'Could not read groundcover.');
    });
    return () => { live = false; };
  }, [api, attempt, data, installation, profile]);

  async function edit(classified: boolean) {
    if (panel === undefined || api.editGroundcover === undefined || busy || selected.length === 0) return;
    setBusy(true);
    setError('');
    try {
      const selection = await api.editGroundcover(installation, {
        profileId: profile, at: panel.selection.at, names: selected, classified,
      });
      if (latest.current === data && selection.profileId === profile) {
        setView({ data, panel: { ...panel, selection } });
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : 'Could not update groundcover.');
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="stack stack--8" aria-label="Groundcover classification">
      <h3>Groundcover</h3>
      {error !== '' && (
        <>
          <p role="alert">{error}</p>
          <button type="button" className="btn btn--sm" onClick={() => {
            setError('');
            setView(undefined);
            setAttempt((value) => value + 1);
          }}>Refresh groundcover</button>
        </>
      )}
      {panel === undefined && error === '' && <p role="status">Reading groundcover…</p>}
      {panel !== undefined && (
        <>
          <p className="caption">{panel.selection.at === null ? 'Inherited from the game config' : 'Profile selection'}</p>
          {panel.selection.at === null && (
            <p className="caption">The first profile edit replaces the inherited selection.</p>
          )}
          {panel.selection.at !== null && (
            <p className="caption">{panel.selection.plugins.join(', ') || 'No plugins classified as groundcover.'}</p>
          )}
          <label className="field">
            <span>Groundcover plugins</span>
            <select multiple className="input" value={selected} disabled={busy}
              onChange={(event) => setNames(Array.from(event.currentTarget.selectedOptions, (option) => option.value))}>
              {panel.eligible.map((name) => <option key={name} value={name}>{name}</option>)}
            </select>
          </label>
          <div className="row">
            <button type="button" className="btn btn--sm" disabled={busy || selected.length === 0}
              onClick={() => void edit(true)}>Add as groundcover</button>
            <button type="button" className="btn btn--sm" disabled={busy || selected.length === 0}
              onClick={() => void edit(false)}>Remove groundcover</button>
          </div>
        </>
      )}
    </section>
  );
}
