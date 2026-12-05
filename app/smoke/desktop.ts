/**
 * Desktop shell smoke lane.
 *
 * Proves the built Tauri shell starts under a real WebKit webview, loads the
 * bundled frontend, renders the authoritative status view, and answers one
 * typed read-only command over its own IPC transport. There is no Vite dev
 * server, no mocked transport and no skipped attach: if the WebDriver cannot
 * start the app, this script fails.
 *
 * `status` is invoked on a fresh catalog root, so the expected result is the
 * real empty workspace with deploy and restore typed as unavailable. It never
 * asserts a deploy success.
 */

import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const driverUrl = process.env.MARDUK_DRIVER_URL ?? 'http://127.0.0.1:4444';
const here = dirname(fileURLToPath(import.meta.url));
const binary =
  process.env.MARDUK_DESKTOP_BINARY ??
  resolve(
    here,
    `../src-tauri/target/debug/marduk-desktop${process.platform === 'win32' ? '.exe' : ''}`,
  );
const attachTimeoutMs = Number(process.env.MARDUK_ATTACH_TIMEOUT_MS ?? 90_000);
const uiTimeoutMs = Number(process.env.MARDUK_UI_TIMEOUT_MS ?? 90_000);

/** Evaluated in the page. Reports only what the shell actually rendered. */
const DOM_STATE = `
  const root = document.getElementById('root');
  const shell = root && root.querySelector('.app__shell');
  const game = shell && shell.querySelector('[aria-label="Game installation"]');
  const profile = shell && shell.querySelector('[aria-label="Active profile"]');
  const emptyMods = shell && Array.from(shell.querySelectorAll('h2'))
    .some(function (heading) { return heading.textContent.trim() === 'No mods yet'; });
  return {
    documentTitle: document.title,
    game: game ? game.innerText : null,
    profile: profile ? profile.innerText : null,
    emptyMods: emptyMods === true,
  };
`;

interface DesktopState {
  documentTitle: string;
  game: string | null;
  profile: string | null;
  emptyMods: boolean;
}

/** Evaluated in the page on failure. Captures the rendered state for diagnosis. */
const DIAG_STATE = `
  const alertNodes = Array.from(document.querySelectorAll('[role="alert"], .notice, .error'));
  const alertText = alertNodes.length
    ? alertNodes.map(function (node) { return (node.textContent || '').trim(); }).filter(Boolean).join('\\n')
    : (document.body ? (document.body.textContent || '').trim() : '');
  const internals = window.__TAURI_INTERNALS__;
  return {
    documentTitle: document.title,
    locationHref: location.href,
    bodyHtml: document.body ? document.body.innerHTML.slice(0, 2000) : '',
    alertText: alertText.slice(0, 4000),
    tauriInternalsExists: typeof internals !== 'undefined' && internals !== null,
    tauriInvokeIsFunction: !!(internals && typeof internals.invoke === 'function'),
  };
`;

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

function sleep(ms: number): Promise<void> {
  return new Promise((done) => setTimeout(done, ms));
}

function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface WebDriverResponse {
  sessionId?: string;
}

async function http(
  method: string,
  path: string,
  body?: unknown,
  timeoutMs = 30_000,
): Promise<unknown> {
  const response = await fetch(`${driverUrl}${path}`, {
    method,
    headers: body === undefined ? undefined : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs),
  });
  const text = await response.text();
  let payload: { value?: unknown };
  try {
    payload = text === '' ? {} : JSON.parse(text);
  } catch {
    throw new Error(`${method} ${path} returned non-JSON (${response.status}): ${text.slice(0, 500)}`);
  }
  if (!response.ok) {
    throw new Error(`${method} ${path} failed (${response.status}): ${text.slice(0, 1000)}`);
  }
  return payload.value;
}

async function waitForDriver(): Promise<void> {
  const deadline = Date.now() + attachTimeoutMs;
  let last = 'no response';
  while (Date.now() < deadline) {
    try {
      await http('GET', '/status', undefined, 5_000);
      return;
    } catch (error) {
      last = describe(error);
      await sleep(500);
    }
  }
  throw new Error(
    `WebDriver never answered at ${driverUrl} within ${attachTimeoutMs}ms; last error: ${last}`,
  );
}

