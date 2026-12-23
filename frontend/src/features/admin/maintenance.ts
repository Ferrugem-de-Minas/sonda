import { tr } from '../../lib/i18n';
import { placeParts, qualified, quoteIdent } from '../../lib/dialects.svelte';

/** A maintenance command of a database, for one table or for all of it. */
export interface Tool {
  id: string;
  label: string;
  what: string;
  /** Holds up whoever uses the table while it runs. */
  blocks?: boolean;
  sql: string;
}

export function tools(driver: string, schema: string, table: string | null): Tool[] {
  const t = table ? qualified(schema, table, driver) : '';
  const text = (s: string) => `'${s.replace(/'/g, "''")}'`;
  switch (driver) {
    case 'postgres':
      return [
        { id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Lê uma amostra para o planejador escolher planos melhores.', 'Reads a sample so the planner chooses better plans.'), sql: `ANALYZE VERBOSE ${t}`.trim() + ';' },
        { id: 'vacuum', label: tr('Limpar linhas mortas', 'Clean dead rows'), what: tr('Libera o espaço de linhas apagadas para uso da própria tabela.', 'Frees the space of deleted rows for the table to reuse.'), sql: `VACUUM (VERBOSE, ANALYZE) ${t}`.trim() + ';' },
        { id: 'full', label: tr('Compactar', 'Compact'), what: tr('Reescreve a tabela e devolve o espaço ao disco.', 'Rewrites the table and gives the space back to the disk.'), blocks: true, sql: `VACUUM (FULL, VERBOSE, ANALYZE) ${t}`.trim() + ';' },
        table
          ? { id: 'reindex', label: tr('Refazer índices', 'Rebuild indexes'), what: tr('Refaz os índices sem parar as gravações (PostgreSQL 12 ou mais novo).', 'Rebuilds the indexes without stopping writes (PostgreSQL 12 or newer).'), sql: `REINDEX TABLE CONCURRENTLY ${t};` }
          : { id: 'reindex', label: tr('Refazer índices', 'Rebuild indexes'), what: tr(`Refaz os índices do esquema ${schema} sem parar as gravações.`, `Rebuilds the indexes of the schema ${schema} without stopping writes.`), sql: `REINDEX SCHEMA CONCURRENTLY ${quoteIdent(schema, driver)};` },
      ];
    case 'mysql':
      return !table
        ? []
        : [
            { id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Conta de novo a distribuição das chaves.', 'Counts the distribution of the keys again.'), sql: `ANALYZE TABLE ${t};` },
            { id: 'optimize', label: tr('Compactar', 'Compact'), what: tr('Refaz a tabela e os índices e devolve o espaço livre.', 'Rebuilds the table and its indexes and gives free space back.'), blocks: true, sql: `OPTIMIZE TABLE ${t};` },
            { id: 'check', label: tr('Procurar erros', 'Look for errors'), what: tr('Confere se a tabela e os índices estão íntegros.', 'Checks that the table and its indexes are sound.'), sql: `CHECK TABLE ${t};` },
            { id: 'checksum', label: tr('Soma de verificação', 'Checksum'), what: tr('Um número para comparar com a mesma tabela em outro servidor.', 'A number to compare with the same table on another server.'), sql: `CHECKSUM TABLE ${t};` },
          ];
    case 'sqlite':
      return [
        { id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Ajuda o SQLite a escolher os índices.', 'Helps SQLite choose the indexes.'), sql: `ANALYZE ${t}`.trim() + ';' },
        { id: 'reindex', label: tr('Refazer índices', 'Rebuild indexes'), what: tr('Refaz os índices do zero.', 'Rebuilds the indexes from scratch.'), sql: `REINDEX ${t}`.trim() + ';' },
        { id: 'check', label: tr('Procurar erros', 'Look for errors'), what: tr('Confere se o arquivo está íntegro.', 'Checks that the file is sound.'), sql: table ? `PRAGMA integrity_check(${text(table)});` : 'PRAGMA integrity_check;' },
        ...(table ? [] : [{ id: 'vacuum', label: tr('Compactar', 'Compact'), what: tr('Reescreve o arquivo sem os espaços vazios. Precisa de espaço livre do tamanho dele.', 'Rewrites the file without the gaps. Needs as much free space as its size.'), blocks: true, sql: 'VACUUM;' }]),
      ];
    case 'clickhouse':
      return !table
        ? []
        : [
            { id: 'optimize', label: tr('Juntar as partes', 'Merge the parts'), what: tr('Junta as partes da tabela agora, sem esperar o segundo plano.', 'Merges the parts of the table now, without waiting for the background.'), sql: `OPTIMIZE TABLE ${t} FINAL;` },
            { id: 'check', label: tr('Procurar erros', 'Look for errors'), what: tr('Confere as somas de verificação das partes.', 'Checks the checksums of the parts.'), sql: `CHECK TABLE ${t};` },
          ];
    case 'oracle':
      return [
        table
          ? { id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Coleta as estatísticas da tabela e dos índices.', 'Gathers the statistics of the table and its indexes.'), sql: `BEGIN DBMS_STATS.GATHER_TABLE_STATS(${text(`"${schema}"`)}, ${text(`"${table}"`)}, cascade => TRUE); END;\n/` }
          : { id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Coleta as estatísticas do esquema inteiro.', 'Gathers the statistics of the whole schema.'), sql: `BEGIN DBMS_STATS.GATHER_SCHEMA_STATS(${text(`"${schema}"`)}); END;\n/` },
        ...(table ? [{ id: 'move', label: tr('Compactar', 'Compact'), what: tr('Reescreve a tabela e mantém os índices (Oracle 12.2 ou mais novo).', 'Rewrites the table and keeps its indexes (Oracle 12.2 or newer).'), sql: `ALTER TABLE ${t} MOVE ONLINE;` }] : []),
      ];
    case 'sqlserver': {
      const [db] = placeParts(schema).length > 1 ? placeParts(schema) : [''];
      return table
        ? [
            { id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Lê a tabela inteira e refaz as estatísticas.', 'Reads the whole table and rebuilds its statistics.'), sql: `UPDATE STATISTICS ${t} WITH FULLSCAN;` },
            { id: 'reorganize', label: tr('Arrumar índices', 'Tidy indexes'), what: tr('Desfragmenta os índices sem parar ninguém.', 'Defragments the indexes without stopping anyone.'), sql: `ALTER INDEX ALL ON ${t} REORGANIZE;` },
            { id: 'rebuild', label: tr('Refazer índices', 'Rebuild indexes'), what: tr('Refaz todos os índices do zero.', 'Rebuilds every index from scratch.'), blocks: true, sql: `ALTER INDEX ALL ON ${t} REBUILD;` },
            { id: 'check', label: tr('Procurar erros', 'Look for errors'), what: tr('Confere a integridade da tabela e dos índices.', 'Checks the integrity of the table and its indexes.'), sql: `${db ? `USE ${quoteIdent(db, driver)};\n` : ''}DBCC CHECKTABLE (${text(qualified(placeParts(schema).pop() ?? '', table, driver))});` },
          ]
        : [{ id: 'analyze', label: tr('Atualizar estatísticas', 'Update statistics'), what: tr('Atualiza as estatísticas que envelheceram no banco todo.', 'Updates the statistics that went stale in the whole database.'), sql: `EXEC ${db ? `${quoteIdent(db, driver)}..` : ''}sp_updatestats;` }];
    }
    default:
      return [];
  }
}
