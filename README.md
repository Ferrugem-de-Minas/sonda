# Sonda

**English** | [Português](README.pt-BR.md)

A free, open source and lightweight database client. PostgreSQL, MySQL/MariaDB, ClickHouse and SQLite connect
directly; Oracle, SQL Server and over 40 others through JDBC drivers that Sonda downloads by itself, plus any driver of
your own. And one SELECT can join tables of different databases.
Desktop app built with Tauri (Rust + Svelte), a 40 MB download on Linux (`.deb`), more than half of it
the engine that joins databases.

> **Light on memory: Sonda uses about 225 MB of RAM.**
> No Electron and no bundled Chromium: the window uses the WebKit that Linux already has, and the rest runs in Rust.
> Measured on Ubuntu 24.04 right after opening, adding up every process of the app (PSS).
> Connections through a JDBC driver add a Java process while they are open.

The interface follows the system language: Portuguese or English.

## Highlights

- **Joins between databases.** "Join different databases" turns connections you already have into one: a table of
  PostgreSQL, another of Oracle and a folder of CSV files in the same SELECT. It uses
  [Trevo](https://github.com/Ferrugem-de-Minas/trevo), our federated driver, which
  comes with Sonda; the data is crossed on your computer. Pick the databases on the home screen, or
  Ctrl+click them in the tree, and choose **Query together**.
- **Any JDBC driver.** Give the `.jar`, the Maven coordinates or an address, and Sonda finds the driver class.
- **Coming from DBeaver?** Sonda reads your connections, folders and saved passwords from it, on your computer.
- **Production is protected.** Mark a connection as production and every change shows its SQL and asks first. What reaches a whole table (`DROP`, `TRUNCATE`, `DELETE` or `UPDATE` without `WHERE`) also asks you to type its name.
- **Scripts with Git, for the whole team.** Save versions, see what changed line by line, send and receive, without
  leaving Sonda.
- **Extensions.** Commands, themes and exporters made by anyone, run apart from the app: no network and no files.
- **Dashboards, charts and a query builder**, which usually are in the paid edition of other clients.

## What it does

- Databases through JDBC: Oracle, SQL Server, Db2, Sybase, Firebird, Informix, SAP HANA, Teradata, Snowflake,
  BigQuery, Redshift, Databricks, Trino, Hive, Spark, DuckDB, H2, Derby, MongoDB (Atlas SQL), Elasticsearch, Access,
  CSV files and others. The driver is downloaded and checked on the first connection. Java 17 is used if the computer
  has it; otherwise Sonda downloads one of its own.
- Connections in folders, with colors and environments (development, test, production), SQL that runs when connecting,
  automatic or manual commit, and a signal every minute for networks that drop quiet sessions.
- Projects: each one gathers its connections, scripts, tabs, tasks and dashboards. Change projects at the top of the
  side panel.
- Client certificates and your own certificate authority in PostgreSQL, MySQL and ClickHouse; SOCKS5 and HTTP proxies;
  Kerberos sign-in in PostgreSQL and in JDBC drivers that support it.
- Command palette (Ctrl+K): goes to any table, script, dashboard or action.
- Query builder: pick the tables, which come in already joined by their keys, check columns, summarize and filter.
- Results as a grid, a chart or text; pin one to compare it with the next; server messages in the Output tab.
- Dashboards: charts, big numbers and tables from queries of several connections, refreshed by themselves.
  Claude in the terminal can create them and change one widget at a time.
- **Any file with data, crossed with a database**: drop a file on the window and Claude writes a small program that turns
  it into a table on your computer. It doesn't have to be tidy: titles, totals, merged cells and local numbers and dates
  are fine, and so is a log with no columns, as long as each line is a record. Accepts CSV, TSV, Excel (.xlsx, .xlsm,
  .xlsb, .xls), LibreOffice (.ods), JSON, JSONL, TXT and LOG. Files are read in blocks, up to 2 GB (30 MB for .xls, .xlsb
  and .ods). Sonda compares every value with its line of the file and leaves out, on screen, what doesn't match. Then find
  each line in a table of any database: which were found and which are missing, even when the keys are written in
  different ways. The next file of the same format doesn't need Claude. It only appears when Claude Code is installed.
  The method comes from [IDAE](https://github.com/carloseduardodb/idae).
- **Reports to present**: say what you want to show and Claude designs a page, in the assistant or in the terminal. Sonda
  puts in the numbers from your queries, so none is typed by the AI, and one click updates them next month. Pick a look
  (Executive, Editorial, Dark for a big screen, Minimal) or let Claude choose, and change it later. Save it as a
  single HTML file that opens in any browser without internet, and make a PDF from it. The page runs isolated: it can't
  reach the network, your databases or the app.
- **Reports from your own queries**: click “Create report” under a result or in a dashboard, tick the queries that go in
  (open editors, dashboards and saved scripts, even from different databases) and say what each one shows. Claude only
  designs the page: it gets no access to the database, and the SQL that runs is always yours, whatever it answers. You
  choose whether it sees up to 10 rows of each or only the SQL and the columns, and you can edit the queries of a finished
  report without the AI.
- History of every command, of all connections, with search (Ctrl+H).
- In the SQL editor, Ctrl+click or F12 opens the table or function under the cursor, hovering shows the columns,
  statements fold, and Ctrl+Shift+O lists the ones of the script.
- Commands inside a script: `@set name = value`, `@unset`, `@include file.sql`, `@export` (saves the next result in a
  file) and `@echo`.
- Calculated columns in the grid: type a formula with the other columns (`price * amount`). They exist only in Sonda;
  they come along when you copy from the grid, but not in the export of the complete result.
- Windows to create views, functions, procedures, triggers, sequences and tablespaces, and PostgreSQL row security,
  with the SQL shown.
- Relations of a table, in and out, and the rows that use a given row. For databases without declared keys you can
  note a relation in Sonda only.
- Test data: fills a table with rows that respect types, keys and uniqueness.
- Maintenance: statistics, vacuum, compacting, rebuilding indexes and integrity checks, with the SQL shown.
- Saved connections with color, read-only mode, SSL and URL pasting
  (`postgres://…`, `mysql://…`, `clickhouse://…` or `https://…:8443`, SQLite
  file path).
- SSH tunnel by password, private key or the SSH agent, also through a jump host. The SSH server key is saved
  on the first connection; if it changes, Sonda refuses to connect.
- Object tree: schemas, tables, partitioned tables, views, materialized
  views, ClickHouse dictionaries, functions, procedures and sequences,
  with estimated counts. From the menu: generate SELECT, INSERT, UPDATE, DELETE and
  DDL; rename, empty and delete, always showing the SQL first.
- Table tab: data with `WHERE` filter, where each condition can be removed by itself, and `ORDER BY`, and the whole structure in
  one page: columns, indexes, constraints, relations and DDL.
- With tabs of more than one database open, a bar shows which are in use, each tab says which is its own, and
  **Query together** joins them.
- Details panel (Ctrl+Shift+D): follows the selected row and shows all its values,
  to read and edit, with the old value and the SQL that will run, or the columns of the open table.
- Grid editing: edit cells, paste blocks from a spreadsheet, add,
  duplicate and delete rows, see the SQL before saving. Everything goes in one
  transaction, and nothing is saved if a command changes zero rows or more than one.
  It uses the primary key, or a unique index on non-null columns.
- Grid: sort in the database by one or more columns (Shift+click), filter by the cell value or by a list of
  values, color rows by value, open
  the foreign key's row, view one record at a time, sum, average, minimum and
  maximum of the selection, copy as CSV, JSON, SQL INSERT or Markdown.
- SQL editor (CodeMirror 6): runs the command under the cursor (Ctrl+Enter), the
  selection or the whole script (Ctrl+Shift+Enter), autocompletes tables and
  columns of the chosen schema, underlines the error position and keeps history.
  Formats SQL (Ctrl+Shift+F), opens and saves `.sql` files (Ctrl+O, Ctrl+S),
  asks for the value of `:name` and `${name}` variables and has code snippets
  (`sel`, `join`, `upd`, `cte`…). After `JOIN … ON` it suggests the condition, from the keys of the database or from
  the names of the columns, also between databases. A table dragged from the tree enters with its full name.
- Transactions: automatic or manual mode per editor. In manual mode, changes
  wait for Commit or Roll back, and Sonda warns you before closing the tab.
- Execution plan (Ctrl+E): in PostgreSQL it becomes a tree with the time of
  each step and the slowest one highlighted; MySQL, SQLite and ClickHouse too.
- Server sessions: lists who is connected and what is running, with
  query cancellation and session termination (PostgreSQL, MySQL and ClickHouse).
- Exports the complete result, not just the rows on screen, as CSV, TSV, JSON,
  SQL INSERT or Markdown.
- Cancels running queries (PostgreSQL, MySQL and ClickHouse).
- Structure editor: create and alter tables, columns, indexes, primary and
  foreign keys in all four databases, with the SQL on screen before
  applying it.
- Import CSV, JSON (a list of objects or one per line) and spreadsheets
  (.xlsx, .xls, .ods, choosing the sheet). For CSV, it detects the separator and encoding, guesses the types (including
  decimals with a comma and dd/mm/yyyy dates), creates the table or writes to one that
  already exists, all in one transaction.
- Copy tables between connections, also between different databases: columns,
  primary key, indexes and data.
- Also exports to Excel (.xlsx), HTML, XML and Parquet (typed integers, dates and
  booleans; decimals as text, without losing digits).
- Table diagram of a schema, with the foreign key
  links, zoom, search, saved positions and export to PNG or SVG.
  You can create a foreign key by dragging from a column to the column
  it references, and delete one by right-clicking the link; the SQL
  is shown before it is applied.
- Administration per connection: live server dashboard, sessions, the queries that cost the server most
  (total time, average, executions and reads, one click away from their plan; PostgreSQL, MySQL, ClickHouse,
  Oracle and SQL Server), the history charts of ClickHouse, who is blocking whom, accounts and roles, permissions, and password changes.
- **Backups that are proven to work**, in one click (PostgreSQL, MySQL and SQLite): Sonda picks how to make the copy, restores
  it into a temporary database, compares the rows of every table and drops it. Restoring first examines the file
  (another version, missing users or extensions, no permission) and always goes into a new database; in PostgreSQL
  it can then take the place of the current one, which is kept under another name. For the rest there are still `.sql`
  scripts, only some tables, and every option of `pg_dump` and `mysqldump`.
- Viewers in the details panel (Shift+Enter on a cell): JSON as a tree,
  image, map for geometries (MySQL and PostGIS WKB/EWKB, WKT, GeoJSON),
  text and hexadecimal. The OpenStreetMap background is optional and only downloads
  when turned on.
- Grid columns: hide, pin to the left and group with counts and
  sums.
- Search the database (Ctrl+Shift+F): names of tables, views, functions,
  triggers and columns in all schemas, ignoring case and
  accents, with `*` to join parts; or a text inside the tables of a
  schema, showing where it appears and in how many rows, and opening the table
  already filtered.
- The tree also shows PostgreSQL triggers and extensions, MySQL scheduled
  events and the server's accounts.
- Saved scripts: what you type in the SQL editor becomes a `.sql` file
  in a folder per connection, saved as you type, and open scripts
  come back when Sonda opens again. The Scripts panel lists, renames, moves
  between folders, marks favorites and deletes. **Versions** keeps them in Git, in one repository for everything or
  one per project; when you and the server changed the same lines, it asks what stays. Tables and views can also be
  pinned to the top of each connection's tree, above the last ones you opened.
- Tasks: a query export, a backup or a copy between
  connections is stored with the choices you made, runs again with one click
  and shows the history of the latest runs. With an interval, it runs by itself
  while Sonda is open. The file name accepts `{data}` (date) and
  `{hora}` (time).
- Compare: two schemas (tables, columns, keys and indexes), on the same
  connection or another one, with the SQL that makes the target equal to the source; or the
  rows of a table in both places, matched by primary key, with the
  differences side by side and the synchronization SQL. The SQL opens in the editor and only
  runs when you say so.
- Assistant (Ctrl+J or "Assistant" at the top): a conversation about the open database,
  using the Claude Code installed on your computer, with the account you
  logged in to there; usage counts toward your plan's limit and Sonda never sees the login.
  Each connection has its "knowledge": folders (for example, the code that loads
  the database) and notes that the AI reads. In a connection that joins databases, it knows the tables of all of them,
  uses the knowledge of each one and writes a single query across them. It also queries the database through a server of
  Sonda's own that only reads: commands that change anything are refused and, in PostgreSQL
  and MySQL, each query runs in a read-only transaction. In the editor, a
  line `@ai what you want` with Ctrl+Enter becomes the SQL; the "AI" button sends the
  command under the cursor to the conversation, and errors have "Explain with AI".
- PL/pgSQL debugger: in the menu of a function or procedure, "Debug…".
  You provide the arguments, the function runs and stops at the first line; from there you can
  step line by line (F10), step into another function (F11), continue to a
  breakpoint (F5), set breakpoints by clicking the line number, see and change the
  value of variables and follow the stack. By default the function runs in a
  transaction that is undone at the end.
- Appearance: eight themes (Night, Day, Graphite, Forest, Plum, Paper, Sand and
  High contrast) or automatic from the system, text size of the editor and the
  grid, and row density, in Ctrl+, or the gear. Every keyboard shortcut can be changed there too.
- Extensions, from a folder or a Git repository: they arrive turned off and show what they bring before you turn them
  on. See [how to make one](docs/extensions.md).

## Using it from the terminal (MCP)

While it is open, Sonda handles requests from [Claude Code](https://claude.com/claude-code) in the terminal. Register it once:

```bash
claude mcp add --scope user sonda -- sonda mcp
```

With the AppImage, replace the second `sonda` with the path to the file; the **Claude** button shows the ready-made
command. Then just ask: "find the orders without a customer in the shop database and show me how to fix them".

- When the app is closed, the tools say that it needs to be opened.
- It covers the whole app: connections, tables, SQL, rows, structure, import and export, copies, comparisons, backup,
  sessions, locks, users, scripts, tasks, the function debugger, the assistant, tabs and preferences.
- **Queries that only read run right away**, in a read-only transaction of the database itself.
- **Waits for your confirmation in the Sonda window:** everything that changes data, structure, users or files. It
  shows the exact SQL and the server. Connections marked as read-only refuse changes.
- **You type passwords in the app window**, never in the conversation.
- **Undo** covers Sonda's own data (connections, scripts, favorites, tasks, preferences), not what changed in a
  database. For that, ask for an open transaction: it can be rolled back.
- The **Claude** button shows what was done, with **Undo** for the whole request. What you changed afterwards stays
  as you left it. The history disappears when the app closes.
- Claude receives the rows it asks for. Columns with names such as password or token come as `‹hidden›`; a secret in
  a column with an ordinary name may get through.
- Communication goes through a local socket (`$XDG_RUNTIME_DIR/sonda.sock`) that only your user can access. It
  doesn't open a network port.

The tool names and their replies to Claude are always in English. The code is in `src-tauri/src/mcp.rs` and
`frontend/src/mcp/`; the tools are described in `tools.json`. The **Assistant** inside the app is something else: it
only reads, and has its own server in `crates/core/src/mcp.rs`.

## Running in development

Requirements: stable Rust, Node 22 and, on Linux, `libwebkit2gtk-4.1-dev`,
`librsvg2-dev` and `libayatana-appindicator3-dev`.

```sh
npm ci --prefix frontend
node frontend/node_modules/@tauri-apps/cli/tauri.js dev
```

There is also a browser mode, useful for debugging the interface. It only
listens on 127.0.0.1 and refuses requests from other origins:

```sh
npm run build --prefix frontend
cargo run -p sonda-server -- --dist frontend/dist
# opens http://127.0.0.1:7878
```

The prototype with sample data, with no database at all, comes from
`npm run build:demo --prefix frontend` (folder `frontend/dist-demo`).

## Building installers

```sh
node frontend/node_modules/@tauri-apps/cli/tauri.js build
```

## Versions and automatic updates

Each push to `main` runs the `.github/workflows/ci.yml` workflow, which tests, builds, signs and
publishes a new version for Linux (`.AppImage` and `.deb`) in
[Releases](https://github.com/Ferrugem-de-Minas/sonda/releases). Documentation-only changes don't
produce a version.

The installed app checks for a new version when it opens and every 5 minutes, downloads it in the background
and asks before restarting. Prefer the **AppImage**: it updates without asking for a password. The `.deb` asks
for the computer's password on each update.

The version number is the `<major>.<minor>` from `tauri.conf.json` plus the workflow run number.

## Tests

```sh
cargo test -p sonda-core --lib     # script splitting, quoting, pagination
docker compose -f dev/docker-compose.yml up -d --wait   # includes an SSH server on port 52222
LC_ALL=pt_BR.UTF-8 SONDA_TEST_DATABASES=1 cargo test -p sonda-core --test databases -- --test-threads=1
```

The database tests compare messages in Portuguese, which is why they set `LC_ALL`.

The test databases (PostgreSQL 16 and 12, MySQL 8.4, ClickHouse 24.8) start with data that is
awkward on purpose: a schema with a space and an accent, a table called
`Tabela "Estranha"`, `citext`, `money`, intervals, ranges, integers above
2^53, `BIGINT UNSIGNED` at its maximum, a partitioned table, one million rows
for pagination; in ClickHouse, `UInt64` and `Int128` at their limits, `nan`, `Map`,
`Tuple`, `Enum8`, `DateTime64` with a time zone, a dictionary, a materialized view and a
database with a space in its name. The SQLite test always runs, because it doesn't need a
server.

The JDBC tests need Java 17 and the internet the first time. After `node src-tauri/bundle-trevo.mjs`, which every
`tauri build` runs, they use the same Trevo as the installer. With `servers` they also use Oracle and SQL Server,
whose images are large:

```sh
SONDA_TEST_JDBC=1 cargo test -p sonda-core --test jdbc -- --test-threads=1
docker compose -f dev/docker-compose.yml --profile jdbc up -d --wait
LC_ALL=pt_BR.UTF-8 SONDA_TEST_JDBC=servers cargo test -p sonda-core --test jdbc -- --test-threads=1
```

The debugger has a separate test, which needs a PostgreSQL with the pldebugger
extension (`shared_preload_libraries = 'plugin_debugger'`) on port 55434,
user and password `sonda`, database `loja`:

```sh
SONDA_TEST_DEBUGGER=1 cargo test -p sonda-core --test databases debugger_steps -- --test-threads=1
```

## Structure

| Folder | Contents |
|---|---|
| `crates/core` | Core in Rust, shared by the desktop app and browser mode, in layers (below) |
| `crates/server` | Browser mode (axum), the same core over local HTTP |
| `jdbc` | The bridge to the JDBC drivers, in Java. `sh jdbc/build.sh` compiles it into the JAR kept in the repository |
| `src-tauri` | Desktop app |
| `frontend` | Interface in Svelte 5 |
| `dev` | Test databases in Docker and their data |

The core is split into layers, and dependencies only point inward
(`crates/core/tests/architecture.rs` checks it):

| Folder in `crates/core/src` | Contents |
|---|---|
| `domain/` | The rules, with no input or output: script splitting and what each statement does (`sql/`), quoting and literals, the table editor's plans, grid edits, CSV and value types |
| `application/` | What Sonda does with a database: backup, server panel, users, compare, copy and import, search, ER diagram, debugger. It reaches the database only through the traits in `application/ports.rs` |
| `infrastructure/` | Everything that talks to the outside: one driver per database in `db/` (sqlx for PostgreSQL, MySQL and SQLite; ClickHouse through its HTTP interface), SSH tunnels, the keychain, files on disk, export formats and Claude Code |
| `service/` | The composition root and the single entry point (`Service::call`) |
| `mcp.rs` | The assistant's read-only database server |

Every interface call goes through `Service::call`, so desktop, browser mode
and prototype use the same screen code. In `frontend/src`:

| Folder | Contents |
|---|---|
| `api/` | The calls to the core; `api/generated` holds the TypeScript types and method list generated from Rust with `npm run types` (CI fails if they are out of date) |
| `state/` | The app's state, one store per subject: connections, tabs, objects read, saved scripts, tasks, settings and so on |
| `features/` | One folder per subject: `sql`, `table`, `sidebar`, `admin`, `assistant`, `compare`, `transfer`, `tasks` and so on |
| `components/` | Pieces shared by several screens: the result grid, menus, icons |
| `lib/` | What needs no screen: translations, formats, what each database can do (`traits.ts`) and the SQL the app writes (`sql/`) |
| `mcp/` | The terminal tools (MCP) |

Dependencies also point one way here: `features` → `components` → `state` → `lib`. Only `lib/` knows the
databases by name, and a file that grows too much has to be split; `src/architecture.test.ts` checks it.
`frontend/e2e` opens the real app in Chrome and uses it as a person would:
`npm run build && cargo build -p sonda-server`, then `npm run test:e2e`.

## Known limitations

- **Databases through JDBC**: what appears depends on what each driver tells. The structure editor and
  the administration follow what each product accepts. Oracle, SQL Server, H2, DuckDB, HSQLDB, Derby and CSV are tested against
  the real thing; the SQL for the other databases of the list follows their documentation and was not tried on a server.
- Dashboards, reports, noted relations and the history stay on this computer.
- **Saved passwords** are kept in the system keychain (Keychain on macOS,
  Credential Manager on Windows, GNOME Keyring or KWallet on Linux).
  If no keychain responds, they go back to the `connections.json` file in the configuration
  folder, readable only by your user, and the connection window warns you.
  Web mode (`sonda-server`) only uses the keychain with `--keychain`.
- **Open transaction in PostgreSQL**: to paginate, Sonda wraps the
  `SELECT` in `SELECT * FROM (…) LIMIT`. If the command doesn't accept this
  wrapper and you are inside a `BEGIN`, the attempt marks the transaction
  as aborted and the command itself doesn't even run; you need to
  `ROLLBACK`. Outside a transaction there is no effect.
- **ClickHouse** connects through the HTTP interface (port 8123, or 8443 with HTTPS),
  not the native protocol (9000). Each editor tab has its own session, so
  `USE` and `SET` last until you close the tab or it sits idle for an hour. Values
  appear in the same text as `clickhouse-client` (arrays as `['a','b']`).
  Constraints (`CONSTRAINT … CHECK`) appear only in the DDL.
- The test of a backup needs a user that can create databases, and space for a second copy; without them the backup is
  saved and marked as not tested. In production the test is off until you turn it on. Roles, passwords and server
  settings aren't part of a backup.
- PostgreSQL backups use the `pg_dump` of the computer when it isn't older than the server, and Sonda's own copy otherwise.
- Backups made by Sonda itself, in SQL, suit small and medium databases and leave MySQL scheduled events out. The ones
  with `pg_dump` and `mysqldump` need these programs on the computer.
- **Versions** need Git installed, and use the keys and passwords it already has.
- Text search reads each whole table in the database; on very large tables
  it takes a while, and you can stop at any time.
- SQLite only opens files that already exist.
- **Assistant**: needs Claude Code installed and logged in (`claude` in a
  terminal). What goes to Claude: your questions, the queries you send, the
  names of tables and columns, the results of the queries the AI runs and the
  files it reads in the knowledge folders. A password typed only for the
  session (not saved) reaches the assistant's server in a temporary file,
  readable only by your user and deleted once read.
  Of a file turned into a table, up to 34 sample lines go (and later the ones it got wrong), with names and documents swapped for
  made up ones unless you say otherwise; titles, dates and amounts go as they are.
- **Debugger** only works on PostgreSQL servers with the
  pldebugger extension installed, `shared_preload_libraries = 'plugin_debugger'` in
  `postgresql.conf` and `CREATE EXTENSION pldbgapi` in the database, with a
  superuser. When something is missing, the tab says what. It doesn't work on
  read-only connections, because the function really runs.

## License and credits

Apache License 2.0 (`LICENSE`). Parts of the PostgreSQL catalog
queries and edge cases of script splitting were adapted from
[DBeaver Community Edition](https://github.com/dbeaver/dbeaver), also
Apache 2.0. See `NOTICE` and `THIRD_PARTY.md`. Sonda is not a DBeaver
product.
