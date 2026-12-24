import { expect, it } from 'vitest';
import type { DbUser } from '../../api/generated/DbUser';
import { drop, keyOf, leave, revoke, stepOf } from './accountSteps';

const ana = { name: 'ana', host: null, canLogin: true } as DbUser;
const rui = { name: 'rui', host: '10.%', canLogin: true } as DbUser;

it('creates an account, with the place it logs in from only where that exists', () => {
  const form = { kind: 'create' as const, name: ' ana ', host: '', password: 's3cret', login: true, options: [] };
  expect(stepOf(form, null, 'postgres')!.change).toEqual({ action: 'create', name: 'ana', host: null, password: 's3cret', login: true, options: [] });
  const made = stepOf(form, null, 'mysql')!;
  expect(made.change).toMatchObject({ host: '%' });
  expect(made.title + made.body + made.done).not.toContain('s3cret');
});
it('says what is missing in a form', () => {
  expect(() => stepOf({ kind: 'password', password: 'a', again: 'b' }, ana, 'postgres')).toThrow();
  expect(() => stepOf({ kind: 'grant', scope: 'table', object: ' ', privileges: ['SELECT'], grantable: false }, ana, 'postgres')).toThrow();
  expect(() => stepOf({ kind: 'role', role: '' }, ana, 'postgres')).toThrow();
  expect(stepOf({ kind: 'role', role: 'leitura' }, null, 'postgres')).toBeNull();
});
it('grants, takes back, leaves a role and deletes', () => {
  expect(stepOf({ kind: 'grant', scope: 'server', object: '', privileges: ['SELECT'], grantable: true }, rui, 'mysql')!.change).toMatchObject({ host: '10.%', scope: 'server', grantable: true, revoke: false });
  const p = { scope: 'schema', object: 'shop', privileges: ['SELECT'], grantable: false } as never;
  expect(revoke(p, rui, 'mysql').change).toMatchObject({ scope: 'database', revoke: true });
  expect(revoke(p, ana, 'postgres').change).toMatchObject({ scope: 'schema', revoke: true });
  expect(leave('leitura', ana).change).toMatchObject({ action: 'role', revoke: true });
  expect(drop({ ...ana, canLogin: false }, 'postgres').change).toMatchObject({ action: 'drop', role: true });
  expect([keyOf(ana), keyOf(rui)]).toEqual(['ana', 'rui@10.%']);
});
