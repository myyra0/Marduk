import { useEffect, useMemo, useRef, useState } from 'react';

import type { WorkspaceData } from '../../data/model';
import { useWorkspace } from '../../data/WorkspaceProvider';
import {
  SAVE_STORES,
  type SaveAvailability,
  type SaveChange,
  type SaveChangeApplied,
  type SaveChangeKind,
  type SaveChangePreview,
  type SaveEntriesView,
  type SaveEntry,
  type SaveLocation,
  type SaveScope,
  type SaveStore,
} from '../../transport/wire';

const DEFAULT_STORE: SaveStore = 'steam';

function codeOf(error: unknown): string | null {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    const code = (error as { code?: unknown }).code;
    if (typeof code === 'string') {
      return code;
    }
  }
  return null;
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : 'The save action failed.';
}

function locationLabel(location: SaveLocation): string {
  return location.kind.charAt(0).toUpperCase() + location.kind.slice(1);
}

function availabilityMessage(availability: SaveAvailability): string {
  return availability === 'missing'
    ? 'This save location is missing; nothing was read or created.'
    : 'This save location is unavailable; nothing was read or created.';
}

function statusLabel(status: SaveChangeApplied['entries'][number]['status']): string {
  return status === 'applied' ? 'Applied' : 'Pending cleanup';
}

