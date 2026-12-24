/** Reads a pasted connection address, such as `postgres://user:pass@host:5432/db?sslmode=require`. */
import type { ConnectionConfig, Dialect } from '../api/types';
import type { DriverStatus } from '../api/generated/DriverStatus';
import { DEFAULT_PORT } from './dialects.svelte';
import { traits } from './traits';

export type Found = Partial<Pick<ConnectionConfig, 'host' | 'port' | 'user' | 'password' | 'database' | 'file' | 'sslMode' | 'name'>>;

/** ClickHouse talks HTTP; these modes mean HTTPS. */
export const usesHttps = (mode: string | null | undefined) => mode === 'require' || mode === 'verify-full' || mode === 'verify-ca';

const SCHEMES: [RegExp, Dialect][] = [
  [/^postgres(ql)?$/, 'postgres'],
  [/^(mysql|mariadb|singlestore)$/, 'mysql'],
  [/^sqlite$/, 'sqlite'],
  [/^(clickhouse|ch)s?$/, 'clickhouse'],
];

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? '';

/** The database and the fields the address fills in; null when it isn't one Sonda speaks to by itself. */
export function readAddress(text: string, current?: string): { driver: Dialect; fields: Found } | null {
  const jdbc = /^jdbc:(postgresql|mysql|mariadb|clickhouse|sqlite):(.*)$/i.exec(text.trim());
  const address = !jdbc ? text.trim() : jdbc[1].toLowerCase() === 'sqlite' ? `sqlite://${jdbc[2]}` : `${jdbc[1]}:${jdbc[2]}`;
  let u: URL;
  try {
    u = new URL(address);
  } catch {
    return null;
  }
  const scheme = u.protocol.replace(':', '');
  // ClickHouse is also known by its HTTP address: http://host:8123.
  const http = /^https?$/.test(scheme) && (traits(current).overHttp || /^(8123|8443)$/.test(u.port) || /clickhouse/i.test(u.hostname));
  const driver = http ? 'clickhouse' : SCHEMES.find(([is]) => is.test(scheme))?.[1];
  if (!driver) return null;
  if (traits(driver).file) {
    const file = decodeURIComponent(u.pathname);
    return { driver, fields: { file, name: fileName(file) } };
  }
  const q = u.searchParams;
  const fields: Found = { host: u.hostname, user: decodeURIComponent(u.username), database: q.get('database') || decodeURIComponent(u.pathname.replace(/^\//, '')) };
  if (u.password) fields.password = decodeURIComponent(u.password);
  if (jdbc && q.get('user')) fields.user = q.get('user')!;
  if (jdbc && q.get('password')) fields.password = q.get('password')!;
  if (traits(driver).overHttp) fields.sslMode = /^(https|clickhouses|chs)$/.test(scheme) || q.get('secure') === 'true' || u.port === '8443' ? 'verify-full' : 'disable';
  else if (q.get('sslmode')) fields.sslMode = q.get('sslmode')!;
  fields.port = u.port ? Number(u.port) : traits(driver).overHttp && usesHttps(fields.sslMode) ? 8443 : DEFAULT_PORT[driver];
  fields.name = fields.database || fields.host;
  return { driver, fields };
}

/** The driver whose address starts like this one, and the server in it. */
export function readJdbc(text: string, list: DriverStatus[]): { driver: DriverStatus; host?: string; port?: number } | null {
  const driver = list.find((x) => {
    const start = x.url.split(/[[{]/)[0];
    return start.length > 5 && text.toLowerCase().startsWith(start.toLowerCase().replace(/\/\/$/, ''));
  });
  if (!driver) return null;
  const at = /\/\/([^:/;?@]+)(?::(\d+))?/.exec(text) ?? /@([^:/;?@]+):(\d+)/.exec(text);
  return { driver, host: at?.[1], port: at?.[2] ? Number(at[2]) : undefined };
}

/** The address a driver gets from the fields: the parts in brackets go away when a field is empty. */
export function fillAddress(template: string, fields: Record<string, string>): string {
  const part = template.replace(/\[([^\]]*)\]/g, (_, p: string) => ([...p.matchAll(/\{(\w+)\}/g)].every((m) => fields[m[1]]) ? p : ''));
  return part.replace(/\{(host|port|database|file)\}/g, (_, k) => fields[k]);
}
