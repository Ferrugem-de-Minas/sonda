// In-browser stand-in for the backend, used by the published prototype.
// It holds a small sample store and understands simple SELECTs on its tables.
import type { GitCommit } from './generated/GitCommit';
import type { GitStatus } from './generated/GitStatus';
import { tr } from '../lib/i18n';
import type { Cell, ColumnInfo, ConstraintMeta, IndexMeta, ObjectInfo, ResultSet, TableDetails, ValueKind } from './types';

type Table = { schema: string; name: string; kind: string; comment: string | null; cols: [string, string, ValueKind][]; rows: Cell[][]; pk: string[] };

function rnd(seed: number) {
  let s = seed;
  return () => ((s = (s * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
}

const first = ['Ana', 'Bruno', 'Carla', 'Diego', 'Elisa', 'Fábio', 'Gabriela', 'Heitor', 'Isabela', 'João', 'Larissa', 'Marcelo', 'Natália', 'Otávio', 'Paula', 'Rafael', 'Sofia', 'Tiago', 'Vitória', 'Yuri'];
const last = ['Silva', 'Souza', 'Oliveira', 'Pereira', 'Lima', 'Carvalho', 'Ribeiro', 'Almeida', 'Costa', 'Gomes', 'Martins', 'Araújo'];
const cities = ['São Paulo', 'Rio de Janeiro', 'Belo Horizonte', 'Curitiba', 'Porto Alegre', 'Recife', 'Salvador', 'Fortaleza', 'Goiânia', 'Florianópolis'];
const products = ['Café especial 500 g', 'Moedor manual', 'Prensa francesa', 'Chaleira bico de ganso', 'Filtro de papel 100 un', 'Xícara de cerâmica', 'Balança de precisão', 'Garrafa térmica 1 L', 'Coador de pano', 'Kit degustação'];

function pad(n: number, w = 2) {
  return String(n).padStart(w, '0');
}

function build(): Table[] {
  const r = rnd(7);
  const clientes: Cell[][] = [];
  for (let i = 1; i <= 1200; i++) {
    const n = `${first[Math.floor(r() * first.length)]} ${last[Math.floor(r() * last.length)]}`;
    const d = new Date(Date.UTC(2023, 0, 1) + Math.floor(r() * 1000) * 86400000 + Math.floor(r() * 86400) * 1000);
    clientes.push([
      i,
      n,
      i % 17 === 0 ? null : `${n.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(' ', '.')}${i}@exemplo.com.br`,
      cities[Math.floor(r() * cities.length)],
      `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())}-03`,
      r() > 0.15,
      JSON.stringify({ newsletter: r() > 0.5, tema: r() > 0.6 ? 'escuro' : 'claro' }),
    ]);
  }
  const produtos: Cell[][] = products.map((p, i) => [i + 1, `SKU-${pad(i + 1, 5)}`, p, (Math.round((20 + r() * 480) * 100) / 100).toFixed(2), Math.floor(r() * 400), i % 4 === 0 ? null : `{${Math.floor(r() * 30)},${Math.floor(r() * 20)},${Math.floor(r() * 10)}}`]);
  const status = ['novo', 'pago', 'enviado', 'cancelado'];
  const pedidos: Cell[][] = [];
  for (let i = 1; i <= 8000; i++) {
    const d = new Date(Date.UTC(2026, 0, 1) + i * 17 * 60000);
    pedidos.push([
      i,
      1 + Math.floor(r() * 1200),
      status[Math.floor(r() * 4)],
      (Math.round(r() * 120000) / 100).toFixed(2),
      `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:00`,
      `${Math.floor(r() * 10)} days ${pad(Math.floor(r() * 24))}:00:00`,
    ]);
  }
  const resumo: Cell[][] = cities.map((c) => [c, clientes.filter((x) => x[3] === c).length, (r() * 900000).toFixed(2)]);
  return [
    { schema: 'loja', name: 'clientes', kind: 'table', comment: 'Clientes cadastrados', pk: ['id'], rows: clientes, cols: [['id', 'int8', 'number'], ['nome', 'text', 'text'], ['email', 'citext', 'text'], ['cidade', 'varchar', 'text'], ['criado_em', 'timestamptz', 'date'], ['ativo', 'bool', 'bool'], ['preferencias', 'jsonb', 'json']] },
    { schema: 'loja', name: 'pedidos', kind: 'table', comment: null, pk: ['id'], rows: pedidos, cols: [['id', 'int8', 'number'], ['cliente_id', 'int8', 'number'], ['status', 'status_pedido', 'text'], ['total', 'numeric', 'number'], ['feito_em', 'timestamp', 'date'], ['prazo', 'interval', 'date']] },
    { schema: 'loja', name: 'produtos', kind: 'table', comment: 'Catálogo', pk: ['id'], rows: produtos, cols: [['id', 'int4', 'number'], ['sku', 'varchar', 'text'], ['nome', 'text', 'text'], ['preco', 'numeric', 'number'], ['estoque', 'int4', 'number'], ['dimensoes', '_int4', 'array']] },
    { schema: 'loja', name: 'vendas_por_cidade', kind: 'view', comment: null, pk: [], rows: resumo, cols: [['cidade', 'varchar', 'text'], ['clientes', 'int8', 'number'], ['receita', 'numeric', 'number']] },
  ];
}

let tables: Table[] | null = null;
const T = () => (tables ??= build());

const connections = [
  { id: 'demo-pg', name: 'Loja · produção', driver: 'postgres', host: 'db.loja.internal', port: 5432, database: 'loja', user: 'leitura', password: null, savePassword: true, hasPassword: true, sslMode: 'require', file: null, color: '#e8452c', readOnly: true, environment: 'production' },
  { id: 'demo-my', name: 'Analytics', driver: 'mysql', host: '10.0.4.12', port: 3306, database: 'analytics', user: 'albert', password: null, savePassword: true, hasPassword: true, sslMode: null, file: null, color: '#4fc1c6', readOnly: false, environment: 'production' },
  { id: 'demo-lite', name: 'notas.sqlite', driver: 'sqlite', host: '', port: null, database: '', user: '', password: null, savePassword: false, sslMode: null, file: '~/Documentos/notas.sqlite', color: null, readOnly: false },
];

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

function details(name: string): TableDetails {
  const t = T().find((x) => x.name === name)!;
  const columns = t.cols.map(([n, ty], i) => ({
    name: n,
    position: i + 1,
    dataType: ty === 'int8' ? 'bigint' : ty === 'int4' ? 'integer' : ty === 'bool' ? 'boolean' : ty === 'timestamptz' ? 'timestamp with time zone' : ty === '_int4' ? 'integer[]' : ty === 'numeric' ? 'numeric(12,2)' : ty,
    nullable: !t.pk.includes(n) && n !== 'nome',
    default: n === 'id' ? null : n === 'criado_em' ? 'now()' : n === 'ativo' ? 'true' : null,
    comment: n === 'email' ? 'E-mail sem diferenciar maiúsculas' : null,
    primaryKey: t.pk.includes(n),
    extra: n === 'id' && t.kind === 'table' ? 'GENERATED ALWAYS AS IDENTITY' : null,
  }));
  const constraints: ConstraintMeta[] = t.pk.length
    ? [{ name: `${name}_pkey`, kind: 'primary', columns: t.pk, refSchema: null, refTable: null, refColumns: [], onUpdate: null, onDelete: null, definition: `PRIMARY KEY (${t.pk.join(', ')})` }]
    : [];
  if (name === 'pedidos')
    constraints.push({ name: 'pedidos_cliente_id_fkey', kind: 'foreign', columns: ['cliente_id'], refSchema: 'loja', refTable: 'clientes', refColumns: ['id'], onUpdate: 'NO ACTION', onDelete: 'CASCADE', definition: 'FOREIGN KEY (cliente_id) REFERENCES loja.clientes(id) ON DELETE CASCADE' });
  const indexes: IndexMeta[] = t.pk.length ? [{ name: `${name}_pkey`, columns: t.pk, unique: true, primary: true, method: 'btree', definition: `CREATE UNIQUE INDEX ${name}_pkey ON loja.${name} USING btree (id)` }] : [];
  if (name === 'pedidos') indexes.push({ name: 'pedidos_cliente_idx', columns: ['cliente_id', 'feito_em DESC'], unique: false, primary: false, method: 'btree', definition: 'CREATE INDEX pedidos_cliente_idx ON loja.pedidos USING btree (cliente_id, feito_em DESC)' });
  const ddl =
    t.kind === 'view'
      ? `CREATE OR REPLACE VIEW loja.${name} AS\n SELECT c.cidade,\n    count(DISTINCT c.id) AS clientes,\n    sum(p.total) AS receita\n   FROM loja.clientes c\n     LEFT JOIN loja.pedidos p ON p.cliente_id = c.id\n  GROUP BY c.cidade;`
      : `CREATE TABLE loja.${name} (\n${columns
          .map((c) => `    ${c.name} ${c.dataType}${c.extra ? ' ' + c.extra : ''}${c.default ? ' DEFAULT ' + c.default : ''}${c.nullable ? '' : ' NOT NULL'}`)
          .concat(constraints.map((c) => `    CONSTRAINT ${c.name} ${c.definition}`))
          .join(',\n')}\n);\n${indexes.filter((i) => !i.primary).map((i) => i.definition + ';').join('\n')}`;
  return { schema: 'loja', name, kind: t.kind, comment: t.comment, columns, indexes, constraints, ddl, rowEstimate: t.kind === 'view' ? null : t.rows.length, sizeBytes: t.rows.length * 180 + 16384, engine: null };
}

function cmp(a: Cell, b: Cell) {
  if (a === b) return 0;
  if (a === null) return 1;
  if (b === null) return -1;
  const na = Number(a), nb = Number(b);
  if (!isNaN(na) && !isNaN(nb)) return na - nb;
  return String(a).localeCompare(String(b), 'pt-BR');
}

function runOne(sql: string, limit: number, offset: number): Omit<ResultSet, 'start' | 'end' | 'statement'> {
  const started = performance.now();
  const base = { messages: [] as string[], rows: [] as Cell[][], columns: [] as ColumnInfo[], rowsAffected: null as number | null, truncated: false, offset, durationMs: 0, error: null as ResultSet['error'], isQuery: false };
  const s = sql.replace(/--.*$/gm, '').trim().replace(/;$/, '');
  const kw = s.split(/\s+/)[0]?.toUpperCase();
  if (kw && ['INSERT', 'UPDATE', 'DELETE', 'CREATE', 'DROP', 'ALTER', 'TRUNCATE'].includes(kw)) {
    return { ...base, error: { message: 'Conexão somente leitura: este comando altera dados ou estrutura e não foi executado.' } };
  }
  const from = /\bfrom\s+(?:"?loja"?\.)?"?(\w+)"?/i.exec(s);
  const t = from && T().find((x) => x.name === from[1].toLowerCase());
  if (!t) {
    const sel = /^select\s+(.+?)$/is.exec(s);
    if (sel && !from) {
      const exprs = sel[1].split(',').map((x) => x.trim());
      const vals = exprs.map((e) => {
        if (/^now\(\)$/i.test(e)) return new Date().toISOString().replace('T', ' ').slice(0, 19) + '-03';
        if (/^version\(\)$/i.test(e)) return 'PostgreSQL 16.6 on x86_64-pc-linux-musl';
        if (/^[\d+\-*/ ().]+$/.test(e)) {
          try {
            return Function(`return (${e})`)() as number;
          } catch {
            return e;
          }
        }
        return e.replace(/^'(.*)'$/, '$1');
      });
      return { ...base, isQuery: true, columns: exprs.map((e) => ({ name: /^\w+\(\)$/.test(e) ? e.replace('()', '') : '?column?', typeName: 'text', kind: typeof vals[0] === 'number' ? 'number' : 'text' })), rows: [vals], durationMs: 0.4 };
    }
    return { ...base, error: { message: from ? `relation "${from[1]}" does not exist` : 'No protótipo, só consultas simples às tabelas de exemplo funcionam.', code: from ? '42P01' : null, hint: 'Tabelas de exemplo: loja.clientes, loja.pedidos, loja.produtos e loja.vendas_por_cidade.' } };
  }
  let rows = t.rows;
  const cols = t.cols.map(([name, typeName, kind]) => ({ name, typeName, kind }));
  const where = /\bwhere\s+(\w+)\s*(=|>|<|>=|<=|<>|!=|ilike|like)\s*('?[^']*'?|[\w.]+)/i.exec(s);
  if (where) {
    const ci = cols.findIndex((c) => c.name === where[1].toLowerCase());
    const op = where[2].toLowerCase();
    const raw = where[3].replace(/^'|'$/g, '');
    if (ci >= 0) {
      const re = new RegExp('^' + raw.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/%/g, '.*').replace(/_/g, '.') + '$', op === 'ilike' ? 'i' : '');
      rows = rows.filter((r) => {
        const v = r[ci];
        if (op === 'like' || op === 'ilike') return v !== null && re.test(String(v));
        const c = cmp(v, raw === 'true' ? true : raw === 'false' ? false : raw);
        return op === '=' ? c === 0 : op === '>' ? c > 0 : op === '<' ? c < 0 : op === '>=' ? c >= 0 : op === '<=' ? c <= 0 : c !== 0;
      });
    }
  }
  if (/^select\s+count\(\*\)/i.test(s)) {
    return { ...base, isQuery: true, columns: [{ name: 'count', typeName: 'int8', kind: 'number' }], rows: [[rows.length]], durationMs: 1.2 + rows.length / 4000 };
  }
  const order = /\border\s+by\s+(\w+)(\s+desc)?/i.exec(s);
  if (order) {
    const ci = cols.findIndex((c) => c.name === order[1].toLowerCase());
    if (ci >= 0) rows = [...rows].sort((a, b) => cmp(a[ci], b[ci]) * (order[2] ? -1 : 1));
  }
  const lim = /\blimit\s+(\d+)/i.exec(s);
  if (lim) rows = rows.slice(0, Number(lim[1]));
  let projected = cols;
  const sel = /^select\s+(.+?)\s+from/is.exec(s);
  if (sel && sel[1].trim() !== '*') {
    const want = sel[1].split(',').map((x) => x.trim().toLowerCase());
    const idx = want.map((w) => cols.findIndex((c) => c.name === w)).filter((i) => i >= 0);
    if (idx.length) {
      projected = idx.map((i) => cols[i]);
      rows = rows.map((r) => idx.map((i) => r[i]));
    }
  }
  const page = rows.slice(offset, offset + limit);
  return { ...base, isQuery: true, columns: projected, rows: page, truncated: rows.length > offset + limit, durationMs: 2 + Math.random() * 9 + page.length / 300 };
}

// A small version of the Rust splitter: semicolons and blank lines end a
// statement, except inside quotes and comments.
function split(sql: string) {
  const out: { text: string; start: number; end: number }[] = [];
  const push = (a: number, b: number) => {
    const raw = sql.slice(a, b);
    const lead = raw.length - raw.trimStart().length;
    const text = raw.trim();
    if (text && text.replace(/--.*$/gm, '').replace(/\/\*[\s\S]*?\*\//g, '').trim()) out.push({ text, start: a + lead, end: a + lead + text.length });
  };
  let start = 0;
  let i = 0;
  let lineHasContent = false;
  while (i < sql.length) {
    const c = sql[i];
    const n = sql[i + 1];
    if (c === "'" || c === '"' || c === '`') {
      const close = sql.indexOf(c, i + 1);
      i = close < 0 ? sql.length : close + 1;
      lineHasContent = true;
      continue;
    }
    if (c === '-' && n === '-') {
      const nl = sql.indexOf('\n', i);
      i = nl < 0 ? sql.length : nl;
      lineHasContent = true;
      continue;
    }
    if (c === '/' && n === '*') {
      const close = sql.indexOf('*/', i + 2);
      i = close < 0 ? sql.length : close + 2;
      lineHasContent = true;
      continue;
    }
    if (c === ';') {
      push(start, i);
      start = i + 1;
    } else if (c === '\n') {
      if (!lineHasContent && sql.slice(start, i).trim()) {
        push(start, i);
        start = i + 1;
      }
      lineHasContent = false;
    } else if (!/\s/.test(c)) {
      lineHasContent = true;
    }
    i++;
  }
  push(start, sql.length);
  return out;
}

let demoTick = 0;

type DemoScript = { info: { path: string; name: string; folder: string; connId: string | null; favorite: boolean; modified: number; size: number }; text: string };
const demoScripts = new Map<string, DemoScript>();
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const demoTasks: any[] = [];
const demoFavorites: { connId: string; schema: string; name: string; kind: string }[] = [];
function putScript(path: string, text: string, connId: string | null, favorite = false) {
  const prev = demoScripts.get(path);
  const [folder, file] = path.includes('/') ? [path.slice(0, path.lastIndexOf('/')), path.slice(path.lastIndexOf('/') + 1)] : ['', path];
  const info = { path, name: file.replace(/\.sql$/i, ''), folder, connId: connId ?? prev?.info.connId ?? null, favorite: favorite || (prev?.info.favorite ?? false), modified: Date.now(), size: text.length };
  demoScripts.set(path, { info, text });
  return info;
}

// A pretend run through total_cliente, for the debugger screen.
const DEBUG_SRC = `
DECLARE
  v_total numeric := 0;
  v_pedidos integer := 0;
  r record;
BEGIN
  FOR r IN SELECT total FROM loja.pedidos WHERE cliente_id = p_cliente LOOP
    v_total := v_total + r.total;
    v_pedidos := v_pedidos + 1;
  END LOOP;
  IF v_pedidos = 0 THEN
    RAISE NOTICE 'cliente % sem pedidos', p_cliente;
  END IF;
  RETURN v_total;
END;
`;
const DEBUG_PATH = [7, 8, 9, 8, 9, 8, 9, 11, 14];
const debugRun = { at: 0, bps: [] as number[] };
function debugState(): unknown {
  const i = debugRun.at;
  const done = i >= DEBUG_PATH.length;
  const pedidos = Math.min(3, Math.floor(i / 2));
  const total = [0, 0, 189.9, 189.9, 437.4, 437.4, 512.3, 512.3, 512.3][Math.min(i, 8)];
  return {
    debugId: 'demo-dbg', finished: done, oid: 16501, line: done ? 0 : DEBUG_PATH[i], source: DEBUG_SRC, breakpoints: debugRun.bps,
    stack: done ? [] : [{ level: 0, name: 'loja.total_cliente', oid: 16501, line: DEBUG_PATH[i], args: 'p_cliente=42' }],
    variables: done ? [] : [
      { name: 'p_cliente', class: 'A', dataType: 'bigint', value: '42' },
      { name: 'v_total', class: 'L', dataType: 'numeric', value: String(total) },
      { name: 'v_pedidos', class: 'L', dataType: 'integer', value: String(pedidos) },
      { name: 'r', class: 'L', dataType: 'record', value: i >= 1 ? `(${[189.9, 247.5, 74.9][Math.min(2, pedidos)]})` : null },
    ],
    columns: done ? ['total_cliente'] : [], rows: done ? [[512.3]] : [], error: null,
  };
}

// The assistant in the prototype: a scripted answer that arrives in pieces.
const demoKnowledge: Record<string, { folders: string[]; notes: string }> = {};
const demoJobs = new Map<string, { started: number; events: { kind: string; text: string; tool?: string }[] }>();
function demoAnswer(prompt: string, sqlOnly: boolean) {
  if (sqlOnly) {
    return [{ kind: 'text', text: '```sql\nselect status, count(*) as pedidos, sum(total) as valor\nfrom pedidos\ngroup by status\norder by pedidos desc\n```' }];
  }
  return [
    { kind: 'text', text: 'Vou olhar a tabela e contar.' },
    { kind: 'tool', tool: 'mcp__sonda__describe_table', text: 'loja.pedidos' },
    { kind: 'tool', tool: 'mcp__sonda__run_query', text: 'select status, count(*) from pedidos group by status' },
    {
      kind: 'text',
      text:
        (/erro/i.test(prompt) ? 'O comando usa uma coluna que não existe. ' : '') +
        'Há **8.000** pedidos. A maior parte já foi paga:\n\n| Situação | Pedidos |\n|---|---|\n| pago | 4.890 |\n| enviado | 1.920 |\n| cancelado | 1.190 |\n\nPara acompanhar por situação:\n\n```sql\nselect status, count(*) as pedidos\nfrom pedidos\ngroup by status\norder by pedidos desc;\n```',
    },
  ];
}

const demoGit: GitStatus = {
  version: '2.47.0', folder: '', branch: 'main', hasCommits: true, upstream: 'origin/main', ahead: 1, behind: 2, remote: 'git@example.com:loja/scripts.git', author: 'Ana <ana@example.com>',
  files: [
    { path: 'Loja demo/Vendas por status.sql', change: 'changed', oldPath: null },
    { path: 'Loja demo/Clientes sem pedido.sql', change: 'added', oldPath: null },
  ],
};
const demoBackup = (path: string, at: number, test: boolean) => ({ id: path, connId: 'demo', connName: 'Loja', driver: 'postgres', database: 'loja', server: 'PostgreSQL 16.4', path, kind: 'archive', bytes: 2_411_724, at, rows: { clientes: 1240, pedidos: 9800, itens: 28400, produtos: 860, cupons: 12, avaliacoes: 989 }, test: test ? { ok: true, place: 'sonda_teste', problem: null } : null, notes: [] });
const demoBackups = [demoBackup('~/Documents/Sonda/Loja-2026-07-01-0900.dump', Date.UTC(2026, 6, 1, 12), true)];
const demoLog: GitCommit[] = [
  { id: 'c3f1a2', message: 'Vendas por status', author: 'Ana', at: Date.now() - 7.2e6, files: ['Loja demo/Vendas por status.sql'] },
  { id: 'a81b09', message: 'Primeiros scripts', author: 'Ana', at: Date.now() - 1.9e8, files: ['Loja demo/Estoque baixo.sql', 'Loja demo/Vendas por status.sql'] },
];

export async function demoRpc(method: string, p: Record<string, any>): Promise<unknown> {
  switch (method) {
    case 'aiStatus':
    case 'saveAiConfig':
      return { found: true, path: '/usr/local/bin/claude', version: '2.1 (Claude Code)', problem: null, config: { claudePath: p.claudePath ?? null, model: p.model ?? null } };
    case 'aiKnowledge':
      return demoKnowledge[p.id] ?? { folders: [], notes: '' };
    case 'saveAiKnowledge':
      demoKnowledge[p.id] = p.knowledge;
      return p.knowledge;
    case 'aiAsk': {
      const id = `job${demoJobs.size + 1}`;
      demoJobs.set(id, { started: Date.now(), events: demoAnswer(p.prompt, !!p.sqlOnly) });
      return { jobId: id };
    }
    case 'aiPoll': {
      const j = demoJobs.get(p.jobId);
      if (!j) throw new Error('Essa resposta não existe mais.');
      const shown = Math.min(j.events.length, Math.floor((Date.now() - j.started) / 450) + 1);
      const done = shown >= j.events.length && Date.now() - j.started > 450 * j.events.length;
      const from = Math.min(p.from ?? 0, shown);
      return { events: j.events.slice(from, shown).map((e) => ({ tool: null, ...e })), next: done ? shown : Math.max(from, shown - 1), done, sessionId: 'demo' };
    }
    case 'aiCancel':
      return null;
    case 'debugSupport':
      return { ok: true, missing: [] };
    case 'debugTargets':
      return p.name === 'total_cliente' || p.name === 'cancelar_pedido'
        ? [{ oid: 16501, name: p.name, signature: 'p_cliente bigint', procedure: p.name !== 'total_cliente', args: [{ name: p.name === 'total_cliente' ? 'p_cliente' : 'p_id', dataType: 'bigint', mode: 'in' }], returns: p.name === 'total_cliente' ? 'numeric' : null }]
        : [];
    case 'debugStart':
      await wait(300);
      debugRun.at = 0;
      return debugState();
    case 'debugStep':
      await wait(120);
      if (p.step === 'continue') {
        let j = debugRun.at + 1;
        while (j < DEBUG_PATH.length && !debugRun.bps.includes(DEBUG_PATH[j])) j++;
        debugRun.at = j;
      } else debugRun.at++;
      return debugState();
    case 'debugBreakpoint':
      debugRun.bps = p.on ? [...new Set([...debugRun.bps, p.line])] : debugRun.bps.filter((l) => l !== p.line);
      return debugRun.bps;
    case 'debugSetValue':
      return debugState();
    case 'debugStop':
      return null;
    case 'listConnections':
      return connections;
    case 'saveConnection':
      return { ...p, id: p.id || `demo-${Date.now()}` };
    case 'deleteConnection':
    case 'disconnect':
    case 'closeSession':
    case 'cancel':
    case 'endTransaction':
      return null;
    case 'saveChanges': {
      // The prototype has no database to change: it shows the statements and keeps the rows as they were.
      const q = (v: unknown) => (v === null ? 'NULL' : typeof v === 'number' || typeof v === 'boolean' ? String(v) : `'${String(v).replace(/'/g, "''")}'`);
      const kv = (cs: { column: string; value: unknown }[], sep: string) => cs.map((c) => `${c.column} = ${q(c.value)}`).join(sep);
      const t = `${p.schema}.${p.table}`;
      const statements = (p.changes as any[]).map((c) =>
        c.kind === 'update'
          ? `UPDATE ${t} SET ${kv(c.values, ', ')} WHERE ${kv(c.key, ' AND ')}`
          : c.kind === 'delete'
            ? `DELETE FROM ${t} WHERE ${kv(c.key, ' AND ')}`
            : `INSERT INTO ${t} (${c.values.map((v: any) => v.column).join(', ')}) VALUES (${c.values.map((v: any) => q(v.value)).join(', ')})`,
      );
      if (p.dryRun) return { statements, saved: false };
      return { statements, saved: false, error: { message: 'Este protótipo usa dados de exemplo e não grava alterações.', code: null, position: null, detail: null, hint: null }, failed: 0 };
    }
    case 'testConnection':
    case 'connect': {
      await wait(350);
      const c = connections.find((x) => x.id === p.id) ?? connections[0];
      return { dialect: c.driver, version: c.driver === 'postgres' ? 'PostgreSQL 16.6' : c.driver === 'mysql' ? '8.4.3' : 'SQLite 3.46.0', database: c.database || 'main', user: c.user };
    }
    case 'schemas':
      await wait(120);
      if (p.id === 'demo-pg')
        return [
          { name: 'loja', system: false, comment: 'Loja de exemplo' },
          { name: 'public', system: false, comment: 'standard public schema' },
          { name: 'information_schema', system: true, comment: null },
          { name: 'pg_catalog', system: true, comment: null },
        ];
      if (p.id === 'demo-my') return [{ name: 'analytics', system: false, comment: null }, { name: 'mysql', system: true, comment: null }];
      return [{ name: 'main', system: false, comment: null }];
    case 'objects': {
      await wait(160);
      if (p.schema !== 'loja') return [];
      const objs: ObjectInfo[] = T().map((t) => ({ name: t.name, kind: t.kind, comment: t.comment, rowEstimate: t.kind === 'view' ? null : t.rows.length, detail: null }));
      objs.push({ name: 'vendas_por_dia', kind: 'matview', comment: null, rowEstimate: 365, detail: null });
      objs.push({ name: 'total_cliente', kind: 'function', comment: null, rowEstimate: null, detail: 'p_cliente bigint' });
      objs.push({ name: 'cancelar_pedido', kind: 'procedure', comment: null, rowEstimate: null, detail: 'p_id bigint' });
      objs.push({ name: 'numero_nota', kind: 'sequence', comment: null, rowEstimate: null, detail: null });
      return objs;
    }
    case 'table':
      await wait(140);
      if (!T().find((x) => x.name === p.name)) {
        return { schema: p.schema, name: p.name, kind: 'function', comment: null, columns: [], indexes: [], constraints: [], ddl: `CREATE OR REPLACE FUNCTION loja.${p.name}(p_cliente bigint)\n RETURNS numeric\n LANGUAGE sql\n STABLE\nAS $function$\n  SELECT coalesce(sum(total), 0) FROM loja.pedidos WHERE cliente_id = p_cliente;\n$function$;`, rowEstimate: null, sizeBytes: null, engine: null };
      }
      return details(p.name);
    case 'tableDesign': {
      const t = details(p.name);
      return {
        schema: t.schema,
        original: t.name,
        name: t.name,
        comment: t.comment,
        columns: t.columns.map((c) => ({ original: c.name, name: c.name, dataType: c.dataType, nullable: c.nullable, default: c.default, comment: c.comment })),
        primaryKey: t.columns.filter((c) => c.primaryKey).map((c) => c.name),
        indexes: t.indexes.filter((i) => !i.primary).map((i) => ({ original: i.name, name: i.name, columns: i.columns, unique: i.unique })),
        foreignKeys: t.constraints.filter((c) => c.kind === 'foreign').map((c) => ({ original: c.name, name: c.name, columns: c.columns, refSchema: c.refSchema ?? t.schema, refTable: c.refTable ?? '', refColumns: c.refColumns, onDelete: c.onDelete, onUpdate: c.onUpdate })),
      };
    }
    case 'designTable': {
      // The prototype has no database to alter: it shows what the editor would send.
      const d = p.design;
      const statements = d.original ? [] : [`CREATE TABLE ${d.schema}.${d.name} (\n  ${d.columns.map((c: any) => `${c.name} ${c.dataType}${c.nullable ? '' : ' NOT NULL'}${c.default ? ` DEFAULT ${c.default}` : ''}`).join(',\n  ')}${d.primaryKey.length ? `,\n  PRIMARY KEY (${d.primaryKey.join(', ')})` : ''}\n)`];
      const note = d.original ? 'No protótipo, o SQL de ALTER TABLE aparece só no aplicativo conectado a um banco.' : null;
      if (p.dryRun) return { statements, saved: false, note, transactional: true };
      return { statements, saved: false, transactional: true, error: { message: 'Este protótipo usa dados de exemplo e não grava alterações.', code: null, position: null, detail: null, hint: null }, failed: 0 };
    }
    case 'erModel': {
      await wait(200);
      if (p.schema !== 'loja') return { schema: p.schema, tables: [], links: [], skipped: 0, failed: [], outside: 0 };
      const list = T().filter((t) => p.views || t.kind !== 'view');
      const all = list.map((t) => details(t.name));
      const links = all.flatMap((d) =>
        d.constraints
          .filter((c) => c.kind === 'foreign' && list.some((t) => t.name === c.refTable))
          .map((c) => ({
            name: c.name,
            from: d.name,
            fromColumns: c.columns,
            to: c.refTable!,
            toColumns: c.refColumns,
            optional: c.columns.every((n) => d.columns.find((x) => x.name === n)?.nullable),
            oneToOne: false,
          })),
      );
      const tables = all.map((d, i) => {
        const fk = new Set(d.constraints.filter((c) => c.kind === 'foreign').flatMap((c) => c.columns));
        return {
          name: d.name,
          kind: list[i].kind,
          comment: d.comment,
          rowEstimate: d.rowEstimate,
          columns: d.columns.map((c) => ({ name: c.name, dataType: c.dataType, nullable: c.nullable, primaryKey: c.primaryKey, foreignKey: fk.has(c.name), unique: c.primaryKey })),
        };
      });
      return { schema: p.schema, tables, links, skipped: 0, failed: [], outside: 0 };
    }
    case 'convertImport': {
      if (p.format !== 'json') throw new Error('Na demonstração, planilhas não abrem. Use CSV ou JSON.');
      const data = JSON.parse(String(p.text));
      const list: Record<string, unknown>[] = Array.isArray(data) ? data : [data];
      const names: string[] = [];
      for (const o of list) for (const k of Object.keys(o ?? {})) if (!names.includes(k)) names.push(k);
      const q = (v: unknown) => {
        if (v === null || v === undefined) return '\\N';
        const t = typeof v === 'object' ? JSON.stringify(v) : String(v);
        return /[",\n]/.test(t) ? `"${t.replaceAll('"', '""')}"` : t;
      };
      const csv = [names.join(','), ...list.map((o) => names.map((n) => q(o?.[n])).join(','))].join('\n');
      return { csv, sheets: [], sheet: null, rows: list.length, note: null };
    }
    case 'csvPreview': {
      // A small reader for the prototype; the app uses the full one on the Rust side.
      const lines = String(p.text).replace(/^\uFEFF/, '').split(/\r?\n/).filter((l) => l.trim());
      const o = p.options ?? {};
      const first = lines[0] ?? '';
      const delimiter = o.delimiter || [',', ';', '\t', '|'].sort((a, b) => first.split(b).length - first.split(a).length)[0];
      const cells = lines.map((l) => l.split(delimiter).map((v) => v.replace(/^"|"$/g, '')));
      const head = o.header === false ? cells[0].map((_, i) => `coluna_${i + 1}`) : cells[0];
      const body = (o.header === false ? cells : cells.slice(1)).map((r) => r.map((v) => (v === '' && o.emptyIsNull !== false) || (o.nullText && v === o.nullText) ? null : v));
      const guess = (vals: (string | null)[]) => {
        const v = vals.filter((x): x is string => x !== null);
        if (v.length && v.every((x) => /^-?\d+$/.test(x))) return ['integer', 'bigint'];
        if (v.length && v.every((x) => /^-?\d+[.,]\d+$/.test(x))) return ['decimal', 'numeric(12,2)'];
        if (v.length && v.every((x) => /^(true|false|sim|não)$/i.test(x))) return ['boolean', 'boolean'];
        if (v.length && v.every((x) => /^\d{4}-\d{2}-\d{2}$/.test(x))) return ['date', 'date'];
        return ['text', 'text'];
      };
      return {
        delimiter,
        columns: head.map((name, i) => {
          const vals = body.map((r) => r[i] ?? null);
          const [guessed, sqlType] = guess(vals);
          return { name, guessed, sqlType, hasNull: vals.some((x) => x === null), maxLength: Math.max(0, ...vals.map((x) => x?.length ?? 0)) };
        }),
        rows: body.slice(0, 50),
        totalRows: body.length,
      };
    }
    case 'importCsv': {
      const cols = (p.columns as any[]).map((c) => c.target);
      const statements = [
        ...(p.create ? [`CREATE TABLE ${p.schema}.${p.table} (\n  ${(p.columns as any[]).map((c) => `${c.target} ${c.sqlType ?? 'text'}`).join(',\n  ')}\n)`] : []),
        ...(p.replace ? [`DELETE FROM ${p.schema}.${p.table}`] : []),
        `INSERT INTO ${p.schema}.${p.table} (${cols.join(', ')}) VALUES (…)`,
      ];
      if (p.dryRun) return { statements, rows: 0, created: false, partial: false, note: null, error: null, failedRows: null };
      return { statements, rows: 0, created: false, partial: false, note: null, failedRows: null, error: { message: 'Este protótipo usa dados de exemplo e não grava alterações.', code: null, position: null, detail: null, hint: null } };
    }
    case 'copyTables': {
      return (p.tables as string[]).map((t) => ({
        table: t,
        result: {
          statements: [`CREATE TABLE ${p.targetSchema}.${t} (…)`, `INSERT INTO ${p.targetSchema}.${t} (…) VALUES (…)\n-- as linhas de: SELECT * FROM ${p.sourceSchema}.${t}`],
          rows: 0,
          created: false,
          partial: false,
          note: null,
          failedRows: null,
          error: p.dryRun ? null : { message: 'Este protótipo usa dados de exemplo e não grava alterações.', code: null, position: null, detail: null, hint: null },
        },
      }));
    }
    case 'serverStats': {
      // Counters grow a little on each read, so the panel's lines move in the prototype too.
      const t = Math.floor(Date.now() / 2000);
      const wave = (k: number) => Math.round(40 + 30 * Math.sin(t / 3 + k));
      demoTick += 1;
      const c = (key: string, label: string, base: number, unit = 'count') => ({ key, label, value: base + demoTick * wave(base % 7), unit, counter: true });
      return {
        version: 'PostgreSQL 16.6',
        uptimeSecs: 3 * 86400 + 4 * 3600 + demoTick * 2,
        maxConnections: 100,
        metrics: [
          { key: 'connections', label: 'Conexões', value: 12 + (t % 4), unit: 'count', counter: false },
          { key: 'active', label: 'Consultas rodando', value: 1 + (t % 3), unit: 'count', counter: false },
          { key: 'waiting_locks', label: 'Esperando trava', value: 0, unit: 'count', counter: false },
          c('cache_hit', 'Leituras do cache', 9_800_000),
          c('cache_miss', 'Leituras do disco', 41_000),
          c('commits', 'Confirmações', 52_000),
          c('rollbacks', 'Desfeitas', 310),
          c('rows_read', 'Linhas lidas', 8_400_000),
          c('rows_inserted', 'Linhas inseridas', 120_000),
          c('temp_bytes', 'Arquivos temporários', 4_200_000, 'bytes'),
          { key: 'file_size', label: 'Tamanho do banco', value: 48_234_496, unit: 'bytes', counter: false },
        ],
        sizes: [
          { name: 'loja', bytes: 48_234_496 },
          { name: 'postgres', bytes: 7_655_936 },
        ],
        settings: [
          ['shared_buffers', '128MB'],
          ['work_mem', '4MB'],
          ['max_connections', '100'],
          ['TimeZone', 'America/Sao_Paulo'],
        ],
        notes: [],
      };
    }
    case 'listScripts':
      return [...demoScripts.values()].map((x) => x.info).sort((a, b) => b.modified - a.modified);
    case 'readScript':
      return demoScripts.get(String(p.path))?.text ?? '';
    case 'createScript': {
      const conn = String(p.id);
      let n = 1;
      const path = () => `Loja demo/${n === 1 ? 'Script' : `Script-${n}`}.sql`;
      const names = new Set([...demoScripts.values()].map((x) => x.info.name.toLowerCase()));
      while (demoScripts.has(path()) || names.has(n === 1 ? 'script' : `script-${n}`)) n++;
      return putScript(path(), '', conn);
    }
    case 'saveScript':
      return putScript(String(p.path), String(p.text), (p.connId as string) ?? null);
    case 'renameScript': {
      const from = demoScripts.get(String(p.from));
      if (!from) throw new Error('Script não encontrado');
      demoScripts.delete(String(p.from));
      const to = String(p.to).endsWith('.sql') ? String(p.to) : `${p.to}.sql`;
      return putScript(to, from.text, from.info.connId, from.info.favorite);
    }
    case 'deleteScript':
      demoScripts.delete(String(p.path));
      return null;
    case 'setScriptMeta': {
      const x = demoScripts.get(String(p.path));
      if (!x) throw new Error('Script não encontrado');
      return putScript(x.info.path, x.text, (p.connId as string) ?? x.info.connId, (p.favorite as boolean) ?? x.info.favorite);
    }
    case 'listFavorites':
      return demoFavorites;
    case 'setFavorite': {
      const f = p.favorite as { connId: string; schema: string; name: string; kind: string };
      const i = demoFavorites.findIndex((x) => x.connId === f.connId && x.schema === f.schema && x.name === f.name);
      if (i >= 0) demoFavorites.splice(i, 1);
      if (p.on) demoFavorites.push(f);
      return [...demoFavorites];
    }
    case 'compareSchemas':
      await wait(300);
      return { tables: T().filter((t) => t.kind === 'table').map((t) => ({ name: t.name, status: 'same', changes: [], statements: [] })), sameDialect: true, notes: ['Na demonstração há uma conexão só: os dois lados são o mesmo.'] };
    case 'compareData': {
      await wait(300);
      const t = T().find((x) => x.name === p.table);
      const n = t?.rows.length ?? 0;
      return { table: p.table, key: [t?.cols[0][0] ?? 'id'], columns: (t?.cols ?? []).map((c) => c[0]), sourceRows: n, targetRows: n, onlySource: 0, onlyTarget: 0, changed: 0, same: n, samples: [], script: null, scriptTruncated: false, skippedColumns: [] };
    }
    case 'listTasks':
      return demoTasks;
    case 'saveTask': {
      const t = { ...(p as Record<string, any>) };
      if (!t.id) t.id = `t${demoTasks.length + 1}`;
      const i = demoTasks.findIndex((x) => x.id === t.id);
      if (i >= 0) {
        t.runs = demoTasks[i].runs;
        demoTasks[i] = t;
      } else {
        t.runs = [];
        demoTasks.push(t);
      }
      return t;
    }
    case 'deleteTask': {
      const i = demoTasks.findIndex((x) => x.id === p.id);
      if (i >= 0) demoTasks.splice(i, 1);
      return null;
    }
    case 'runTask': {
      await wait(500);
      const t = demoTasks.find((x) => x.id === p.id);
      const file = t?.job?.copy ? null : `${t?.folder}/${String(t?.fileName ?? '').replaceAll('{data}', String(p.stamp).split(' ')[0]).replaceAll('{hora}', String(p.stamp).split(' ')[1] ?? '')}`;
      const run = { at: Date.now(), ms: 480, ok: true, message: t?.job?.copy ? '2 tabelas e 1.240 linhas copiadas' : t?.job?.backup ? '6 tabelas e 41.301 linhas' : '312 linhas exportadas', file, scheduled: !!p.scheduled };
      t?.runs.unshift(run);
      return run;
    }
    case 'safePlan':
      return { supported: true, folder: '~/Documents/Sonda', extension: 'dump', databases: ['loja'], cannotTest: null, backups: [...demoBackups] };
    case 'safeBackup':
      demoBackups.unshift(demoBackup(p.path, Date.now(), p.test));
      return { jobId: 'backup' };
    case 'safeCheck':
      return { kind: 'archive', database: 'loja', server: 'PostgreSQL 16.4', tables: 6, backup: demoBackups.find((b) => b.path === p.path) ?? null, findings: [], withoutOwners: false, missingExtensions: [], suggested: 'loja_restaurado' };
    case 'safeRestore':
      return { jobId: `restore ${p.database}` };
    case 'safeProgress': {
      await wait(600);
      const step = (id: string) => ({ id, state: 'done', detail: '' });
      const restoring = p.jobId !== 'backup';
      return { state: 'done', steps: ['save', 'restore', 'compare', 'clean'].slice(restoring ? 1 : 0, restoring ? 3 : 4).map(step), elapsedMs: 600, problem: null, backup: restoring ? null : demoBackups[0], restored: restoring ? { database: p.jobId.slice(8), tables: 6, rows: 41301, compared: true } : null };
    }
    case 'nativeTools':
      return { program: 'pg_dump', dump: null, restore: null, script: null, serverNewer: null };
    case 'nativeProgress':
      return null;
    case 'gitStatus':
      return structuredClone(demoGit);
    case 'gitBranches':
      return ['main', 'relatorios'];
    case 'gitLog':
      return demoLog.slice(0, p.limit);
    case 'gitDiff': {
      const now = "SELECT status, count(*) AS pedidos, sum(total) AS valor\nFROM loja.pedidos\nWHERE criado_em >= now() - interval '30 days'\nGROUP BY status\nORDER BY valor DESC;\n";
      const before = 'SELECT status, count(*) AS pedidos\nFROM loja.pedidos\nGROUP BY status\nORDER BY pedidos DESC;\n';
      return p.commit ? { before: '', after: before } : { before, after: now };
    }
    case 'gitCommit':
      demoLog.unshift({ id: `demo${Date.now()}`, message: p.message, author: 'Ana', at: Date.now(), files: [...p.paths] });
      demoGit.files = demoGit.files.filter((f) => !p.paths.includes(f.path));
      demoGit.ahead++;
      return null;
    case 'gitDiscard':
      demoGit.files = demoGit.files.filter((f) => !p.paths.includes(f.path));
      return null;
    case 'gitSync':
      if (p.what === 'push') demoGit.ahead = 0;
      if (p.what === 'pull') demoGit.behind = 0;
      return null;
    case 'gitSwitch':
      demoGit.branch = p.name;
      return null;
    case 'gitStart':
    case 'gitSetup':
      return null;
    case 'listExtensions':
      return [];
    case 'installExtension':
      throw new Error(tr('A demonstração não instala extensões.', "The demo doesn't install extensions."));
    case 'secretStorage':
      return { keychain: true, problem: null };
    case 'searchNames': {
      await wait(180);
      const fold = (x: string) => x.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
      const q = fold(String(p.text ?? ''));
      const hits: { schema: string; name: string; kind: string; column: string | null; detail: string | null }[] = [];
      for (const t of T()) {
        if (fold(t.name).includes(q)) hits.push({ schema: 'loja', name: t.name, kind: t.kind, column: null, detail: null });
        for (const [c] of t.cols) if (fold(c).includes(q)) hits.push({ schema: 'loja', name: t.name, kind: t.kind, column: c, detail: null });
      }
      return { hits, truncated: false, schemas: 2, errors: [] };
    }
    case 'searchTable': {
      await wait(120 + Math.random() * 200);
      const t = T().find((x) => x.name === p.table);
      if (!t) return { table: p.table, count: 0, capped: false, columns: [], filter: '', skipped: null, error: 'Tabela não encontrada' };
      const q = String(p.text ?? '').toLowerCase();
      const cols = t.cols.filter(([, , k]) => k === 'text' || k === 'json').map(([c]) => c);
      const idx = cols.map((c) => t.cols.findIndex(([n]) => n === c));
      const count = t.rows.filter((r) => idx.some((i) => r[i] !== null && String(r[i]).toLowerCase().includes(q))).length;
      const lit = q.replace(/'/g, "''");
      return { table: t.name, count, capped: false, columns: cols, filter: cols.map((c) => `${c}::text ILIKE '%${lit}%'`).join(' OR '), skipped: cols.length ? null : 'sem colunas de texto', error: null };
    }
    case 'users':
      return {
        users: [
          { name: 'app_loja', host: null, canLogin: true, superuser: false, flags: [], memberOf: ['leitura'], comment: null, current: false },
          { name: 'postgres', host: null, canLogin: true, superuser: true, flags: ['cria bancos', 'cria papéis'], memberOf: [], comment: null, current: true },
          { name: 'leitura', host: null, canLogin: false, superuser: false, flags: [], memberOf: [], comment: 'Só consultas', current: false },
        ],
        limited: false,
        note: null,
      };
    case 'userPrivileges':
      if (p.name === 'postgres') return [{ scope: 'server', object: '', privileges: ['superusuário'], grantable: true }];
      if (p.name === 'leitura') return [{ scope: 'schema', object: 'loja', privileges: ['USAGE'], grantable: false }, { scope: 'table', object: 'loja.clientes', privileges: ['SELECT'], grantable: false }, { scope: 'table', object: 'loja.pedidos', privileges: ['SELECT'], grantable: false }];
      return [{ scope: 'database', object: 'loja', privileges: ['CONNECT'], grantable: false }, { scope: 'table', object: 'loja.pedidos', privileges: ['INSERT', 'SELECT', 'UPDATE'], grantable: false }];
    case 'changeUser': {
      const ch = p.change ?? {};
      const statements = [`-- ${ch.action ?? "alteração"} ${ch.name ?? ""}`.trim()];
      if (p.dryRun) return { statements, done: false };
      throw new Error('Este protótipo usa dados de exemplo e não altera contas.');
    }
    case 'completion': {
      const m: Record<string, string[]> = {};
      for (const t of T()) m[t.name] = t.cols.map((c) => c[0]);
      return m;
    }
    case 'split':
      return split(p.sql);
    case 'jdbcStatus':
      return { java: null, drivers: [] };
    case 'onlyReads':
      return split(p.sql).every((s) => /^\s*(--.*\n\s*)*(select|with|show|explain)\b/i.test(s.text));
    case 'wipes':
      return split(p.sql).flatMap((s) => (/\bwhere\b/i.test(s.text) ? [] : (/^\s*(?:drop\s+table|truncate(?:\s+table)?|delete\s+from|update)\s+(?:\w+\.)?(\w+)/i.exec(s.text)?.[1] ?? [])));
    case 'query': {
      const stmts = p.mode === 'exact' ? [{ text: p.sql, start: 0, end: p.sql.length }] : split(p.sql);
      let chosen = stmts;
      if (p.mode === 'current') {
        const at = stmts.find((s) => p.cursor >= s.start && p.cursor <= s.end) ?? [...stmts].reverse().find((s) => s.start <= p.cursor) ?? stmts[0];
        chosen = at ? [at] : [];
      }
      const results: ResultSet[] = [];
      for (const st of chosen) {
        const r = runOne(st.text, p.limit ?? 1000, p.offset ?? 0);
        await wait(Math.min(600, 80 + r.durationMs * 6));
        results.push({ ...r, statement: st.text, start: st.start + (p.base ?? 0), end: st.end + (p.base ?? 0) });
        if (r.error && !p.continueOnError) break;
      }
      return { results, inTransaction: false };
    }
  }
  throw new Error(`método desconhecido: ${method}`);
}
