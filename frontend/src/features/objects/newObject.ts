/** What each database can create besides tables: the form of each kind and the SQL it writes, for the screens and the MCP. */
import { tr } from '../../lib/i18n';
import { placeParts, qualified, quoteIdent } from '../../lib/dialects.svelte';

export type Values = Record<string, string | boolean | string[]>;

export interface Field {
  key: string;
  label: string;
  /** `code` is a tall box; `many` marks several options; `choice` also takes a text of one's own. */
  type: 'text' | 'code' | 'select' | 'choice' | 'many' | 'check';
  options?: readonly string[];
  /** Where the options come from, when only the database knows them. */
  from?: 'tables' | 'schemas' | 'roles' | 'extensions' | 'tablespaces' | 'triggerFunctions';
  value?: string | boolean | string[];
  hint?: string;
  required?: boolean;
  /** Shown only while another field has one of these values. */
  when?: [string, ...(string | boolean)[]];
}

export interface Recipe {
  kind: string;
  label: string;
  icon: string;
  what: string;
  /** Lives in the server or the database, not in a schema. */
  outside?: boolean;
  fields: Field[];
  /** Each statement apart: some databases take only one at a time. */
  sql: (v: Values, at: Place) => string[];
}

export interface Place {
  driver: string;
  /** Id of the JDBC driver, or the dialect itself. */
  product: string;
  schema: string;
}

const s = (v: Values, k: string) => String(v[k] ?? '').trim();
const list = (v: Values, k: string) => (Array.isArray(v[k]) ? (v[k] as string[]) : s(v, k).split(',').map((x) => x.trim())).filter(Boolean);
const text = (t: string, driver = '') => `'${(driver === 'mysql' || driver === 'clickhouse' ? t.replace(/\\/g, '\\\\') : t).replace(/'/g, "''")}'`;
const body = (v: Values, k = 'body') => s(v, k).replace(/;\s*$/, '');
const lines = (...parts: (string | false | undefined)[]) => parts.filter(Boolean).join('\n');
/** A dollar quote that the text doesn't have inside. */
const dollar = (t: string) => {
  let tag = '$$';
  for (let i = 1; t.includes(tag); i++) tag = `$body${i}$`;
  return `${tag}\n${t}\n${tag}`;
};
const pgLike = ['postgres', 'postgresql', 'yugabyte', 'opengauss', 'kingbase'];

const NAME: Field = { key: 'name', label: tr('Nome', 'Name'), type: 'text', required: true };
const REPLACE: Field = { key: 'replace', label: tr('Trocar se já existir', 'Replace it if it exists'), type: 'check', value: false };
const COMMENT: Field = { key: 'comment', label: tr('Comentário', 'Comment'), type: 'text' };
const ARGS = (hint: string): Field => ({ key: 'args', label: tr('Parâmetros', 'Parameters'), type: 'text', hint });
const TABLE: Field = { key: 'table', label: tr('Tabela', 'Table'), type: 'choice', from: 'tables', required: true };
const code = (label: string, value: string, key = 'body'): Field => ({ key, label, type: 'code', value, required: true });

function view(p: Place): Recipe {
  const canReplace = ['postgres', 'mysql', 'oracle', 'sqlserver', 'clickhouse', 'hive'].includes(p.driver) || [...pgLike, 'db2', 'duckdb', 'snowflake', 'redshift', 'vertica', 'exasol', 'hana', 'h2', 'h2-server', 'trino', 'presto', 'cubrid'].includes(p.product);
  return {
    kind: 'view', label: 'View', icon: 'view', what: tr('Uma consulta com nome, usada como tabela.', 'A query with a name, used like a table.'),
    fields: [
      NAME,
      ...(canReplace ? [REPLACE] : []),
      ...(p.driver === 'postgres' || p.driver === 'mysql' ? [{ key: 'check', label: tr('Recusar linhas que a view não mostraria', "Refuse rows the view wouldn't show"), type: 'check', value: false } as Field] : []),
      code(tr('Consulta', 'Query'), 'SELECT ', 'query'),
      ...(p.driver === 'postgres' ? [COMMENT] : []),
    ],
    sql: (v, at) => {
      const name = qualified(at.schema, s(v, 'name'), at.driver);
      const word = v.replace ? (at.driver === 'sqlserver' ? 'CREATE OR ALTER' : 'CREATE OR REPLACE') : 'CREATE';
      return [
        ...useDatabase(at),
        `${word} VIEW ${inDatabase(at, s(v, 'name')) ?? name} AS\n${body(v, 'query')}${v.check ? '\nWITH CHECK OPTION' : ''}`,
        ...(s(v, 'comment') ? [`COMMENT ON VIEW ${name} IS ${text(s(v, 'comment'))}`] : []),
      ];
    },
  };
}

// SQL Server creates code only in the database in use, without its name in front.
const useDatabase = (at: Place) => (at.driver === 'sqlserver' && placeParts(at.schema).length > 1 ? [`USE ${quoteIdent(placeParts(at.schema)[0], at.driver)}`] : []);
const inDatabase = (at: Place, name: string) => (at.driver === 'sqlserver' ? qualified(placeParts(at.schema).pop() ?? '', name, at.driver) : null);

