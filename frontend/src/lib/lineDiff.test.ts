import { expect, it } from 'vitest';
import { around, lineDiff } from './lineDiff';
const show = (a: string, b: string) => lineDiff(a, b).map((l) => ({ same: ' ', add: '+', del: '-', gap: '…' })[l.kind] + l.text).join('|');

it('finds the lines that changed', () => {
  expect(show('a\nb\nc\n', 'a\nx\nc\nd')).toBe(' a|-b|+x| c|+d');
  expect(show('', 'a\n')).toBe('+a');
  expect(show('a', '')).toBe('-a');
  expect(show('a\r\nb', 'a\nb')).toBe(' a| b');
  expect(show('a\na\na', 'a\na')).toBe(' a| a|-a');
});
it('hides what is far from a change', () => {
  const t = Array.from({ length: 20 }, (_, i) => `l${i}`);
  const l = around(lineDiff(t.join('\n'), t.map((x, i) => (i === 10 ? 'x' : x)).join('\n')), 1);
  expect(l.map((x) => x.kind)).toEqual(['gap', 'same', 'del', 'add', 'same', 'gap']);
  expect(l[0].text).toBe('9');
  expect(l[1]).toMatchObject({ a: 10, b: 10 });
});
