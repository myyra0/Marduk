import { createTauriTransport, type InvokeFn, type WorkspaceTransport } from '../transport/client';

/** Keep normal workspace reads on their fixture; exercise selected commands through Tauri's wire. */
export function desktopCommands(
  methods: readonly (keyof WorkspaceTransport)[],
  respond: InvokeFn,
): { calls: [string, Record<string, unknown>?][]; transport: Partial<WorkspaceTransport> } {
  const calls: [command: string, args?: Record<string, unknown>][] = [];
  const native = createTauriTransport((command, args) => {
    calls.push(args === undefined ? [command] : [command, args]);
    return respond(command, args);
  });
  return { calls, transport: Object.fromEntries(methods.map((method) => [method, native[method]])) };
}

export function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((settle) => { resolve = settle; });
  return { promise, resolve };
}