function matview(p: Place): Recipe {
  const ch = p.driver === 'clickhouse';
  return {
    kind: 'matview', label: tr('View materializada', 'Materialized view'), icon: 'view', what: ch ? tr('Guarda em uma tabela o resultado de cada inserção.', 'Keeps the result of each insert in a table.') : tr('Uma consulta com o resultado guardado, atualizado quando você pede.', 'A query with its result kept, refreshed when you ask.'),
    fields: [
      NAME,
      ...(ch ? [{ ...TABLE, key: 'target', label: tr('Guardar em', 'Keep in'), hint: tr('Uma tabela que já existe, com as colunas da consulta.', 'A table that already exists, with the columns of the query.') }] : []),
      code(tr('Consulta', 'Query'), 'SELECT ', 'query'),
      ...(ch ? [] : [{ key: 'empty', label: tr('Criar vazia e preencher depois', 'Create it empty and fill it later'), type: 'check', value: false } as Field].filter(() => ['postgres', 'oracle'].includes(p.driver))),
    ],
    sql: (v, at) => {
      const name = qualified(at.schema, s(v, 'name'), at.driver);
      if (ch) return [`CREATE MATERIALIZED VIEW ${name} TO ${place(at, s(v, 'target'))} AS\n${body(v, 'query')}`];
      if (at.driver === 'oracle') return [`CREATE MATERIALIZED VIEW ${name}\nBUILD ${v.empty ? 'DEFERRED' : 'IMMEDIATE'}\nREFRESH COMPLETE ON DEMAND\nAS\n${body(v, 'query')}`];
      return [`CREATE MATERIALIZED VIEW ${name} AS\n${body(v, 'query')}${v.empty ? '\nWITH NO DATA' : ''}`];
    },
  };
}

