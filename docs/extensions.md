# Making an extension

An extension is a folder with a file named `extension.json`. It can bring commands, themes, SQL snippets and JDBC
drivers. Start by copying [`example-extension`](example-extension), and install it in **Settings → Extensions**, from
the folder or from the address of a Git repository. Extensions arrive turned off, also after an update, and Sonda shows
what they bring before they are turned on.

## extension.json

| Field | What it is |
|---|---|
| `id` | Lowercase letters, numbers and hyphens. It names the folder |
| `name`, `version` | Shown in the settings |
| `sonda` | `1`, the version of this contract |
| `author`, `description` | Optional |
| `permissions` | `read`: run queries that only read. `write`: ask to run others |
| `commands` | See below |
| `snippets` | `prefix`, `label` and `body`, with `${field}` where the cursor stops |
| `themes` | `id`, `name`, `note`, `dark` and `colors`, all as `#rrggbb` |
| `drivers` | `id`, `name`, `dialect`, `kind`, `class`, `url`, `port` and `files` (`maven`, `link` or `path` inside the folder) |
| `main` | The JavaScript file, for commands without `sql` |

A JDBC driver is a Java program, so it runs with access to the computer. Everything else is limited to what is
described here.

## Commands

Each command has an `id`, a `title` and the place where it appears, in `on`:

- `table`: menu of a table or view;
- `connection`: command palette, for the open connection;
- `editor`: menu of the SQL editor;
- `result`: export menu of a result.

`databases` limits it to some of them: `postgres`, `mysql`, `sqlite`, `clickhouse` or the id of a JDBC driver.

With `sql`, the command opens that text in the editor, and nothing runs by itself. `${table}` (already quoted, with the
schema), `${schema}`, `${name}` and `${sql}` are replaced. Without `sql`, the command is a function in `main`:

```js
sonda.command('typescript', async ({ schema, table }) => {
  const columns = await sonda.columns(schema, table);
  await sonda.copy(columns.map((c) => c.name).join(', '));
});
```

The function receives `connection` (`name`, `database`, `driver`), `schema`, `table`, `quotedTable` and `sql`. Commands
on `result` also receive `columns`, `rows` (the ones on the screen) and `truncated`.

## The `sonda` object

| Call | What it does |
|---|---|
| `columns(schema, table)` | Name, `type`, `kind` (`number`, `bool`, `date`, `json`, `array`, `text`), `nullable`, `primaryKey` and `comment` |
| `query(sql, { limit })` | Runs a query that only reads: `{ columns, rows, truncated }`. Up to 10,000 rows. Needs `read` |
| `execute(sql)` | Shows the SQL to the person and runs it if they agree: `{ rowsAffected }`. Needs `write` |
| `openEditor(sql)` | Opens a tab with the text |
| `copy(text)` | Copies to the clipboard |
| `save(name, text)` | Asks where and saves a file. Returns `false` when cancelled |
| `ask(label, value)` | Asks for a text. Returns `null` when cancelled |
| `notify(text)` | Shows a notice |
| `quote(name)` | Quotes a name for this database |

The code runs in a worker that lives only while the command runs: no page, no network, no files and no memory from one
time to the next. It is stopped after a minute without calling anything. `import` is not available: put everything in
one file.
