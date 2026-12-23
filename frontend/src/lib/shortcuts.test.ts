import { expect, it } from 'vitest';
import { keyNames, keysOf, match, normal, pressed, problem, SHORTCUTS } from './shortcuts';

const ev = (key: string, mods = '') => ({ key, ctrlKey: mods.includes('c'), metaKey: false, altKey: mods.includes('a'), shiftKey: mods.includes('s') });

it('the default ones are valid and do not clash', () => {
  for (const s of SHORTCUTS) expect(problem(s.id, s.keys), s.id).toBeNull();
});
it('reads keys however they are written', () => {
  expect(normal('shift+CTRL+f')).toBe('Mod-Shift-f');
  expect(normal('Ctrl--')).toBe('Mod--');
  expect(normal('f5')).toBe('F5');
  expect(normal('Ctrl+Nope')).toBeNull();
  expect(keyNames('Mod-Shift-Enter')).toEqual(['Ctrl', 'Shift', '↵']);
  expect(keyNames('Mod--')).toEqual(['Ctrl', '-']);
});
it('matches what was pressed', () => {
  expect(match('app', pressed(ev('K', 'c')))).toBe('palette');
  expect(match('app', pressed(ev('Tab', 'cs')))).toBe('previous_tab');
  expect(match('editor', pressed(ev('/', 'cs')))).toBe('comment');
  expect(match('app', pressed(ev('F', 'cs')), { search: 'Alt-b' })).toBeNull();
  expect(match('app', pressed(ev('b', 'a')), { search: 'Alt-b' })).toBe('search');
  expect(pressed(ev('Shift', 's'))).toBeNull();
});
it('refuses keys that would break typing or another shortcut', () => {
  expect(problem('run', 'g')).not.toBeNull();
  expect(problem('run', 'Mod-c')).not.toBeNull();
  expect(problem('run', 'Mod-s')?.clash).toBe('save');
  expect(problem('run', 'Mod-t')).toBeNull();
  expect(problem('run', 'Mod-s', { save: '' })).toBeNull();
  expect(keysOf('run', { run: '' })).toBe('');
});
