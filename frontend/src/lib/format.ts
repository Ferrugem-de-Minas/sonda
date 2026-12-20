// Turning grid cells into text: "copy as" formats and SQL literals. The
// same rules as the backend's export (crates/core/src/export.rs), so a row
// copied from the grid and one exported to a file read the same.
import { tr } from './i18n';
import type { Cell, ColumnInfo } from '../api/types';

export type CopyFormat = 'tsv' | 'csv' | 'json' | 'sql' | 'markdown';

const PLAIN_NUMBER = /^-?\d+(\.\d+)?([eE][-+]?\d+)?$/;

export function sqlString(s: string, dialect: string): string {
  if (dialect === 'postgres' && s.includes('\\')) return `E'${s.replace(/\\/g, '\\\\').replace(/'/g, "''")}'`;
  if (dialect === 'mysql' || dialect === 'clickhouse') return `'${s.replace(/\\/g, '\\\\').replace(/'/g, "\\'")}'`;
  return `'${s.replace(/'/g, "''")}'`;
}

export function sqlLiteral(v: Cell, col: ColumnInfo | undefined, dialect: string): string {
  if (v === null) return 'NULL';
  if (typeof v === 'boolean') return dialect === 'postgres' || dialect === 'clickhouse' ? (v ? 'TRUE' : 'FALSE') : v ? '1' : '0';
  if (typeof v === 'number') return String(v);
  if (col?.kind === 'number' && PLAIN_NUMBER.test(v)) return v;
  return sqlString(v, dialect);
}

function csvCell(v: Cell, sep: string) {
  if (v === null) return '';
  const s = String(v);
  return s.includes(sep) || /["\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

function jsonValue(v: Cell, col: ColumnInfo) {
  if (v === null) return 'null';
  if (typeof v !== 'string') return JSON.stringify(v);
  // Numbers keep every digit (a bigint or a numeric(30,10) would lose some as a JS number).
  if (col.kind === 'number' && PLAIN_NUMBER.test(v)) return v;
  if (col.kind === 'json') {
    try {
      JSON.parse(v);
      return v;
    } catch {
      /* not JSON after all: keep it as text */
    }
  }
  return JSON.stringify(v);
}

function mdCell(v: Cell) {
  if (v === null) return 'NULL';
  return String(v).replace(/\\/g, '\\\\').replace(/\|/g, '\\|').replace(/\r?\n/g, '<br>');
}

export function formatRows(format: CopyFormat, columns: ColumnInfo[], rows: Cell[][], dialect: string, table = tr('tabela', 'table')): string {
  switch (format) {
    case 'tsv':
    case 'csv': {
      const sep = format === 'tsv' ? '\t' : ',';
      const lines = [columns.map((c) => csvCell(c.name, sep)).join(sep)];
      for (const r of rows) lines.push(r.map((v) => csvCell(v, sep)).join(sep));
      return lines.join('\n') + '\n';
    }
    case 'json': {
      const seen: Record<string, number> = {};
      const keys = columns.map((c) => {
        seen[c.name] = (seen[c.name] ?? 0) + 1;
        return seen[c.name] === 1 ? c.name : `${c.name}_${seen[c.name]}`;
      });
      const objs = rows.map((r) => '  {' + r.map((v, i) => `${JSON.stringify(keys[i])}: ${jsonValue(v, columns[i])}`).join(', ') + '}');
      return `[\n${objs.join(',\n')}\n]\n`;
    }
    case 'sql': {
      const cols = columns.map((c) => quoteName(c.name, dialect)).join(', ');
      return rows.map((r) => `INSERT INTO ${table} (${cols}) VALUES (${r.map((v, i) => sqlLiteral(v, columns[i], dialect)).join(', ')});`).join('\n') + '\n';
    }
    case 'markdown': {
      const head = `| ${columns.map((c) => mdCell(c.name)).join(' | ')} |`;
      const rule = `| ${columns.map((c) => (c.kind === 'number' ? '---:' : '---')).join(' | ')} |`;
      return [head, rule, ...rows.map((r) => `| ${r.map(mdCell).join(' | ')} |`)].join('\n') + '\n';
    }
  }
}

export function quoteName(name: string, dialect: string): string {
  if (dialect === 'mysql') return '`' + name.replace(/`/g, '``') + '`';
  if (dialect === 'clickhouse') return /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) ? name : '`' + name.replace(/\\/g, '\\\\').replace(/`/g, '\\`') + '`';
  if (/^[a-z_][a-z0-9_]*$/.test(name)) return name;
  return '"' + name.replace(/"/g, '""') + '"';
}

/** Reads what was typed into a cell editor as the value for its column. */
export function parseTyped(text: string, col: ColumnInfo): Cell {
  if (col.kind === 'bool') {
    const t = text.trim().toLowerCase();
    if (['true', 't', '1', 'sim', 's', 'yes', 'y'].includes(t)) return true;
    if (['false', 'f', '0', tr('não', 'no'), 'nao', 'n', 'no'].includes(t)) return false;
  }
  return text;
}

export interface SelectionStats {
  cells: number;
  numbers: number;
  sum: number;
  avg: number;
  min: number;
  max: number;
}
