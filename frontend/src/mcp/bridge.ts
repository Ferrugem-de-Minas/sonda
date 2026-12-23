/**
 * Serves the requests that arrive through MCP (see src-tauri/src/mcp.rs): checks them, queues them,
 * asks in the window when needed and keeps what was done so it can be undone.
 * The tools live in handle.ts.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import tools from "./tools.json";

export type Args = Record<string, any>;

/** A field the person fills in the window. Passwords come in this way and never go through Claude. */
export interface Field {
  key: string;
  label: string;
  secret?: boolean;
  optional?: boolean;
  /** Only this text confirms. */
  match?: string;
}

export interface Question {
  title: string;
  items: string[];
  yes: string;
  fields: Field[];
  answer: (values: Record<string, string> | null) => void;
}

export interface Call {
  cancelled: () => boolean;
  /** Called when whoever asked gives up halfway. */
  onCancel: (stop: () => void) => void;
  /** Only returns if the person confirms in the window. */
  confirm: (title: string, items: string[], yes: string) => Promise<void>;
  /** Like `confirm`, with fields to fill in. */
  ask: (title: string, items: string[], yes: string, fields: Field[]) => Promise<Record<string, string>>;
  /** Notes what was done. `undo` returns false when the item changed afterwards and was left alone. */
  done: (label: string, undo?: () => Promise<boolean>) => void;
}

export type Handler = (args: Args, call: Call) => Promise<string>;

interface Step {
  label: string;
  undo?: () => Promise<boolean>;
}

export interface Entry {
  at: number;
  last: number;
  steps: Step[];
  undone: boolean;
  kept: number;
}

/** An observable value, for the screen to follow. */
export class Cell<T> {
  private listeners = new Set<() => void>();
  constructor(private value: T) {}
  get = () => this.value;
  set = (value: T) => {
    this.value = value;
    this.listeners.forEach((f) => f());
  };
  subscribe = (f: () => void) => {
    this.listeners.add(f);
    return () => void this.listeners.delete(f);
  };
}

interface Tool {
  name: string;
  inputSchema: Schema;
  annotations: { readOnlyHint: boolean };
}

export const questions = new Cell<Question[]>([]);
export const history = new Cell<Entry[]>([]);

/** No answer from the person in this time counts as "no". */
const CONFIRM_TIMEOUT = 4.5 * 60 * 1000;
/** Changes less than a minute apart count as one request. */
const SAME_REQUEST = 60_000;
/** Under the reply limit of Claude Code (25 thousand tokens). */
const MAX_REPLY = 60_000;

export const DECLINED = "The user did not confirm in the Sonda window. Nothing was done.";

// ---------- history ----------

function record(step: Step) {
  const all = history.get();
  const last = all[all.length - 1];
  const now = Date.now();
  if (last && !last.undone && now - last.last < SAME_REQUEST) {
    history.set([...all.slice(0, -1), { ...last, last: now, steps: [...last.steps, step] }]);
  } else {
    history.set([...all.slice(-49), { at: now, last: now, steps: [step], undone: false, kept: 0 }]);
  }
}

/** The last request that can still be undone. Only that one: earlier ones may depend on what came later. */
export function undoable(): Entry | undefined {
  return history.get().filter((e) => !e.undone && e.steps.some((s) => s.undo)).at(-1);
}

async function undo(entry: Entry): Promise<Entry> {
  let current = entry;
  const update = (patch: Partial<Entry>) => {
    const next = { ...current, ...patch };
    history.set(history.get().map((e) => (e === current ? next : e)));
    current = next;
  };
  for (let i = entry.steps.length - 1; i >= 0; i--) {
    const step = current.steps[i];
    if (!step.undo) continue;
    const ok = await step.undo();
    // What already went back does not go back again if the next one fails.
    update({ kept: current.kept + (ok ? 0 : 1), steps: current.steps.map((s, j) => (j === i ? { label: s.label } : s)) });
  }
  update({ undone: true });
  return current;
}

/** The "Undo" button on the screen, in the same queue as the requests. */
export const undoFromScreen = (entry: Entry) =>
  enqueue(async () => {
    if (undoable() === entry) await undo(entry);
  });

export async function undoLast(): Promise<string> {
  const entry = undoable();
  if (!entry) throw new Error("there is nothing done from the terminal that can be undone");
  const labels = entry.steps.filter((s) => s.undo).map((s) => `- ${s.label}`);
  const { kept } = await undo(entry);
  return `undone:\n${labels.join("\n")}${kept ? `\n${kept} item(s) were left as they are, because they changed afterwards` : ""}`;
}

/** Undoes by writing the previous value back, if nobody changed it since. */
export function restore<T>(read: () => Promise<T>, after: T, write: () => Promise<unknown>): () => Promise<boolean> {
  const expected = stable(after);
  return async () => {
    if (stable(await read()) !== expected) return false;
    await write();
    return true;
  };
}

const stable = (v: unknown): string =>
  JSON.stringify(v, (_, x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x)) ?? "undefined";

