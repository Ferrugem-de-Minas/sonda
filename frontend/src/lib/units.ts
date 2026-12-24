/** Numbers as a person reads them. */
import { locale, tr } from './i18n';

export function formatCount(n: number | null | undefined) {
  if (n === null || n === undefined) return '';
  if (n >= 1_000_000) return `${(n / 1_000_000).toLocaleString(locale, { maximumFractionDigits: 1 })} ${tr('mi', 'M')}`;
  if (n >= 10_000) return tr(`${Math.round(n / 1000).toLocaleString(locale)} mil`, `${Math.round(n / 1000).toLocaleString(locale)}K`);
  return n.toLocaleString(locale);
}
export function formatBytes(n: number | null | undefined) {
  if (n === null || n === undefined) return '';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toLocaleString(locale, { maximumFractionDigits: v < 10 ? 1 : 0 })} ${u[i]}`;
}
export function formatMs(ms: number) {
  if (ms < 1) return '<1 ms';
  if (ms < 1000) return `${Math.round(ms)} ms`;
  return `${(ms / 1000).toLocaleString(locale, { maximumFractionDigits: 2 })} s`;
}