export function SavesScreen({ data }: { data: WorkspaceData }) {
  const { api } = useWorkspace();
  const installationId = data.activeInstallationId;
  const profileId = data.activeProfileId;

  const [store, setStore] = useState<SaveStore>(DEFAULT_STORE);
  const [reload, setReload] = useState(0);
  const [locations, setLocations] = useState<SaveLocation[]>([]);
  const [loadingLocations, setLoadingLocations] = useState(false);
  const [locationsError, setLocationsError] = useState<string | null>(null);
  const [selectedLocationId, setSelectedLocationId] = useState<string | null>(null);
  const [entries, setEntries] = useState<SaveEntry[]>([]);
  const [entriesAvailability, setEntriesAvailability] = useState<SaveAvailability | null>(null);
  const [entriesLocationId, setEntriesLocationId] = useState<string | null>(null);
  const [selectedEntries, setSelectedEntries] = useState<string[]>([]);
  const [kind, setKind] = useState<SaveChangeKind>('copy');
  const [destination, setDestination] = useState('');
  const [review, setReview] = useState<SaveChangePreview | null>(null);
  const [applied, setApplied] = useState<SaveChangeApplied | null>(null);
  const [alert, setAlert] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const locationRequest = useRef(0);
  const entriesRequest = useRef(0);
  const previewRequest = useRef(0);

  const scope = useMemo<SaveScope>(
    () => ({ installationId, profileId, store }),
    [installationId, profileId, store],
  );

  useEffect(() => {
    const read = api.saveLocations;
    const request = locationRequest.current + 1;
    locationRequest.current = request;
    entriesRequest.current += 1;
    setLocations([]);
    setSelectedLocationId(null);
    setEntries([]);
    setEntriesAvailability(null);
    setEntriesLocationId(null);
    setSelectedEntries([]);
    setDestination('');
    previewRequest.current += 1;
    setReview(null);
    setApplied(null);
    setAlert(null);
    setLocationsError(null);
    if (read === undefined) {
      setLocationsError('Local save inspection is unavailable in this workspace.');
      return;
    }
    setLoadingLocations(true);
    read(scope)
      .then((view) => {
        if (locationRequest.current === request) {
          setLocations(view.locations);
        }
      })
      .catch((error: unknown) => {
        if (locationRequest.current === request) {
          setLocationsError(messageOf(error));
        }
      })
      .finally(() => {
        if (locationRequest.current === request) {
          setLoadingLocations(false);
        }
      });
  }, [api, scope, reload]);

  const selectedLocation =
    locations.find((location) => location.id === selectedLocationId) ?? null;
  const live =
    selectedLocation !== null &&
    selectedLocation.availability === 'available' &&
    entriesLocationId === selectedLocation.id &&
    entriesAvailability === 'available';
  const destinations = locations.filter(
    (location) => location.id !== selectedLocationId && location.availability === 'available',
  );
  const selectedSaveEntries = entries.filter((entry) =>
    selectedEntries.includes(entry.relative),
  );

  async function chooseLocation(location: SaveLocation) {
    const request = entriesRequest.current + 1;
    entriesRequest.current = request;
    locationRequest.current += 1;
    setSelectedLocationId(location.id);
    setEntries([]);
    setEntriesAvailability(location.availability);
    setEntriesLocationId(null);
    setSelectedEntries([]);
    setDestination('');
    previewRequest.current += 1;
    setReview(null);
    setApplied(null);
    setAlert(null);
    if (location.availability !== 'available') {
      return;
    }
    const read = api.saveEntries;
    if (read === undefined) {
      setAlert('Local save entries are unavailable in this workspace.');
      return;
    }
    try {
      const view: SaveEntriesView = await read(scope, location.id);
      if (entriesRequest.current !== request) {
        return;
      }
      setEntries(view.entries);
      setEntriesAvailability(view.availability);
      setEntriesLocationId(location.id);
    } catch (error) {
      if (entriesRequest.current === request) {
        setAlert(messageOf(error));
      }
    }
  }

  function toggleEntry(relative: string) {
    setSelectedEntries((current) =>
      current.includes(relative)
        ? current.filter((entry) => entry !== relative)
        : [...current, relative],
    );
    previewRequest.current += 1;
    setReview(null);
    setApplied(null);
    setAlert(null);
  }

  function chooseKind(next: SaveChangeKind) {
    setKind(next);
    if (next === 'remove') {
      setDestination('');
    }
    previewRequest.current += 1;
    setReview(null);
    setApplied(null);
    setAlert(null);
  }

  async function preview() {
    const read = api.saveChangePreview;
    if (read === undefined || selectedLocation === null) {
      return;
    }
    if (selectedSaveEntries.length === 0 || (kind !== 'remove' && destination === '')) {
      return;
    }
    const changes: SaveChange[] = selectedSaveEntries.map((entry) => ({
      kind,
      source: {
        location: selectedLocation.id,
        relative: entry.relative,
        revision: entry.revision,
      },
      ...(kind === 'remove' ? {} : { destination }),
    }));
    const request = previewRequest.current + 1;
    previewRequest.current = request;
    setBusy(true);
    setAlert(null);
    setApplied(null);
    try {
      const view = await read(scope, changes);
      if (previewRequest.current !== request) {
        return;
      }
      setReview(view);
    } catch (error) {
      if (previewRequest.current !== request) {
        return;
      }
      setReview(null);
      const code = codeOf(error);
      setAlert(code === null ? messageOf(error) : `${code}: ${messageOf(error)}`);
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    const write = api.saveChangeApply;
    if (write === undefined || review === null) {
      return;
    }
    previewRequest.current += 1;
    setBusy(true);
    setAlert(null);
    try {
      const result = await write(review.installationId, review.planId);
      setApplied(result);
      if (result.entries.every((entry) => entry.status === 'applied')) {
        setReview(null);
      }
    } catch (error) {
      const code = codeOf(error);
      setAlert(code === null ? messageOf(error) : `${code}: ${messageOf(error)}`);
    } finally {
      setBusy(false);
    }
  }

  const canReview =
    live &&
    !busy &&
    selectedSaveEntries.length > 0 &&
    (kind === 'remove' || destination !== '');

  return (
    <main className="screen">
      <div className="screen__head">
        <div>
          <h1>Saves</h1>
          <p className="caption">
            Local save inventory for the active profile. A missing root is reported, never created.
          </p>
        </div>
        <div className="row">
          <label className="field">
            <span className="field-label">Store</span>
            <select
              className="select"
              aria-label="Store"
              value={store}
              disabled={busy}
              onChange={(event) => setStore(event.target.value as SaveStore)}
            >
              {SAVE_STORES.map((option) => (
                <option key={option} value={option}>
                  {option}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => setReload((current) => current + 1)}
          >
            Refresh save locations
          </button>
        </div>
      </div>

      {alert !== null && (
        <div className="empty" role="alert" style={{ borderColor: 'var(--error)' }}>
          <p>{alert}</p>
        </div>
      )}

      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)',
          gap: 16,
          alignItems: 'start',
        }}
      >
        <section
          role="region"
          aria-label="Save locations"
          className="stack"
          style={{ gap: 8 }}
        >
          <h2>Save locations</h2>
          {loadingLocations && <p className="caption">Reading save locations…</p>}
          {locationsError !== null && <p className="caption">{locationsError}</p>}
          {!loadingLocations && locationsError === null && locations.length === 0 && (
            <div className="empty">
              <h3>No save locations</h3>
              <p>Nothing was read or created.</p>
            </div>
          )}
          {locations.map((location) => {
            const selected = location.id === selectedLocationId;
            return (
              <button
                key={location.id}
                type="button"
                className="list-row"
                aria-pressed={selected}
                disabled={busy}
                onClick={() => void chooseLocation(location)}
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  alignItems: 'stretch',
                  gap: 4,
                  padding: '10px 12px',
                  border: '1px solid var(--border)',
                  borderRadius: 'var(--radius)',
                  background: selected ? 'var(--panel)' : 'transparent',
                  textAlign: 'left',
                }}
              >
                <span className="row row--between">
                  <strong>{locationLabel(location)}</strong>
                  <span className="badge">{location.availability}</span>
                </span>
                <span className="mono truncate">{location.path}</span>
                <span className="caption mono truncate">revision {location.revision || '—'}</span>
              </button>
            );
          })}
        </section>

        <section
          role="region"
          aria-label="Save entries"
          className="stack"
          style={{ gap: 8 }}
        >
          <h2>Save entries</h2>
          {selectedLocation === null && (
            <p className="caption">Choose a save location to inspect its entries.</p>
          )}
          {selectedLocation !== null && selectedLocation.availability !== 'available' && (
            <div className="empty">
              <p>{availabilityMessage(selectedLocation.availability)}</p>
            </div>
          )}
          {live && entries.length === 0 && (
            <div className="empty">
              <p>This save location has no reviewed entries.</p>
            </div>
          )}
          {live && entries.length > 0 && (
            <div className="stack" style={{ gap: 4 }}>
              {entries.map((entry) => (
                <label
                  key={entry.relative}
                  className="row"
                  style={{ gap: 8, padding: '6px 4px' }}
                >
                  <input
                    type="checkbox"
                    aria-label={`Select ${entry.relative}`}
                    checked={selectedEntries.includes(entry.relative)}
                    disabled={busy}
                    onChange={() => toggleEntry(entry.relative)}
                  />
                  <span className="mono">{entry.relative}</span>
                  <span className="caption mono truncate">{entry.revision}</span>
                </label>
              ))}
            </div>
          )}
        </section>
      </div>

      <section className="stack" style={{ gap: 10 }}>
        <h2>Save actions</h2>
        <div className="row" style={{ gap: 16 }}>
          {(['copy', 'move', 'remove'] as const).map((option) => (
            <label key={option} className="row" style={{ gap: 6 }}>
              <input
                type="radio"
                name="save-change-kind"
                value={option}
                checked={kind === option}
                disabled={!live || busy}
                onChange={() => chooseKind(option)}
              />
              {option.charAt(0).toUpperCase() + option.slice(1)}
            </label>
          ))}
        </div>
        {kind !== 'remove' && (
          <label className="field" style={{ maxWidth: 360 }}>
            <span className="field-label">Destination location</span>
            <select
              className="select"
              aria-label="Destination location"
              value={destination}
              disabled={!live || busy}
              onChange={(event) => {
                setDestination(event.target.value);
                previewRequest.current += 1;
                setReview(null);
                setApplied(null);
                setAlert(null);
              }}
            >
              <option value="">Choose a destination</option>
              {destinations.map((location) => (
                <option key={location.id} value={location.id}>
                  {locationLabel(location)} — {location.path}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="row">
          <button
            type="button"
            className="btn"
            disabled={!canReview}
            onClick={() => void preview()}
          >
            Review {kind}
          </button>
          {review !== null && (
            <button
              type="button"
              className="btn btn--primary"
              disabled={busy}
              onClick={() => void apply()}
            >
              Apply save change
            </button>
          )}
        </div>
      </section>

      {review !== null && (
        <section
          role="region"
          aria-label="Save change review"
          className="stack"
          style={{ gap: 6 }}
        >
          <h2>Save change review</h2>
          <p className="caption">
            Installation {review.installationId}, profile {review.profileId}, plan{' '}
            {review.planId}
          </p>
          {review.changes.map((change, index) => {
            const source = locations.find((location) => location.id === change.source.location);
            const target =
              change.destination === undefined
                ? null
                : (locations.find((location) => location.id === change.destination) ?? null);
            return (
              <div
                key={`${change.source.location}:${change.source.relative}:${index}`}
                className="stack"
                style={{ gap: 2, padding: '6px 0' }}
              >
                <p>
                  {change.kind} <span className="mono">{change.source.relative}</span> revision{' '}
                  <span className="mono">{change.source.revision}</span>
                </p>
                <p className="caption">
                  From {source === undefined ? change.source.location : locationLabel(source)}:{' '}
                  <span className="mono">{source?.path ?? ''}</span> revision{' '}
                  <span className="mono">{source?.revision ?? ''}</span>
                </p>
                {target !== null && (
                  <p className="caption">
                    To {locationLabel(target)}: <span className="mono">{target.path}</span>{' '}
                    revision <span className="mono">{target.revision}</span>
                  </p>
                )}
              </div>
            );
          })}
        </section>
      )}

      {applied !== null && (
        <section
          role="region"
          aria-label="Save change result"
          className="stack"
          style={{ gap: 6 }}
        >
          <h2>Save change result</h2>
          {applied.entries.map((entry, index) => (
            <p key={`${entry.source.location}:${entry.source.relative}:${index}`}>
              <span className="mono">{entry.source.relative}</span> · {entry.kind}
              {entry.destination === undefined ? '' : ` → ${entry.destination}`} ·{' '}
              {statusLabel(entry.status)}
              {entry.reason === undefined ? '' : ` · ${entry.reason}`}
            </p>
          ))}
        </section>
      )}
    </main>
  );
}
