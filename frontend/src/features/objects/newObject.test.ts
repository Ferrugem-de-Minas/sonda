import { expect, it } from 'vitest';
import { blank, build, placeOf, recipes, type Values } from './newObject';

// What the form writes, kept in a file that the tests of the backend run on
// real databases. After changing the SQL: npx vitest run newObject -u
const FILE = '../../../../dev/fixtures/new_objects.json';

const TABLE = 'CREATE TABLE base (id INTEGER PRIMARY KEY, name VARCHAR(40), total INTEGER)';
type Case = [string, Values];
const CASES: Record<string, { driver: string; jdbc?: string; schema: string; table?: string; make: Case[] }> = {
  postgres: {
    driver: 'postgres', schema: 'made',
    make: [
      ['view', { name: 'big ones', query: 'SELECT * FROM made.base WHERE total > 10;', check: true, comment: "it's big" }],
      ['view', { name: 'big ones', query: 'SELECT * FROM made.base WHERE total > 20', replace: true }],
      ['matview', { name: 'mv', query: 'SELECT count(*) AS n FROM made.base', empty: true }],
      ['function', { name: 'plus', args: 'a integer, b integer DEFAULT 1', returns: 'integer', volatility: 'IMMUTABLE', body: "BEGIN\n  -- $$ inside\n  RETURN a + b;\nEND;", comment: 'adds', definer: true }],
      ['function', { name: 'one', language: 'sql', returns: 'integer', body: 'SELECT 1' }],
      ['procedure', { name: 'wipe', args: 'p_id integer', body: 'BEGIN\n  DELETE FROM made.base WHERE id = p_id;\nEND;' }],
      ['trigger', { name: 'tidy', table: 'base', timing: 'BEFORE', events: ['INSERT', 'UPDATE'], row: true, condition: 'NEW.total > 0', body: "BEGIN\n  NEW.name := trim(NEW.name);\n  RETURN NEW;\nEND;" }],
      ['trigger', { name: 'tidy2', table: 'base', timing: 'AFTER', events: ['DELETE'], row: true, function: 'tidy_fn' }],
      ['sequence', { name: 'Counter', start: '10', increment: '5', min: '1', max: '1000', cache: '3', cycle: true }],
      ['type', { name: 'mood', shape: 'ENUM', labels: "ok\nit's bad" }],
      ['type', { name: 'address', shape: 'COMPOSITE', attributes: 'street text, number integer' }],
      ['type', { name: 'zip', shape: 'DOMAIN', base: 'text', check: "VALUE ~ '^[0-9]{8}$'" }],
      ['policy', { name: 'mine', table: 'base', command: 'ALL', roles: ['public'], using: "name = current_user", check: 'total > 0', enable: true }],
      ['policy', { name: 'only add', table: 'base', command: 'INSERT', roles: ['current_user'], check: 'total < 100', restrictive: true, enable: false }],
      ['extension', { name: 'fuzzystrmatch' }],
      ['schema', { name: 'made_too' }],
    ],
  },
  mysql: {
    driver: 'mysql', schema: 'loja',
    make: [
      ['view', { name: 'made_view', query: 'SELECT * FROM base WHERE total > 10', replace: true, check: true }],
      ['function', { name: 'made_plus', args: 'a INT', returns: 'INT', deterministic: true, data: 'NO SQL', body: 'BEGIN\n  RETURN a + 1;\nEND' }],
      ['procedure', { name: 'made_wipe', args: 'IN p_id INT, OUT n INT', body: 'BEGIN\n  DELETE FROM base WHERE id = p_id;\n  SET n = ROW_COUNT();\nEND' }],
      ['trigger', { name: 'made_tidy', table: 'base', timing: 'BEFORE', events: 'INSERT', body: 'BEGIN\n  SET NEW.name = TRIM(NEW.name);\nEND' }],
      ['event', { name: 'made_event', schedule: 'EVERY 1 DAY', keep: true, body: 'DELETE FROM base WHERE id < 0' }],
      ['tablespace', { name: 'made_space', location: 'made_space.ibd' }],
      ['schema', { name: 'made_db', charset: 'utf8mb4', collation: 'utf8mb4_0900_ai_ci' }],
    ],
  },
  sqlite: {
    driver: 'sqlite', schema: 'main',
    make: [
      ['view', { name: 'big', query: 'SELECT * FROM base WHERE total > 10' }],
      ['trigger', { name: 'tidy', table: 'base', timing: 'AFTER', events: 'INSERT', condition: 'NEW.total > 5', body: 'BEGIN\n  UPDATE base SET name = trim(name) WHERE id = NEW.id;\nEND' }],
    ],
  },
  clickhouse: {
    driver: 'clickhouse', schema: 'loja', table: 'CREATE TABLE base (id Int32, name String, total Int32) ENGINE = MergeTree ORDER BY id',
    make: [
      ['view', { name: 'made_view', query: 'SELECT * FROM loja.base WHERE total > 10', replace: true }],
      ['matview', { name: 'made_mv', target: 'base', query: 'SELECT id, name, total FROM loja.base WHERE id < 0' }],
      ['function', { name: 'made_plus', args: 'x, y', body: 'x + y', replace: true }],
      ['schema', { name: 'made_db', engine: 'Atomic' }],
    ],
  },
  oracle: {
    driver: 'oracle', schema: 'SONDA', table: 'CREATE TABLE base (id NUMBER(10) PRIMARY KEY, name VARCHAR2(40), total NUMBER(10))',
    make: [
      ['view', { name: 'BIG', query: 'SELECT * FROM base WHERE total > 10', replace: true }],
      ['function', { name: 'PLUS', replace: true, args: 'a IN NUMBER', returns: 'NUMBER', body: 'BEGIN\n  RETURN a + 1;\nEND;' }],
      ['procedure', { name: 'WIPE', replace: true, args: 'p_id IN NUMBER', body: 'BEGIN\n  DELETE FROM base WHERE id = p_id;\nEND;' }],
      ['trigger', { name: 'TIDY', replace: true, table: 'BASE', timing: 'BEFORE', events: ['INSERT', 'UPDATE'], row: true, condition: 'NEW.total > 0', body: 'BEGIN\n  :NEW.name := TRIM(:NEW.name);\nEND;' }],
      ['sequence', { name: 'COUNTER', start: '10', increment: '5', max: '1000', cache: '20' }],
    ],
  },
  sqlserver: {
    driver: 'sqlserver', schema: 'loja.dbo',
    make: [
      ['view', { name: 'big', query: 'SELECT * FROM dbo.base WHERE total > 10', replace: true }],
      ['function', { name: 'plus', args: '@a int', returns: 'int', body: 'BEGIN\n  RETURN @a + 1;\nEND' }],
      ['procedure', { name: 'wipe', args: '@id int', body: 'BEGIN\n  SET NOCOUNT ON;\n  DELETE FROM dbo.base WHERE id = @id;\nEND' }],
      ['trigger', { name: 'tidy', table: 'base', timing: 'AFTER', events: ['INSERT', 'UPDATE'], body: 'BEGIN\n  SET NOCOUNT ON;\n  UPDATE b SET name = TRIM(b.name) FROM dbo.base b JOIN inserted i ON i.id = b.id;\nEND' }],
      ['sequence', { name: 'counter', start: '10', increment: '5' }],
      ['synonym', { name: 'other', target: 'base' }],
      ['schema', { name: 'extra' }],
    ],
  },
  h2: { driver: 'ansi', jdbc: 'h2', schema: 'PUBLIC', make: [['view', { name: 'big', query: 'SELECT * FROM base WHERE total > 10', replace: true }], ['sequence', { name: 'counter', start: '10', increment: '5', max: '1000', cache: '3' }], ['schema', { name: 'extra' }]] },
  hsqldb: {
    driver: 'ansi', jdbc: 'hsqldb', schema: 'PUBLIC',
    make: [
      ['view', { name: 'big', query: 'SELECT * FROM base WHERE total > 10' }],
      ['function', { name: 'plus', args: 'a INTEGER', returns: 'INTEGER', body: 'RETURN a + 1' }],
      ['procedure', { name: 'wipe', args: 'IN p_id INTEGER', body: 'BEGIN ATOMIC\n  DELETE FROM base WHERE id = p_id;\nEND' }],
      ['trigger', { name: 'tidy', table: 'BASE', timing: 'AFTER', events: 'INSERT', row: true, referencing: 'NEW AS n', body: 'DELETE FROM base WHERE id = n.id AND n.total < 0' }],
      ['sequence', { name: 'counter', start: '10', increment: '5' }],
      ['schema', { name: 'extra' }],
    ],
  },
  derby: {
    driver: 'ansi', jdbc: 'derby', schema: 'APP', table: 'CREATE TABLE base (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(40), total INTEGER)',
    make: [
      ['view', { name: 'big', query: 'SELECT * FROM base WHERE total > 10' }],
      ['trigger', { name: 'tidy', table: 'BASE', timing: 'AFTER', events: 'INSERT', row: true, referencing: 'NEW AS n', body: 'DELETE FROM base WHERE id = n.id AND n.total < 0' }],
      ['sequence', { name: 'counter', start: '10', increment: '5' }],
      ['schema', { name: 'extra' }],
    ],
  },
  duckdb: { driver: 'ansi', jdbc: 'duckdb', schema: 'main', make: [['view', { name: 'big', query: 'SELECT * FROM base WHERE total > 10', replace: true }], ['function', { name: 'plus', args: 'x, y', body: 'x + y', replace: true }], ['sequence', { name: 'counter', start: '10', increment: '5' }], ['schema', { name: 'extra' }]] },
  firebird: {
    driver: 'ansi', jdbc: 'firebird', schema: '', table: 'CREATE TABLE base (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(40), total INTEGER)',
    make: [
      ['view', { name: 'BIG', query: 'SELECT * FROM base WHERE total > 10' }],
      ['function', { name: 'PLUS', args: 'a INTEGER', returns: 'INTEGER', body: 'BEGIN\n  RETURN a + 1;\nEND' }],
      ['procedure', { name: 'WIPE', args: 'p_id INTEGER', body: 'BEGIN\n  DELETE FROM base WHERE id = :p_id;\nEND' }],
      ['trigger', { name: 'TIDY', table: 'BASE', timing: 'BEFORE', events: ['INSERT', 'UPDATE'], body: 'BEGIN\n  NEW.name = TRIM(NEW.name);\nEND' }],
      ['sequence', { name: 'COUNTER', start: '10', increment: '5' }],
    ],
  },
};