async function fetchBrowserConsoleMessages(sessionId: string): Promise<unknown[] | null> {
  const attempts: Array<() => Promise<unknown>> = [
    () => http('POST', `/session/${sessionId}/log`, { type: 'browser' }, 10_000),
    () => http('GET', `/session/${sessionId}/log?type=browser`, undefined, 10_000),
  ];
  for (const attempt of attempts) {
    try {
      const value = await attempt();
      if (Array.isArray(value)) return value;
      if (value && typeof value === 'object' && Array.isArray((value as { value?: unknown }).value)) {
        return (value as { value: unknown[] }).value;
      }
      if (value !== null && value !== undefined) return [value];
    } catch {
      // driver may not expose browser logs; try the next shape
    }
  }
  return null;
}

async function waitFor<T>(
  label: string,
  timeoutMs: number,
  probe: () => Promise<T | null>,
): Promise<T> {
  const deadline = Date.now() + timeoutMs;
  let last = 'not ready';
  while (Date.now() < deadline) {
    try {
      const value = await probe();
      if (value !== null) return value;
    } catch (error) {
      last = describe(error);
    }
    await sleep(500);
  }
  throw new Error(`timed out after ${timeoutMs}ms waiting for ${label}; last: ${last}`);
}

let sessionId: string | null = null;
let execute: ((script: string) => Promise<unknown>) | null = null;
let executeAsync: ((script: string) => Promise<unknown>) | null = null;