// ---------- arguments and replies ----------

interface Schema {
  type?: string;
  enum?: unknown[];
  properties?: Record<string, Schema>;
  required?: string[];
  items?: Schema;
  minimum?: number;
  maximum?: number;
  maxItems?: number;
  minItems?: number;
}

/** Checks the arguments against the inputSchema. Returns the first problem. */
export function invalid(value: unknown, schema: Schema, path = ""): string | null {
  const at = path || "the arguments";
  if (schema.enum && !schema.enum.includes(value)) return `${at} must be one of: ${schema.enum.join(", ")}`;
  switch (schema.type) {
    case "object": {
      if (typeof value !== "object" || value === null || Array.isArray(value)) return `${at} must be an object`;
      const props = schema.properties;
      const missing = schema.required?.find((k) => (value as Args)[k] === undefined);
      if (missing) return `missing "${path ? `${path}.` : ""}${missing}"`;
      if (!props) return null;
      for (const [k, v] of Object.entries(value)) {
        if (!props[k]) return `unknown parameter "${path ? `${path}.` : ""}${k}"; the valid ones are: ${Object.keys(props).join(", ") || "none"}`;
        const bad = v === undefined ? null : invalid(v, props[k], path ? `${path}.${k}` : k);
        if (bad) return bad;
      }
      return null;
    }
    case "array": {
      if (!Array.isArray(value)) return `${at} must be a list`;
      if (schema.maxItems !== undefined && value.length > schema.maxItems) return `${at} accepts up to ${schema.maxItems} items`;
      if (schema.minItems !== undefined && value.length < schema.minItems) return `${at} needs at least ${schema.minItems} item(s)`;
      for (const [i, v] of value.entries()) {
        const bad = schema.items && invalid(v, schema.items, `${path}[${i}]`);
        if (bad) return bad;
      }
      return null;
    }
    case "string":
      return typeof value === "string" ? null : `${at} must be a text`;
    case "boolean":
      return typeof value === "boolean" ? null : `${at} must be true or false`;
    case "integer":
    case "number":
      if (typeof value !== "number" || !Number.isFinite(value) || (schema.type === "integer" && !Number.isInteger(value))) return `${at} must be a number`;
      if (schema.minimum !== undefined && value < schema.minimum) return `${at} must be at least ${schema.minimum}`;
      if (schema.maximum !== undefined && value > schema.maximum) return `${at} must be at most ${schema.maximum}`;
      return null;
  }
  return null;
}

export const HIDDEN = "‹hidden›";
const SECRET_NAME = /pass(word|wd|phrase)?$|senha|secret|token|cookie|credential|api[-_]?key|private[-_]?key|authorization/i;
// [pattern, what stays]. No lookbehind: older WebKits would not open the app.
const SECRET_VALUE: [RegExp, string][] = [
  [/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(-----END [A-Z ]*PRIVATE KEY-----|$)/g, HIDDEN],
  [/\b(?:xox[a-z]-|gh[pousr]_|github_pat_|glpat-|sk-|AKIA|ASIA)[A-Za-z0-9_-]{10,}/g, HIDDEN],
  [/\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*/g, HIDDEN],
  [/\b(Bearer|Basic) [A-Za-z0-9._~+/=-]{8,}/g, `$1 ${HIDDEN}`],
  [/\b([a-z][a-z0-9+.-]*:\/\/[^\s:/@]*:)[^\s@/]+@/gi, `$1${HIDDEN}@`],
  // SECRET=value, "api_key": "value", password: value
  [/([\w-]*(?:password|passwd|senha|secret|token|api[_-]?key)["']?[ \t]*[=:][ \t]*["']?)[^\s"',;{}[\]()]{3,}/gi, `$1${HIDDEN}`],
];

export const hideText = (text: string) => SECRET_VALUE.reduce((t, [re, kept]) => t.replace(re, kept), text);

/** Replaces secrets with the mark, by the name of the field or the shape of the value. */
export function hide<T>(value: T, name = ""): T {
  if (typeof value === "string") return (value && SECRET_NAME.test(name) ? HIDDEN : hideText(value)) as T;
  if (Array.isArray(value)) return value.map((v) => hide(v, name)) as T;
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, hide(v, k)])) as T;
  return value;
}

/** An object as short text for Claude, without secrets or empty fields. */
export const show = (value: unknown): string =>
  JSON.stringify(hide(value), (_, v) => (v === null || v === "" || (Array.isArray(v) && !v.length) ? undefined : v), 1) ?? "nothing";

const cut = (text: string) => (text.length > MAX_REPLY ? `${text.slice(0, MAX_REPLY)}\n… cut: ${text.length - MAX_REPLY} more characters. Ask for less at a time.` : text);

