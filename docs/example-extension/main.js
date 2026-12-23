// Runs apart from the app: no network, no files, no page. `sonda` is all there is.

const TYPES = { number: 'number', bool: 'boolean', json: 'unknown', array: 'unknown[]' };

sonda.command('typescript', async ({ schema, table }) => {
  const columns = await sonda.columns(schema, table);
  const name = table.replace(/(^|_)(\w)/g, (_, __, c) => c.toUpperCase());
  const lines = columns.map((c) => `  ${/^\w+$/.test(c.name) ? c.name : JSON.stringify(c.name)}: ${TYPES[c.kind] ?? 'string'}${c.nullable ? ' | null' : ''};`);
  await sonda.copy(`export interface ${name} {\n${lines.join('\n')}\n}\n`);
  sonda.notify(`${name} copied`);
});

sonda.command('nulls', async ({ schema, table, quotedTable }) => {
  const columns = await sonda.columns(schema, table);
  const counts = columns.map((c) => `count(*) - count(${sonda.quote(c.name)}) AS ${sonda.quote(c.name)}`);
  const { rows } = await sonda.query(`SELECT ${counts.join(', ')} FROM ${quotedTable}`);
  const found = columns.map((c, i) => [c.name, Number(rows[0][i])]).filter(([, n]) => n > 0);
  sonda.notify(found.length ? found.map(([c, n]) => `${c}: ${n}`).join(', ') : 'No empty values');
});

// A command on "result" receives the rows and saves a file in the format it knows.
sonda.command('yaml', async ({ columns, rows }) => {
  const value = (v) => (v === null ? 'null' : typeof v === 'string' ? JSON.stringify(v) : String(v));
  const text = rows.map((r) => columns.map((c, i) => `${i ? '  ' : '- '}${JSON.stringify(c.name)}: ${value(r[i])}`).join('\n')).join('\n');
  await sonda.save('result.yaml', text + '\n');
});