/** `table` or `schema.table`, as typed or picked. */
function place(at: Place, typed: string) {
  const parts = placeParts(typed);
  return parts.length > 1 ? qualified(parts.slice(0, -1).map((x) => (/[."]/.test(x) ? `"${x.replace(/"/g, '""')}"` : x)).join('.'), parts[parts.length - 1], at.driver) : (inDatabase(at, typed) ?? qualified(at.schema, typed, at.driver));
}

function routine(p: Place, kind: 'function' | 'procedure'): Recipe | null {
  const fn = kind === 'function';
  const base = { kind, icon: fn ? 'function' : 'procedure', label: fn ? tr('Função', 'Function') : tr('Procedimento', 'Procedure'), what: fn ? tr('Recebe valores e devolve um resultado.', 'Takes values and gives a result back.') : tr('Um conjunto de comandos com nome, chamado com CALL ou EXEC.', 'A set of statements with a name, run with CALL or EXEC.') };
  const RETURNS = (value: string, hint?: string): Field => ({ key: 'returns', label: tr('Devolve', 'Returns'), type: 'text', value, required: true, hint });
  if (pgLike.includes(p.product)) {
    return {
      ...base,
      fields: [
        NAME, REPLACE, ARGS('p_id bigint, p_note text DEFAULT NULL'),
        ...(fn ? [RETURNS('integer', tr('Um tipo, TABLE (coluna tipo, …), SETOF tabela ou trigger.', 'A type, TABLE (column type, …), SETOF table or trigger.'))] : []),
        { key: 'language', label: tr('Linguagem', 'Language'), type: 'choice', options: ['plpgsql', 'sql'], value: 'plpgsql' },
        ...(fn ? [{ key: 'volatility', label: tr('Resultado', 'Result'), type: 'select', options: ['VOLATILE', 'STABLE', 'IMMUTABLE'], value: 'VOLATILE', hint: tr('STABLE: igual dentro da mesma consulta. IMMUTABLE: sempre igual.', 'STABLE: the same within one query. IMMUTABLE: always the same.') } as Field] : []),
        { key: 'definer', label: tr('Roda com as permissões de quem criou', 'Runs with the permissions of its creator'), type: 'check', value: false },
        code(tr('Código', 'Code'), fn ? 'BEGIN\n  RETURN 1;\nEND;' : 'BEGIN\n  \nEND;'),
        COMMENT,
      ],
      sql: (v, at) => {
        const name = `${qualified(at.schema, s(v, 'name'), at.driver)}(${s(v, 'args')})`;
        const types = `${qualified(at.schema, s(v, 'name'), at.driver)}`;
        return [
          lines(
            `CREATE ${v.replace ? 'OR REPLACE ' : ''}${kind.toUpperCase()} ${name}`,
            fn && `RETURNS ${s(v, 'returns')}`,
            `LANGUAGE ${s(v, 'language')}`,
            fn && s(v, 'volatility') !== 'VOLATILE' && s(v, 'volatility'),
            // Without a fixed search_path, whoever calls it chooses which tables it touches.
            !!v.definer && `SECURITY DEFINER\nSET search_path = ${quoteIdent(at.schema, at.driver)}, pg_temp`,
            `AS ${dollar(String(v.body).trim())}`,
          ),
          ...(s(v, 'comment') ? [`COMMENT ON ${kind.toUpperCase()} ${types} IS ${text(s(v, 'comment'))}`] : []),
        ];
      },
    };
  }
  const plain = (fields: Field[], sql: Recipe['sql']): Recipe => ({ ...base, fields: [NAME, ...fields], sql });
  switch (p.driver) {
    case 'mysql':
      return plain(
        [ARGS(fn ? 'p_id BIGINT, p_note TEXT' : 'IN p_id BIGINT, OUT p_total DECIMAL(12,2)'), ...(fn ? [RETURNS('INT'), { key: 'deterministic', label: tr('Mesmos valores, mesmo resultado (DETERMINISTIC)', 'Same values, same result (DETERMINISTIC)'), type: 'check', value: true } as Field] : []),
          { key: 'data', label: tr('Dados', 'Data'), type: 'select', options: ['READS SQL DATA', 'MODIFIES SQL DATA', 'CONTAINS SQL', 'NO SQL'], value: fn ? 'READS SQL DATA' : 'MODIFIES SQL DATA' },
          code(tr('Código', 'Code'), fn ? 'BEGIN\n  RETURN 1;\nEND' : 'BEGIN\n  SELECT 1;\nEND')],
        (v, at) => [lines(`CREATE ${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), 'mysql')}(${s(v, 'args')})`, fn && `RETURNS ${s(v, 'returns')}`, fn && !!v.deterministic && 'DETERMINISTIC', s(v, 'data'), body(v))],
      );
    case 'oracle':
      return plain(
        [REPLACE, ARGS('p_id IN NUMBER, p_note IN VARCHAR2 DEFAULT NULL'), ...(fn ? [RETURNS('NUMBER')] : []), code(tr('Código', 'Code'), fn ? 'BEGIN\n  RETURN 1;\nEND;' : 'BEGIN\n  NULL;\nEND;')],
        (v, at) => [lines(`CREATE ${v.replace ? 'OR REPLACE ' : ''}${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), 'oracle')}${s(v, 'args') ? ` (${s(v, 'args')})` : ''}`, fn && `RETURN ${s(v, 'returns')}`, 'AS', `${body(v)};`)],
      );
    case 'sqlserver':
      if (p.product === 'sybase' && fn) return null;
      return plain(
        [...(p.product === 'sqlserver' ? [REPLACE] : []), ARGS('@id bigint, @note nvarchar(max) = NULL'), ...(fn ? [RETURNS('int', tr('Um tipo, ou TABLE para devolver uma consulta.', 'A type, or TABLE to give back a query.'))] : []), code(tr('Código', 'Code'), fn ? 'BEGIN\n  RETURN 1;\nEND' : 'BEGIN\n  SET NOCOUNT ON;\n  SELECT 1;\nEND')],
        (v, at) => [...useDatabase(at), lines(`CREATE ${v.replace ? 'OR ALTER ' : ''}${kind.toUpperCase()} ${inDatabase(at, s(v, 'name'))}${fn ? `(${s(v, 'args')})` : s(v, 'args') ? ` ${s(v, 'args')}` : ''}`, fn && `RETURNS ${s(v, 'returns')}`, 'AS', body(v))],
      );
    case 'clickhouse':
      return !fn ? null : { ...base, outside: true, what: tr('Uma conta com nome, que vale para o servidor todo.', 'A named calculation, valid in the whole server.'), fields: [NAME, REPLACE, ARGS('x, y'), code(tr('Conta', 'Calculation'), 'x + y')], sql: (v) => [`CREATE ${v.replace ? 'OR REPLACE ' : ''}FUNCTION ${quoteIdent(s(v, 'name'), 'clickhouse')} AS (${s(v, 'args')}) -> ${body(v)}`] };
  }
  switch (p.product) {
    case 'duckdb':
      return !fn ? null : plain([REPLACE, ARGS('x, y'), code(tr('Conta', 'Calculation'), 'x + y')], (v, at) => [`CREATE ${v.replace ? 'OR REPLACE ' : ''}MACRO ${qualified(at.schema, s(v, 'name'), at.driver)}(${s(v, 'args')}) AS ${body(v)}`]);
    case 'firebird':
      return plain(
        [ARGS('p_id INTEGER'), { key: 'returns', label: tr('Devolve', 'Returns'), type: 'text', value: fn ? 'INTEGER' : '', required: fn, hint: fn ? undefined : 'total NUMERIC(12,2)' }, code(tr('Código', 'Code'), fn ? 'BEGIN\n  RETURN 1;\nEND' : 'BEGIN\nEND')],
        (v, at) => [lines(`CREATE ${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), at.driver)}${s(v, 'args') || fn ? ` (${s(v, 'args')})` : ''}`, s(v, 'returns') && (fn ? `RETURNS ${s(v, 'returns')}` : `RETURNS (${s(v, 'returns')})`), 'AS', body(v))],
      );
    case 'hsqldb':
    case 'db2':
      return plain(
        [ARGS(fn ? 'p_id INTEGER' : 'IN p_id INTEGER'), ...(fn ? [RETURNS('INTEGER')] : []), code(tr('Código', 'Code'), fn ? 'RETURN 1' : 'BEGIN ATOMIC\n  \nEND')],
        (v, at) => [lines(`CREATE ${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), at.driver)}(${s(v, 'args')})`, fn && `RETURNS ${s(v, 'returns')}`, p.product === 'db2' ? 'LANGUAGE SQL' : fn ? 'READS SQL DATA' : 'MODIFIES SQL DATA', body(v))],
      );
    case 'hana':
      return plain(
        [REPLACE, ARGS('IN p_id INTEGER'), ...(fn ? [RETURNS('result INTEGER')] : []), code(tr('Código', 'Code'), fn ? 'BEGIN\n  result := 1;\nEND' : 'BEGIN\n  SELECT 1 FROM dummy;\nEND')],
        (v, at) => [lines(`CREATE ${v.replace ? 'OR REPLACE ' : ''}${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), at.driver)}(${s(v, 'args')})`, fn && `RETURNS ${s(v, 'returns')}`, 'LANGUAGE SQLSCRIPT AS', body(v))],
      );
    case 'snowflake':
      return plain(
        [REPLACE, ARGS('p_id NUMBER'), RETURNS('NUMBER'), code(tr('Código', 'Code'), fn ? 'p_id + 1' : 'BEGIN\n  RETURN 1;\nEND')],
        (v, at) => [lines(`CREATE ${v.replace ? 'OR REPLACE ' : ''}${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), at.driver)}(${s(v, 'args')})`, `RETURNS ${s(v, 'returns')}`, 'LANGUAGE SQL', `AS ${dollar(String(v.body).trim())}`)],
      );
    case 'redshift':
      return plain(
        [REPLACE, ARGS(fn ? 'bigint, text' : 'p_id bigint'), ...(fn ? [RETURNS('bigint')] : []), code(tr('Código', 'Code'), fn ? 'SELECT $1 + 1' : 'BEGIN\n  \nEND;')],
        (v, at) => [lines(`CREATE ${v.replace ? 'OR REPLACE ' : ''}${kind.toUpperCase()} ${qualified(at.schema, s(v, 'name'), at.driver)}(${s(v, 'args')})`, fn && `RETURNS ${s(v, 'returns')}\nSTABLE`, `AS ${dollar(String(v.body).trim())}`, `LANGUAGE ${fn ? 'sql' : 'plpgsql'}`)],
      );
  }
  return null;
}

function trigger(p: Place): Recipe | null {
  const base = { kind: 'trigger', icon: 'bolt', label: 'Trigger', what: tr('Roda sozinho quando a tabela muda.', 'Runs by itself when the table changes.') };
  const EVENTS = (options = ['INSERT', 'UPDATE', 'DELETE'], one = false): Field => (one ? { key: 'events', label: tr('Quando a tabela recebe', 'When the table gets'), type: 'select', options, value: 'INSERT' } : { key: 'events', label: tr('Quando a tabela recebe', 'When the table gets'), type: 'many', options, value: ['INSERT'], required: true });
  const TIMING = (options: string[]): Field => ({ key: 'timing', label: tr('Momento', 'Moment'), type: 'select', options, value: options[0] });
  const EACH: Field = { key: 'row', label: tr('Uma vez para cada linha', 'Once for each row'), type: 'check', value: true };
  const WHEN: Field = { key: 'condition', label: tr('Só se', 'Only if'), type: 'text', hint: 'NEW.total > 100' };
  const head = (v: Values, at: Place, name: string, on = place(at, s(v, 'table'))) => `CREATE ${v.replace ? 'OR REPLACE ' : ''}TRIGGER ${name}\n${s(v, 'timing')} ${list(v, 'events').join(' OR ')} ON ${on}`;
  if (pgLike.includes(p.product)) {
    return {
      ...base,
      fields: [
        NAME, TABLE, TIMING(['BEFORE', 'AFTER', 'INSTEAD OF']), EVENTS(['INSERT', 'UPDATE', 'DELETE', 'TRUNCATE']), EACH, WHEN,
        { key: 'function', label: tr('Função', 'Function'), type: 'choice', from: 'triggerFunctions', hint: tr('Vazio: cria uma com o código abaixo.', 'Empty: creates one with the code below.') },
        { ...code(tr('Código', 'Code'), 'BEGIN\n  NEW.updated_at := now();\n  RETURN NEW;\nEND;'), when: ['function', ''] },
      ],
      sql: (v, at) => {
        const own = !s(v, 'function');
        const fn = own ? qualified(at.schema, `${s(v, 'name')}_fn`, at.driver) : place(at, s(v, 'function'));
        return [
          ...(own ? [`CREATE FUNCTION ${fn}()\nRETURNS trigger\nLANGUAGE plpgsql\nAS ${dollar(String(v.body).trim())}`] : []),
          lines(head(v, at, quoteIdent(s(v, 'name'), at.driver)), v.row ? 'FOR EACH ROW' : 'FOR EACH STATEMENT', s(v, 'condition') && `WHEN (${s(v, 'condition')})`, `EXECUTE FUNCTION ${fn}()`),
        ];
      },
    };
  }
  switch (p.driver) {
    case 'mysql':
    case 'sqlite':
      return {
        ...base,
        fields: [NAME, TABLE, TIMING(p.driver === 'mysql' ? ['BEFORE', 'AFTER'] : ['AFTER', 'BEFORE', 'INSTEAD OF']), EVENTS(undefined, true), ...(p.driver === 'sqlite' ? [WHEN] : []), code(tr('Código', 'Code'), p.driver === 'mysql' ? 'BEGIN\n  SET NEW.name = TRIM(NEW.name);\nEND' : 'BEGIN\n  SELECT 1;\nEND')],
        // SQLite's table is written alone: the trigger lives in its schema.
        sql: (v, at) => [lines(head(v, at, qualified(at.schema, s(v, 'name'), at.driver), p.driver === 'sqlite' ? quoteIdent(s(v, 'table'), 'sqlite') : undefined), 'FOR EACH ROW', s(v, 'condition') && `WHEN ${s(v, 'condition')}`, body(v))],
      };
    case 'oracle':
      return {
        ...base,
        fields: [NAME, REPLACE, TABLE, TIMING(['BEFORE', 'AFTER', 'INSTEAD OF']), EVENTS(), EACH, { ...WHEN, hint: 'NEW.total > 100' }, code(tr('Código', 'Code'), 'BEGIN\n  :NEW.updated_at := SYSTIMESTAMP;\nEND;')],
        sql: (v, at) => [lines(head(v, at, qualified(at.schema, s(v, 'name'), 'oracle')), !!v.row && 'FOR EACH ROW', s(v, 'condition') && `WHEN (${s(v, 'condition')})`, `${body(v)};`)],
      };
    case 'sqlserver':
      return {
        ...base,
        fields: [NAME, TABLE, TIMING(p.product === 'sybase' ? ['FOR'] : ['AFTER', 'INSTEAD OF']), EVENTS(), code(tr('Código', 'Code'), 'BEGIN\n  SET NOCOUNT ON;\n  SELECT * FROM inserted;\nEND')],
        sql: (v, at) => [...useDatabase(at), `CREATE TRIGGER ${inDatabase(at, s(v, 'name'))}\nON ${place(at, s(v, 'table'))}\n${s(v, 'timing')} ${list(v, 'events').join(', ')}\nAS\n${body(v)}`],
      };
  }
  switch (p.product) {
    case 'firebird':
      return {
        ...base,
        fields: [NAME, TABLE, TIMING(['BEFORE', 'AFTER']), EVENTS(), code(tr('Código', 'Code'), 'BEGIN\n  NEW.updated_at = CURRENT_TIMESTAMP;\nEND')],
        sql: (v, at) => [`CREATE TRIGGER ${quoteIdent(s(v, 'name'), at.driver)} FOR ${place(at, s(v, 'table'))}\nACTIVE ${s(v, 'timing')} ${list(v, 'events').join(' OR ')}\nAS\n${body(v)}`],
      };
    case 'hsqldb':
    case 'derby':
    case 'derby-server':
    case 'db2':
    case 'hana':
      return {
        ...base,
        fields: [NAME, TABLE, TIMING(p.product.startsWith('derby') ? ['AFTER', 'NO CASCADE BEFORE'] : ['AFTER', 'BEFORE']), EVENTS(undefined, true), { ...EACH, value: true },
          { key: 'referencing', label: tr('Nomes para a linha', 'Names for the row'), type: 'text', hint: p.product === 'hana' ? 'NEW ROW new_row' : 'NEW AS n OLD AS o' }, code(tr('Comando', 'Statement'), '')],
        sql: (v, at) => [lines(head(v, at, qualified(at.schema, s(v, 'name'), at.driver)), s(v, 'referencing') && `REFERENCING ${s(v, 'referencing')}`, v.row ? 'FOR EACH ROW' : 'FOR EACH STATEMENT', body(v))],
      };
  }
  return null;
}

function sequence(p: Place): Recipe | null {
  const known = ['postgres', 'oracle', 'sqlserver'].includes(p.driver) || [...pgLike, 'db2', 'firebird', 'h2', 'h2-server', 'hsqldb', 'derby', 'derby-server', 'duckdb', 'informix', 'hana', 'snowflake', 'vertica'].includes(p.product);
  if (!known || p.product === 'sybase') return null;
  const brief = ['firebird', 'snowflake', 'derby', 'derby-server'].includes(p.product);
  return {
    kind: 'sequence', label: tr('Sequência', 'Sequence'), icon: 'sequence', what: tr('Gera números em ordem, um para cada pedido.', 'Gives out numbers in order, one per request.'),
    fields: [
      NAME,
      { key: 'start', label: tr('Começa em', 'Starts at'), type: 'text', value: '1' },
      { key: 'increment', label: tr('De quanto em quanto', 'Step'), type: 'text', value: '1' },
      ...(brief ? [] : ([
        { key: 'min', label: tr('Mínimo', 'Minimum'), type: 'text' },
        { key: 'max', label: tr('Máximo', 'Maximum'), type: 'text' },
        ...(p.product === 'duckdb' || p.product === 'hsqldb' ? [] : [{ key: 'cache', label: tr('Números guardados em memória', 'Numbers kept in memory'), type: 'text' }]),
        { key: 'cycle', label: tr('Recomeça no fim', 'Starts over at the end'), type: 'check', value: false },
      ] as Field[])),
    ],
    sql: (v, at) => {
      for (const k of ['start', 'increment', 'min', 'max', 'cache']) if (s(v, k) && !/^-?\d+$/.test(s(v, k))) throw new Error(tr(`"${s(v, k)}" não é um número inteiro.`, `"${s(v, k)}" is not a whole number.`));
      return [
        ...useDatabase(at),
        [`CREATE SEQUENCE ${inDatabase(at, s(v, 'name')) ?? qualified(at.schema, s(v, 'name'), at.driver)}`, s(v, 'start') && `START WITH ${s(v, 'start')}`, s(v, 'increment') && `INCREMENT BY ${s(v, 'increment')}`, s(v, 'min') && `MINVALUE ${s(v, 'min')}`, s(v, 'max') && `MAXVALUE ${s(v, 'max')}`, s(v, 'cache') && `CACHE ${s(v, 'cache')}`, v.cycle && 'CYCLE'].filter(Boolean).join(' '),
      ];
    },
  };
}

function schema(p: Place): Recipe | null {
  const base = { kind: 'schema', icon: 'schema', label: tr('Esquema', 'Schema'), outside: true, what: tr('Uma pasta para as tabelas e outros objetos.', 'A folder for tables and other objects.') };
  const make = (v: Values, at: Place) => quoteIdent(s(v, 'name'), at.driver);
  switch (p.driver) {
    case 'postgres':
      return { ...base, fields: [NAME, { key: 'owner', label: tr('Dono', 'Owner'), type: 'choice', from: 'roles' }], sql: (v, at) => [`CREATE SCHEMA ${make(v, at)}${s(v, 'owner') ? ` AUTHORIZATION ${quoteIdent(s(v, 'owner'), at.driver)}` : ''}`] };
    case 'mysql':
      return { ...base, label: tr('Banco', 'Database'), fields: [NAME, { key: 'charset', label: tr('Letras', 'Character set'), type: 'choice', options: ['utf8mb4', 'latin1', 'binary'], value: 'utf8mb4' }, { key: 'collation', label: tr('Ordem alfabética', 'Collation'), type: 'text', hint: 'utf8mb4_0900_ai_ci' }], sql: (v, at) => [`CREATE DATABASE ${make(v, at)}${s(v, 'charset') ? ` CHARACTER SET ${word(s(v, 'charset'))}` : ''}${s(v, 'collation') ? ` COLLATE ${word(s(v, 'collation'))}` : ''}`] };
    case 'clickhouse':
      return { ...base, label: tr('Banco', 'Database'), fields: [NAME, { key: 'engine', label: tr('Motor', 'Engine'), type: 'text', hint: 'Atomic' }], sql: (v, at) => [`CREATE DATABASE ${make(v, at)}${s(v, 'engine') ? ` ENGINE = ${s(v, 'engine')}` : ''}`] };
    // In Oracle a schema is a user, and SQLite has only files.
    case 'oracle':
    case 'sqlite':
      return null;
  }
  return ['firebird', 'informix', 'access', 'csv', 'cubrid', 'teradata', 'sybase'].includes(p.product) ? null : { ...base, fields: [NAME], sql: (v, at) => [...useDatabase(at), `CREATE SCHEMA ${make(v, at)}`] };
}
const word = (t: string) => {
  if (!/^[\w.-]+$/.test(t)) throw new Error(tr(`"${t}" não é um nome válido aqui.`, `"${t}" is not a valid name here.`));
  return t;
};

const type: Recipe = {
  kind: 'type', label: tr('Tipo', 'Type'), icon: 'braces', what: tr('Uma lista de valores, um conjunto de campos ou um tipo com regra.', 'A list of values, a set of fields or a type with a rule.'),
  fields: [
    NAME,
    { key: 'shape', label: tr('Forma', 'Shape'), type: 'select', options: ['ENUM', 'COMPOSITE', 'DOMAIN'], value: 'ENUM' },
    { key: 'labels', label: tr('Valores, um por linha', 'Values, one per line'), type: 'code', value: '', required: true, when: ['shape', 'ENUM'] },
    { key: 'attributes', label: tr('Campos', 'Fields'), type: 'text', hint: 'street text, number integer', required: true, when: ['shape', 'COMPOSITE'] },
    { key: 'base', label: tr('Tipo de base', 'Base type'), type: 'text', value: 'text', required: true, when: ['shape', 'DOMAIN'] },
    { key: 'check', label: tr('Regra', 'Rule'), type: 'text', hint: "VALUE ~ '^[0-9]{8}$'", when: ['shape', 'DOMAIN'] },
  ],
  sql: (v, at) => {
    const name = qualified(at.schema, s(v, 'name'), at.driver);
    if (v.shape === 'COMPOSITE') return [`CREATE TYPE ${name} AS (${s(v, 'attributes')})`];
    if (v.shape === 'DOMAIN') return [`CREATE DOMAIN ${name} AS ${s(v, 'base')}${s(v, 'check') ? `\nCHECK (${s(v, 'check')})` : ''}`];
    return [`CREATE TYPE ${name} AS ENUM (${s(v, 'labels').split('\n').map((x) => x.trim()).filter(Boolean).map((x) => text(x)).join(', ')})`];
  },
};

const extension: Recipe = {
  kind: 'extension', label: tr('Extensão', 'Extension'), icon: 'extension', what: tr('Liga um recurso que já está instalado no servidor.', 'Turns on a feature already installed on the server.'),
  fields: [{ ...NAME, type: 'choice', from: 'extensions' }],
  sql: (v, at) => [`CREATE EXTENSION ${quoteIdent(s(v, 'name'), at.driver)} SCHEMA ${quoteIdent(at.schema, at.driver)}`],
};

const policy: Recipe = {
  kind: 'policy', label: tr('Política de linhas', 'Row policy'), icon: 'lock', what: tr('Diz quais linhas da tabela cada papel pode ver e mudar.', 'Says which rows of the table each role can see and change.'),
  fields: [
    NAME, TABLE,
    { key: 'command', label: tr('Vale para', 'Applies to'), type: 'select', options: ['ALL', 'SELECT', 'INSERT', 'UPDATE', 'DELETE'], value: 'ALL' },
    { key: 'roles', label: tr('Papéis', 'Roles'), type: 'many', from: 'roles', value: [], hint: tr('Nenhum: vale para todos.', 'None: applies to everyone.') },
    { key: 'using', label: tr('Linhas que ele vê e muda', 'Rows it sees and changes'), type: 'text', hint: 'owner = current_user', when: ['command', 'ALL', 'SELECT', 'UPDATE', 'DELETE'] },
    { key: 'check', label: tr('Linhas que ele pode gravar', 'Rows it may write'), type: 'text', hint: tr('Vazio: a mesma regra de cima.', 'Empty: the same rule as above.'), when: ['command', 'ALL', 'INSERT', 'UPDATE'] },
    { key: 'restrictive', label: tr('Soma restrição (as outras políticas também precisam aceitar)', 'Restrictive (the other policies must accept too)'), type: 'check', value: false },
    { key: 'enable', label: tr('Ligar a segurança por linha na tabela', 'Turn row security on in the table'), type: 'check', value: true },
  ],
  sql: (v, at) => {
    const on = place(at, s(v, 'table'));
    const cmd = s(v, 'command') || 'ALL';
    const roles = list(v, 'roles').map((r) => (['public', 'current_user', 'session_user', 'current_role'].includes(r.toLowerCase()) ? r.toUpperCase() : quoteIdent(r, at.driver)));
    const using = cmd !== 'INSERT' && s(v, 'using');
    const check = !['SELECT', 'DELETE'].includes(cmd) && s(v, 'check');
    if (!using && !check) throw new Error(tr('Escreva a regra: quais linhas valem.', 'Write the rule: which rows apply.'));
    return [
      lines(`CREATE POLICY ${quoteIdent(s(v, 'name'), at.driver)} ON ${on}`, !!v.restrictive && 'AS RESTRICTIVE', cmd !== 'ALL' && `FOR ${cmd}`, roles.length > 0 && `TO ${roles.join(', ')}`, using && `USING (${using})`, check && `WITH CHECK (${check})`),
      ...(v.enable ? [`ALTER TABLE ${on} ENABLE ROW LEVEL SECURITY`] : []),
    ];
  },
};

const event: Recipe = {
  kind: 'event', label: tr('Evento agendado', 'Scheduled event'), icon: 'event', what: tr('O próprio MySQL roda na hora marcada.', 'MySQL itself runs it at the set time.'),
  fields: [
    NAME,
    { key: 'schedule', label: tr('Quando', 'When'), type: 'choice', options: ['EVERY 1 DAY', 'EVERY 1 HOUR', "EVERY 1 DAY STARTS CURRENT_DATE + INTERVAL 1 DAY + INTERVAL 3 HOUR", 'AT CURRENT_TIMESTAMP + INTERVAL 1 HOUR'], value: 'EVERY 1 DAY', required: true },
    { key: 'keep', label: tr('Guardar depois de terminar', 'Keep it after it ends'), type: 'check', value: false },
    code(tr('Comando', 'Statement'), 'BEGIN\n  \nEND'),
  ],
  sql: (v, at) => [lines(`CREATE EVENT ${qualified(at.schema, s(v, 'name'), 'mysql')}`, `ON SCHEDULE ${s(v, 'schedule')}`, !!v.keep && 'ON COMPLETION PRESERVE', `DO ${body(v)}`)],
};

const synonym: Recipe = {
  kind: 'synonym', label: tr('Sinônimo', 'Synonym'), icon: 'link', what: tr('Outro nome para uma tabela ou rotina.', 'Another name for a table or routine.'),
  fields: [NAME, { ...TABLE, key: 'target', label: tr('Aponta para', 'Points to') }],
  sql: (v, at) => [...useDatabase(at), `CREATE SYNONYM ${inDatabase(at, s(v, 'name')) ?? qualified(at.schema, s(v, 'name'), at.driver)} FOR ${place(at, s(v, 'target'))}`],
};

function tablespace(p: Place): Recipe | null {
  const base = { kind: 'tablespace', icon: 'db', label: 'Tablespace', outside: true, what: tr('Um lugar no disco do servidor para guardar tabelas.', "A place on the server's disk to keep tables.") };
  const size = (t: string) => {
    if (!/^\d+\s*[KMGT]?$/i.test(t)) throw new Error(tr(`Escreva o tamanho como 100M, e não "${t}".`, `Write the size as 100M, not "${t}".`));
    return t.replace(/\s/g, '').toUpperCase();
  };
  switch (p.product) {
    case 'postgres':
    case 'postgresql':
      return { ...base, fields: [NAME, { key: 'location', label: tr('Pasta no servidor', 'Folder on the server'), type: 'text', hint: '/mnt/fast/pg', required: true }, { key: 'owner', label: tr('Dono', 'Owner'), type: 'choice', from: 'roles' }], sql: (v, at) => [`CREATE TABLESPACE ${quoteIdent(s(v, 'name'), at.driver)}${s(v, 'owner') ? ` OWNER ${quoteIdent(s(v, 'owner'), at.driver)}` : ''} LOCATION ${text(s(v, 'location'))}`] };
    case 'mysql':
      return { ...base, fields: [NAME, { key: 'location', label: tr('Arquivo', 'File'), type: 'text', hint: 'fast.ibd', required: true }], sql: (v, at) => [`CREATE TABLESPACE ${quoteIdent(s(v, 'name'), at.driver)} ADD DATAFILE ${text(s(v, 'location'), 'mysql')} ENGINE = InnoDB`] };
    case 'oracle':
      return {
        ...base,
        fields: [NAME, { key: 'location', label: tr('Arquivo', 'File'), type: 'text', hint: tr('Vazio: o servidor escolhe.', 'Empty: the server chooses.') }, { key: 'size', label: tr('Tamanho', 'Size'), type: 'text', value: '100M', required: true }, { key: 'grow', label: tr('Cresce sozinho', 'Grows by itself'), type: 'check', value: true }, { key: 'max', label: tr('Até', 'Up to'), type: 'text', value: '', when: ['grow', true] }],
        sql: (v, at) => [`CREATE TABLESPACE ${quoteIdent(s(v, 'name'), at.driver)} DATAFILE${s(v, 'location') ? ` ${text(s(v, 'location'))}` : ''} SIZE ${size(s(v, 'size'))}${v.grow ? ` AUTOEXTEND ON${s(v, 'max') ? ` MAXSIZE ${size(s(v, 'max'))}` : ''}` : ''}`],
      };
    case 'db2':
      return { ...base, fields: [NAME], sql: (v, at) => [`CREATE TABLESPACE ${quoteIdent(s(v, 'name'), at.driver)}`] };
  }
  return null;
}

export const placeOf = (c: { driver: string; jdbc?: { driver: string } | null }, schema: string): Place => ({ driver: c.driver, product: c.jdbc?.driver ?? c.driver, schema });

/** What can be created in a place, in the order of the menu. */
export function recipes(p: Place): Recipe[] {
  const reads = ['csv', 'access', 'mongodb', 'elasticsearch', 'opensearch', 'neo4j', 'trevo'].includes(p.product);
  if (reads) return [];
  const pg = p.driver === 'postgres';
  const mv = pg || ['oracle', 'clickhouse'].includes(p.driver) || ['yugabyte', 'opengauss', 'kingbase', 'redshift', 'snowflake'].includes(p.product);
  const all = [
    view(p), mv ? matview(p) : null, routine(p, 'function'), routine(p, 'procedure'), trigger(p), sequence(p),
    pg ? type : null, pg ? policy : null, pg ? extension : null, p.driver === 'mysql' ? event : null,
    p.driver === 'oracle' || p.product === 'sqlserver' ? synonym : null, schema(p), tablespace(p),
  ];
  return all.filter((r): r is Recipe => !!r);
}

export const visible = (f: Field, v: Values) => !f.when || f.when.slice(1).some((x) => (v[f.when![0]] ?? '') === x);
export const blank = (r: Recipe): Values => Object.fromEntries(r.fields.map((f) => [f.key, f.value ?? (f.type === 'check' ? false : f.type === 'many' ? [] : '')]));

/** The statements, or an error that says what is missing. */
export function build(r: Recipe, v: Values, at: Place): string[] {
  for (const f of r.fields) {
    if (!f.required || !visible(f, v)) continue;
    if (!list(v, f.key).length) throw new Error(tr(`Preencha: ${f.label}.`, `Fill in: ${f.label}.`));
  }
  return r.sql(v, at);
}

/** As a script for the editor, with what separates the statements in each database. */
export function script(statements: string[], driver: string): string {
  if (driver === 'sqlserver') return statements.map((x) => `${x}\nGO`).join('\n') + '\n';
  if (driver === 'oracle') return statements.map((x) => (/^CREATE\s+(OR\s+REPLACE\s+)?(FUNCTION|PROCEDURE|TRIGGER)\b/i.test(x) ? `${x}\n/` : `${x};`)).join('\n\n') + '\n';
  return statements.map((x) => `${x};`).join('\n\n') + '\n';
}
