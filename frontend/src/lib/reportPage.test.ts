import { expect, it } from 'vitest';
import type { ResultSet } from '../api/types';
import { compose, personal, problems, readDraft, rowsOf, writeDraft } from './reportPage';

const data = { data: { q: [{ a: '</script><script>alert(1)</script>' }] }, columns: { q: ['a', 'E-mail'] }, updatedAt: '2026-01-01T00:00:00Z' };

it('the policy comes first, and no value gets out of its text', () => {
  const page = compose('<!DOCTYPE html><html><script>before()</script><head><title>T</title></head><SCRIPT>x</SCRIPT>', 'T', data, false, 'N');
  expect(page.indexOf('Content-Security-Policy')).toBeLessThan(page.indexOf('<script'));
  expect(page).toContain("script-src 'nonce-N'");
  expect(page.match(/<script/gi)).toHaveLength(3);
  expect(page.match(/<script nonce="N"/gi)).toHaveLength(3);
  expect(page).not.toContain('alert(1)</script>');
  expect(page.match(/<!doctype/gi)).toHaveLength(1);
  expect(compose('<p>', 'A </title><script>', data)).toContain('<title>A &lt;/title>&lt;script></title>');
  expect(compose('<p>', 'T', data)).not.toEqual(compose('<p>', 'T', data));
});

it('says what would be blocked, and lets a good page through', () => {
  const good = `<style>h1{background:url(data:image/png;base64,AA)}</style><h1>Hi</h1><a href="https://example.com">site</a>
<svg xmlns="http://www.w3.org/2000/svg"></svg><script>const allocation = 1; let relocation = 2; el.addEventListener('click', go); if (a < b && one == two) {}</script>`;
  expect(problems(good)).toEqual([]);
  for (const bad of ['<script src=x.js>', '<link rel=stylesheet href=a>', '<iframe>', '<base href=x>', '<meta http-equiv="refresh" content="0">', '<b onclick="x()">', '<style>@import "a"</style>', '<img src="https://e.com/a.png">', '<script>fetch("/a")</script>', '<script>localStorage.a</script>', '<script>location.href = "x"</script>', '<script>window.open("x")</script>', 'text']) expect(problems(bad), bad).not.toEqual([]);
});

it('numbers are numbers, unless rounding would change them', () => {
  const rs = { columns: [{ name: 'n', kind: 'number' }, { name: 'big', kind: 'number' }, { name: 'zip', kind: 'text' }, { name: 'none', kind: 'number' }], rows: [['10.50', '9223372036854775807', '01310', null]] } as unknown as ResultSet;
  expect(rowsOf(rs)).toEqual([{ n: 10.5, big: '9223372036854775807', zip: '01310', none: null }]);
  expect(personal(data)).toEqual(['q.E-mail']);
});

it('reads the report of an answer, and writes it back the same', () => {
  const draft = { title: 'Sales', queries: [{ name: 'q', sql: "select '</script>' as a" }], html: '<h1>Hi</h1>' };
  expect(readDraft(writeDraft(draft))).toEqual(draft);
  expect(readDraft('<h1>Hi</h1>')).toBeNull();
  expect(readDraft('<script type="application/sonda">{"title": "x"')).toBeNull();
});
