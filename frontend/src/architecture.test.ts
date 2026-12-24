import { expect, it } from 'vitest';

const all = import.meta.glob(['./**/*.ts', './**/*.svelte', '!./**/*.test.ts', '!./**/generated/**'], { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const files = Object.entries(all).map(([path, text]) => ({ path: path.slice(2), text }));

/** The folder of `src` that each import of a file reaches. */
function reaches(path: string, text: string) {
  const out: string[] = [];
  for (const [, from] of text.matchAll(/(?:from|import)\s*\(?\s*'(\.[^']*)'/g)) {
    const at = path.split('/').slice(0, -1);
    for (const part of from.split('/')) {
      if (part === '..') at.pop();
      else if (part !== '.') at.push(part);
    }
    out.push(at[0]);
  }
  return out;
}

// Dependencies point one way: features → components → state → lib → api.
const NEVER: Record<string, string[]> = {
  lib: ['state', 'components', 'features', 'mcp'],
  state: ['components', 'features'],
  components: ['features'],
};
it('no layer imports the ones above it', () => {
  const wrong = files.flatMap(({ path, text }) => reaches(path, text).filter((to) => NEVER[path.split('/')[0]]?.includes(to)).map((to) => `${path} → ${to}`));
  expect(wrong).toEqual([]);
});

// What changes from one database to another is a trait in lib/, not an `if` in a screen.
it('only lib/ knows the databases by name', () => {
  const name = `'(?:postgres|mysql|mariadb|sqlite|clickhouse|oracle|sqlserver|mongodb)'`;
  const compares = new RegExp(`[!=]==\\s*${name}|${name}\\s*[!=]==|case ${name}:`);
  const wrong = files.filter(({ path }) => !path.startsWith('lib/') && path !== 'api/demo.ts').flatMap(({ path, text }) => text.split('\n').flatMap((l, i) => (compares.test(l) ? [`${path}:${i + 1}`] : [])));
  expect(wrong).toEqual([]);
});

// A file that passes this does more than one thing: split it. Raise the number only with a reason.
it('no file grows without an end', () => {
  const code = (text: string) => text.split(/^<style/m)[0].split('\n').length;
  const big = files.filter(({ path }) => path !== 'api/demo.ts').filter(({ text }) => code(text) > 650).map(({ path, text }) => `${path}: ${code(text)}`);
  expect(big).toEqual([]);
});
