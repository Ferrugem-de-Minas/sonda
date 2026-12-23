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
| `crates/core/src/infrastructure/db/pg_catalog.rs` | `org.jkiss.dbeaver.ext.postgresql/…/model/PostgreDatabase.java`, `PostgreSchema.java`, `PostgreTableBase.java`, `PostgreProcedure.java`, `impls/PostgreServerExtensionBase.java` | Consultas a `pg_namespace`, `pg_class`, `pg_attribute`, `pg_constraint`, `pg_index` e `pg_proc`; regras para esquemas de sistema, tabelas particionadas, agregações antes do PostgreSQL 11 e tipos de restrição |
| `crates/core/src/domain/sql/split.rs` | `org.jkiss.dbeaver.model.sql/…/parser/SQLScriptParser.java` | Casos de borda da divisão de scripts: `BEGIN;` como transação e não bloco, `END IF`/`END LOOP`/`END CASE` que não abrem bloco novo, `CASE … END` como expressão, `;` dentro de parênteses, e qual comando fica "sob o cursor". Os testes `dbeaver_block_cases` reproduzem esses casos |

O texto completo da licença está em `LICENSE`.

### Comportamentos conferidos no DBeaver, sem código adaptado

Estes pontos foram escritos do zero, mas seguem o comportamento do DBeaver,
consultado no mesmo commit:

- Edição na grade: identificar a linha pela chave primária ou por um índice
  único de colunas não nulas, e recusar salvar quando um comando atinge zero
  ou mais de uma linha (`org.jkiss.dbeaver.model/…/data/…/ResultSetPersister`
  e afins).
- Importar conexões: o formato de `data-sources.json` e de
  `credentials-config.json`, para ler as conexões, as pastas e as senhas que a
  própria pessoa salvou nele (`crates/core/src/domain/dbeaver.rs`).
- Sessões do servidor: as consultas a `pg_stat_activity`, `PROCESSLIST` e
  `system.processes` e a diferença entre cancelar a consulta e encerrar a
  sessão (`…/admin/sessions`).

- Editor de estrutura, importação de CSV e cópia entre bancos: a ordem dos
  comandos, a troca de tipos entre bancos e o que fazer com chaves e índices
  (`…/ext/…/edit`, `org.jkiss.dbeaver.data.transfer`).
- Diagrama de tabelas: o que entra no diagrama e como as chaves estrangeiras
  ligam as caixas (`org.jkiss.dbeaver.erd.model`).
- Administração: travas, usuários, papéis e permissões de cada banco
  (`…/ext/postgresql/…/model/lock`, `PostgreRole`, `MySQLUser` e afins).
- Visualizadores de valor e busca no banco: quais tipos abrem em cada painel
  e como procurar nomes e texto nas tabelas (`…/ui/data/editors`,
  `…/ui/search`).
- Triggers, extensões e eventos na árvore (`PostgreTrigger`,
  `PostgreExtension`, `MySQLEvent`).

## Depurador de PL/pgSQL

O depurador conversa com a extensão pldebugger
(https://github.com/EnterpriseDB/pldebugger), instalada no servidor, pelas
funções SQL que ela oferece (`pldbg_create_listener`, `pldbg_wait_for_target`,
`pldbg_step_into` e afins), da mesma forma que o pgAdmin. Nenhum código da
extensão faz parte do Sonda.

## Mapas

O fundo do visualizador de mapas, quando ligado, usa os mosaicos do
OpenStreetMap (https://www.openstreetmap.org/copyright), dados © colaboradores
do OpenStreetMap sob a licença ODbL. O mapa mostra essa atribuição.

## Bibliotecas

As dependências são baixadas pelos gerenciadores de pacotes (Cargo e npm) e
seguem suas próprias licenças. As que mais pesam no produto:

| Biblioteca | Licença | Uso |
|---|---|---|
| sqlx | MIT ou Apache-2.0 | PostgreSQL, MySQL e SQLite |
| reqwest | MIT ou Apache-2.0 | ClickHouse pela interface HTTP |
| russh | Apache-2.0 | Túnel SSH |
| Tauri | MIT ou Apache-2.0 | Aplicativo de desktop |
| Svelte | MIT | Interface |
| CodeMirror 6 | MIT | Editor SQL |
| sql-formatter | MIT | Formatar SQL |
| rust_xlsxwriter | MIT ou Apache-2.0 | Exportar Excel |
| csv | MIT ou Unlicense | Ler e escrever CSV |
| calamine | MIT | Ler planilhas na importação |
| parquet (Apache Arrow) | Apache-2.0 | Exportar Parquet |
| keyring | MIT ou Apache-2.0 | Senhas no chaveiro do sistema |

## Drivers JDBC

O instalador traz só o Trevo (https://github.com/Ferrugem-de-Minas/trevo),
nosso, sob a Apache License 2.0. O Sonda não distribui os outros drivers JDBC.
Eles são baixados do Maven Central ou do
endereço oficial quando alguém conecta, cada um com a sua licença. O mesmo
vale para o Java (Eclipse Temurin), quando o computador não tem um.