/** Finds an item by id or name, ignoring case. */
export function find<T>(list: T[], wanted: string, keys: (item: T) => string[], what: string): T {
  const same = (a: string) => a.trim().toLowerCase() === wanted.trim().toLowerCase();
  const byKey = list.filter((i) => same(keys(i)[0]));
  const matches = byKey.length ? byKey : list.filter((i) => keys(i).some(same));
  if (matches.length === 1) return matches[0];
  if (matches.length) throw new Error(`more than one ${what} is called "${wanted}"; use the id: ${matches.map((m) => keys(m)[0]).join(", ")}`);
  const names = list.slice(0, 40).map((i) => keys(i)[1] ?? keys(i)[0]);
  throw new Error(`${what} not found: "${wanted}". ${names.length ? `There is: ${names.join("; ")}` : `There is no ${what} yet.`}`);
}

/** The app does not know which folder the terminal is in, so paths must be complete. */
export function absolute(path: string): string {
  if (!/^([A-Za-z]:[\\/]|\/)/.test(path)) throw new Error(`use an absolute path instead of "${path}"`);
  return path;
}

export function message(e: unknown): string {
  if (e instanceof Error) return e.message;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}

// ---------- serving ----------

// One change at a time, so the next sees the result of the previous one. Reads do not wait.
let queue: Promise<unknown> = Promise.resolve();
function enqueue<T>(work: () => Promise<T>): Promise<T> {
  const result = queue.then(work);
  queue = result.catch(() => {});
  return result;
}

export async function run(handlers: Record<string, Handler>, name: string, args: Args | null | undefined, call: Call): Promise<string> {
  const tool = (tools as unknown as Tool[]).find((t) => t.name === name);
  if (!tool || !Object.hasOwn(handlers, name)) throw new Error(`unknown tool: ${name}`);
  const bad = invalid(args ?? {}, tool.inputSchema);
  if (bad) throw new Error(bad);
  const work = async () => {
    if (call.cancelled()) throw new Error("canceled");
    return cut(await handlers[name](args ?? {}, call));
  };
  return tool.annotations.readOnlyHint ? work() : enqueue(work);
}

/** Draws attention to the window while there is something for the person to answer. */
export const attention = (on: boolean) => invoke("mcp_attention", { on }).catch(() => {});

function callFor(id: string, stops: Map<string, Set<() => void>>): Call {
  const cancelled = () => !stops.has(id);
  const ask: Call["ask"] = (title, items, yes, fields) =>
    new Promise((resolve, reject) => {
      if (cancelled()) return reject(new Error("canceled"));
      const question: Question = {
        title,
        items,
        yes,
        fields,
        answer: (values) => {
          clearTimeout(timer);
          stops.get(id)?.delete(no);
          questions.set(questions.get().filter((q) => q !== question));
          if (!questions.get().length) attention(false);
          if (values) resolve(values);
          else reject(new Error(DECLINED));
        },
      };
      const no = () => question.answer(null);
      const timer = setTimeout(no, CONFIRM_TIMEOUT);
      stops.get(id)?.add(no);
      questions.set([...questions.get(), question]);
      attention(true);
    });
  return {
    cancelled,
    onCancel: (stop) => void stops.get(id)?.add(stop),
    ask,
    confirm: async (title, items, yes) => void (await ask(title, items, yes, [])),
    done: (label, undo) => record({ label, undo }),
  };
}

/** Connects the app to the terminal while the window exists. */
export function startMcp(handlers: Record<string, Handler>): () => void {
  const stops = new Map<string, Set<() => void>>();
  const cancel = (id: string) => {
    const pending = stops.get(id);
    stops.delete(id);
    pending?.forEach((stop) => stop());
  };
  const calm = () => void attention(false);
  const listeners = Promise.all([
    listen<{ id: string; tool: string; args: Args | null }>("mcp-call", ({ payload: { id, tool, args } }) => {
      stops.set(id, new Set());
      run(handlers, tool, args, callFor(id, stops))
        .then(
          (text) => ({ ok: true, text }),
          (e) => ({ ok: false, text: hideText(message(e)) }),
        )
        .then((reply) => invoke("mcp_reply", { id, ...reply }))
        .finally(() => stops.delete(id));
    }),
    listen<string>("mcp-cancel", ({ payload }) => cancel(payload)),
  ]);
  listeners.then(() => invoke("mcp_ready", { ready: true }));
  window.addEventListener("focus", calm);
  return () => {
    invoke("mcp_ready", { ready: false });
    window.removeEventListener("focus", calm);
    [...stops.keys()].forEach(cancel);
    listeners.then((off) => off.forEach((f) => f()));
  };
}

/** For tests: answers the questions with `answer` and collects what was asked. */
export function testCall(answer: (q: { title: string; items: string[]; fields: Field[] }) => Record<string, string> | null = () => ({})): Call & { asked: string[] } {
  const asked: string[] = [];
  const ask: Call["ask"] = async (title, items, _yes, fields) => {
    asked.push([title, ...items].join("\n"));
    const values = answer({ title, items, fields });
    if (!values) throw new Error(DECLINED);
    return values;
  };
  return { asked, cancelled: () => false, onCancel: () => {}, ask, confirm: async (t, i, y) => void (await ask(t, i, y, [])), done: (label, undo) => record({ label, undo }) };
}
