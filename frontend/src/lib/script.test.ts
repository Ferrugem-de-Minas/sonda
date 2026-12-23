import { expect, it } from 'vitest';
import { blankCommands, commands, findVariables, plan, substituteVariables, type Sources } from './script';

const files: Record<string, string> = { 'a.sql': '@set city = Rio\nSELECT 1;\n@include b.sql', 'b.sql': "SELECT '${city}', ${city};", 'loop.sql': '@include loop.sql' };
const src = (given: Record<string, string> | null = {}): Sources & { asked: string[][] } => {
  const asked: string[][] = [];
  return {
    asked,
    dialect: 'postgres',
    read: async (p) => ({ name: p, text: files[p] ?? Promise.reject(new Error('no file')) }) as { name: string; text: string },
    split: async (s) => [...s.matchAll(/[^\s;][^;]*/g)].map((m) => ({ start: m.index, end: m.index + m[0].length })),
    ask: async (n) => (asked.push(n), given),
  };
};

it('finds commands only where a statement could start', () => {
  const s = "@set a = 1;\nSELECT 1,\n@set\n, '\n@echo no';\n-- @echo no\n  @Echo hi;\n";
  expect(commands(s, 'postgres').map((c) => [c.name, c.arg])).toEqual([['set', 'a = 1'], ['echo', 'hi;']]);
  expect(blankCommands(s, 'postgres')).toHaveLength(s.length);
  expect(blankCommands(s, 'postgres').startsWith('           \nSELECT 1,\n@set')).toBe(true);
  expect(commands('@ai list clients\n@settings', 'postgres')).toEqual([]);
});

it('fills in the variables set above and asks once for the others', async () => {
  const s = src({ b: '9' });
  const steps = await plan('SELECT ${a};\n@set a = 5\n@set c = ${a}0\nSELECT ${a}, :b, ${c};\n@unset a\n@echo ${c} ok', 10, { ...s, ask: async (n) => (s.asked.push(n), { a: '1', b: '9' }) });
  expect(s.asked).toEqual([['a', 'b']]);
  expect(steps!.map((x) => (x.kind === 'echo' ? x.text : x.sql.trim()))).toEqual(['SELECT 1;', 'SELECT 5, 9, 50;', '50 ok']);
  expect(steps![0]).toMatchObject({ at: 10, inside: false });
  expect(await plan('SELECT :x', 0, src(null))).toBeNull();
});

it('includes other scripts, sharing the variables', async () => {
  const steps = await plan('@include a.sql\nSELECT ${city};', 0, src());
  expect(steps!.map((x) => [(x as { sql: string }).sql.trim(), x.inside])).toEqual([['SELECT 1;', true], ["SELECT '${city}', Rio;", true], ['SELECT Rio;', false]]);
  expect(steps![1]).toMatchObject({ at: 0, end: 14 });
  await expect(plan('@include loop.sql', 0, src())).rejects.toThrow('loop.sql');
});

it('sends only the next query to the file', async () => {
  const steps = await plan('@set day = 3\n@export "out-${day}.csv"\nSELECT 1;\nSELECT 2;', 0, src());
  expect(steps).toMatchObject([{ kind: 'export', path: 'out-3.csv', sql: 'SELECT 1' }, { kind: 'sql', sql: 'SELECT 2;' }]);
  await expect(plan('@export x.csv', 0, src())).rejects.toThrow('@export');
});

it('runs only what is under the cursor, with the variables set above', async () => {
  const text = "@set a = 1\nSELECT ${a};\nSELECT 2;\n@set a = 7\n@export x.csv\nSELECT ${a};";
  const one = async (at: number) => (await plan(text, 0, src(), null, at))!.map((s) => (s.kind === 'echo' ? s.text : `${s.kind} ${s.sql}`));
  expect(await one(3)).toEqual([]);
  expect(await one(text.indexOf('${a}'))).toEqual(['sql SELECT 1']);
  expect(await one(text.indexOf('SELECT 2'))).toEqual(['sql SELECT 2']);
  expect(await one(text.indexOf('@export') + 2)).toEqual(['export SELECT 7']);
});

it('leaves strings, casts and assignments alone', () => {
  expect(findVariables("SELECT ':a', b::int, :c, $$ :d $$ -- :e\n", 'postgres')).toEqual(['c']);
  expect(substituteVariables('x := 1; SELECT :x', { x: '2' }, 'mysql')).toBe('x := 1; SELECT 2');
});