it('writes the SQL that the backend runs on real databases', async () => {
  const out = Object.fromEntries(
    Object.entries(CASES).map(([id, c]) => {
      const at = placeOf({ driver: c.driver, jdbc: c.jdbc ? { driver: c.jdbc } : null }, c.schema);
      const list = recipes(at);
      const made = c.make.map(([kind, values]) => {
        const r = list.find((x) => x.kind === kind);
        if (!r) throw new Error(`${id} has no ${kind}`);
        const unknown = Object.keys(values).find((k) => !r.fields.some((f) => f.key === k));
        if (unknown) throw new Error(`${id} ${kind}: ${unknown}`);
        return { kind, name: values.name, sql: build(r, { ...blank(r), ...values }, at) };
      });
      return [id, { schema: c.schema, table: c.table ?? TABLE, made }];
    }),
  );
  await expect(JSON.stringify(out, null, 2) + '\n').toMatchFileSnapshot(FILE);
});

it('says what is missing, and refuses what is not a number', () => {
  const at = placeOf({ driver: 'postgres' }, 'public');
  const of = (kind: string) => recipes(at).find((r) => r.kind === kind)!;
  expect(() => build(of('view'), { ...blank(of('view')), name: '' }, at)).toThrow();
  expect(() => build(of('sequence'), { ...blank(of('sequence')), name: 's', start: '1; DROP TABLE x' }, at)).toThrow();
  expect(() => build(of('policy'), { ...blank(of('policy')), name: 'p', table: 't' }, at)).toThrow();
});

it('every database offers something it can create', () => {
  for (const driver of ['postgres', 'mysql', 'sqlite', 'clickhouse', 'oracle', 'sqlserver']) expect(recipes(placeOf({ driver }, 's')).length).toBeGreaterThan(1);
  expect(recipes(placeOf({ driver: 'ansi', jdbc: { driver: 'csv' } }, 's'))).toEqual([]);
});
