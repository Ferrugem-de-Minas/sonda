/**
 * Runs the script of an extension in a worker of its own. It has no page, no network, no storage
 * and no way to reach the rest of the app: everything goes through the messages answered here.
 */
export type HostCall = (method: string, args: unknown[]) => Promise<unknown>;

/** Runs before the extension: takes away what a worker can reach, and leaves `sonda`. */
export const PRELUDE = `(() => {
  const post = self.postMessage.bind(self);
  const listen = self.addEventListener.bind(self);
  for (const name of ['fetch', 'XMLHttpRequest', 'WebSocket', 'WebSocketStream', 'WebTransport', 'EventSource', 'RTCPeerConnection', 'importScripts', 'Worker', 'SharedWorker', 'indexedDB', 'caches', 'cookieStore', 'BroadcastChannel', 'FileReaderSync', 'Notification', 'navigator', 'webkitRequestFileSystem', 'webkitRequestFileSystemSync', 'webkitResolveLocalFileSystemURL', 'webkitResolveLocalFileSystemSyncURL', 'postMessage', 'onmessage', 'location', 'origin']) {
    for (let o = self; o; o = Object.getPrototypeOf(o)) try { delete o[name]; } catch {}
    try { Object.defineProperty(self, name, { value: undefined, configurable: false, writable: false }); } catch {}
  }
  const commands = new Map();
  const waiting = new Map();
  let next = 0;
  const call = (method, ...args) => new Promise((ok, fail) => { waiting.set(++next, { ok, fail }); post({ call: next, method, args }); });
  const sonda = { command: (id, run) => { if (typeof run !== 'function') throw new TypeError('sonda.command(id, function)'); commands.set(String(id), run); } };
  for (const m of ['columns', 'query', 'execute', 'openEditor', 'copy', 'save', 'ask']) sonda[m] = (...a) => call(m, ...a);
  sonda.notify = (text) => void call('notify', String(text)).catch(() => {});
  let quote = '"';
  sonda.quote = (name) => { const [a, b] = quote === '[' ? ['[', ']'] : [quote, quote]; return a + String(name).split(b).join(b + b) + b; };
  Object.defineProperty(self, 'sonda', { value: Object.freeze(sonda), writable: false, configurable: false });
  listen('message', async (e) => {
    const m = e.data;
    if (m.answer) {
      const w = waiting.get(m.answer);
      waiting.delete(m.answer);
      if (w) m.error === undefined ? w.ok(m.value) : w.fail(new Error(m.error));
    } else if (m.run) {
      try {
        const f = commands.get(m.run);
        if (!f) throw new Error('the script has no sonda.command("' + m.run + '")');
        quote = m.quote;
        await f(m.input);
        post({ done: true });
      } catch (x) { post({ done: true, error: String((x && x.message) || x) }); }
    }
  });
})();
`;

const QUIET = 60_000;

/** Runs one command and ends the worker. A script stuck for a minute without asking for anything is stopped. */
export function runInWorker(code: string, command: string, input: unknown, quote: string, host: HostCall): { done: Promise<void>; stop: () => void } {
  const url = URL.createObjectURL(new Blob([PRELUDE, code], { type: 'text/javascript' }));
  const worker = new Worker(url);
  let stop = () => {};
  const done = new Promise<void>((ok, fail) => {
    let timer: ReturnType<typeof setTimeout>;
    let pending = 0;
    const end = (error?: string) => {
      clearTimeout(timer);
      worker.terminate();
      URL.revokeObjectURL(url);
      if (error === undefined) ok();
      else fail(new Error(error));
    };
    const watch = () => {
      clearTimeout(timer);
      if (!pending) timer = setTimeout(() => end('the extension took more than a minute and was stopped'), QUIET);
    };
    stop = () => end('stopped');
    worker.onerror = (e) => (e.preventDefault(), end(e.message ? `${e.message}${e.lineno ? ` (line ${Math.max(1, e.lineno - PRELUDE.split('\n').length + 1)})` : ''}` : 'the script could not be read'));
    worker.onmessage = async ({ data }) => {
      if (data?.done) return end(data.error);
      if (typeof data?.call !== 'number' || typeof data.method !== 'string' || !Array.isArray(data.args)) return;
      // While the app works or the person decides, the clock stops.
      pending++;
      watch();
      let answer: { answer: number; value?: unknown; error?: string };
      try {
        answer = { answer: data.call, value: await host(data.method, data.args) };
      } catch (e) {
        answer = { answer: data.call, error: String((e as Error).message ?? e) };
      }
      pending--;
      watch();
      worker.postMessage(answer);
    };
    watch();
    worker.postMessage({ run: command, input, quote });
  });
  return { done, stop: () => stop() };
}