try {
  assert(
    existsSync(binary),
    `desktop binary is missing at ${binary}; build app/src-tauri before running the smoke lane`,
  );

  await waitForDriver();

  const session = (await http(
    'POST',
    '/session',
    { capabilities: { alwaysMatch: { 'tauri:options': { application: binary } } } },
    attachTimeoutMs,
  )) as WebDriverResponse;
  assert(
    typeof session?.sessionId === 'string' && session.sessionId.length > 0,
    `driver did not return a sessionId: ${JSON.stringify(session)}`,
  );
  sessionId = session.sessionId;

  execute = (script: string): Promise<unknown> =>
    http('POST', `/session/${sessionId}/execute/sync`, { script, args: [] }, 60_000);
  executeAsync = (script: string): Promise<unknown> =>
    http('POST', `/session/${sessionId}/execute/async`, { script, args: [] }, 60_000);

  // The driver can attach to the webview before it has loaded the workspace.
  const rendered = await waitFor('the desktop workspace to load', uiTimeoutMs, async () => {
    const state = (await execute(DOM_STATE)) as DesktopState;
    return state.game !== null && state.profile !== null ? state : null;
  });
  assert(rendered.documentTitle === 'Marduk', `document title was ${JSON.stringify(rendered.documentTitle)}`);
  assert(rendered.game?.includes('No game'), `desktop game selector was ${JSON.stringify(rendered.game)}`);
  assert(rendered.profile?.includes('No profile'), `desktop profile selector was ${JSON.stringify(rendered.profile)}`);
  assert(rendered.emptyMods, 'desktop did not render the empty mod list');

  const nativeTitle = await http('GET', `/session/${sessionId}/title`);
  assert(nativeTitle === 'Marduk', `native window title was ${JSON.stringify(nativeTitle)}`);

  // An invalid installation ID must reach Workspace and get a typed refusal,
  // not fail IPC routing or capability checks. These requests cannot publish.
  const groupCommands = (await executeAsync(`
    const done = arguments[arguments.length - 1];
    const installationId = '0';
    const transfer = {
      sourceProfileId: '1', sourceMemberId: '1', targetProfileId: '2',
      action: { kind: 'link' },
    };
    const requests = {
      group_preview: { installationId, change: { kind: 'create', name: 'Smoke', members: ['1'] } },
      group_apply: { installationId, planId: '1' },
      profile_transfer_preview: { installationId, transfer },
      profile_transfer_apply: { installationId, action: { kind: 'apply', planId: '1', transfer } },
    };
    Promise.all(Object.entries(requests).map(async function ([command, args]) {
      try {
        const result = await window.__TAURI_INTERNALS__.invoke(command, args);
        return { command, reached: result.ok === false && result.error.code === 'InvalidRequest', result };
      } catch (error) {
        return { command, reached: false, error: String(error) };
      }
    })).then(done);
  `)) as { reached: boolean }[];
  assert(
    groupCommands.length === 4 && groupCommands.every(({ reached }) => reached),
    `group commands did not all reach Workspace: ${JSON.stringify(groupCommands)}`,
  );

  // Check that the real status command agrees with the rendered workspace.
  const invoked = (await executeAsync(`
    const done = arguments[arguments.length - 1];
    const internals = window.__TAURI_INTERNALS__;
    if (!internals || typeof internals.invoke !== 'function') {
      done({ transport: false, error: '__TAURI_INTERNALS__.invoke is absent' });
      return;
    }
    internals.invoke('status').then(
      function (value) { done({ transport: true, value: value }); },
      function (error) { done({ transport: true, error: String(error) }); },
    );
  `)) as { transport: boolean; value?: unknown; error?: string };

  assert(
    invoked.transport === true,
    `the shell is missing its typed command transport: ${invoked.error ?? 'unknown'}`,
  );
  assert(invoked.error === undefined, `the status command failed: ${invoked.error}`);

  const envelope = invoked.value as {
    ok?: boolean;
    error?: unknown;
    result?: {
      installation?: unknown;
      profile?: unknown;
      availability?: {
        deploy?: { available?: unknown; blocker?: { code?: unknown } };
        restore?: { available?: unknown; blocker?: { code?: unknown } };
      };
      pending?: unknown;
    };
  };
  assert(envelope !== null && typeof envelope === 'object', 'status returned no envelope');
  assert(
    envelope.ok === true,
    `status refused a fresh workspace: ${JSON.stringify(envelope.error)}`,
  );
  const result = envelope.result;
  assert(result !== null && typeof result === 'object', 'status envelope had no result');
  assert(result.installation === null, 'fresh app data unexpectedly bound an installation');
  assert(result.profile === null, 'fresh app data unexpectedly selected a profile');
  for (const action of ['deploy', 'restore'] as const) {
    const availability = result.availability?.[action];
    assert(
      availability?.available === false && availability.blocker?.code === 'UnsupportedTarget',
      `${action} should be blocked without an installation: ${JSON.stringify(availability)}`,
    );
  }
  assert(result.pending === null, 'fresh workspace reported pending work');

  console.log('desktop smoke passed: empty workspace, no game or profile, deploy/restore unavailable');
} catch (error) {
  console.error(`desktop smoke failed: ${describe(error)}`);
  if (sessionId !== null && execute !== null) {
    try {
      const diag = (await execute(DIAG_STATE)) as {
        documentTitle?: string;
        locationHref?: string;
        bodyHtml?: string;
        alertText?: string;
        tauriInternalsExists?: boolean;
        tauriInvokeIsFunction?: boolean;
      } | null;
      if (diag) {
        console.error(`document title: ${diag.documentTitle ?? '(none)'}`);
        console.error(`location.href: ${diag.locationHref ?? '(none)'}`);
        console.error(`body.innerHTML (first 2000 chars):\n${diag.bodyHtml ?? ''}`);
        console.error(`alert/notice/error text: ${diag.alertText ?? '(none)'}`);
        console.error(
          `window.__TAURI_INTERNALS__ exists: ${diag.tauriInternalsExists === true}; invoke is function: ${diag.tauriInvokeIsFunction === true}`,
        );
      }
    } catch (diagError) {
      console.error(`diagnostic DOM capture failed: ${describe(diagError)}`);
    }
    try {
      const consoleMessages = await fetchBrowserConsoleMessages(sessionId);
      if (consoleMessages !== null) {
        console.error(`captured browser console messages (${consoleMessages.length}):`);
        for (const message of consoleMessages) {
          console.error(typeof message === 'string' ? message : JSON.stringify(message));
        }
      }
    } catch (consoleError) {
      // skip silently if the driver does not expose console messages
    }
  }
  process.exitCode = 1;
} finally {
  if (sessionId !== null) {
    await http('DELETE', `/session/${sessionId}`, undefined, 10_000).catch(() => {});
  }
}
