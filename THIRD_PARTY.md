# Código de terceiros

## DBeaver Community Edition

- Projeto: https://github.com/dbeaver/dbeaver
- Licença: Apache License 2.0
- Copyright (C) 2010-2026 DBeaver Corp and others
- Versão consultada: commit `4939132779bb129677bfeccc6da61f3745227c16`

O Sonda não copia a estrutura em Java do DBeaver. Ele reescreve em Rust o
conhecimento acumulado ali: as consultas ao catálogo do PostgreSQL e os casos
de borda de divisão de scripts SQL. As partes adaptadas são estas, e cada uma
traz no código um comentário que aponta a classe de origem.

| Arquivo do Sonda | Adaptado de (`plugins/…`) | O que foi adaptado |
|---|---|---|
| `crates/core/src/driver/postgres.rs` | `org.jkiss.dbeaver.ext.postgresql/…/model/PostgreDatabase.java`, `PostgreSchema.java`, `PostgreTableBase.java`, `PostgreProcedure.java`, `impls/PostgreServerExtensionBase.java` | Consultas a `pg_namespace`, `pg_class`, `pg_attribute`, `pg_constraint`, `pg_index` e `pg_proc`; regras para esquemas de sistema, tabelas particionadas, agregações antes do PostgreSQL 11 e tipos de restrição |
| `crates/core/src/split.rs` | `org.jkiss.dbeaver.model.sql/…/parser/SQLScriptParser.java` | Casos de borda da divisão de scripts: `BEGIN;` como transação e não bloco, `END IF`/`END LOOP`/`END CASE` que não abrem bloco novo, `CASE … END` como expressão, `;` dentro de parênteses, e qual comando fica "sob o cursor". Os testes `dbeaver_block_cases` reproduzem esses casos |

O texto completo da licença está em `LICENSE`.
