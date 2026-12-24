# Sonda

[English](README.md) | **Português**

Cliente de banco de dados leve, gratuito e de código aberto. PostgreSQL, MySQL/MariaDB, ClickHouse e SQLite conectam
direto; Oracle, SQL Server e mais de 40 outros por drivers JDBC que o Sonda baixa sozinho, além de qualquer driver
seu. E um SELECT pode juntar tabelas de bancos diferentes.
App de desktop com Tauri (Rust + Svelte), download de 40 MB no Linux (`.deb`), mais da metade
do motor que junta bancos.

> **Leve na memória: o Sonda usa cerca de 225 MB de RAM.**
> Sem Electron e sem Chromium embutido: a janela usa o WebKit que o Linux já tem, e o resto roda em Rust.
> Medido no Ubuntu 24.04 logo depois de abrir, somando todos os processos do app (PSS).
> Conexões por driver JDBC somam um processo Java enquanto estão abertas.

A interface segue o idioma do sistema: português ou inglês.

## Destaques

- **JOIN entre bancos.** "Juntar bancos diferentes" transforma conexões que você já tem em uma só: uma tabela do
  PostgreSQL, outra do Oracle e uma pasta de arquivos CSV no mesmo SELECT. Usa o
  [Trevo](https://github.com/Ferrugem-de-Minas/trevo), nosso driver federado, que já vem com o
  Sonda; os dados se cruzam no seu computador. Escolha os bancos na tela inicial, ou com
  Ctrl+clique na árvore, e use **Consultar juntos**.
- **Qualquer driver JDBC.** Informe o `.jar`, a coordenada do Maven ou um endereço, e o Sonda descobre a classe.
- **Vindo do DBeaver?** O Sonda lê dele as conexões, as pastas e as senhas salvas, no seu computador.
- **Produção protegida.** Marque a conexão como produção e cada alteração mostra o SQL e pergunta antes. O que atinge uma tabela inteira (`DROP`, `TRUNCATE`, `DELETE` ou `UPDATE` sem `WHERE`) também pede para digitar o nome dela.
- **Scripts com Git, para a equipe toda.** Salve versões, veja o que mudou linha a linha, envie e receba, sem sair do
  Sonda.
- **Extensões.** Comandos, temas e exportadores feitos por qualquer pessoa, que rodam separados do app: sem rede e sem
  arquivos.
- **Painéis, gráficos e montador de consultas**, que em outros clientes costumam ficar na edição paga.

## O que já faz

- Bancos por JDBC: Oracle, SQL Server, Db2, Sybase, Firebird, Informix, SAP HANA, Teradata, Snowflake, BigQuery,
  Redshift, Databricks, Trino, Hive, Spark, DuckDB, H2, Derby, MongoDB (Atlas SQL), Elasticsearch, Access, arquivos CSV
  e outros. O driver é baixado e conferido na primeira conexão. O Java 17 do computador é usado, se houver; senão o
  Sonda baixa um só para ele.
- Conexões em pastas, com cores e ambientes (desenvolvimento, homologação, produção), SQL que roda ao conectar,
  confirmação automática ou manual, e um sinal por minuto para redes que derrubam sessões paradas.
- Projetos: cada um reúne suas conexões, scripts, abas, tarefas e painéis. Troque de projeto no topo da barra lateral.
- Certificado de cliente e autoridade certificadora própria no PostgreSQL, MySQL e ClickHouse; proxy SOCKS5 e HTTP;
  entrada com Kerberos no PostgreSQL e nos drivers JDBC que aceitam.
- Paleta de comandos (Ctrl+K): vai para qualquer tabela, script, painel ou ação.
- Montador de consultas: escolha as tabelas, que já entram ligadas pelas chaves, marque colunas, resuma e filtre.
- Resultado em grade, gráfico ou texto; fixe um para comparar com o próximo; mensagens do servidor na aba Saída.
- Painéis: gráficos, números grandes e tabelas de consultas de várias conexões, atualizados sozinhos.
  O Claude no terminal pode criá-los e mudar um quadro por vez.
- **Qualquer arquivo com dados, cruzado com o banco**: solte um arquivo na janela e o Claude escreve um pequeno programa
  que o transforma em tabela no seu computador. Não precisa estar arrumado: pode ter títulos, totais, células mescladas,
  números e datas no formato local, ou nem ter colunas, como um log, desde que cada linha seja um registro. Aceita CSV,
  TSV, Excel (.xlsx, .xlsm, .xlsb, .xls), LibreOffice (.ods), JSON, JSONL, TXT e LOG. O arquivo é lido em blocos, até 2 GB
  (30 MB em .xls, .xlsb e .ods). O Sonda compara cada valor com a linha do arquivo e deixa de fora, na tela, o que não
  bate. Depois, procure cada linha numa tabela de qualquer banco: quais achou e quais faltam, mesmo com as chaves escritas
  de jeitos diferentes. O próximo arquivo do mesmo formato nem precisa do Claude. Só aparece com o Claude Code instalado.
  O método vem do [IDAE](https://github.com/carloseduardodb/idae).
- **Relatórios para apresentar**: diga o que quer mostrar e o Claude desenha uma página, no assistente ou no terminal. O
  Sonda põe os números das suas consultas, então nenhum é digitado pela IA, e um clique atualiza tudo no mês seguinte.
  Escolha um estilo (Executivo, Editorial, Escuro para telão, Minimalista) ou deixe com o Claude, e troque depois.
  Salve num arquivo HTML único, que abre em qualquer navegador sem internet, e gere o PDF a partir dele. A página roda
  isolada: não alcança a internet, os seus bancos nem o app.
- **Relatórios com as suas consultas**: clique em “Criar relatório” embaixo de um resultado ou num painel, marque as
  consultas que entram (dos editores abertos, painéis e scripts salvos, até de bancos diferentes) e diga o que cada uma
  mostra. O Claude só desenha a página: ele fica sem acesso ao banco, e o SQL que roda é sempre o seu, responda ele o que
  responder. Você escolhe se ele vê até 10 linhas de cada uma ou só o SQL e as colunas, e pode editar as consultas de um
  relatório pronto sem a IA.
- Histórico de todos os comandos, de todas as conexões, com busca (Ctrl+H).
- No editor SQL, Ctrl+clique ou F12 abre a tabela ou função sob o cursor, passar o mouse mostra as colunas, os
  comandos se dobram, e Ctrl+Shift+O lista os do script.
- Comandos dentro do script: `@set nome = valor`, `@unset`, `@include arquivo.sql`, `@export` (salva o próximo
  resultado num arquivo) e `@echo`.
- Colunas calculadas na grade: digite uma fórmula com as outras colunas (`preco * quantidade`). Existem só no Sonda;
  vão junto quando você copia da grade, mas não na exportação do resultado completo.
- Janelas para criar views, funções, procedures, triggers, sequências e tablespaces, e a segurança por linha do
  PostgreSQL, com o SQL à vista.
- Relações da tabela, de ida e de volta, e as linhas que usam uma linha. Em bancos sem chaves declaradas dá para
  anotar uma relação só no Sonda.
- Dados de teste: preenche uma tabela com linhas que respeitam tipos, chaves e unicidade.
- Manutenção: estatísticas, vacuum, compactar, refazer índices e conferir a integridade, com o SQL à vista.
- Conexões salvas com cor, modo somente leitura, SSL e colar URL
  (`postgres://…`, `mysql://…`, `clickhouse://…` ou `https://…:8443`, caminho
  de arquivo SQLite).
- Túnel SSH por senha, chave privada ou agente SSH, também passando por um servidor intermediário. A chave do servidor SSH fica guardada
  na primeira conexão; se ela mudar, o Sonda recusa conectar.
- Árvore de objetos: esquemas, tabelas, tabelas particionadas, views, views
  materializadas, dicionários do ClickHouse, funções, procedures e sequências,
  com contagem estimada. Pelo menu: gerar SELECT, INSERT, UPDATE, DELETE e
  DDL; renomear, esvaziar e excluir, sempre mostrando o SQL antes.
- Aba de tabela: dados com filtro `WHERE`, em que cada condição sai sozinha, e `ORDER BY`, e a estrutura inteira em
  uma página: colunas, índices, restrições, relações e DDL.
- Com abas de mais de um banco abertas, uma barra mostra quais estão em uso, cada aba diz de qual é, e
  **Consultar juntos** cruza os dados deles.
- Painel de detalhes (Ctrl+Shift+D): acompanha a linha selecionada e mostra todos
  os valores dela, para ler e editar, com o valor de antes e o SQL que vai rodar, ou as colunas da tabela aberta.
- Edição na grade: editar células, colar blocos de uma planilha, incluir,
  duplicar e excluir linhas, ver o SQL antes de salvar. Tudo vai numa
  transação, e nada é salvo se um comando mudar zero ou mais de uma linha.
  Usa a chave primária, ou um índice único de colunas não nulas.
- Grade: ordenar no banco por uma ou mais colunas (Shift+clique), filtrar pelo valor da célula ou por uma lista de
  valores, colorir linhas pelo valor, abrir
  a linha da chave estrangeira, ver um registro por vez, soma, média, mínimo e
  máximo da seleção, copiar como CSV, JSON, SQL INSERT ou Markdown.
- Editor SQL (CodeMirror 6): executa o comando sob o cursor (Ctrl+Enter), a
  seleção ou o script inteiro (Ctrl+Shift+Enter), autocompleta tabelas e
  colunas do esquema escolhido, sublinha o ponto do erro e guarda histórico.
  Formata o SQL (Ctrl+Shift+F), abre e salva arquivos `.sql` (Ctrl+O, Ctrl+S),
  pergunta o valor de variáveis `:nome` e `${nome}` e tem modelos de código
  (`sel`, `join`, `upd`, `cte`…). Depois de `JOIN … ON` sugere a condição, pelas chaves do banco ou pelos nomes das
  colunas, também entre bancos. Uma tabela arrastada da árvore entra com o nome completo.
- Transações: modo automático ou manual por editor. No manual, as alterações
  esperam Confirmar ou Desfazer, e o Sonda avisa antes de fechar a aba.
- Plano de execução (Ctrl+E): no PostgreSQL vira uma árvore com o tempo de
  cada etapa e a mais lenta em destaque; MySQL, SQLite e ClickHouse também.
- Sessões do servidor: lista quem está conectado e o que está rodando, com
  cancelar consulta e encerrar sessão (PostgreSQL, MySQL e ClickHouse).
- Exporta o resultado completo, não só as linhas na tela, em CSV, TSV, JSON,
  SQL INSERT ou Markdown.
- Cancela consultas em andamento (PostgreSQL, MySQL e ClickHouse).
- Editor de estrutura: criar e alterar tabelas, colunas, índices, chaves
  primárias e estrangeiras nos quatro bancos, com o SQL na tela antes de
  aplicar.
- Importar CSV, JSON (lista de objetos ou um por linha) e planilhas
  (.xlsx, .xls, .ods, escolhendo a aba). No CSV, descobre separador e codificação, adivinha os tipos (decimal
  com vírgula e data dd/mm/aaaa inclusive), cria a tabela ou grava numa que
  já existe, tudo numa transação.
- Copiar tabelas entre conexões, também entre bancos diferentes: colunas,
  chave primária, índices e dados.
- Exportar também em Excel (.xlsx), HTML, XML e Parquet (inteiros, datas e
  booleanos com tipo; decimais como texto, sem perder casas).
- Diagrama de tabelas de um esquema, com as ligações das chaves
  estrangeiras, zoom, busca, posições guardadas e exportação em PNG ou SVG.
  Dá para criar uma chave estrangeira arrastando de uma coluna até a coluna
  que ela referencia, e excluir uma com o botão direito na ligação; o SQL
  aparece antes de aplicar.
- Administração por conexão: painel do servidor ao vivo, sessões, as consultas que mais pesam
  no servidor (tempo total, média, execuções e leitura, a um clique do plano; PostgreSQL, MySQL, ClickHouse,
  Oracle e SQL Server), os gráficos de histórico do ClickHouse, quem trava quem, contas e papéis, permissões, e troca de senha.
- **Backup com prova de que volta**, em um clique (PostgreSQL, MySQL e SQLite): o Sonda escolhe como copiar, restaura
  num banco temporário, compara as linhas de cada tabela e apaga. Antes de restaurar, ele examina o arquivo
  (outra versão, usuários ou extensões que faltam, falta de permissão) e sempre usa um banco novo; no PostgreSQL
  esse banco pode depois tomar o lugar do atual, que fica guardado com outro nome. Para o resto continuam os scripts
  `.sql`, só algumas tabelas, e todas as opções do `pg_dump` e do `mysqldump`.
- Visualizadores no painel de detalhes (Shift+Enter numa célula): JSON em árvore,
  imagem, mapa para geometrias (WKB/EWKB do MySQL e PostGIS, WKT, GeoJSON),
  texto e hexadecimal. O fundo do OpenStreetMap é opcional e só baixa
  quando ligado.
- Colunas da grade: esconder, fixar à esquerda e agrupar com contagens e
  somas.
- Buscar no banco (Ctrl+Shift+F): nomes de tabelas, views, funções,
  triggers e colunas em todos os esquemas, sem ligar para maiúsculas e
  acentos, com `*` para juntar partes; ou um texto dentro das tabelas de um
  esquema, mostrando em quais aparece e em quantas linhas, e abrindo a tabela
  já filtrada.
- A árvore também mostra triggers e extensões do PostgreSQL, eventos
  agendados do MySQL e as contas do servidor.
- Scripts salvos: o que você digita no editor SQL vira um arquivo `.sql`
  numa pasta por conexão, salvo enquanto você digita, e os scripts abertos
  voltam quando o Sonda abre de novo. O painel Scripts lista, renomeia, move
  entre pastas, marca favoritos e exclui. **Versões** guarda tudo no Git, num repositório só ou em um por projeto;
  quando você e o servidor mudaram as mesmas linhas, ele pergunta o que fica. Tabelas e views também podem ser
  fixadas no alto da árvore de cada conexão, acima das últimas que você abriu.
- Tarefas: uma exportação de consulta, um backup ou uma cópia entre
  conexões fica guardada com as escolhas feitas, roda de novo com um clique
  e mostra o histórico das últimas execuções. Com intervalo, roda sozinha
  enquanto o Sonda estiver aberto. O nome do arquivo aceita `{data}` e
  `{hora}`.
- Comparar: dois esquemas (tabelas, colunas, chaves e índices), na mesma
  conexão ou em outra, com o SQL que deixa o destino igual à origem; ou as
  linhas de uma tabela nos dois lugares, casadas pela chave primária, com as
  diferenças lado a lado e o SQL de sincronização. O SQL abre no editor e só
  roda quando você mandar.
- Assistente (Ctrl+J ou "Assistente" no topo): conversa sobre o banco aberto,
  usando o Claude Code instalado no seu computador, com a conta em que você
  entrou nele; o uso conta no limite do seu plano e o Sonda nunca vê o login.
  Cada conexão tem um "conhecimento": pastas (por exemplo, o código que carrega
  o banco) e notas que a IA lê. Numa conexão que junta bancos, ela conhece as tabelas de todos, usa o conhecimento
  de cada um e escreve uma única consulta que cruza todos. Ela também consulta o banco por um servidor do
  próprio Sonda que só lê: comandos que alteram são recusados e, no PostgreSQL
  e no MySQL, cada consulta roda numa transação só de leitura. No editor, uma
  linha `@ai o que você quer` com Ctrl+Enter vira o SQL; o botão "IA" manda o
  comando sob o cursor para a conversa, e um erro tem "Explicar com a IA".
- Depurador de PL/pgSQL: no menu de uma função ou procedimento, "Depurar…".
  Você dá os argumentos, a função roda e para na primeira linha; daí dá para
  passar linha a linha (F10), entrar em outra função (F11), continuar até uma
  parada (F5), marcar paradas clicando no número da linha, ver e trocar o
  valor das variáveis e acompanhar a pilha. Por padrão a função roda numa
  transação desfeita no fim.
- Aparência: oito temas (Noite, Dia, Grafite, Floresta, Ameixa, Papel, Areia e
  Alto contraste) ou automático pelo sistema, tamanho do texto do editor e da
  grade e densidade das linhas, em Ctrl+, ou na engrenagem. Todos os atalhos do teclado também mudam ali.
- Extensões, de uma pasta ou de um repositório Git: chegam desligadas e mostram o que trazem antes de você ligar. Veja
  [como fazer uma](docs/extensions.md) (em inglês).

## Uso pelo terminal (MCP)

Enquanto está aberto, o Sonda atende pedidos do [Claude Code](https://claude.com/claude-code) do terminal. Cadastre uma vez:

```bash
claude mcp add --scope user sonda -- sonda mcp
```

No AppImage, troque o segundo `sonda` pelo caminho do arquivo; o botão **Claude** mostra o comando pronto. Depois é
só pedir: "ache os pedidos sem cliente no banco da loja e me mostre como corrigir".

- Com o app fechado, as ferramentas avisam que é preciso abrir.
- Cobre o app inteiro: conexões, tabelas, SQL, linhas, estrutura, importação e exportação, cópias, comparações,
  backup, sessões, travas, usuários, scripts, tarefas, depurador de funções, assistente, abas e preferências.
- **Consultas que só leem rodam na hora**, numa transação somente leitura do próprio banco.
- **Espera a sua confirmação na janela do Sonda:** tudo o que muda dados, estrutura, usuários ou arquivos. Ela
  mostra o SQL exato e o servidor. Conexões marcadas como somente leitura recusam mudanças.
- **Senhas são digitadas na janela do app**, nunca na conversa.
- O **Desfazer** vale para os dados do Sonda (conexões, scripts, favoritos, tarefas, preferências), não para o que
  mudou num banco. Para isso, peça uma transação aberta: ela pode ser desfeita.
- O botão **Claude** mostra o que foi feito, com **Desfazer** para o pedido inteiro. O que você mudou depois fica
  como você deixou. O histórico some quando o app fecha.
- O Claude recebe as linhas que pedir. Colunas com nomes como senha ou token chegam como `‹hidden›`; um segredo numa
  coluna de nome comum pode passar.
- A comunicação passa por um soquete local (`$XDG_RUNTIME_DIR/sonda.sock`) que só o seu usuário acessa. Não abre
  porta de rede.

Os nomes das ferramentas e as respostas para o Claude são sempre em inglês. O código está em `src-tauri/src/mcp.rs` e
`frontend/src/mcp/`; as ferramentas estão descritas em `tools.json`. O **Assistente** de dentro do app é outra coisa:
ele só lê, e tem servidor próprio em `crates/core/src/mcp.rs`.

## Rodar em desenvolvimento

Pré-requisitos: Rust estável, Node 22 e, no Linux, `libwebkit2gtk-4.1-dev`,
`librsvg2-dev` e `libayatana-appindicator3-dev`.

```sh
npm ci --prefix frontend
node frontend/node_modules/@tauri-apps/cli/tauri.js dev
```

Também existe um modo navegador, útil para depurar a interface. Ele só
escuta em 127.0.0.1 e recusa pedidos de outras origens:

```sh
npm run build --prefix frontend
cargo run -p sonda-server -- --dist frontend/dist
# abre http://127.0.0.1:7878
```

O protótipo com dados de exemplo, sem banco nenhum, sai de
`npm run build:demo --prefix frontend` (pasta `frontend/dist-demo`).

## Gerar instaladores

```sh
node frontend/node_modules/@tauri-apps/cli/tauri.js build
```

## Versões e atualização automática

Cada push na `main` roda o workflow `.github/workflows/ci.yml`, que testa, compila, assina e
publica uma versão nova para Linux (`.AppImage` e `.deb`) em
[Releases](https://github.com/Ferrugem-de-Minas/sonda/releases). Mudanças só em documentação não
geram versão.

O app instalado procura versão nova ao abrir e a cada 5 minutos, baixa em segundo plano e pergunta
antes de reiniciar. Prefira o **AppImage**: ele se atualiza sem pedir senha. O `.deb` pede a senha
do computador a cada atualização.

O número da versão é o `<maior>.<menor>` do `tauri.conf.json` mais o número da execução do workflow.

## Testes

```sh
cargo test -p sonda-core --lib     # divisão de scripts, aspas, paginação
docker compose -f dev/docker-compose.yml up -d --wait   # inclui um servidor SSH na porta 52222
SONDA_TEST_DATABASES=1 cargo test -p sonda-core --test databases -- --test-threads=1
```

Os bancos de teste (PostgreSQL 16 e 12, MySQL 8.4, ClickHouse 24.8) sobem com dados
incômodos de propósito: esquema com espaço e acento, tabela chamada
`Tabela "Estranha"`, `citext`, `money`, intervalos, faixas, inteiros acima de
2^53, `BIGINT UNSIGNED` no máximo, tabela particionada, um milhão de linhas
para paginação; no ClickHouse, `UInt64` e `Int128` nos extremos, `nan`, `Map`,
`Tuple`, `Enum8`, `DateTime64` com fuso, dicionário, view materializada e
banco com espaço no nome. O teste de SQLite roda sempre, porque não precisa de
servidor.

Os testes de JDBC precisam do Java 17 e da internet na primeira vez. Depois de `node src-tauri/bundle-trevo.mjs`, que
todo `tauri build` roda, eles usam o mesmo Trevo do instalador. Com `servers` usam também Oracle e SQL Server,
cujas imagens são grandes:

```sh
SONDA_TEST_JDBC=1 cargo test -p sonda-core --test jdbc -- --test-threads=1
docker compose -f dev/docker-compose.yml --profile jdbc up -d --wait
LC_ALL=pt_BR.UTF-8 SONDA_TEST_JDBC=servers cargo test -p sonda-core --test jdbc -- --test-threads=1
```

O depurador tem um teste à parte, que precisa de um PostgreSQL com a extensão
pldebugger (`shared_preload_libraries = 'plugin_debugger'`) na porta 55434,
usuário e senha `sonda`, banco `loja`:

```sh
SONDA_TEST_DEBUGGER=1 cargo test -p sonda-core --test databases debugger_steps -- --test-threads=1
```

## Estrutura

| Pasta | O que tem |
|---|---|
| `crates/core` | Núcleo em Rust, usado pelo app de desktop e pelo modo navegador, em camadas (abaixo) |
| `crates/server` | Modo navegador (axum), o mesmo núcleo por HTTP local |
| `jdbc` | A ponte para os drivers JDBC, em Java. `sh jdbc/build.sh` compila o JAR guardado no repositório |
| `src-tauri` | App de desktop |
| `frontend` | Interface em Svelte 5 |
| `dev` | Bancos de teste em Docker e seus dados |

O núcleo é dividido em camadas, e as dependências só apontam para dentro
(`crates/core/tests/architecture.rs` confere):

| Pasta em `crates/core/src` | O que tem |
|---|---|
| `domain/` | As regras, sem entrada nem saída: divisão de scripts e o que cada comando faz (`sql/`), aspas e literais, os planos do editor de tabelas, edições da grade, CSV e tipos de valor |
| `application/` | O que o Sonda faz com um banco: backup, painel do servidor, usuários, comparação, cópia e importação, busca, diagrama ER, depurador. Só chega ao banco pelos traits de `application/ports.rs` |
| `infrastructure/` | Tudo que fala com o mundo de fora: um driver por banco em `db/` (sqlx para PostgreSQL, MySQL e SQLite; ClickHouse pela interface HTTP), túneis SSH, o chaveiro, arquivos no disco, formatos de exportação e o Claude Code |
| `service/` | A raiz de composição e o ponto único de entrada (`Service::call`) |
| `mcp.rs` | O servidor de banco somente leitura do assistente |

Toda chamada da interface passa por `Service::call`, então desktop, modo
navegador e protótipo usam o mesmo código de tela. Em `frontend/src`:

| Pasta | O que tem |
|---|---|
| `api/` | As chamadas ao núcleo; `api/generated` tem os tipos TypeScript e a lista de métodos gerados a partir do Rust com `npm run types` (o CI falha se ficarem desatualizados) |
| `state/` | O estado do app, um arquivo por assunto: conexões, abas, objetos lidos, scripts salvos, tarefas, configurações e assim por diante |
| `features/` | Uma pasta por assunto: `sql`, `table`, `sidebar`, `admin`, `assistant`, `compare`, `transfer`, `tasks` e assim por diante |
| `components/` | Peças usadas por várias telas: a grade de resultados, menus, ícones |
| `lib/` | O que não precisa de tela: traduções, formatos, o que cada banco sabe fazer (`traits.ts`) e o SQL que o app escreve (`sql/`) |
| `mcp/` | As ferramentas do terminal (MCP) |

Aqui as dependências também têm um sentido só: `features` → `components` → `state` → `lib`. Só `lib/` conhece
os bancos pelo nome, e um arquivo que cresce demais precisa ser dividido; `src/architecture.test.ts` confere.
`frontend/e2e` abre o app de verdade no Chrome e usa como uma pessoa usaria:
`npm run build && cargo build -p sonda-server` e depois `npm run test:e2e`.

## Limites conhecidos

- **Bancos por JDBC**: o que aparece depende do que cada driver informa. O editor de estrutura e
  a administração seguem o que cada produto aceita. Oracle, SQL Server, H2, DuckDB, HSQLDB, Derby e CSV são testados de verdade; o SQL dos outros
  bancos da lista segue a documentação deles e não foi experimentado num servidor.
- Painéis, relatórios, relações anotadas e o histórico ficam neste computador.
- **Senhas salvas** ficam no chaveiro do sistema (Chaves no macOS,
  Gerenciador de Credenciais no Windows, GNOME Keyring ou KWallet no Linux).
  Se nenhum chaveiro responder, voltam ao arquivo `connections.json` da pasta
  de configuração, legível só pelo seu usuário, e a janela da conexão avisa.
  O modo web (`sonda-server`) só usa o chaveiro com `--keychain`.
- **Transação aberta no PostgreSQL**: para paginar, o Sonda envolve o
  `SELECT` em `SELECT * FROM (…) LIMIT`. Se o comando não aceitar esse
  envelope e você estiver dentro de um `BEGIN`, a tentativa marca a transação
  como abortada e o próprio comando nem chega a rodar; é preciso dar
  `ROLLBACK`. Fora de transação não há efeito.
- **ClickHouse** conecta pela interface HTTP (porta 8123, ou 8443 com HTTPS),
  não pelo protocolo nativo (9000). Cada aba do editor tem a sua sessão, então
  `USE` e `SET` valem até fechar a aba ou passar uma hora parada. Valores
  aparecem no mesmo texto do `clickhouse-client` (arrays como `['a','b']`).
  Restrições (`CONSTRAINT … CHECK`) aparecem só no DDL.
- O teste de um backup precisa de um usuário que possa criar bancos e de espaço para uma segunda cópia; sem isso, o
  backup é salvo e marcado como sem teste. Em produção o teste fica desligado até você ligar. Papéis, senhas e
  configurações do servidor não entram no backup.
- No PostgreSQL o backup usa o `pg_dump` do computador, se não for mais antigo que o servidor; senão, a cópia do próprio Sonda.
- O backup feito pelo próprio Sonda, em SQL, serve para bancos pequenos e médios e deixa de fora os eventos agendados
  do MySQL. O que usa `pg_dump` e `mysqldump` precisa desses programas no computador.
- As **Versões** precisam do Git instalado e usam as chaves e senhas que ele já tem.
- A busca de texto lê cada tabela inteira no banco; em tabelas muito grandes
  ela demora, e dá para parar a qualquer momento.
- O SQLite abre só arquivos que já existem.
- **Assistente**: precisa do Claude Code instalado e logado (`claude` num
  terminal). O que vai para o Claude: as perguntas, as consultas mandadas, os
  nomes de tabelas e colunas, o resultado das consultas que a IA rodar e os
  arquivos que ela ler nas pastas de conhecimento. Uma senha digitada só para a
  sessão (não salva) chega ao servidor do assistente num arquivo temporário,
  legível só pelo seu usuário e apagado ao ser lido.
  De um arquivo transformado em tabela vão até 34 linhas de exemplo (e depois as que ele errou), com nomes e documentos trocados por outros de
  mentira, a não ser que você diga o contrário; títulos, datas e valores vão como estão.
- **Depurador** só funciona em servidores PostgreSQL com a extensão
  pldebugger instalada, `shared_preload_libraries = 'plugin_debugger'` no
  `postgresql.conf` e `CREATE EXTENSION pldbgapi` no banco, com um usuário
  superusuário. Quando falta algo, a aba diz o quê. Não funciona em conexões
  somente leitura, porque a função roda de verdade.

## Licença e créditos

Apache License 2.0 (`LICENSE`). Partes das consultas ao catálogo do
PostgreSQL e casos de borda da divisão de scripts foram adaptados do
[DBeaver Community Edition](https://github.com/dbeaver/dbeaver), também
Apache 2.0. Veja `NOTICE` e `THIRD_PARTY.md`. O Sonda não é um produto do
DBeaver.
