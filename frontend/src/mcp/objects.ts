import { traits } from '../lib/traits';
import { tr } from '../lib/i18n';
import { catalog } from '../state/catalog.svelte';
import { runAll } from '../features/objects/create';
import { blank, build, placeOf, recipes, script, type Field, type Values } from '../lib/sql/newObject';
import { dropPolicySql, POLICIES_SQL, policiesOf, STATE_SQL, switchSql, type Switch } from '../lib/sql/rowSecurity';
import { areFilegroups, canMove, dropSpaceSql, moveSql, SPACES } from '../lib/sql/spaces';
import { engineOf } from '../lib/sql/serverSql';
import type { SavedConnection } from '../api/types';
import type { Call, Handler } from './bridge';
import { change, fullName, label, noHidden, object, open, readOne, refresh, rowsText, sqlItem, writable } from './common';

const needs = (f: Field) => `${f.key}${f.required && !f.when ? ' (required)' : ''}${f.type === 'check' ? ': true or false' : f.type === 'many' ? ': list' : ''}${f.options ? `, one of ${f.options.join(' | ')}` : ''}${f.when ? `, only when ${f.when[0]} is ${f.when.slice(1).map((x) => x || 'empty').join(' or ')}` : ''}${typeof f.value === 'string' && f.value ? `, default ${JSON.stringify(f.value)}` : f.type === 'check' && f.value ? ', default true' : ''}`;
const postgres = (c: SavedConnection) => {
  if (!traits(c.driver).rowSecurity) throw new Error('row security exists only in PostgreSQL');
};
async function confirmed(c: SavedConnection, title: string, yes: string, sql: string, note: string[], call: Call) {
  await call.confirm(title, [label(c), ...note, sqlItem(sql)], yes);
  await change(c, sql, call);
}

export const objects: Record<string, Handler> = {
  create_object: async (a, call) => {
    const c = await open(a.connection, call);
    const at = placeOf(c, a.schema ?? '');
    const list = recipes(at);
    if (!a.kind) return list.map((r) => `${r.kind}:\n${r.fields.map((f) => `  ${needs(f)}`).join('\n')}`).join('\n\n') || 'nothing can be created in this database';
    writable(c);
    const r = list.find((x) => x.kind === a.kind);
    if (!r) throw new Error(`this database has no "${a.kind}" here. There is: ${list.map((x) => x.kind).join(', ')}`);
    if (!r.outside && !a.schema) throw new Error('missing "schema"');
    const typed = { name: a.name, ...(a.fields ?? {}) } as Values;
    const unknown = Object.keys(typed).find((k) => !r.fields.some((f) => f.key === k));
    if (unknown) throw new Error(`"${unknown}" is not a field of ${a.kind}. There is:\n${r.fields.map(needs).join('\n')}`);
    noHidden(typed);
    const statements = build(r, { ...blank(r), ...typed }, at);
    await call.confirm(tr(`Criar ${a.name}?`, `Create ${a.name}?`), [`${label(c)}${a.schema ? `, ${a.schema}` : ''}`, r.label, sqlItem(script(statements, c.driver))], tr('Criar', 'Create'));
    await runAll(c, statements);
    if (a.kind === 'schema') await catalog.loadSchemas(c.id);
    else if (a.schema) refresh(c, a.schema, [], true);
    call.done(tr(`${a.name} criado em "${c.name}"`, `${a.name} created in "${c.name}"`));
    return `created:\n${script(statements, c.driver)}`;
  },

  view_row_security: async (a, call) => {
    const c = await open(a.connection, call);
    postgres(c);
    const { name } = await object(c, a.schema, a.table);
    const [state] = (await readOne(c, STATE_SQL(a.schema, name), call)).rows;
    const list = policiesOf((await readOne(c, POLICIES_SQL(a.schema, name), call, { limit: 1000 })).rows);
    return [`row security: ${state?.[0] ? 'on' : 'off'}${state?.[1] ? ', also for the owner' : ''}`, ...list.map((p) => `${p.name}: ${p.permissive ? '' : 'restrictive, '}${p.command}, to ${p.roles}${p.using ? `, using (${p.using})` : ''}${p.check ? `, with check (${p.check})` : ''}`), ...(list.length ? [] : ['no policies'])].join('\n');
  },

  edit_row_security: async (a, call) => {
    const c = await open(a.connection, call);
    postgres(c);
    writable(c);
    const { name } = await object(c, a.schema, a.table);
    if (a.action === 'drop_policy' && !a.policy) throw new Error('missing "policy"');
    const sql = a.action === 'drop_policy' ? dropPolicySql(a.schema, name, a.policy) : switchSql(a.schema, name, a.action as Switch);
    await confirmed(c, tr(`Mudar a segurança por linha de ${name}?`, `Change the row security of ${name}?`), tr('Rodar', 'Run'), sql, [tr('Muda quais linhas cada papel vê.', 'It changes which rows each role sees.')], call);
    call.done(tr(`Segurança por linha de ${a.schema}.${name}: ${a.action}`, `Row security of ${a.schema}.${name}: ${a.action}`));
    return 'done';
  },

  list_tablespaces: async (a, call) => {
    const c = await open(a.connection, call);
    const sql = SPACES[engineOf(c)];
    if (!sql) throw new Error('Sonda does not list tablespaces in this database');
    const rs = await readOne(c, sql, call, { limit: 1000 });
    return rowsText(['name', 'place', 'bytes_used', 'bytes_total', 'fact', 'builtin'], rs.rows);
  },

  edit_tablespace: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const engine = engineOf(c);
    if (a.action === 'drop') {
      if (!SPACES[engine] || areFilegroups(engine)) throw new Error('this database has no tablespaces to delete');
      await confirmed(c, tr(`Excluir o tablespace ${a.name}?`, `Delete the tablespace ${a.name}?`), tr('Excluir', 'Delete'), dropSpaceSql(engine, c.driver, a.name), [], call);
      call.done(tr(`Tablespace ${a.name} excluído`, `Tablespace ${a.name} deleted`));
      return 'deleted';
    }
    if (!canMove(engine)) throw new Error('Sonda does not move tables between tablespaces in this database');
    if (!a.schema || !a.table) throw new Error('missing "schema" or "table"');
    const { name } = await object(c, a.schema, a.table);
    await confirmed(c, tr(`Levar ${name} para ${a.name}?`, `Move ${name} to ${a.name}?`), tr('Mover', 'Move'), moveSql(engine, fullName(c, a.schema, name), a.name, c.driver), [tr('A tabela fica travada enquanto é copiada.', 'The table is locked while it is copied.')], call);
    call.done(tr(`${name} agora está em ${a.name}`, `${name} is now in ${a.name}`));
    return 'moved';
  },
};
