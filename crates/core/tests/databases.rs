//! Tests against real databases. They need the containers from
//! dev/docker-compose.yml and run only when SONDA_TEST_DATABASES is set:
//!
//!   sh dev/tls/make.sh
//!   docker compose -f dev/docker-compose.yml up -d --wait
//!   SONDA_TEST_DATABASES=1 cargo test -p sonda-core --test databases -- --test-threads=1

use std::path::PathBuf;

use serde_json::{json, Value};
use sonda_core::Service;

fn enabled() -> bool {
    let on = std::env::var_os("SONDA_TEST_DATABASES").is_some();
    if !on {
        eprintln!(
            "pulado: defina SONDA_TEST_DATABASES=1 com os bancos de dev/docker-compose.yml no ar"
        );
    }
    on
}

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sonda-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Db {
    svc: Service,
    id: String,
}

impl Db {
    async fn open(cfg: Value) -> Db {
        let svc = Service::new(Some(temp_dir().join("connections.json")));
        let saved = svc
            .call("saveConnection", cfg)
            .await
            .expect("saveConnection");
        let id = saved["id"].as_str().unwrap().to_string();
        svc.call("connect", json!({ "id": id }))
            .await
            .expect("connect");
        Db { svc, id }
    }

    async fn pg(port: u16, read_only: bool) -> Db {
        Db::open(json!({
            "id": "", "name": "pg", "driver": "postgres", "host": "127.0.0.1", "port": port,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": read_only
        }))
        .await
    }

    async fn mysql() -> Db {
        Db::open(json!({
            "id": "", "name": "my", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": false
        }))
        .await
    }

    async fn clickhouse(read_only: bool) -> Db {
        Db::open(json!({
            "id": "", "name": "ch", "driver": "clickhouse", "host": "127.0.0.1", "port": 58123,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": read_only
        }))
        .await
    }

    async fn run(&self, sql: &str, extra: Value) -> Vec<Value> {
        let mut p = json!({ "id": self.id, "session": "t", "sql": sql, "mode": "all" });
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        let r = self.svc.call("query", p).await.expect("query");
        r["results"].as_array().unwrap().clone()
    }

    /// Runs one statement and returns its rows, failing on a database error.
    async fn rows(&self, sql: &str, extra: Value) -> Vec<Vec<Value>> {
        let rs = self.run(sql, extra).await;
        let last = rs.last().expect("nenhum resultado");
        assert!(last["error"].is_null(), "{sql}: {}", last["error"]);
        serde_json::from_value(last["rows"].clone()).unwrap()
    }

    async fn export(
        &self,
        sql: &str,
        schema: Option<&str>,
        format: &str,
    ) -> anyhow::Result<(u64, String)> {
        let req: sonda_core::domain::export::ExportArg = serde_json::from_value(json!({
            "id": self.id, "sql": sql, "schema": schema, "format": format, "table": "t"
        }))
        .unwrap();
        let mut buf = Vec::new();
        let n = self.svc.export(&req, &mut buf).await?;
        Ok((n, String::from_utf8(buf).unwrap()))
    }

    async fn call(&self, method: &str, extra: Value) -> Value {
        let mut p = json!({ "id": self.id });
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        self.svc
            .call(method, p)
            .await
            .unwrap_or_else(|e| panic!("{method}: {e:#}"))
    }
}

fn no_schema() -> Value {
    json!({})
}

// ---------------------------------------------------------------- PostgreSQL

#[tokio::test]
async fn pg_notices_come_with_the_result() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let r = db
        .run(
            "do $$ begin raise notice 'step %', 1; raise warning 'careful'; end $$; select 1",
            no_schema(),
        )
        .await;
    assert_eq!(r[0]["messages"], json!(["step 1", "careful"]));
    assert_eq!(r[1]["messages"], json!([]));
}

#[tokio::test]
async fn pg_values_keep_their_precision_and_types() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let r = db
        .rows(
            "select bigint_grande from public.grande order by id limit 1",
            no_schema(),
        )
        .await;
    // Above 2^53 a JavaScript number would round, so it travels as text.
    assert_eq!(r[0][0], json!("9007199254740994"));

    let rs = db
        .run("select 'NaN'::numeric, '{1,2,3}'::int[], '\\x00ff'::bytea, interval '1 day 2 hours', email from loja.clientes where email is not null limit 1", no_schema())
        .await;
    let rs = &rs[0];
    assert!(rs["error"].is_null(), "{}", rs["error"]);
    let row = &rs["rows"][0];
    assert_eq!(row[0], json!("NaN"));
    assert_eq!(row[1], json!("{1,2,3}"));
    assert_eq!(row[2], json!("\\x00ff"));
    assert_eq!(row[3], json!("1 day 02:00:00"));
    // citext comes from an extension; its name is looked up by oid.
    assert_eq!(rs["columns"][4]["typeName"], json!("CITEXT"));
}

#[tokio::test]
async fn pg_quoted_names_work_everywhere() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let objects = db
        .call("objects", json!({ "schema": "Esquema Com Espaço" }))
        .await;
    let names: Vec<&str> = objects
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"Tabela \"Estranha\""), "{names:?}");

    let t = db
        .call(
            "table",
            json!({ "schema": "Esquema Com Espaço", "name": "Tabela \"Estranha\"" }),
        )
        .await;
    let cols: Vec<&str> = t["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(cols, ["Coluna Com Espaço", "ação", "select", "x;y"]);
    assert!(t["ddl"]
        .as_str()
        .unwrap()
        .contains("\"Esquema Com Espaço\".\"Tabela \"\"Estranha\"\"\""));

    let r = db
        .rows(
            "select * from \"Tabela \"\"Estranha\"\"\"",
            json!({ "schema": "Esquema Com Espaço" }),
        )
        .await;
    assert_eq!(r[0][0], json!("olá; mundo"));
}

#[tokio::test]
async fn pg_editor_schema_decides_unqualified_names() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let r = db
        .rows("select count(*) from pedidos", json!({ "schema": "loja" }))
        .await;
    assert_eq!(r[0][0], json!(20000));

    let rs = db
        .run(
            "select count(*) from pedidos",
            json!({ "schema": "public" }),
        )
        .await;
    assert_eq!(rs[0]["error"]["code"], json!("42P01"));
    // Position points at the table name in the statement as typed.
    assert_eq!(rs[0]["error"]["position"], json!(22));
}

#[tokio::test]
async fn pg_pages_through_a_million_rows() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let first = db
        .run(
            "select id from public.grande order by id",
            json!({ "limit": 1000 }),
        )
        .await;
    assert_eq!(first[0]["rows"].as_array().unwrap().len(), 1000);
    assert_eq!(first[0]["truncated"], json!(true));

    let next = db
        .run(
            "select id from public.grande order by id",
            json!({ "limit": 1000, "offset": 1000, "mode": "exact" }),
        )
        .await;
    assert_eq!(next[0]["rows"][0][0], json!(1001));
}

#[tokio::test]
async fn pg_tree_and_ddl_cover_partitions_sequences_and_routines() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let objects = db.call("objects", json!({ "schema": "loja" })).await;
    let find = |name: &str| {
        objects
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(find("eventos")["kind"], json!("partitioned"));
    assert_eq!(find("numero_nota")["kind"], json!("sequence"));
    assert_eq!(find("vendas_por_dia")["kind"], json!("matview"));

    let seq = db
        .call("table", json!({ "schema": "loja", "name": "numero_nota" }))
        .await;
    let ddl = seq["ddl"].as_str().unwrap();
    assert!(ddl.contains("CREATE SEQUENCE loja.numero_nota"), "{ddl}");
    assert!(ddl.contains("START WITH 1000"), "{ddl}");

    let pedidos = db
        .call("table", json!({ "schema": "loja", "name": "pedidos" }))
        .await;
    let idx: Vec<&str> = pedidos["indexes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert!(idx.contains(&"pedidos_status_parcial"), "{idx:?}");
}

#[tokio::test]
async fn pg_failed_statement_inside_a_transaction_can_be_rolled_back() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let rs = db
        .run(
            "begin; update loja.produtos set nome = nome || '!' where id = 1; select 1/0; select 2",
            no_schema(),
        )
        .await;
    // The script stops at the first error.
    assert_eq!(rs.len(), 3);
    assert_eq!(rs[2]["error"]["code"], json!("22012"));
    let rs = db.run("rollback", no_schema()).await;
    assert!(rs[0]["error"].is_null(), "{}", rs[0]["error"]);
    let r = db
        .rows(
            "select count(*) from loja.produtos where nome like '%!'",
            no_schema(),
        )
        .await;
    assert_eq!(r[0][0], json!(0));
}

#[tokio::test]
async fn pg12_read_only_connection_refuses_writes() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55433, true).await;
    let r = db
        .rows("select count(*) from loja.pedidos", no_schema())
        .await;
    assert_eq!(r[0][0], json!(20000));
    let rs = db.run("delete from loja.pedidos", no_schema()).await;
    assert!(
        !rs[0]["error"].is_null(),
        "a conexão somente leitura aceitou um DELETE"
    );
    let r = db
        .rows("select count(*) from loja.pedidos", no_schema())
        .await;
    assert_eq!(r[0][0], json!(20000));
    // Catalog queries written for 16 must still run on 12.
    let t = db
        .call("table", json!({ "schema": "loja", "name": "pedidos" }))
        .await;
    assert!(!t["columns"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn pg_csv_export_has_every_row_and_follows_the_schema() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let (n, text) = db
        .export("select * from pedidos", Some("loja"), "csv")
        .await
        .unwrap();
    assert_eq!(n, 20000);
    assert_eq!(text.lines().count(), 20001);
    assert!(text.starts_with("id,cliente_id,status,total"));

    let err = db
        .export("select * from pedidos", Some("public"), "csv")
        .await
        .unwrap_err();
    assert_eq!(format!("{err:#}"), "relation \"pedidos\" does not exist");

    // JSON keeps types; SQL INSERTs load back into the same table.
    let (_, json) = db
        .export(
            "select 9223372036854775807::int8 as big, 1.50::numeric as n, true as b, null::text as t, '{\"a\":1}'::jsonb as j",
            None,
            "json",
        )
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v[0]["b"], json!(true));
    assert_eq!(v[0]["t"], json!(null));
    assert!(json.contains("\"big\": 9223372036854775807"), "{json}");
    let (_, sql) = db
        .export("select 1 as id, 'O''Hara \\ x' as nome", None, "sql")
        .await
        .unwrap();
    assert_eq!(
        sql,
        "INSERT INTO t (id, nome) VALUES (1, E'O''Hara \\\\ x');\n"
    );
}

/// Grid edits: each change by key, all in one transaction.
async fn edit_roundtrip(db: &Db, schema: &str, table: &str, create: &str) {
    let rs = db.run(create, json!({ "schema": schema })).await;
    assert!(rs.iter().all(|r| r["error"].is_null()), "{rs:?}");
    let cols = json!([
        { "name": "id", "typeName": "int4", "kind": "number" },
        { "name": "nome", "typeName": "text", "kind": "text" },
        { "name": "valor", "typeName": "numeric", "kind": "number" }
    ]);
    let save = |changes: Value, dry: bool| {
        db.call(
            "saveChanges",
            json!({ "schema": schema, "table": table, "columns": cols, "changes": changes, "dryRun": dry }),
        )
    };
    let odd = "O'Hara \\ ; -- \"x\" ção";
    let r = save(
        json!([
            { "kind": "insert", "values": [{ "column": "id", "value": 1 }, { "column": "nome", "value": odd }, { "column": "valor", "value": "12.50" }] },
            { "kind": "insert", "values": [{ "column": "id", "value": 2 }, { "column": "nome", "value": null }, { "column": "valor", "value": null }] },
        ]),
        false,
    )
    .await;
    assert_eq!(r["saved"], json!(true), "{r}");
    let r = save(
        json!([
            { "kind": "update", "key": [{ "column": "id", "value": 2 }], "values": [{ "column": "nome", "value": "dois" }] },
            { "kind": "delete", "key": [{ "column": "id", "value": 1 }] },
        ]),
        false,
    )
    .await;
    assert_eq!(r["saved"], json!(true), "{r}");
    let rows = db
        .rows(
            &format!("select id, nome from {table} order by id"),
            json!({ "schema": schema }),
        )
        .await;
    assert_eq!(rows, vec![vec![json!(2), json!("dois")]]);

    // A row that is gone: nothing is saved, not even the change before it.
    let r = save(
        json!([
            { "kind": "update", "key": [{ "column": "id", "value": 2 }], "values": [{ "column": "nome", "value": "não fica" }] },
            { "kind": "delete", "key": [{ "column": "id", "value": 99 }] },
        ]),
        false,
    )
    .await;
    assert_eq!(r["saved"], json!(false));
    assert_eq!(r["failed"], json!(1));
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .contains("não foi encontrada"),
        "{r}"
    );
    let rows = db
        .rows(
            &format!("select nome from {table}"),
            json!({ "schema": schema }),
        )
        .await;
    assert_eq!(rows, vec![vec![json!("dois")]]);

    // The odd text goes in and comes back unchanged.
    let r = save(
        json!([{ "kind": "update", "key": [{ "column": "id", "value": "2" }], "values": [{ "column": "nome", "value": odd }] }]),
        false,
    )
    .await;
    assert_eq!(r["saved"], json!(true), "{r}");
    let rows = db
        .rows(
            &format!("select nome from {table}"),
            json!({ "schema": schema }),
        )
        .await;
    assert_eq!(rows[0][0], json!(odd));

    let r = save(
        json!([{ "kind": "delete", "key": [{ "column": "id", "value": 2 }] }]),
        true,
    )
    .await;
    assert_eq!(r["saved"], json!(false));
    assert_eq!(r["statements"].as_array().unwrap().len(), 1);
    db.run(&format!("drop table {table}"), json!({ "schema": schema }))
        .await;
}

#[tokio::test]
async fn pg_grid_edits_and_manual_commit() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let t = format!("edit_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    edit_roundtrip(
        &db,
        "public",
        &t,
        &format!("create table {t} (id int primary key, nome text, valor numeric(10,2))"),
    )
    .await;

    // Manual commit: the INSERT opens a transaction that other sessions
    // don't see until it is committed.
    db.run(&format!("create table {t} (id int)"), no_schema())
        .await;
    let manual = json!({ "manualCommit": true });
    let mut p = json!({ "id": db.id, "session": "m", "sql": format!("insert into {t} values (1)"), "mode": "all", "manualCommit": true });
    let r = db.svc.call("query", p.clone()).await.unwrap();
    assert_eq!(r["inTransaction"], json!(true));
    let seen = db
        .rows(&format!("select count(*) from {t}"), no_schema())
        .await;
    assert_eq!(seen[0][0], json!(0));
    // A statement that fails as a paged query still runs, and the
    // transaction survives the failed attempt.
    p["sql"] = json!(format!("select 1 as v into {t}_b"));
    let r = db.svc.call("query", p.clone()).await.unwrap();
    assert!(r["results"][0]["error"].is_null(), "{r}");
    assert_eq!(r["inTransaction"], json!(true));
    db.call("endTransaction", json!({ "session": "m", "commit": false }))
        .await;
    let seen = db
        .rows(&format!("select count(*) from {t}"), no_schema())
        .await;
    assert_eq!(seen[0][0], json!(0));
    p["sql"] = json!(format!("insert into {t} values (2)"));
    db.svc.call("query", p.clone()).await.unwrap();
    db.call("endTransaction", json!({ "session": "m", "commit": true }))
        .await;
    let seen = db
        .rows(&format!("select count(*) from {t}"), no_schema())
        .await;
    assert_eq!(seen[0][0], json!(1));
    // Reads alone open nothing; BEGIN typed by hand is tracked.
    p["sql"] = json!("select 1");
    let r = db.svc.call("query", p.clone()).await.unwrap();
    assert_eq!(r["inTransaction"], json!(false));
    p["sql"] = json!("begin; select 1");
    let r = db.svc.call("query", p.clone()).await.unwrap();
    assert_eq!(r["inTransaction"], json!(true));
    p["sql"] = json!("rollback");
    let r = db.svc.call("query", p).await.unwrap();
    assert_eq!(r["inTransaction"], json!(false));
    let _ = manual;
    db.run(&format!("drop table {t}"), no_schema()).await;
}

// ---------------------------------------------------------------- MySQL

#[tokio::test]
async fn mysql_values_names_and_counts() {
    if !enabled() {
        return;
    }
    let db = Db::mysql().await;
    let r = db
        .rows("select * from `tabela com espaço`", no_schema())
        .await;
    assert_eq!(r[0][0], json!("a;b"));
    // BIGINT UNSIGNED max does not fit a signed 64-bit integer.
    assert_eq!(r[0][2], json!("18446744073709551615"));

    let r = db
        .rows("select count(*) from pedidos", json!({ "schema": "loja" }))
        .await;
    assert_eq!(r[0][0], json!(10000));

    // A b'...' literal is a binary string, shown as hex.
    let r = db
        .rows("select b'101', cast('{\"a\": 1}' as json)", no_schema())
        .await;
    assert_eq!(r[0][0], json!("0x05"));
    assert_eq!(r[0][1], json!("{\"a\": 1}"));

    let t = db
        .call(
            "table",
            json!({ "schema": "loja", "name": "tabela com espaço" }),
        )
        .await;
    assert_eq!(t["rowEstimate"], json!(1));
    assert!(t["ddl"]
        .as_str()
        .unwrap()
        .starts_with("CREATE TABLE `tabela com espaço`"));

    let t = format!("edit_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    edit_roundtrip(
        &db,
        "loja",
        &t,
        &format!("create table {t} (id int primary key, nome text, valor decimal(10,2))"),
    )
    .await;
}

// ---------------------------------------------------------------- ClickHouse

#[tokio::test]
async fn clickhouse_values_keep_their_exact_text() {
    if !enabled() {
        return;
    }
    let db = Db::clickhouse(false).await;
    let r = db
        .rows("SELECT * FROM numeros ORDER BY i128 DESC", no_schema())
        .await;
    // 64/128-bit integers past 2^53 and decimals stay strings; nan and inf too.
    assert_eq!(r[0][0], json!("9007199254740993"));
    assert_eq!(r[0][1], json!(1));
    assert_eq!(r[0][2], json!("inf"));
    assert_eq!(r[0][3], json!("0.1"));
    assert_eq!(r[0][4], json!("abcd"));
    assert_eq!(r[0][5], json!(false));
    assert_eq!(r[1][0], json!("18446744073709551615"));
    assert_eq!(r[1][1], json!("-170141183460469231731687303715884105728"));
    assert_eq!(r[1][2], json!("nan"));
    assert_eq!(r[1][3], json!("12345678901234567890.0123456789"));
    assert_eq!(r[1][4], json!("ab\0\0"));
    assert_eq!(r[1][6], json!("1900-01-01"));

    let rs = db
        .run(
            "SELECT tags, extra, par, obs, total, feito_em, ip FROM pedidos WHERE id = 34",
            no_schema(),
        )
        .await;
    let cols: Vec<(&str, &str)> = rs[0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["typeName"].as_str().unwrap(), c["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(cols[0], ("Array(String)", "array"));
    assert_eq!(cols[3], ("Nullable(String)", "text"));
    assert_eq!(cols[4], ("Decimal(18, 2)", "number"));
    assert_eq!(cols[5].1, "date");
    let row = &rs[0]["rows"][0];
    assert_eq!(row[0], json!("['a','b;c']"));
    assert_eq!(row[1], json!("{'canal':'loja'}"));
    assert_eq!(row[2], json!("(33,'x')"));
    assert_eq!(row[3], json!("linha 1\nlinha 2"));
    assert_eq!(row[4], json!("49.5"));
    let r = db
        .rows("SELECT obs FROM pedidos WHERE id = 1", no_schema())
        .await;
    assert_eq!(r[0][0], Value::Null);
}

#[tokio::test]
async fn clickhouse_paging_errors_and_sessions() {
    if !enabled() {
        return;
    }
    let db = Db::clickhouse(false).await;
    let rs = db
        .run(
            "SELECT id FROM pedidos ORDER BY id",
            json!({ "limit": 1000 }),
        )
        .await;
    assert_eq!(rs[0]["rows"].as_array().unwrap().len(), 1000);
    assert_eq!(rs[0]["truncated"], json!(true));
    let r = db
        .rows(
            "SELECT id FROM pedidos ORDER BY id",
            json!({ "limit": 1000, "offset": 1000 }),
        )
        .await;
    assert_eq!(r[0][0], json!(1001));

    // Syntax errors point at the statement as typed, not at the paging wrapper.
    let rs = db.run("SELECT 1 FORM x", no_schema()).await;
    let e = &rs[0]["error"];
    assert_eq!(e["code"], json!("62 SYNTAX_ERROR"));
    assert_eq!(e["position"], json!(15));
    assert!(
        e["message"].as_str().unwrap().starts_with("Syntax error"),
        "{e}"
    );

    // An error raised after rows were streamed still reaches the user.
    let rs = db.run("SELECT throwIf(number = 300000, 'boom') FROM numbers(1000000) SETTINGS max_block_size = 1000", json!({ "limit": 2000000 })).await;
    assert!(
        rs[0]["error"]["message"].as_str().unwrap().contains("boom"),
        "{}",
        rs[0]["error"]
    );

    // USE and SET persist within the editor tab.
    db.rows("USE `Banco Com Espaço`", no_schema()).await;
    let r = db
        .rows("SELECT * FROM `Tabela \"Estranha\"`", no_schema())
        .await;
    assert_eq!(r[0], vec![json!("olá; mundo"), json!(1), json!("a;b")]);
    db.run("SET max_result_rows = 7", no_schema()).await;
    let r = db
        .rows("SELECT getSetting('max_result_rows')", no_schema())
        .await;
    assert_eq!(r[0][0], json!(7));

    // The schema picked in the toolbar switches the tab's database.
    let r = db
        .rows(
            "SELECT count() FROM clientes FINAL",
            json!({ "schema": "loja" }),
        )
        .await;
    assert_eq!(r[0][0], json!(5000));

    // Statements with their own FORMAT come back as text.
    let rs = db
        .run("SELECT 1 AS a FORMAT JSONEachRow", no_schema())
        .await;
    assert_eq!(rs[0]["rows"][0][0], json!("{\"a\":1}\n"));

    // Inserts report the rows written; the script splitter knows `#` comments.
    let rs = db
        .run(
            "CREATE TEMPORARY TABLE t (a UInt8, s String); # cria\nINSERT INTO t VALUES (1, 'x;y'), (2, 'a\\'b'); SELECT count() FROM t",
            no_schema(),
        )
        .await;
    assert_eq!(rs.len(), 3, "{rs:?}");
    assert_eq!(rs[1]["rowsAffected"], json!(2));
    assert_eq!(rs[2]["rows"][0][0], json!(2));
}

#[tokio::test]
async fn clickhouse_cancel_stops_a_running_query() {
    if !enabled() {
        return;
    }
    let db = std::sync::Arc::new(Db::clickhouse(false).await);
    let runner = db.clone();
    let task = tokio::spawn(async move {
        runner
            .run(
                "SELECT count() FROM numbers(100000000000) WHERE sleepEachRow(0) = 0",
                no_schema(),
            )
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    db.call("cancel", json!({ "session": "t" })).await;
    let rs = tokio::time::timeout(std::time::Duration::from_secs(20), task)
        .await
        .expect("não parou")
        .unwrap();
    let msg = rs[0]["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(msg.contains("QUERY_WAS_CANCELLED"), "{}", rs[0]["error"]);
}

/// A query stopped from outside must not run again as written: the paged
/// form failing used to trigger the plain retry, which restarted it.
#[tokio::test]
async fn cancel_is_not_undone_by_the_plain_retry() {
    if !enabled() {
        return;
    }
    for (name, db, sql) in [
        (
            "postgres",
            Db::pg(55432, false).await,
            "SELECT pg_sleep(20) AS dormiu",
        ),
        ("mysql", Db::mysql().await, "SELECT SLEEP(20) AS dormiu"),
    ] {
        let db = std::sync::Arc::new(db);
        let runner = db.clone();
        let started = std::time::Instant::now();
        let task = tokio::spawn(async move { runner.run(sql, no_schema()).await });
        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        db.call("cancel", json!({ "session": "t" })).await;
        let rs = tokio::time::timeout(std::time::Duration::from_secs(10), task)
            .await
            .unwrap_or_else(|_| panic!("{name}: a consulta voltou a rodar depois de cancelada"))
            .unwrap();
        assert!(
            started.elapsed().as_secs() < 8,
            "{name}: {:?}",
            started.elapsed()
        );
        // MySQL's SLEEP returns 1 when interrupted instead of failing; either way it stopped.
        if name == "postgres" {
            assert_eq!(rs[0]["error"]["code"], json!("57014"), "{}", rs[0]);
        }
    }
}

#[tokio::test]
async fn clickhouse_tree_details_and_export() {
    if !enabled() {
        return;
    }
    let db = Db::clickhouse(true).await;
    let schemas = db.call("schemas", json!({})).await;
    let names: Vec<(&str, bool)> = schemas
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["system"].as_bool().unwrap()))
        .collect();
    assert!(
        names.contains(&("loja", false))
            && names.contains(&("system", true))
            && names.contains(&("Banco Com Espaço", false)),
        "{names:?}"
    );

    let objs = db.call("objects", json!({ "schema": "loja" })).await;
    let kinds: Vec<(&str, &str)> = objs
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o["name"].as_str().unwrap(), o["kind"].as_str().unwrap()))
        .collect();
    for want in [
        ("pedidos", "table"),
        ("pedidos_resumo", "view"),
        ("vendas_por_dia_mv", "matview"),
        ("clientes_dic", "dictionary"),
    ] {
        assert!(kinds.contains(&want), "{want:?} em {kinds:?}");
    }
    assert!(!kinds.iter().any(|(n, _)| n.starts_with(".inner")));
    let pedidos = objs
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "pedidos")
        .unwrap();
    assert_eq!(pedidos["rowEstimate"], json!(100000));
    let def = db.call("objects", json!({ "schema": "default" })).await;
    assert!(def
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["name"] == "dobro" && o["kind"] == "function"));

    let t = db
        .call("table", json!({ "schema": "loja", "name": "pedidos" }))
        .await;
    assert_eq!(t["engine"], json!("MergeTree"));
    assert_eq!(t["rowEstimate"], json!(100000));
    let cols = t["columns"].as_array().unwrap();
    assert_eq!(cols.len(), 11);
    assert_eq!(cols[1]["comment"], json!("Referência a loja.clientes"));
    assert_eq!(cols[1]["primaryKey"], json!(true));
    assert_eq!(cols[9]["nullable"], json!(true));
    let idx: Vec<&str> = t["indexes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(idx, vec!["PRIMARY KEY", "PARTITION BY", "obs_idx"]);
    assert!(
        t["ddl"]
            .as_str()
            .unwrap()
            .starts_with("CREATE TABLE loja.pedidos"),
        "{}",
        t["ddl"]
    );

    let d = db
        .call("table", json!({ "schema": "loja", "name": "clientes_dic" }))
        .await;
    assert_eq!(d["kind"], json!("dictionary"));
    assert!(d["ddl"].as_str().unwrap().starts_with("CREATE DICTIONARY"));
    assert!(
        !d["ddl"].as_str().unwrap().contains("'sonda')"),
        "a senha do dicionário apareceu: {}",
        d["ddl"]
    );
    let f = db
        .call("table", json!({ "schema": "default", "name": "dobro" }))
        .await;
    assert_eq!(f["ddl"], json!("CREATE FUNCTION dobro AS x -> (x * 2);"));
    let s = db
        .call(
            "table",
            json!({ "schema": "Banco Com Espaço", "name": "Tabela \"Estranha\"" }),
        )
        .await;
    assert_eq!(s["columns"][0]["name"], json!("Coluna Com Espaço"));

    let comp = db.call("completion", json!({ "schema": "loja" })).await;
    assert!(comp["pedidos"]
        .as_array()
        .unwrap()
        .contains(&json!("feito_em")));

    // Read-only connections refuse writes before and at the server.
    let rs = db.run("OPTIMIZE TABLE pedidos", no_schema()).await;
    assert!(rs[0]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("somente leitura"));

    let (n, text) = db
        .export("SELECT id, obs, tags FROM pedidos ORDER BY id", None, "csv")
        .await
        .unwrap();
    assert_eq!(n, 100000);
    assert!(
        text.starts_with("id,obs,tags\n1,,\"['a','b;c']\"\n2,ok,[]\n"),
        "{}",
        &text[..60]
    );
    assert!(text.contains("\"linha 1\nlinha 2\""));
    let e = db
        .export("SELECT * FROM pedidos_x", Some("loja"), "csv")
        .await
        .unwrap_err();
    let (_, md) = db
        .export("SELECT 1 AS n, 'a|b' AS s, NULL AS z", None, "markdown")
        .await
        .unwrap();
    assert_eq!(
        md,
        "| n | s | z |\n| ---: | --- | --- |\n| 1 | a\\|b | NULL |\n"
    );
    assert!(e.to_string().contains("pedidos_x"), "{e}");
}

// ---------------------------------------------------------------- SQLite

#[tokio::test]
async fn sqlite_fixture_script_runs_through_the_splitter() {
    // SQLite needs no server, so this one always runs.
    // Sonda opens existing files only; an empty file is an empty database.
    let file = temp_dir().join("loja.sqlite");
    std::fs::write(&file, b"").unwrap();
    let db = Db::open(json!({
        "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
        "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
    }))
    .await;
    let script = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dev/fixtures/sqlite.sql"
    ))
    .unwrap();
    let rs = db.run(&script, no_schema()).await;
    for r in &rs {
        assert!(r["error"].is_null(), "{}: {}", r["statement"], r["error"]);
    }
    // The trigger body (BEGIN ... END;) has to stay one statement.
    assert!(rs.iter().any(|r| r["statement"]
        .as_str()
        .unwrap()
        .starts_with("CREATE TRIGGER")
        && r["statement"].as_str().unwrap().ends_with("END")));

    let r = db.rows("select count(*) from clientes", no_schema()).await;
    assert_eq!(r[0][0], json!(2000));
    edit_roundtrip(
        &db,
        "main",
        "edicao",
        "create table edicao (id integer primary key, nome text, valor numeric)",
    )
    .await;
    let r = db
        .rows(
            "select count(*) from pedidos where obs in ('grande', 'pequeno')",
            no_schema(),
        )
        .await;
    assert!(r[0][0].as_i64().unwrap() > 0, "o gatilho não rodou");
    let r = db
        .rows(
            "select foto, nome_maiusculo from clientes where id = 10",
            no_schema(),
        )
        .await;
    // Blobs read as SQLite's own literal, so they can be pasted back.
    assert_eq!(r[0][0], json!("X'89504E47'"));
    assert_eq!(r[0][1], json!("CLIENTE 10"));
    let r = db
        .rows("select * from \"tabela [estranha]\"", no_schema())
        .await;
    assert_eq!(r[0], vec![json!("a;b"), json!(1)]);

    let t = db
        .call("table", json!({ "schema": "main", "name": "pedidos" }))
        .await;
    let idx: Vec<&str> = t["indexes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert!(idx.contains(&"pedidos_expr"), "{idx:?}");
}

#[tokio::test]
async fn ssh_tunnel_reaches_every_server_and_pins_the_host_key() {
    if !enabled() {
        return;
    }
    let ssh = json!({ "host": "127.0.0.1", "port": 52222, "user": "sonda", "password": "sonda" });
    let store = temp_dir().join("connections.json");
    let svc = Service::new(Some(store.clone()));
    let mut ids = vec![];
    for (driver, host, port, sql) in [
        (
            "postgres",
            "postgres",
            5432,
            "select count(*) as n from loja.clientes",
        ),
        ("mysql", "mysql", 3306, "select count(*) as n from clientes"),
        (
            "clickhouse",
            "clickhouse",
            8123,
            "select count() as n from pedidos",
        ),
    ] {
        let saved = svc
            .call(
                "saveConnection",
                json!({
                    "id": "", "name": driver, "driver": driver, "host": host, "port": port,
                    "database": "loja", "user": "sonda", "password": "sonda", "savePassword": true,
                    "sslMode": "disable", "ssh": ssh
                }),
            )
            .await
            .expect("saveConnection");
        let id = saved["id"].as_str().unwrap().to_string();
        svc.call("connect", json!({ "id": id }))
            .await
            .expect(driver);
        let r = svc
            .call(
                "query",
                json!({ "id": id, "session": "t", "sql": sql, "mode": "all" }),
            )
            .await
            .expect(driver);
        let rs = &r["results"][0];
        assert!(rs["error"].is_null(), "{driver}: {rs}");
        assert_eq!(rs["rows"].as_array().unwrap().len(), 1, "{driver}");
        ids.push(id);
    }

    // The server key was learned, and the secrets don't leave the backend.
    let list = svc.call("listConnections", json!({})).await.unwrap();
    for c in list.as_array().unwrap() {
        assert!(
            c["ssh"]["hostKey"].as_str().unwrap().starts_with("SHA256:"),
            "{c}"
        );
        assert!(c["ssh"]["password"].is_null(), "{c}");
        assert_eq!(c["hasSshSecret"], true);
    }

    // Another key for the same server is refused.
    let raw = std::fs::read_to_string(&store).unwrap();
    let mut saved: Value = serde_json::from_str(&raw).unwrap();
    saved[0]["ssh"]["hostKey"] = json!("SHA256:outra-chave");
    std::fs::write(&store, saved.to_string()).unwrap();
    let err = svc
        .call("connect", json!({ "id": ids[0] }))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("mudou"), "{err}");

    // A wrong SSH password says so.
    let mut cfg = saved[1].clone();
    cfg["ssh"]["password"] = json!("errada");
    let err = svc.call("testConnection", cfg).await.unwrap_err();
    assert!(err.to_string().contains("recusou"), "{err}");
}

// ---------------------------------------------------------------- table editor

struct Types {
    int: &'static str,
    text: &'static str,
    num: &'static str,
    fk: bool,
    index: bool,
    comments: bool,
}

async fn design_roundtrip(db: &Db, schema: &str, t: Types) {
    for name in ["sonda_design2", "sonda_design", "sonda_design_pai"] {
        db.run(
            &format!("DROP TABLE IF EXISTS {schema}.{name}"),
            no_schema(),
        )
        .await;
    }
    let col = |name: &str, ty: &str, nullable: bool| json!({ "name": name, "dataType": ty, "nullable": nullable });
    let save = |design: Value, dry: bool| {
        let p = json!({ "design": design, "dryRun": dry });
        async move {
            let r = db.call("designTable", p).await;
            assert!(
                r["error"].is_null(),
                "{}: {:#}",
                r["error"],
                r["statements"]
            );
            r
        }
    };
    save(
        json!({ "schema": schema, "name": "sonda_design_pai",
            "columns": [col("id", t.int, false), col("nome", t.text, true)],
            "primaryKey": ["id"], "indexes": [], "foreignKeys": [] }),
        false,
    )
    .await;
    let fks = if t.fk {
        json!([{ "name": "", "columns": ["pai_id"], "refSchema": schema, "refTable": "sonda_design_pai",
                 "refColumns": ["id"], "onDelete": "CASCADE" }])
    } else {
        json!([])
    };
    let idx = if t.index {
        json!([{ "name": "", "columns": ["nome"], "unique": false }])
    } else {
        json!([])
    };
    let r = save(
        json!({ "schema": schema, "name": "sonda_design",
            "columns": [col("id", t.int, false), col("pai_id", t.int, false), col("nome", t.text, true)],
            "primaryKey": ["id"], "indexes": idx, "foreignKeys": fks }),
        false,
    )
    .await;
    assert_eq!(r["saved"], true, "{r}");
    db.rows(
        &format!("INSERT INTO {schema}.sonda_design_pai (id, nome) VALUES (1, 'a')"),
        no_schema(),
    )
    .await;
    db.rows(
        &format!("INSERT INTO {schema}.sonda_design (id, pai_id, nome) VALUES (1, 1, 'x')"),
        no_schema(),
    )
    .await;

    // Rename a column, make it required with a default, add one, swap the
    // index for a unique one and rename the table.
    let mut d = db
        .call(
            "tableDesign",
            json!({ "schema": schema, "name": "sonda_design" }),
        )
        .await;
    let empty = save(d.clone(), true).await;
    assert_eq!(empty["statements"], json!([]), "{schema}: nada mudou");
    let nome = d["columns"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["name"] == "nome")
        .unwrap();
    nome["name"] = json!("titulo");
    nome["nullable"] = json!(false);
    nome["default"] = json!("'sem'");
    if t.comments {
        nome["comment"] = json!("o título");
    }
    d["columns"].as_array_mut().unwrap().push(json!({
        "name": "valor", "dataType": t.num, "nullable": false, "default": "0"
    }));
    if t.index {
        d["indexes"] = json!([{ "name": "", "columns": ["titulo"], "unique": true }]);
    }
    d["name"] = json!("sonda_design2");
    let preview = save(d.clone(), true).await;
    assert!(!preview["statements"].as_array().unwrap().is_empty());
    let r = save(d, false).await;
    assert_eq!(r["saved"], true, "{r}");

    let after = db
        .call(
            "table",
            json!({ "schema": schema, "name": "sonda_design2" }),
        )
        .await;
    let titulo = after["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "titulo")
        .expect("titulo");
    assert_eq!(titulo["nullable"], false, "{schema}: {titulo}");
    if t.comments {
        assert_eq!(titulo["comment"], "o título");
    }
    assert!(after["columns"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["name"] == "valor"));
    if t.index {
        assert!(
            after["indexes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["unique"] == true && i["columns"] == json!(["titulo"])),
            "{schema}: {}",
            after["indexes"]
        );
    }
    if t.fk {
        assert!(
            after["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["kind"] == "foreign" && c["refTable"] == "sonda_design_pai"),
            "{schema}: {}",
            after["constraints"]
        );
    }
    let rows = db
        .rows(
            &format!("SELECT id, titulo FROM {schema}.sonda_design2"),
            no_schema(),
        )
        .await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], "x");
    // The design read back is what is there now: no statements.
    let d = db
        .call(
            "tableDesign",
            json!({ "schema": schema, "name": "sonda_design2" }),
        )
        .await;
    let again = save(d.clone(), true).await;
    assert_eq!(again["statements"], json!([]), "{schema}");

    // A broken change is undone where the database allows it.
    if matches!(schema, "loja" | "main") && t.fk && t.comments {
        let mut bad = d.clone();
        bad["columns"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "z", "dataType": t.int, "nullable": true }));
        bad["columns"][0]["dataType"] = json!("tipo_que_nao_existe");
        let r = db.call("designTable", json!({ "design": bad })).await;
        assert_eq!(r["saved"], false);
        assert!(!r["error"].is_null());
    }
    for name in ["sonda_design2", "sonda_design_pai"] {
        db.rows(&format!("DROP TABLE {schema}.{name}"), no_schema())
            .await;
    }
}

#[tokio::test]
async fn table_editor_creates_and_alters_on_every_database() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    design_roundtrip(
        &pg,
        "loja",
        Types {
            int: "integer",
            text: "text",
            num: "numeric(10,2)",
            fk: true,
            index: true,
            comments: true,
        },
    )
    .await;
    // The failed change above left no column z behind.
    let my = Db::mysql().await;
    design_roundtrip(
        &my,
        "loja",
        Types {
            int: "int",
            text: "varchar(80)",
            num: "decimal(10,2)",
            fk: true,
            index: true,
            comments: true,
        },
    )
    .await;
    let ch = Db::clickhouse(false).await;
    design_roundtrip(
        &ch,
        "loja",
        Types {
            int: "UInt32",
            text: "String",
            num: "Decimal(10,2)",
            fk: false,
            index: false,
            comments: true,
        },
    )
    .await;
}

#[tokio::test]
async fn table_editor_rebuilds_sqlite_tables() {
    let file = temp_dir().join("design.sqlite");
    std::fs::write(&file, b"").unwrap();
    let db = Db::open(json!({
        "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
        "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
    }))
    .await;
    design_roundtrip(
        &db,
        "main",
        Types {
            int: "INTEGER",
            text: "TEXT",
            num: "NUMERIC",
            fk: true,
            index: true,
            comments: false,
        },
    )
    .await;
}

// ------------------------------------------------------------ import & copy

impl Db {
    /// Saves and opens another connection in the same service.
    async fn add(&self, cfg: Value) -> String {
        let saved = self
            .svc
            .call("saveConnection", cfg)
            .await
            .expect("saveConnection");
        let id = saved["id"].as_str().unwrap().to_string();
        self.svc
            .call("connect", json!({ "id": id }))
            .await
            .expect("connect");
        id
    }

    async fn count(&self, id: &str, table: &str) -> i64 {
        let r = self
            .svc
            .call("query", json!({ "id": id, "session": "c", "sql": format!("SELECT count(*) FROM {table}"), "mode": "all" }))
            .await
            .unwrap();
        let v = &r["results"][0]["rows"][0][0];
        assert!(
            r["results"][0]["error"].is_null(),
            "{table}: {}",
            r["results"][0]["error"]
        );
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            .unwrap()
    }

    async fn first(&self, id: &str, sql: &str) -> Vec<Value> {
        let r = self
            .svc
            .call(
                "query",
                json!({ "id": id, "session": "c", "sql": sql, "mode": "all" }),
            )
            .await
            .unwrap();
        assert!(
            r["results"][0]["error"].is_null(),
            "{sql}: {}",
            r["results"][0]["error"]
        );
        r["results"][0]["rows"][0].as_array().unwrap().clone()
    }

    async fn exec(&self, id: &str, sql: &str) {
        let r = self
            .svc
            .call(
                "query",
                json!({ "id": id, "session": "c", "sql": sql, "mode": "all" }),
            )
            .await
            .unwrap();
        for rs in r["results"].as_array().unwrap() {
            assert!(rs["error"].is_null(), "{sql}: {}", rs["error"]);
        }
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "NULL".into(),
        other => other.to_string(),
    }
}

const CSV: &str = "\u{FEFF}id;nome;preco;ativo;criado\n1;Ana;10.50;true;2024-01-02 03:04:05\n2;\"Bia; B\";;false;2024-02-03T10:00:00Z\n3;Caio;7;true;\n";

async fn import_roundtrip(db: &Db, id: &str, schema: &str, table: &str) {
    db.exec(id, &format!("DROP TABLE IF EXISTS {schema}.{table}"))
        .await;
    let opts = json!({ "header": true, "emptyIsNull": true });
    let pv = db
        .svc
        .call(
            "csvPreview",
            json!({ "id": id, "text": CSV, "options": opts }),
        )
        .await
        .unwrap();
    assert_eq!(pv["delimiter"], ";");
    assert_eq!(pv["totalRows"], 3);
    let guessed: Vec<&str> = pv["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["guessed"].as_str().unwrap())
        .collect();
    assert_eq!(
        guessed,
        ["integer", "text", "decimal", "boolean", "timestamp"]
    );
    let columns: Vec<Value> = pv["columns"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, c)| json!({ "source": i, "target": c["name"], "sqlType": c["sqlType"] }))
        .collect();
    let base = json!({ "id": id, "schema": schema, "table": table, "text": CSV, "options": opts, "columns": columns });
    let mut create = base.clone();
    create["create"] = json!(true);
    let r = db.svc.call("importCsv", create).await.unwrap();
    assert!(r["error"].is_null(), "{table}: {}", r["error"]);
    assert_eq!(r["rows"], 3);
    assert_eq!(r["created"], true);
    let full = format!("{schema}.{table}");
    assert_eq!(db.count(id, &full).await, 3);
    let row = db
        .first(
            id,
            &format!("SELECT nome, preco, criado FROM {full} WHERE id = 2"),
        )
        .await;
    assert_eq!(text_of(&row[0]), "Bia; B");
    assert_eq!(row[1], Value::Null);
    assert!(text_of(&row[2]).starts_with("2024-02-03"), "{:?}", row[2]);
    // Replace keeps the count; a bad value fails and, where the database
    // has transactions, leaves the table as it was.
    let mut replace = base.clone();
    replace["replace"] = json!(true);
    let r = db.svc.call("importCsv", replace).await.unwrap();
    assert!(r["error"].is_null(), "{}", r["error"]);
    assert_eq!(db.count(id, &full).await, 3);
    let bad = "id;nome;preco;ativo;criado\n9;X;1;true;\n10;Y;abc;true;\n";
    let mut wrong = base.clone();
    wrong["text"] = json!(bad);
    let r = db.svc.call("importCsv", wrong).await.unwrap();
    // SQLite keeps any text in any column.
    if schema == "main" {
        assert!(r["error"].is_null(), "{}", r["error"]);
        db.exec(id, &format!("DROP TABLE {full}")).await;
        return;
    }
    assert!(
        !r["error"].is_null(),
        "{schema}.{table}: a bad number was accepted"
    );
    assert_eq!(r["failedRows"], json!([1, 2]));
    let after = db.count(id, &full).await;
    if r["partial"] == true {
        assert!(after >= 3);
    } else {
        assert_eq!(after, 3, "{table}: a failed import left rows behind");
    }
    db.exec(id, &format!("DROP TABLE {full}")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn csv_import_and_copy_between_databases() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let my = pg
        .add(json!({
            "id": "", "name": "my", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": false
        }))
        .await;
    let ch = pg
        .add(json!({
            "id": "", "name": "ch", "driver": "clickhouse", "host": "127.0.0.1", "port": 58123,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": false
        }))
        .await;
    let file = temp_dir().join("copy.sqlite");
    std::fs::write(&file, b"").unwrap();
    let lite = pg
        .add(json!({
            "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
            "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
        }))
        .await;
    let pg_id = pg.id.clone();

    for (id, schema) in [
        (&pg_id, "loja"),
        (&my, "loja"),
        (&ch, "loja"),
        (&lite, "main"),
    ] {
        import_roundtrip(&pg, id, schema, "importado_csv").await;
    }

    // A source table with the awkward types, bigger than one batch.
    pg.exec(&pg_id, "DROP TABLE IF EXISTS loja.copia_origem")
        .await;
    pg.exec(
        &pg_id,
        "CREATE TABLE loja.copia_origem (
            id integer PRIMARY KEY, nome varchar(40) NOT NULL, valor numeric(12,2), ativo boolean,
            criado timestamptz, dia date, dados jsonb, bin bytea, codigo uuid, obs text)",
    )
    .await;
    pg.exec(
        &pg_id,
        "INSERT INTO loja.copia_origem
         SELECT g, 'nome ' || g || CASE WHEN g = 7 THEN ' com ''aspas'' e \\ barra' ELSE '' END,
                g * 1.25, g % 2 = 0, timestamptz '2024-01-01 00:00:00+00' + g * interval '1 hour',
                date '2024-01-01' + g, jsonb_build_object('n', g), decode('00ff' || lpad(to_hex(g % 256), 2, '0'), 'hex'),
                md5(g::text)::uuid, CASE WHEN g % 3 = 0 THEN NULL ELSE 'x' END
         FROM generate_series(1, 1203) g",
    )
    .await;
    let sum = |v: &Value| -> f64 { text_of(v).parse().unwrap() };
    for (id, schema, d) in [
        (&my, "loja", "mysql"),
        (&ch, "loja", "clickhouse"),
        (&lite, "main", "sqlite"),
        (&pg_id, "public", "postgres"),
    ] {
        let copy = json!({
            "sourceId": pg_id, "sourceSchema": "loja", "tables": ["copia_origem"],
            "targetId": id, "targetSchema": schema, "mode": "create"
        });
        let mut dry = copy.clone();
        dry["dryRun"] = json!(true);
        let r = pg.svc.call("copyTables", dry).await.unwrap();
        assert!(
            r[0]["result"]["error"].is_null(),
            "{d}: {}",
            r[0]["result"]["error"]
        );
        assert!(r[0]["result"]["statements"][0]
            .as_str()
            .unwrap()
            .starts_with("CREATE TABLE"));
        let r = pg.svc.call("copyTables", copy.clone()).await.unwrap();
        let res = &r[0]["result"];
        assert!(res["error"].is_null(), "{d}: {}", res["error"]);
        assert_eq!(res["rows"], 1203, "{d}");
        let full = format!("{schema}.copia_origem");
        assert_eq!(pg.count(id, &full).await, 1203, "{d}");
        let row = pg
            .first(id, &format!("SELECT sum(valor), max(nome) FROM {full}"))
            .await;
        assert_eq!(
            sum(&row[0]),
            (1..=1203).map(|g| g as f64 * 1.25).sum::<f64>(),
            "{d}"
        );
        let quoted = pg
            .first(id, &format!("SELECT nome, obs FROM {full} WHERE id = 7"))
            .await;
        assert_eq!(text_of(&quoted[0]), "nome 7 com 'aspas' e \\ barra", "{d}");
        let nulls = pg
            .first(
                id,
                &format!("SELECT count(*) FROM {full} WHERE obs IS NULL"),
            )
            .await;
        assert_eq!(text_of(&nulls[0]), "401", "{d}");
        // Creating it again is refused before anything runs.
        let r = pg.svc.call("copyTables", copy.clone()).await.unwrap();
        let msg = r[0]["result"]["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(msg.starts_with("Já existe copia_origem"), "{d}: {msg}");
        assert_eq!(pg.count(id, &full).await, 1203, "{d}");
        // Append doubles, replace puts it back.
        let mut append = copy.clone();
        append["mode"] = json!("append");
        let r = pg.svc.call("copyTables", append).await.unwrap();
        if d == "clickhouse" {
            assert!(
                r[0]["result"]["error"].is_null(),
                "{d}: {}",
                r[0]["result"]["error"]
            );
            assert_eq!(pg.count(id, &full).await, 2406, "{d}");
        } else {
            // The primary key refuses the repeated rows, and nothing is added.
            assert!(!r[0]["result"]["error"].is_null(), "{d}");
            assert_eq!(pg.count(id, &full).await, 1203, "{d}");
        }
        let mut replace = copy.clone();
        replace["mode"] = json!("replace");
        let r = pg.svc.call("copyTables", replace).await.unwrap();
        assert!(
            r[0]["result"]["error"].is_null(),
            "{d}: {}",
            r[0]["result"]["error"]
        );
        assert_eq!(pg.count(id, &full).await, 1203, "{d}");
        pg.exec(id, &format!("DROP TABLE {full}")).await;
    }
    // And back from MySQL to PostgreSQL.
    pg.exec(&my, "DROP TABLE IF EXISTS loja.copia_my").await;
    pg.exec(&my, "CREATE TABLE loja.copia_my (id int unsigned PRIMARY KEY, flag tinyint(1), quando datetime(3), nome varchar(10), bits blob)").await;
    pg.exec(&my, "INSERT INTO loja.copia_my VALUES (1, 1, '2024-05-06 07:08:09.123', 'á', x'00ff'), (2, 0, NULL, NULL, NULL)").await;
    let r = pg
        .svc
        .call(
            "copyTables",
            json!({
                "sourceId": my, "sourceSchema": "loja", "tables": ["copia_my"],
                "targetId": pg_id, "targetSchema": "loja", "mode": "create"
            }),
        )
        .await
        .unwrap();
    assert!(
        r[0]["result"]["error"].is_null(),
        "{}",
        r[0]["result"]["error"]
    );
    let row = pg
        .first(
            &pg_id,
            "SELECT flag, quando, nome, encode(bits, 'hex') FROM loja.copia_my WHERE id = 1",
        )
        .await;
    assert_eq!(row[0], json!(true));
    assert!(
        text_of(&row[1]).starts_with("2024-05-06 07:08:09.123"),
        "{:?}",
        row[1]
    );
    assert_eq!(text_of(&row[2]), "á");
    assert_eq!(text_of(&row[3]), "00ff");
    pg.exec(&pg_id, "DROP TABLE loja.copia_my").await;
    pg.exec(&my, "DROP TABLE loja.copia_my").await;
    pg.exec(&pg_id, "DROP TABLE loja.copia_origem").await;
}

#[tokio::test]
async fn er_model_has_tables_and_foreign_keys() {
    if !enabled() {
        return;
    }
    let link = |m: &Value, from: &str, to: &str| -> Value {
        m["links"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["from"] == from && l["to"] == to)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let pg = Db::pg(55432, false).await;
    let m = pg
        .svc
        .call("erModel", json!({ "id": pg.id, "schema": "loja" }))
        .await
        .unwrap();
    assert!(m["tables"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "clientes"));
    assert!(
        !m["tables"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["kind"] == "view"),
        "views only on request"
    );
    let l = link(&m, "itens_pedido", "pedidos");
    assert_eq!(l["fromColumns"], json!(["pedido_id"]), "{m}");
    assert_eq!(l["optional"], json!(false));
    assert!(!link(&m, "pedidos", "clientes").is_null());
    let itens = m["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "itens_pedido")
        .unwrap();
    let pedido_id = itens["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "pedido_id")
        .unwrap();
    assert_eq!(pedido_id["foreignKey"], json!(true));
    let with_views = pg
        .svc
        .call(
            "erModel",
            json!({ "id": pg.id, "schema": "loja", "views": true }),
        )
        .await
        .unwrap();
    assert!(with_views["tables"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["kind"] == "view"));

    let my = Db::mysql().await;
    let m = my
        .svc
        .call("erModel", json!({ "id": my.id, "schema": "loja" }))
        .await
        .unwrap();
    assert_eq!(
        link(&m, "pedidos", "clientes")["fromColumns"],
        json!(["cliente_id"]),
        "{m}"
    );

    let file = temp_dir().join(format!("er-{}.sqlite", uuid::Uuid::new_v4()));
    std::fs::write(&file, b"").unwrap();
    let lite = pg
        .add(json!({
            "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
            "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
        }))
        .await;
    pg.exec(
        &lite,
        "CREATE TABLE pais (id INTEGER PRIMARY KEY, nome TEXT)",
    )
    .await;
    pg.exec(
        &lite,
        "CREATE TABLE perfil (pai_id INTEGER UNIQUE REFERENCES pais(id), bio TEXT)",
    )
    .await;
    let m = pg
        .svc
        .call("erModel", json!({ "id": lite, "schema": "main" }))
        .await
        .unwrap();
    let l = link(&m, "perfil", "pais");
    assert_eq!(l["oneToOne"], json!(true), "{m}");
    assert_eq!(l["optional"], json!(true));

    let ch = pg
        .add(json!({
            "id": "", "name": "ch", "driver": "clickhouse", "host": "127.0.0.1", "port": 58123,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": false
        }))
        .await;
    let m = pg
        .svc
        .call("erModel", json!({ "id": ch, "schema": "loja" }))
        .await
        .unwrap();
    assert!(!m["tables"].as_array().unwrap().is_empty());
    assert!(m["links"].as_array().unwrap().is_empty());
}

// ---------------------------------------------------------------- backup

async fn dump_text(db: &Db, options: Value) -> (Value, String) {
    let mut p = options;
    p["id"] = json!(db.id);
    let req: sonda_core::application::backup::DumpArg = serde_json::from_value(p).unwrap();
    let mut buf = Vec::new();
    let sum = db.svc.dump(&req, &mut buf).await.expect("dump");
    (
        serde_json::to_value(sum).unwrap(),
        String::from_utf8(buf).unwrap(),
    )
}

async fn load_all(db: &Db, script: &str) {
    let rs = db.run(script, no_schema()).await;
    assert!(!rs.is_empty());
    for r in &rs {
        assert!(
            r["error"].is_null(),
            "{}: {}",
            r["statement"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(300)
                .collect::<String>(),
            r["error"]
        );
    }
}

async fn count(db: &Db, table: &str) -> i64 {
    let r = db
        .rows(&format!("select count(*) from {table}"), no_schema())
        .await;
    text_of(&r[0][0]).parse().unwrap()
}

#[tokio::test]
async fn backup_loads_back_on_every_database() {
    if !enabled() {
        return;
    }
    // PostgreSQL: a whole schema into a new database, twice.
    let pg = Db::pg(55432, false).await;
    let (sum, script) = dump_text(&pg, json!({ "schema": "loja", "drop": true })).await;
    assert!(sum["rows"].as_u64().unwrap() > 1000, "{sum}");
    assert!(script.contains("PARTITION OF loja.eventos"), "partições");
    assert!(script.contains("CREATE SEQUENCE IF NOT EXISTS loja.numero_nota"));
    assert!(
        !script.contains("preco_com_imposto,"),
        "coluna gerada fica de fora"
    );
    pg.run("DROP DATABASE IF EXISTS sonda_restore", no_schema())
        .await;
    pg.rows("CREATE DATABASE sonda_restore", no_schema()).await;
    let copy = Db::open(json!({
        "id": "", "name": "pgc", "driver": "postgres", "host": "127.0.0.1", "port": 55432,
        "database": "sonda_restore", "user": "sonda", "password": "sonda", "savePassword": false,
        "sslMode": "disable", "readOnly": false
    }))
    .await;
    load_all(&copy, &script).await;
    load_all(&copy, &script).await;
    for t in [
        "loja.clientes",
        "loja.pedidos",
        "loja.itens_pedido",
        "loja.eventos",
        "loja.produtos",
    ] {
        assert_eq!(count(&pg, t).await, count(&copy, t).await, "{t}");
    }
    let a = pg
        .rows(
            "select sum(preco_com_imposto)::text, max(id) from loja.produtos",
            no_schema(),
        )
        .await;
    let b = copy
        .rows(
            "select sum(preco_com_imposto)::text, max(id) from loja.produtos",
            no_schema(),
        )
        .await;
    assert_eq!(a, b);
    // The counters carry on where they were.
    let next = copy
        .rows(
            "insert into loja.clientes (nome) values ('novo') returning id",
            no_schema(),
        )
        .await;
    let top = pg
        .rows("select max(id) from loja.clientes", no_schema())
        .await;
    assert!(
        text_of(&next[0][0]).parse::<i64>().unwrap() > text_of(&top[0][0]).parse::<i64>().unwrap()
    );
    let v = copy
        .rows("select count(*) from loja.vendas_por_dia", no_schema())
        .await;
    assert!(text_of(&v[0][0]).parse::<i64>().unwrap() > 0);
    copy.call("disconnect", json!({})).await;
    pg.run("DROP DATABASE IF EXISTS sonda_restore", no_schema())
        .await;

    // MySQL: into another database.
    let my = Db::mysql().await;
    let (_, script) = dump_text(&my, json!({ "schema": "loja", "drop": true })).await;
    assert!(!script.contains("DEFINER="), "sem DEFINER");
    // The app's user can't make databases; the container's root can.
    let root = Db::open(json!({
        "id": "", "name": "root", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
        "database": "", "user": "root", "password": "sonda", "savePassword": false,
        "sslMode": "disable", "readOnly": false
    }))
    .await;
    root.run("DROP DATABASE IF EXISTS loja_restore", no_schema())
        .await;
    root.rows("CREATE DATABASE loja_restore", no_schema()).await;
    root.rows("GRANT ALL ON loja_restore.* TO 'sonda'@'%'", no_schema())
        .await;
    // With binary logging on, MySQL wants this before others create triggers.
    root.rows(
        "SET GLOBAL log_bin_trust_function_creators = 1",
        no_schema(),
    )
    .await;
    let myc = Db::open(json!({
        "id": "", "name": "myc", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
        "database": "loja_restore", "user": "sonda", "password": "sonda", "savePassword": false,
        "sslMode": "disable", "readOnly": false
    }))
    .await;
    load_all(&myc, &script).await;
    load_all(&myc, &script).await;
    for t in ["clientes", "pedidos", "`tabela com espaço`"] {
        assert_eq!(
            count(&my, &format!("loja.{t}")).await,
            count(&myc, t).await,
            "{t}"
        );
    }
    let a = my
        .rows(
            "select sum(total), max(feito_em) from loja.pedidos",
            no_schema(),
        )
        .await;
    let b = myc
        .rows("select sum(total), max(feito_em) from pedidos", no_schema())
        .await;
    assert_eq!(a, b);
    root.run("DROP DATABASE IF EXISTS loja_restore", no_schema())
        .await;
    root.run("REVOKE ALL ON loja_restore.* FROM 'sonda'@'%'", no_schema())
        .await;

    // SQLite: from the fixture file into an empty one.
    let file = temp_dir().join("a.sqlite");
    std::fs::write(&file, b"").unwrap();
    let lite = Db::open(json!({
        "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
        "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
    }))
    .await;
    let fixture = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../dev/fixtures/sqlite.sql"
    ))
    .unwrap();
    load_all(&lite, &fixture).await;
    let (_, script) = dump_text(&lite, json!({ "schema": "main" })).await;
    let file2 = temp_dir().join("b.sqlite");
    std::fs::write(&file2, b"").unwrap();
    let lite2 = Db::open(json!({
        "id": "", "name": "lite2", "driver": "sqlite", "host": "", "database": "", "user": "",
        "savePassword": false, "file": file2.to_string_lossy(), "readOnly": false
    }))
    .await;
    load_all(&lite2, &script).await;
    for t in ["clientes", "pedidos", "\"tabela [estranha]\""] {
        assert_eq!(count(&lite, t).await, count(&lite2, t).await, "{t}");
    }
    let tr = lite2
        .rows(
            "select count(*) from sqlite_master where type = 'trigger'",
            no_schema(),
        )
        .await;
    assert_eq!(text_of(&tr[0][0]), "1");

    // ClickHouse: tables only, renamed into another database.
    let ch = Db::clickhouse(false).await;
    let (_, script) = dump_text(
        &ch,
        json!({ "schema": "loja", "tables": ["clientes", "pedidos", "numeros"], "code": false }),
    )
    .await;
    let script = script
        .replace("`loja`.", "`loja_restore`.")
        .replace(" loja.", " loja_restore.")
        .replace("IF NOT EXISTS `loja`;", "IF NOT EXISTS `loja_restore`;");
    ch.run("DROP DATABASE IF EXISTS loja_restore", no_schema())
        .await;
    load_all(&ch, &script).await;
    for t in ["clientes", "pedidos", "numeros"] {
        assert_eq!(
            count(&ch, &format!("loja.{t}")).await,
            count(&ch, &format!("loja_restore.{t}")).await,
            "{t}"
        );
    }
    let q = "select sum(cityHash64(toString(tuple(*)))) from {}.pedidos";
    let a = ch.rows(&q.replace("{}", "loja"), no_schema()).await;
    let b = ch.rows(&q.replace("{}", "loja_restore"), no_schema()).await;
    assert_eq!(a, b, "os valores voltam iguais");
    ch.run("DROP DATABASE IF EXISTS loja_restore", no_schema())
        .await;
}

// ---------------------------------------------------------------- administration

fn privs_of(list: &Value, object: &str) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .filter(|p| p["object"].as_str() == Some(object))
        .flat_map(|p| {
            p["privileges"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_string())
        })
        .collect()
}

async fn user_cycle(db: &Db, host: Option<&str>, table_scope: &str, object: &str) {
    let change = |c: Value| json!({ "change": c, "dryRun": false });
    let _ = db
        .svc
        .call("changeUser", json!({ "id": db.id, "change": { "action": "drop", "name": "sonda_leitor", "host": host } }))
        .await;
    let made = db
        .call("changeUser", change(json!({ "action": "create", "name": "sonda_leitor", "host": host, "password": "s3cr'eto" })))
        .await;
    assert_eq!(made["done"], json!(true), "{made}");
    assert!(
        made["statements"].to_string().contains("••••••"),
        "a senha não aparece"
    );
    let list = db.call("users", json!({})).await;
    assert!(
        list["users"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["name"] == "sonda_leitor"),
        "{list}"
    );
    db.call(
        "changeUser",
        change(
            json!({ "action": "grant", "name": "sonda_leitor", "host": host,
            "privileges": ["SELECT"], "scope": table_scope, "object": object }),
        ),
    )
    .await;
    let p = db
        .call(
            "userPrivileges",
            json!({ "name": "sonda_leitor", "host": host }),
        )
        .await;
    assert!(privs_of(&p, object).iter().any(|x| x == "SELECT"), "{p}");
    db.call(
        "changeUser",
        change(
            json!({ "action": "grant", "name": "sonda_leitor", "host": host, "revoke": true,
            "privileges": ["SELECT"], "scope": table_scope, "object": object }),
        ),
    )
    .await;
    let p = db
        .call(
            "userPrivileges",
            json!({ "name": "sonda_leitor", "host": host }),
        )
        .await;
    assert!(!privs_of(&p, object).iter().any(|x| x == "SELECT"), "{p}");
    db.call("changeUser", change(json!({ "action": "password", "name": "sonda_leitor", "host": host, "password": "outra" })))
        .await;
    db.call(
        "changeUser",
        change(json!({ "action": "drop", "name": "sonda_leitor", "host": host })),
    )
    .await;
    let list = db.call("users", json!({})).await;
    assert!(!list["users"]
        .as_array()
        .unwrap()
        .iter()
        .any(|u| u["name"] == "sonda_leitor"));
}

#[tokio::test]
async fn users_permissions_and_server_panel() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let s = pg.call("serverStats", json!({})).await;
    assert!(s["version"].as_str().unwrap().contains("PostgreSQL"));
    assert!(s["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["key"] == "cache_hit"));
    user_cycle(&pg, None, "table", "loja.clientes").await;

    let ch = Db::clickhouse(false).await;
    let s = ch.call("serverStats", json!({})).await;
    assert!(
        s["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["key"] == "memory"),
        "{s}"
    );
    user_cycle(&ch, None, "table", "loja.clientes").await;

    let root = Db::open(json!({
        "id": "", "name": "root", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
        "database": "loja", "user": "root", "password": "sonda", "savePassword": false,
        "sslMode": "disable", "readOnly": false
    }))
    .await;
    let list = root.call("users", json!({})).await;
    assert_eq!(list["limited"], json!(false), "{list}");
    user_cycle(&root, Some("%"), "table", "loja.clientes").await;

    // A read-only connection previews but refuses.
    let ro = Db::pg(55432, true).await;
    let r = ro
        .svc
        .call(
            "changeUser",
            json!({ "id": ro.id, "change": { "action": "drop", "name": "x" } }),
        )
        .await;
    assert!(r.is_err());
    let r = ro
        .svc
        .call(
            "changeUser",
            json!({ "id": ro.id, "change": { "action": "drop", "name": "x" }, "dryRun": true }),
        )
        .await
        .unwrap();
    assert_eq!(r["done"], json!(false));
}

#[tokio::test]
async fn an_empty_answer_still_has_its_columns() {
    let file = temp_dir().join("vazio.sqlite");
    std::fs::write(&file, b"").unwrap();
    let lite = Db::open(json!({
        "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
        "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
    }))
    .await;
    let mut dbs = vec![("sqlite", lite)];
    if enabled() {
        dbs.push(("postgres", Db::pg(55432, false).await));
        dbs.push(("mysql", Db::mysql().await));
        dbs.push(("clickhouse", Db::clickhouse(false).await));
    }
    for (name, db) in &dbs {
        let rs = db
            .run("select 1 as a, 'x' as b where 1 = 0", no_schema())
            .await;
        let r = &rs[0];
        assert!(r["error"].is_null(), "{name}: {}", r["error"]);
        assert_eq!(r["isQuery"], json!(true), "{name}");
        let names: Vec<&str> = r["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["a", "b"], "{name}");
        assert!(r["rows"].as_array().unwrap().is_empty());
    }
    // A change with no rows back stays a change.
    let lite = &dbs[0].1;
    lite.run("create table t (id integer primary key)", no_schema())
        .await;
    let r = &lite.run("delete from t where 1 = 0", no_schema()).await[0];
    assert_eq!(r["isQuery"], json!(false));
    assert_eq!(r["rowsAffected"], json!(0));
    let r = &lite
        .run("delete from t where 1 = 0 returning id", no_schema())
        .await[0];
    assert_eq!(r["isQuery"], json!(true));
    assert_eq!(r["columns"][0]["name"], json!("id"));
}

// ------------------------------------------------------------------ search

async fn search_text(db: &Db, schema: &str, table: &str, text: &str) -> Value {
    db.call(
        "searchTable",
        json!({ "schema": schema, "table": table, "text": text }),
    )
    .await
}

#[tokio::test]
async fn search_finds_names_and_text_on_every_database() {
    if !enabled() {
        return;
    }
    let rows = "(1, 'Ação Especial', 42, '{\"k\":\"agulha\"}'), (2, 'desconto 50%_off', 7, '{}'), (3, 'desconto 50 ab', 8, '{}')";
    // PostgreSQL, in its own schema.
    let pg = Db::pg(55432, false).await;
    pg.run("drop schema if exists busca_t cascade", no_schema())
        .await;
    for sql in [
        "create schema busca_t".to_string(),
        "create table busca_t.notas_busca (id int primary key, texto text, valor numeric, extra jsonb)".into(),
        format!("insert into busca_t.notas_busca values {rows}"),
    ] {
        let r = pg.run(&sql, no_schema()).await;
        assert!(r[0]["error"].is_null(), "{sql}: {}", r[0]["error"]);
    }
    let names = pg.call("searchNames", json!({ "text": "notas_bus" })).await;
    let hits = names["hits"].as_array().unwrap();
    assert!(
        hits.iter().any(|h| h["schema"] == "busca_t"
            && h["name"] == "notas_busca"
            && h["column"].is_null()),
        "{names}"
    );
    let names = pg
        .call(
            "searchNames",
            json!({ "text": "TEXT*", "schemas": ["busca_t"] }),
        )
        .await;
    assert_eq!(names["hits"][0]["column"], json!("texto"), "{names}");
    let h = search_text(&pg, "busca_t", "notas_busca", "especial").await;
    assert_eq!(h["count"], json!(1), "{h}");
    assert_eq!(h["columns"], json!(["texto", "extra"]));
    assert_eq!(
        search_text(&pg, "busca_t", "notas_busca", "50%_").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&pg, "busca_t", "notas_busca", "AGULHA").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&pg, "busca_t", "notas_busca", "42").await["count"],
        json!(1)
    );
    // The filter opens the table on the same rows.
    let f = search_text(&pg, "busca_t", "notas_busca", "desconto").await;
    let got = pg
        .rows(
            &format!(
                "select id from busca_t.notas_busca where {} order by id",
                f["filter"].as_str().unwrap()
            ),
            no_schema(),
        )
        .await;
    assert_eq!(got, vec![vec![json!(2)], vec![json!(3)]]);
    pg.run("drop schema busca_t cascade", no_schema()).await;

    // MySQL.
    let my = Db::mysql().await;
    my.run("drop table if exists notas_busca", no_schema())
        .await;
    my.run("create table notas_busca (id int primary key, texto varchar(60), valor decimal(10,2), extra json)", no_schema()).await;
    let r = my
        .run(
            &format!("insert into notas_busca values {rows}"),
            no_schema(),
        )
        .await;
    assert!(r[0]["error"].is_null(), "{}", r[0]["error"]);
    // The default collation ignores accents, so "acao" finds "Ação".
    assert_eq!(
        search_text(&my, "loja", "notas_busca", "acao").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&my, "loja", "notas_busca", "ESPECIAL").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&my, "loja", "notas_busca", "50%_").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&my, "loja", "notas_busca", "agulha").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&my, "loja", "notas_busca", "42").await["count"],
        json!(1)
    );
    let names = my
        .call("searchNames", json!({ "text": "notas_busca" }))
        .await;
    assert!(
        names["hits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["name"] == "notas_busca"),
        "{names}"
    );
    my.run("drop table notas_busca", no_schema()).await;

    // ClickHouse.
    let ch = Db::clickhouse(false).await;
    ch.run("drop table if exists loja.notas_busca", no_schema())
        .await;
    ch.run("create table loja.notas_busca (id UInt32, texto LowCardinality(String), tags Array(String), valor Float64) engine = MergeTree order by id", no_schema()).await;
    ch.run("insert into loja.notas_busca values (1, 'Ação Especial', ['agulha'], 42), (2, 'desconto 50%_off', [], 7)", no_schema()).await;
    assert_eq!(
        search_text(&ch, "loja", "notas_busca", "especial").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&ch, "loja", "notas_busca", "agulha").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&ch, "loja", "notas_busca", "50%_").await["count"],
        json!(1)
    );
    assert_eq!(
        search_text(&ch, "loja", "notas_busca", "42").await["count"],
        json!(1)
    );
    let none = search_text(&ch, "loja", "notas_busca", "zzz").await;
    assert_eq!(none["count"], json!(0));
    assert!(none["error"].is_null(), "{none}");
    ch.run("drop table loja.notas_busca", no_schema()).await;
}

#[tokio::test]
async fn the_tree_lists_triggers_events_and_extensions() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    pg.run("drop schema if exists arvore_t cascade", no_schema())
        .await;
    for sql in [
        "create schema arvore_t",
        "create table arvore_t.t (id int primary key, n int)",
        "create function arvore_t.f() returns trigger language plpgsql as $$ begin new.n := 1; return new; end $$",
        "create trigger tr_t before insert or update on arvore_t.t for each row execute function arvore_t.f()",
        "create extension if not exists pg_trgm with schema arvore_t",
    ] {
        let r = pg.run(sql, no_schema()).await;
        assert!(r[0]["error"].is_null(), "{sql}: {}", r[0]["error"]);
    }
    let objs = pg.call("objects", json!({ "schema": "arvore_t" })).await;
    let find = |kind: &str, name: &str| {
        objs.as_array()
            .unwrap()
            .iter()
            .find(|o| o["kind"] == kind && o["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("{kind} {name} em {objs}"))
    };
    assert_eq!(
        find("trigger", "tr_t")["detail"],
        json!("BEFORE INSERT OR UPDATE ON t")
    );
    assert!(find("extension", "pg_trgm")["detail"].is_string());
    let d = pg
        .call("table", json!({ "schema": "arvore_t", "name": "tr_t" }))
        .await;
    assert_eq!(d["kind"], json!("trigger"));
    assert!(
        d["ddl"]
            .as_str()
            .unwrap()
            .starts_with("CREATE TRIGGER tr_t BEFORE INSERT OR UPDATE ON arvore_t.t"),
        "{d}"
    );
    let d = pg
        .call("table", json!({ "schema": "arvore_t", "name": "pg_trgm" }))
        .await;
    assert_eq!(d["kind"], json!("extension"));
    assert!(
        d["ddl"]
            .as_str()
            .unwrap()
            .contains("CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA arvore_t"),
        "{d}"
    );
    // The backup writes the trigger once.
    let (_, script) = dump_text(&pg, json!({ "schema": "arvore_t" })).await;
    assert_eq!(script.matches("CREATE TRIGGER").count(), 1, "{script}");
    pg.run("drop schema arvore_t cascade", no_schema()).await;

    let my = Db::mysql().await;
    my.run("drop event if exists ev_arvore", no_schema()).await;
    let r = my
        .run("create event ev_arvore on schedule every 1 day disable comment 'limpeza' do delete from pedidos where 1 = 0", no_schema())
        .await;
    assert!(r[0]["error"].is_null(), "{}", r[0]["error"]);
    let objs = my.call("objects", json!({ "schema": "loja" })).await;
    let ev = objs
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["kind"] == "event")
        .cloned()
        .unwrap_or_else(|| panic!("{objs}"));
    assert_eq!(ev["name"], json!("ev_arvore"));
    assert_eq!(ev["detail"], json!("a cada 1 dia, desligado"));
    assert_eq!(ev["comment"], json!("limpeza"));
    let d = my
        .call("table", json!({ "schema": "loja", "name": "ev_arvore" }))
        .await;
    assert_eq!(d["kind"], json!("event"));
    assert!(
        d["ddl"].as_str().unwrap().contains("EVENT `ev_arvore`"),
        "{d}"
    );
    my.run("drop event ev_arvore", no_schema()).await;
}

// ---------------------------------------------------------------- tasks

#[tokio::test]
async fn saved_tasks_export_back_up_and_copy() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    // The copy goes to SQLite, in a file of its own.
    let lite_file = temp_dir().join("destino.db");
    std::fs::File::create(&lite_file).unwrap();
    let lite = pg
        .svc
        .call(
            "saveConnection",
            json!({ "id": "", "name": "lite", "driver": "sqlite", "file": lite_file, "savePassword": false }),
        )
        .await
        .unwrap();
    let lite_id = lite["id"].as_str().unwrap().to_string();
    pg.svc
        .call("connect", json!({ "id": lite_id }))
        .await
        .unwrap();

    let out = temp_dir().join("saidas");
    let save = |body: Value| {
        let svc = &pg.svc;
        async move { svc.call("saveTask", body).await.unwrap() }
    };
    let export = save(json!({
        "id": "", "name": "Clientes", "folder": out, "fileName": "clientes-{data}_{hora}.csv",
        "job": { "export": { "id": pg.id, "sql": "select id, nome from loja.clientes order by id limit 5", "format": "csv" } }
    }))
    .await;
    let backup = save(json!({
        "id": "", "name": "Backup", "folder": out, "fileName": "loja-{data}.sql",
        "job": { "backup": { "id": pg.id, "schema": "loja", "tables": ["produtos"], "code": false } }
    }))
    .await;
    let copy = save(json!({
        "id": "", "name": "Copiar produtos",
        "job": { "copy": { "sourceId": pg.id, "sourceSchema": "loja", "tables": ["produtos"], "targetId": lite_id, "targetSchema": "main", "mode": "create" } }
    }))
    .await;

    let run = |id: Value| {
        let svc = &pg.svc;
        async move {
            svc.call("runTask", json!({ "id": id, "stamp": "2026-12-18 21-30" }))
                .await
                .unwrap()
        }
    };
    let r = run(export["id"].clone()).await;
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(r["message"], json!("5 linhas exportadas"));
    let file = out.join("clientes-2026-12-18_21-30.csv");
    assert_eq!(r["file"], json!(file.display().to_string()));
    let csv = std::fs::read_to_string(&file).unwrap();
    assert!(csv.starts_with("id,nome"), "{csv}");
    assert_eq!(csv.lines().count(), 6);

    let r = run(backup["id"].clone()).await;
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(r["message"], json!("1 tabela e 300 linhas"));
    let sql = std::fs::read_to_string(out.join("loja-2026-12-18.sql")).unwrap();
    assert!(sql.contains("CREATE TABLE") && sql.contains("INSERT INTO"));

    let r = run(copy["id"].clone()).await;
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(r["message"], json!("1 tabela e 300 linhas copiadas"));
    // A second run fails (the table exists) and says why; both stay in the history.
    let r = run(copy["id"].clone()).await;
    assert_eq!(r["ok"], json!(false), "{r}");
    assert!(r["message"].as_str().unwrap().contains("produtos"), "{r}");
    let list = pg.svc.call("listTasks", json!({})).await.unwrap();
    let saved = list
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == copy["id"])
        .unwrap();
    assert_eq!(saved["runs"].as_array().unwrap().len(), 2);
    assert_eq!(saved["runs"][0]["ok"], json!(false), "newest first");

    // Removing the target connection removes the copy task.
    pg.svc
        .call("deleteConnection", json!({ "id": lite_id }))
        .await
        .unwrap();
    let list = pg.svc.call("listTasks", json!({})).await.unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
}

// ---------------------------------------------------------------- json, excel, parquet

/// Imports CSV text made from a JSON or Excel file, with the options the
/// import dialog uses for those.
async fn import_converted(db: &Db, id: &str, schema: &str, table: &str, csv: &str) -> Value {
    db.exec(id, &format!("DROP TABLE IF EXISTS {schema}.{table}"))
        .await;
    let opts = json!({ "delimiter": ",", "header": true, "nullText": "\\N" });
    let pv = db
        .svc
        .call(
            "csvPreview",
            json!({ "id": id, "text": csv, "options": opts }),
        )
        .await
        .unwrap();
    let columns: Vec<Value> = pv["columns"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, c)| json!({ "source": i, "target": c["name"], "sqlType": c["sqlType"] }))
        .collect();
    let r = db
        .svc
        .call(
            "importCsv",
            json!({ "id": id, "schema": schema, "table": table, "text": csv, "options": opts, "columns": columns, "create": true }),
        )
        .await
        .unwrap();
    assert!(r["error"].is_null(), "{table}: {}", r["error"]);
    pv
}

#[tokio::test]
async fn json_and_excel_import_and_parquet_export() {
    use base64::Engine;
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let sql = "SELECT id, nome, email, nascimento, ativo, preferencias FROM loja.clientes WHERE id <= 40 ORDER BY id";

    // Excel made by the export comes back in through the import.
    let req: sonda_core::domain::export::ExportArg =
        serde_json::from_value(json!({ "id": pg.id, "sql": sql, "format": "xlsx" })).unwrap();
    let mut xlsx = Vec::new();
    assert_eq!(pg.svc.export(&req, &mut xlsx).await.unwrap(), 40);
    let conv = pg
        .svc
        .call(
            "convertImport",
            json!({ "format": "excel", "base64": base64::engine::general_purpose::STANDARD.encode(&xlsx) }),
        )
        .await
        .unwrap();
    assert_eq!(conv["rows"], 40);
    let pv = import_converted(
        &pg,
        &pg.id,
        "loja",
        "de_excel",
        conv["csv"].as_str().unwrap(),
    )
    .await;
    let guessed: Vec<&str> = pv["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["guessed"].as_str().unwrap())
        .collect();
    assert_eq!(guessed[0], "integer", "{guessed:?}");
    assert_eq!(pg.count(&pg.id, "loja.de_excel").await, 40);
    let row = pg
        .first(&pg.id, "SELECT nome, email FROM loja.de_excel WHERE id = 2")
        .await;
    let orig = pg
        .first(&pg.id, "SELECT nome, email FROM loja.clientes WHERE id = 2")
        .await;
    assert_eq!(row, orig);

    // JSON made by the export, into MySQL.
    let (_, json_text) = pg.export(sql, None, "json").await.unwrap();
    let conv = pg
        .svc
        .call(
            "convertImport",
            json!({ "format": "json", "text": json_text }),
        )
        .await
        .unwrap();
    assert_eq!(conv["rows"], 40);
    let my = pg
        .add(json!({
            "id": "", "name": "my", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
            "database": "loja", "user": "sonda", "password": "sonda", "savePassword": false,
            "sslMode": "disable", "readOnly": false
        }))
        .await;
    import_converted(&pg, &my, "loja", "de_json", conv["csv"].as_str().unwrap()).await;
    assert_eq!(pg.count(&my, "loja.de_json").await, 40);
    let prefs = pg
        .first(&my, "SELECT preferencias FROM loja.de_json WHERE id = 1")
        .await;
    assert!(
        text_of(&prefs[0]).contains("tema"),
        "nested JSON kept as text: {prefs:?}"
    );

    // Parquet keeps types: integers, dates, booleans, and decimals as text.
    let req: sonda_core::domain::export::ExportArg = serde_json::from_value(json!({
        "id": pg.id,
        "sql": "SELECT id, nascimento, ativo, (id * 1.25)::numeric(10,2) AS valor, preferencias FROM loja.clientes WHERE id <= 1000 ORDER BY id",
        "format": "parquet"
    }))
    .unwrap();
    let path = temp_dir().join("clientes.parquet");
    let n = pg
        .svc
        .export(
            &req,
            std::io::BufWriter::new(std::fs::File::create(&path).unwrap()),
        )
        .await
        .unwrap();
    assert_eq!(n, 1000);
    use parquet::file::reader::{FileReader, SerializedFileReader};
    let r = SerializedFileReader::new(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(r.metadata().file_metadata().num_rows(), 1000);
    let first = r
        .get_row_iter(None)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .to_string();
    assert!(first.starts_with("{id: 1, nascimento: "), "{first}");
    assert!(first.contains("valor: \"1.25\""), "{first}");

    pg.exec(&pg.id, "DROP TABLE loja.de_excel").await;
    pg.exec(&my, "DROP TABLE loja.de_json").await;
}

// ---------------------------------------------------------------- compare

#[tokio::test]
async fn compare_schemas_and_rows() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let id = pg.id.clone();
    for sql in [
        "DROP SCHEMA IF EXISTS cmp_a CASCADE",
        "DROP SCHEMA IF EXISTS cmp_b CASCADE",
        "CREATE SCHEMA cmp_a",
        "CREATE SCHEMA cmp_b",
        "CREATE TABLE cmp_a.cat (id int PRIMARY KEY, nome text NOT NULL)",
        "CREATE TABLE cmp_a.prod (id int PRIMARY KEY, nome varchar(40), preco numeric(10,2), cat_id int REFERENCES cmp_a.cat(id), novo text)",
        "CREATE INDEX prod_nome ON cmp_a.prod (nome)",
        "CREATE TABLE cmp_a.so_na_origem (id int PRIMARY KEY)",
        "CREATE TABLE cmp_b.cat (id int PRIMARY KEY, nome text NOT NULL)",
        "CREATE TABLE cmp_b.prod (id int PRIMARY KEY, nome varchar(20), preco numeric(10,2), cat_id int, velho text)",
        "CREATE TABLE cmp_b.so_no_destino (id int PRIMARY KEY)",
        "INSERT INTO cmp_a.cat VALUES (1, 'a'), (2, 'b')",
        "INSERT INTO cmp_b.cat VALUES (1, 'a'), (2, 'B'), (3, 'c')",
        "INSERT INTO cmp_a.prod (id, nome, preco, cat_id) SELECT g, 'p' || g, g * 1.5, 1 FROM generate_series(1, 100) g",
        "INSERT INTO cmp_b.prod (id, nome, preco, cat_id) SELECT g, 'p' || g, g * 1.5, 1 FROM generate_series(2, 101) g",
        "UPDATE cmp_b.prod SET preco = 0 WHERE id IN (10, 20)",
    ] {
        pg.exec(&id, sql).await;
    }
    let arg = |extra: Value| {
        let mut a = json!({ "sourceId": id, "sourceSchema": "cmp_a", "targetId": id, "targetSchema": "cmp_b" });
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    let diff = pg.svc.call("compareSchemas", arg(json!({}))).await.unwrap();
    let status = |name: &str| {
        diff["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(status("cat")["status"], "same");
    assert_eq!(status("so_na_origem")["status"], "onlySource");
    assert_eq!(status("so_no_destino")["status"], "onlyTarget");
    let prod = status("prod");
    assert_eq!(prod["status"], "changed");
    let changes: Vec<&str> = prod["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    assert!(
        changes.contains(&"coluna novo (text) falta no destino"),
        "{changes:?}"
    );
    assert!(
        changes.contains(&"coluna velho só existe no destino"),
        "{changes:?}"
    );
    assert!(
        changes.iter().any(|c| c.starts_with("coluna nome: tipo")),
        "{changes:?}"
    );
    assert!(
        changes.iter().any(|c| c.starts_with("índice nome")),
        "{changes:?}"
    );
    assert!(
        changes.iter().any(|c| c.starts_with("chave estrangeira")),
        "{changes:?}"
    );
    // Running the script makes the target match.
    let script: Vec<String> = diff["tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["status"] != "onlyTarget")
        .flat_map(|t| {
            t["statements"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
        })
        .collect();
    assert!(
        script.iter().any(|s| s.contains("REFERENCES cmp_b.cat")),
        "{script:?}"
    );
    for s in &script {
        pg.exec(&id, s).await;
    }
    let again = pg.svc.call("compareSchemas", arg(json!({}))).await.unwrap();
    let left: Vec<String> = again["tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["status"] != "same" && t["status"] != "onlyTarget")
        .map(|t| format!("{}: {}", t["name"], t["changes"]))
        .collect();
    assert!(left.is_empty(), "{left:?}");

    // Rows: one missing, one extra, two changed; the script fixes them.
    let d = pg
        .svc
        .call("compareData", arg(json!({ "table": "prod" })))
        .await
        .unwrap();
    assert_eq!(
        (d["sourceRows"].as_u64(), d["targetRows"].as_u64()),
        (Some(100), Some(100))
    );
    assert_eq!(d["onlySource"], 1);
    assert_eq!(d["onlyTarget"], 1);
    assert_eq!(d["changed"], 2);
    assert_eq!(d["same"], 97);
    let changed = d["samples"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["status"] == "changed")
        .unwrap();
    assert_eq!(changed["columns"], json!(["preco"]));
    let script = d["script"].as_str().unwrap();
    assert!(
        script.contains("DELETE FROM cmp_b.prod WHERE id = 101"),
        "{script}"
    );
    let r = pg.run(script, json!({ "schema": "cmp_b" })).await;
    assert!(r.iter().all(|x| x["error"].is_null()), "{r:?}");
    let d = pg
        .svc
        .call("compareData", arg(json!({ "table": "prod" })))
        .await
        .unwrap();
    assert_eq!(
        (
            d["onlySource"].as_u64(),
            d["onlyTarget"].as_u64(),
            d["changed"].as_u64()
        ),
        (Some(0), Some(0), Some(0))
    );
    assert!(d["script"].is_null());
    // A filter compares part of the table; text compares exactly.
    let d = pg
        .svc
        .call(
            "compareData",
            arg(json!({ "table": "cat", "filter": "id <= 2" })),
        )
        .await
        .unwrap();
    assert_eq!(d["changed"], 1, "'b' and 'B' differ");
    assert_eq!(d["onlyTarget"], 0);

    pg.exec(&id, "DROP SCHEMA cmp_a CASCADE").await;
    pg.exec(&id, "DROP SCHEMA cmp_b CASCADE").await;
}

#[tokio::test]
async fn debugger_explains_what_the_server_lacks() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let id = pg.id.clone();
    for sql in [
        "DROP SCHEMA IF EXISTS dbg_t CASCADE",
        "CREATE SCHEMA dbg_t",
        "CREATE FUNCTION dbg_t.dobro(x int) RETURNS int LANGUAGE plpgsql AS $$ BEGIN RETURN x * 2; END $$",
        "CREATE FUNCTION dbg_t.dobro(x text) RETURNS text LANGUAGE plpgsql AS $$ BEGIN RETURN x || x; END $$",
        "CREATE FUNCTION dbg_t.em_sql(x int) RETURNS int LANGUAGE sql AS 'SELECT x'",
    ] {
        pg.exec(&id, sql).await;
    }
    // The test servers have no pldebugger: the screen says what is missing.
    let s = pg
        .svc
        .call("debugSupport", json!({ "id": id }))
        .await
        .unwrap();
    assert_eq!(s["ok"], false);
    let missing = s["missing"].as_array().unwrap();
    assert!(
        missing
            .iter()
            .any(|m| m.as_str().unwrap().contains("plugin_debugger")),
        "{s}"
    );

    // Only PL/pgSQL functions are targets, one per overload.
    let t = pg
        .svc
        .call(
            "debugTargets",
            json!({ "id": id, "schema": "dbg_t", "name": "dobro" }),
        )
        .await
        .unwrap();
    let t = t.as_array().unwrap();
    assert_eq!(t.len(), 2, "{t:?}");
    assert!(t
        .iter()
        .all(|x| x["args"][0]["name"] == "x" && x["procedure"] == false));
    let sql = pg
        .svc
        .call(
            "debugTargets",
            json!({ "id": id, "schema": "dbg_t", "name": "em_sql" }),
        )
        .await
        .unwrap();
    assert_eq!(sql.as_array().unwrap().len(), 0);

    // Starting says the same thing in words, instead of a server error.
    let err = pg
        .svc
        .call("debugStart", json!({ "id": id, "schema": "dbg_t", "name": "dobro", "oid": t[0]["oid"], "values": ["21"] }))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("plugin_debugger"), "{err}");

    pg.exec(&id, "DROP SCHEMA dbg_t CASCADE").await;
}

/// Needs a PostgreSQL with pldebugger on port 55434 (see the README).
#[tokio::test]
async fn debugger_steps_through_a_real_function() {
    if std::env::var("SONDA_TEST_DEBUGGER").is_err() {
        return;
    }
    let pg = Db::pg(55434, false).await;
    let id = pg.id.clone();
    for sql in [
        "CREATE EXTENSION IF NOT EXISTS pldbgapi",
        "DROP SCHEMA IF EXISTS dbg_r CASCADE",
        "CREATE SCHEMA dbg_r",
        "CREATE TABLE dbg_r.log (n int)",
        "CREATE FUNCTION dbg_r.dobro(x int) RETURNS int LANGUAGE plpgsql AS $$ BEGIN RETURN x * 2; END $$",
        "CREATE FUNCTION dbg_r.soma(n int) RETURNS int LANGUAGE plpgsql AS $$
DECLARE
  t int := 0;
BEGIN
  FOR i IN 1..n LOOP
    t := t + i;
  END LOOP;
  t := t + dbg_r.dobro(n);
  INSERT INTO dbg_r.log VALUES (t);
  RETURN t;
END $$",
        "CREATE FUNCTION dbg_r.falha() RETURNS int LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'quebrou aqui'; END $$",
    ] {
        pg.exec(&id, sql).await;
    }
    let s = pg
        .svc
        .call("debugSupport", json!({ "id": id }))
        .await
        .unwrap();
    assert_eq!(s["ok"], true, "{s}");
    let oid = |name: &'static str| {
        let svc = &pg.svc;
        let id = id.clone();
        async move {
            let t = svc
                .call(
                    "debugTargets",
                    json!({ "id": id, "schema": "dbg_r", "name": name }),
                )
                .await
                .unwrap();
            t[0]["oid"].clone()
        }
    };
    let var = |st: &Value, name: &str| -> Value {
        st["variables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .map(|v| v["value"].clone())
            .unwrap_or(Value::Null)
    };
    let step = |d: &Value, how: &str| {
        pg.svc
            .call("debugStep", json!({ "debugId": d, "step": how }))
    };

    // Stops on the first statement, with the arguments filled in.
    let soma = oid("soma").await;
    let st = pg
        .svc
        .call(
            "debugStart",
            json!({ "id": id, "schema": "dbg_r", "name": "soma", "oid": soma, "values": ["3"] }),
        )
        .await
        .unwrap();
    let d = st["debugId"].clone();
    assert_eq!(st["finished"], false);
    assert_eq!(st["line"], 5, "{st}");
    assert_eq!(var(&st, "n"), "3");

    // A breakpoint after the loop, a changed value, a step into the nested call.
    let bps = pg
        .svc
        .call(
            "debugBreakpoint",
            json!({ "debugId": d, "line": 8, "on": true }),
        )
        .await
        .unwrap();
    assert_eq!(bps, json!([8]));
    let st = step(&d, "continue").await.unwrap();
    assert_eq!(st["line"], 8, "{st}");
    assert_eq!(var(&st, "t"), "6");
    let st = pg
        .svc
        .call(
            "debugSetValue",
            json!({ "debugId": d, "name": "t", "value": "100" }),
        )
        .await
        .unwrap();
    assert_eq!(var(&st, "t"), "100");
    let st = step(&d, "into").await.unwrap();
    assert_eq!(st["stack"].as_array().unwrap().len(), 2, "{st}");
    assert!(st["stack"][0]["name"].as_str().unwrap().contains("dobro"));
    assert!(st["source"].as_str().unwrap().contains("x * 2"));
    let st = step(&d, "continue").await.unwrap();
    assert_eq!(st["finished"], true, "{st}");
    assert_eq!(st["rows"][0][0].to_string().trim_matches('"'), "106");
    // Without "keep", the insert is undone.
    assert_eq!(pg.count(&id, "dbg_r.log").await, 0);

    // With "keep", it stays.
    let st = pg.svc.call("debugStart", json!({ "id": id, "schema": "dbg_r", "name": "soma", "oid": soma, "values": ["2"], "keep": true })).await.unwrap();
    let st = step(&st["debugId"], "continue").await.unwrap();
    assert_eq!(st["finished"], true);
    assert_eq!(pg.count(&id, "dbg_r.log").await, 1);

    // Stopping midway undoes the run and frees the session.
    let st = pg.svc.call("debugStart", json!({ "id": id, "schema": "dbg_r", "name": "soma", "oid": soma, "values": ["2"], "keep": true })).await.unwrap();
    pg.svc
        .call("debugStop", json!({ "debugId": st["debugId"] }))
        .await
        .unwrap();
    assert_eq!(pg.count(&id, "dbg_r.log").await, 1);
    assert!(step(&st["debugId"], "over").await.is_err());

    // An error ends the run with the server's own words.
    let falha = oid("falha").await;
    let st = pg
        .svc
        .call(
            "debugStart",
            json!({ "id": id, "schema": "dbg_r", "name": "falha", "oid": falha, "values": [] }),
        )
        .await
        .unwrap();
    let st = if st["finished"] == true {
        st
    } else {
        step(&st["debugId"], "continue").await.unwrap()
    };
    assert_eq!(st["finished"], true);
    assert_eq!(st["error"], "quebrou aqui", "{st}");

    pg.exec(&id, "DROP SCHEMA dbg_r CASCADE").await;
}

/// The assistant's database server only reads, even through a function that writes.
#[tokio::test]
async fn assistant_database_server_only_reads() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let id = pg.id.clone();
    for sql in [
        "DROP SCHEMA IF EXISTS mcp_teste CASCADE",
        "CREATE SCHEMA mcp_teste",
        "CREATE TABLE mcp_teste.rascunho (n int)",
        "INSERT INTO mcp_teste.rascunho VALUES (1), (2), (3)",
        "CREATE FUNCTION mcp_teste.apaga() RETURNS int LANGUAGE sql AS 'DELETE FROM mcp_teste.rascunho RETURNING 1'",
    ] {
        pg.exec(&id, sql).await;
    }
    let mut mcp = sonda_core::mcp::McpDb::new(
        pg.svc.store_path().to_path_buf(),
        false,
        id.clone(),
        Some("sonda".into()),
    );
    let call = |n: i64, name: &str, args: Value| json!({ "jsonrpc": "2.0", "id": n, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let init = mcp.handle(&json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } })).await.unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "sonda");
    let tools = mcp
        .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await
        .unwrap();
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 4);
    assert!(mcp
        .handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await
        .is_none());

    let r = mcp
        .handle(&call(
            2,
            "run_query",
            json!({ "sql": "select sum(n) as total from mcp_teste.rascunho" }),
        ))
        .await
        .unwrap();
    assert!(r["result"]["isError"].is_null(), "{r}");
    assert!(r["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains('6'));

    // Refused before reaching the server.
    let r = mcp
        .handle(&call(
            3,
            "run_query",
            json!({ "sql": "delete from mcp_teste.rascunho" }),
        ))
        .await
        .unwrap();
    assert_eq!(r["result"]["isError"], true);
    let r = mcp
        .handle(&call(
            4,
            "run_query",
            json!({ "sql": "select 1; delete from mcp_teste.rascunho" }),
        ))
        .await
        .unwrap();
    assert_eq!(r["result"]["isError"], true);
    // Looks like a read, writes through a function: the read-only transaction stops it.
    let r = mcp
        .handle(&call(
            5,
            "run_query",
            json!({ "sql": "select mcp_teste.apaga()" }),
        ))
        .await
        .unwrap();
    assert_eq!(r["result"]["isError"], true, "{r}");
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("read-only"),
        "{r}"
    );
    assert_eq!(pg.count(&id, "mcp_teste.rascunho").await, 3);

    let r = mcp
        .handle(&call(
            6,
            "describe_table",
            json!({ "schema": "mcp_teste", "table": "rascunho" }),
        ))
        .await
        .unwrap();
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("n integer"),
        "{r}"
    );
    let r = mcp
        .handle(&call(
            7,
            "explain_query",
            json!({ "sql": "select * from mcp_teste.rascunho" }),
        ))
        .await
        .unwrap();
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Seq Scan"),
        "{r}"
    );
    let r = mcp
        .handle(&call(8, "list_tables", json!({ "schema": "mcp_teste" })))
        .await
        .unwrap();
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("rascunho"),
        "{r}"
    );

    pg.exec(&id, "DROP SCHEMA mcp_teste CASCADE").await;
}

/// An authority the computer doesn't know, and an account that only gets in
/// with a certificate.
#[tokio::test]
async fn certificates_of_ones_own() {
    if !enabled() {
        return;
    }
    let tls = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dev/tls/out");
    let at = |f: &str| tls.join(f).display().to_string();
    let svc = Service::new(Some(temp_dir().join("connections.json")));
    let my = Db::open(json!({
        "name": "root", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
        "user": "root", "password": "sonda", "sslMode": "disable"
    }))
    .await;
    my.rows(
        "CREATE USER IF NOT EXISTS tls_user REQUIRE X509; GRANT SELECT ON loja.* TO tls_user; SELECT 1",
        json!({}),
    )
    .await;
    for (driver, port, user, password) in [
        ("postgres", 55432, "tls_user", Value::Null),
        ("mysql", 53306, "tls_user", Value::Null),
        ("clickhouse", 58443, "sonda", json!("sonda")),
    ] {
        let test = |mode: &str, host: &str, ssl: Value| {
            let cfg = json!({
                "name": "tls", "driver": driver, "host": host, "port": port, "database": "loja",
                "user": user, "password": password, "noPassword": password.is_null(),
                "sslMode": mode, "ssl": ssl
            });
            svc.call("testConnection", cfg)
        };
        let all = json!({ "ca": at("ca.pem"), "cert": at("client.pem"), "key": at("client.key") });
        test("verify-full", "localhost", all.clone())
            .await
            .unwrap_or_else(|e| panic!("{driver}: {e:#}"));
        // The certificate is of "localhost", which only the full check minds.
        test("verify-ca", "127.0.0.1", all.clone())
            .await
            .unwrap_or_else(|e| panic!("{driver} verify-ca: {e:#}"));
        assert!(
            test("verify-full", "127.0.0.1", all.clone()).await.is_err(),
            "{driver}"
        );
        assert!(
            test("verify-full", "localhost", Value::Null).await.is_err(),
            "{driver}: unknown authority"
        );
        if driver != "clickhouse" {
            let only_ca = json!({ "ca": at("ca.pem"), "cert": "", "key": "" });
            assert!(
                test("verify-ca", "localhost", only_ca).await.is_err(),
                "{driver}: no certificate"
            );
        }
    }
}

/// Creates what the "create" window writes, the file being kept by its tests.
async fn make_objects(db: &Db, engine: &str, before: &str) {
    let all: Value =
        serde_json::from_str(include_str!("../../../dev/fixtures/new_objects.json")).unwrap();
    let case = &all[engine];
    let how = json!({ "mode": "exact", "schema": case["schema"] });
    for sql in before.split(";;").filter(|s| !s.trim().is_empty()) {
        db.run(sql, how.clone()).await;
    }
    let r = db.run(case["table"].as_str().unwrap(), how.clone()).await;
    assert!(r[0]["error"].is_null(), "{}", r[0]["error"]);
    for m in case["made"].as_array().unwrap() {
        for sql in m["sql"].as_array().unwrap() {
            let r = db.run(sql.as_str().unwrap(), how.clone()).await;
            assert!(
                r[0]["error"].is_null(),
                "{engine}: {sql}\n{}",
                r[0]["error"]
            );
        }
    }
    let list = db
        .call("objects", json!({ "schema": case["schema"] }))
        .await;
    for m in case["made"].as_array().unwrap() {
        if matches!(
            m["kind"].as_str().unwrap(),
            "schema" | "tablespace" | "policy"
        ) || (engine == "clickhouse" && m["kind"] == "function")
        {
            continue;
        }
        let found = list
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["name"] == m["name"]);
        assert!(found, "{engine}: {} is not in {list}", m["name"]);
    }
}

#[tokio::test]
async fn the_create_window_works_on_every_database() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let clean = "DROP SCHEMA IF EXISTS made CASCADE;;DROP SCHEMA IF EXISTS made_too;;DROP EXTENSION IF EXISTS fuzzystrmatch;;CREATE SCHEMA made";
    make_objects(&pg, "postgres", clean).await;
    let mood = pg
        .call("table", json!({ "schema": "made", "name": "mood" }))
        .await;
    assert!(
        mood["ddl"]
            .as_str()
            .unwrap()
            .contains("ENUM ('ok', 'it''s bad')"),
        "{mood}"
    );
    let address = pg
        .call("table", json!({ "schema": "made", "name": "address" }))
        .await;
    assert!(
        address["ddl"]
            .as_str()
            .unwrap()
            .contains("(street text, number integer)"),
        "{address}"
    );
    // The copy brings the types and the policies, and loads back.
    let policies = "SELECT policyname, cmd, permissive, roles::text, qual, with_check FROM pg_policies WHERE schemaname = 'made' ORDER BY 1";
    let before = pg.rows(policies, json!({})).await;
    assert_eq!(before.len(), 2);
    let req =
        serde_json::from_value(json!({ "id": pg.id, "schema": "made", "drop": true })).unwrap();
    let mut buf = Vec::new();
    pg.svc.dump(&req, &mut buf).await.expect("dump");
    pg.rows("DROP SCHEMA made CASCADE", json!({})).await;
    pg.rows(&String::from_utf8(buf).unwrap(), json!({})).await;
    assert_eq!(pg.rows(policies, json!({})).await, before);
    let on = pg
        .rows(
            "SELECT relrowsecurity FROM pg_class WHERE oid = 'made.base'::regclass",
            json!({}),
        )
        .await;
    assert_eq!(on, vec![vec![json!(true)]]);
    let types = pg
        .rows(
            "SELECT NULL::made.address, NULL::made.mood, NULL::made.zip",
            json!({}),
        )
        .await;
    assert_eq!(types.len(), 1);
    pg.rows("DROP SCHEMA made CASCADE; DROP SCHEMA made_too", json!({}))
        .await;

    // A trigger needs an administrator while the binary log is on.
    let my = Db::open(json!({ "name": "root", "driver": "mysql", "host": "127.0.0.1", "port": 53306, "database": "loja", "user": "root", "password": "sonda", "sslMode": "disable" })).await;
    let clean = "DROP TABLE IF EXISTS base;;DROP VIEW IF EXISTS made_view;;DROP FUNCTION IF EXISTS made_plus;;DROP PROCEDURE IF EXISTS made_wipe;;DROP EVENT IF EXISTS made_event;;DROP TABLESPACE made_space;;DROP DATABASE IF EXISTS made_db";
    make_objects(&my, "mysql", clean).await;
    for sql in clean.split(";;") {
        my.rows(sql, json!({ "schema": "loja" })).await;
    }

    let ch = Db::clickhouse(false).await;
    let clean = "DROP TABLE IF EXISTS made_view;;DROP TABLE IF EXISTS made_mv;;DROP TABLE IF EXISTS base;;DROP FUNCTION IF EXISTS made_plus;;DROP DATABASE IF EXISTS made_db";
    make_objects(&ch, "clickhouse", clean).await;
    for sql in clean.split(";;") {
        ch.rows(sql, json!({ "schema": "loja" })).await;
    }

    let dir = temp_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("made.db");
    std::fs::write(&file, "").unwrap();
    let lite = Db::open(json!({ "name": "lite", "driver": "sqlite", "file": file })).await;
    make_objects(&lite, "sqlite", "").await;
}

/// A SOCKS5 and an HTTP proxy that ask for a password and resolve the name of
/// a database only they can reach.
#[tokio::test]
async fn proxies_reach_the_database() {
    if !enabled() {
        return;
    }
    for (kind, port) in [("socks5", 51080), ("http", 58080)] {
        let cfg = |password: &str| {
            json!({
                "id": "", "name": kind, "driver": "postgres", "host": "company", "port": 5432, "database": "loja",
                "user": "sonda", "password": "sonda", "sslMode": "disable", "savePassword": false,
                "proxy": { "kind": kind, "host": "127.0.0.1", "port": port, "user": "sonda", "password": password }
            })
        };
        let db = Db::open(cfg("sonda")).await;
        assert_eq!(
            db.rows("SELECT count(*) FROM people", json!({})).await,
            vec![vec![json!(5)]]
        );
        let err = db
            .svc
            .call("testConnection", cfg("wrong"))
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").to_lowercase().contains("proxy"),
            "{err:#}"
        );
    }
}

async fn native_job(db: &Db, method: &str, args: Value) -> Value {
    let job = db.call(method, args).await["jobId"].clone();
    for _ in 0..600 {
        let p = db.call("nativeProgress", json!({ "jobId": job })).await;
        if p["state"] != "running" {
            return p;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("{method} takes too long");
}

/// The programs of PostgreSQL, from this computer.
#[tokio::test]
async fn pg_dump_backs_up_and_restores() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    let tools = pg.call("nativeTools", json!({})).await;
    if tools["dump"].is_null() || !tools["serverNewer"].is_null() {
        eprintln!("skipped: no pg_dump for this server");
        return;
    }
    let dir = temp_dir().join("out");
    std::fs::create_dir_all(&dir).unwrap();
    pg.rows("DROP SCHEMA IF EXISTS \"Nat ive\" CASCADE; CREATE SCHEMA \"Nat ive\"; CREATE TABLE \"Nat ive\".\"T 1\" (id serial PRIMARY KEY, name text); INSERT INTO \"Nat ive\".\"T 1\" (name) SELECT 'ação ' || g FROM generate_series(1, 5000) g; CREATE TABLE \"Nat ive\".other (id int)", json!({})).await;
    for (format, clean) in [("custom", true), ("directory", true), ("sql", true)] {
        let path = dir.join(format);
        let done = native_job(&pg, "nativeBackup", json!({ "path": path, "format": format, "schemas": ["Nat ive"], "clean": clean, "jobs": 2 })).await;
        assert_eq!(done["state"], "done", "{done}");
        assert!(done["bytes"].as_u64().unwrap() > 1000, "{done}");
        pg.rows("DELETE FROM \"Nat ive\".\"T 1\"", json!({})).await;
        let done = native_job(&pg, "nativeRestore", json!({ "path": path, "clean": clean, "oneTransaction": format != "directory", "jobs": 2 })).await;
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(count(&pg, "\"Nat ive\".\"T 1\"").await, 5000);
    }
    // One table alone, and what goes wrong.
    let path = dir.join("one.sql");
    let done = native_job(
        &pg,
        "nativeBackup",
        json!({ "path": path, "format": "sql", "schemas": ["Nat ive"], "tables": ["T 1"] }),
    )
    .await;
    assert_eq!(done["state"], "done", "{done}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"T 1\"") && !text.contains("other"));
    let again = pg
        .svc
        .call("nativeBackup", json!({ "id": pg.id, "path": path }))
        .await;
    assert!(again.is_err(), "a file that exists is not replaced");
    let bad = native_job(&pg, "nativeRestore", json!({ "path": path })).await;
    assert_eq!(bad["state"], "failed", "{bad}");
    assert!(bad["log"].to_string().contains("already exists"), "{bad}");
    let none = dir.join("none");
    let bad = native_job(
        &pg,
        "nativeBackup",
        json!({ "path": none, "schemas": ["nothing"] }),
    )
    .await;
    assert_eq!(bad["state"], "failed", "{bad}");
    assert!(!none.exists());
    pg.rows("DROP SCHEMA \"Nat ive\" CASCADE", json!({})).await;
}

/// The programs of MySQL, that run in its container.
#[cfg(unix)]
#[tokio::test]
async fn mysqldump_backs_up_and_restores() {
    use std::os::unix::fs::PermissionsExt;
    if !enabled() {
        return;
    }
    let dir = temp_dir().join("out");
    std::fs::create_dir_all(&dir).unwrap();
    let shared = std::env::temp_dir().canonicalize().unwrap();
    for name in ["mysqldump", "mysql"] {
        let file = dir.join(name);
        std::fs::write(&file, format!("#!/bin/sh\nexec docker run --rm -i --user $(id -u) --network host -v '{0}:{0}' -v '{1}:{1}' --entrypoint {name} mysql:8.4 \"$@\"\n", shared.display(), std::env::temp_dir().display())).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let my = Db::open(json!({ "name": "root", "driver": "mysql", "host": "127.0.0.1", "port": 53306, "database": "loja", "user": "root", "password": "sonda", "sslMode": "require" })).await;
    my.rows("DROP DATABASE IF EXISTS native; CREATE DATABASE native; CREATE TABLE native.t (id int PRIMARY KEY, name varchar(20), bin blob); INSERT INTO native.t VALUES (1, 'ação', x'00ff'), (2, NULL, NULL); CREATE TABLE native.u (id int)", json!({})).await;
    let path = dir.join("all.sql");
    let done = native_job(
        &my,
        "nativeBackup",
        json!({ "path": path, "schemas": ["native"], "clean": true, "tools": dir }),
    )
    .await;
    assert_eq!(done["state"], "done", "{done}");
    my.rows("DROP DATABASE native", json!({})).await;
    let done = native_job(&my, "nativeRestore", json!({ "path": path, "tools": dir })).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["bytes"], done["total"]);
    assert_eq!(
        my.rows("SELECT name, hex(bin) FROM native.t ORDER BY id", json!({}))
            .await,
        vec![
            vec![json!("ação"), json!("00FF")],
            vec![Value::Null, Value::Null]
        ]
    );
    let path = dir.join("one.sql");
    let done = native_job(
        &my,
        "nativeBackup",
        json!({ "path": path, "schemas": ["native"], "tables": ["t"], "tools": dir }),
    )
    .await;
    assert_eq!(done["state"], "done", "{done}");
    let bad = native_job(
        &my,
        "nativeRestore",
        json!({ "path": path, "database": "native", "tools": dir }),
    )
    .await;
    assert_eq!(bad["state"], "failed", "{bad}");
    assert!(bad["log"].to_string().contains("already exists"), "{bad}");
    my.rows("DROP DATABASE native", json!({})).await;
}

// ----------------------------------------------------------- safe backup

/// Follows a backup or restore to its end.
async fn safe_wait(db: &Db, started: Value) -> Value {
    for _ in 0..600 {
        let p = db
            .svc
            .call("safeProgress", json!({ "jobId": started["jobId"] }))
            .await
            .unwrap();
        if p["state"] != "running" {
            return p;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the job didn't end");
}

async fn databases(db: &Db, sql: &str) -> Vec<String> {
    let mut v: Vec<String> = db
        .rows(sql, no_schema())
        .await
        .iter()
        .map(|r| text_of(&r[0]))
        .collect();
    v.sort();
    v
}

/// Backs up with a test, looks at what stayed, and restores it elsewhere.
async fn safe_cycle(db: &Db, file: &str, database: &str, list: &str) -> Value {
    let before = databases(db, list).await;
    let path = temp_dir().join(file).display().to_string();
    let _ = std::fs::remove_file(&path);
    let started = db
        .call(
            "safeBackup",
            json!({ "path": path, "database": database, "test": true }),
        )
        .await;
    let p = safe_wait(db, started).await;
    assert_eq!(p["state"], "done", "{p}");
    assert_eq!(p["backup"]["test"]["ok"], true, "{p}");
    assert!(p["backup"]["rows"].as_object().unwrap().len() > 2, "{p}");
    assert_eq!(databases(db, list).await, before, "nothing is left behind");

    let check = db.call("safeCheck", json!({ "path": path })).await;
    assert!(
        !check["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "blocks"),
        "{check}"
    );
    let name = check["suggested"].as_str().unwrap().to_string();
    let go = json!({ "path": path, "database": name, "withoutOwners": check["withoutOwners"], "skipExtensions": check["missingExtensions"] });
    let started = db.call("safeRestore", go.clone()).await;
    let p = safe_wait(db, started).await;
    assert_eq!(p["state"], "done", "{p}");
    assert!(p["problem"].is_null(), "{p}");
    assert_eq!(p["restored"]["compared"], true, "{p}");
    // Never over a database that exists.
    let started = db.call("safeRestore", go).await;
    let again = safe_wait(db, started).await;
    assert_eq!(again["state"], "failed", "{again}");
    let title = again["problem"]["title"].as_str().unwrap();
    assert!(
        title.contains("Já existe") || title.contains("already"),
        "{again}"
    );
    assert!(databases(db, list).await.contains(&name));
    json!({ "path": path, "database": name, "backup": p, "check": check })
}

const PG_LIST: &str = "SELECT datname::text FROM pg_database";
const MY_LIST: &str = "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA";

#[tokio::test]
async fn safe_backup_in_postgres_is_tested_and_restored() {
    if !enabled() {
        return;
    }
    for port in [55432, 55433] {
        let pg = Db::pg(port, false).await;
        for r in pg.rows(PG_LIST, no_schema()).await {
            let n = text_of(&r[0]);
            if n.starts_with("loja_restaurado") || n.starts_with("loja_restored") {
                pg.rows(&format!("DROP DATABASE \"{n}\""), no_schema())
                    .await;
            }
        }
        // Without pg_dump, Sonda makes the copy itself.
        let alone = temp_dir().display().to_string();
        let path = temp_dir().join("sem.sql.gz").display().to_string();
        let plan = pg.call("safePlan", json!({ "tools": alone })).await;
        assert_eq!(plan["extension"], "sql.gz", "{plan}");
        let started = pg
            .call(
                "safeBackup",
                json!({ "path": path, "test": true, "tools": alone }),
            )
            .await;
        let p = safe_wait(&pg, started).await;
        assert_eq!(p["backup"]["kind"], "script", "{p}");
        assert_eq!(p["backup"]["test"]["ok"], true, "{p}");

        let r = safe_cycle(&pg, &format!("pg{port}.dump"), "", PG_LIST).await;
        // A connection to it, and the swap.
        let opened = pg
            .call("safeOpen", json!({ "database": r["database"] }))
            .await;
        assert_eq!(opened["database"], r["database"]);
        pg.call(
            "safeSwap",
            json!({ "database": r["database"], "old": "loja_antes" }),
        )
        .await;
        let now = Db::pg(port, false).await;
        let all = databases(&now, PG_LIST).await;
        assert!(all.contains(&"loja".into()) && all.contains(&"loja_antes".into()));
        assert!(!all.contains(&r["database"].as_str().unwrap().to_string()));
        now.rows("DROP DATABASE loja_antes", no_schema()).await;
    }
}

#[tokio::test]
async fn safe_backup_handles_what_is_missing() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    for s in [
        "DROP DATABASE IF EXISTS sonda_dono",
        "DROP DATABASE IF EXISTS sonda_dono_volta",
        "DROP ROLE IF EXISTS sonda_sumiu",
        "DROP ROLE IF EXISTS sonda_fraco",
        "CREATE ROLE sonda_sumiu",
        "CREATE ROLE sonda_fraco LOGIN PASSWORD 'x'",
        "CREATE DATABASE sonda_dono",
    ] {
        pg.run(s, no_schema()).await;
    }
    let at = |database: &str, user: &str, password: &str| {
        json!({
            "id": "", "name": user, "driver": "postgres", "host": "127.0.0.1", "port": 55432,
            "database": database, "user": user, "password": password, "savePassword": false,
            "sslMode": "disable", "readOnly": false
        })
    };
    let db = Db::open(at("sonda_dono", "sonda", "sonda")).await;
    db.run(
        "CREATE TABLE t (a int); INSERT INTO t SELECT generate_series(1, 7); ALTER TABLE t OWNER TO sonda_sumiu; GRANT SELECT ON t TO sonda_sumiu",
        no_schema(),
    )
    .await;
    let path = temp_dir().join("dono.dump").display().to_string();
    let started = db
        .call("safeBackup", json!({ "path": path, "test": true }))
        .await;
    let p = safe_wait(&db, started).await;
    assert_eq!(p["backup"]["test"]["ok"], true, "{p}");
    db.run("DROP TABLE t; DROP ROLE sonda_sumiu", no_schema())
        .await;
    // Whoever owned the table is gone: it is noticed and dealt with.
    let c = db.call("safeCheck", json!({ "path": path })).await;
    assert_eq!(c["withoutOwners"], true, "{c}");
    assert!(c["findings"][0]["title"]
        .as_str()
        .unwrap()
        .contains("sonda_sumiu"));
    let go = |owners: bool| json!({ "path": path, "database": "sonda_dono_volta", "withoutOwners": owners });
    // Insisting on it fails in plain words, and leaves nothing.
    let started = db.call("safeRestore", go(false)).await;
    let p = safe_wait(&db, started).await;
    assert_eq!(p["state"], "failed", "{p}");
    assert!(
        p["problem"]["title"]
            .as_str()
            .unwrap()
            .contains("sonda_sumiu"),
        "{p}"
    );
    assert!(!databases(&db, PG_LIST)
        .await
        .contains(&"sonda_dono_volta".into()));
    let started = db.call("safeRestore", go(true)).await;
    let p = safe_wait(&db, started).await;
    assert_eq!(p["restored"]["rows"], 7, "{p}");

    // Who can't create databases is told before starting.
    let weak = Db::open(at("sonda_dono", "sonda_fraco", "x")).await;
    let plan = weak.call("safePlan", json!({})).await;
    assert!(plan["cannotTest"].is_string(), "{plan}");
    let c = weak.call("safeCheck", json!({ "path": path })).await;
    assert_eq!(c["findings"][0]["kind"], "blocks", "{c}");

    // A damaged file.
    let bytes = std::fs::read(&path).unwrap();
    let broken = temp_dir().join("quebrado.dump").display().to_string();
    std::fs::write(&broken, &bytes[..bytes.len() * 2 / 3]).unwrap();
    let started = db
        .call(
            "safeRestore",
            json!({ "path": broken, "database": "sonda_quebrado", "withoutOwners": true }),
        )
        .await;
    let p = safe_wait(&db, started).await;
    assert_eq!(p["state"], "failed", "{p}");
    let title = p["problem"]["title"].as_str().unwrap();
    assert!(
        title.contains("incompleto") || title.contains("incomplete"),
        "{p}"
    );
    assert!(!databases(&db, PG_LIST)
        .await
        .contains(&"sonda_quebrado".into()));
    // One that Sonda made, and changed since then, is noticed in the exam.
    std::fs::write(&path, &bytes[..bytes.len() - 9]).unwrap();
    let c = db.call("safeCheck", json!({ "path": path })).await;
    assert_eq!(c["findings"][0]["kind"], "blocks", "{c}");

    // Cancelled in the middle, nothing stays.
    db.run("CREATE TABLE g AS SELECT i, md5(i::text) || repeat('x', 200) t FROM generate_series(1, 1500000) i", no_schema()).await;
    let path = temp_dir().join("cancelado.dump").display().to_string();
    let started = db
        .call("safeBackup", json!({ "path": path, "test": true }))
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    db.svc
        .call("safeCancel", json!({ "jobId": started["jobId"] }))
        .await
        .unwrap();
    let p = safe_wait(&db, started).await;
    assert_eq!(p["state"], "cancelled", "{p}");
    assert!(!std::path::Path::new(&path).exists());
    assert!(!databases(&db, PG_LIST)
        .await
        .iter()
        .any(|d| d.starts_with("sonda_teste_")));
    db.call("disconnect", json!({})).await;
    weak.call("disconnect", json!({})).await;
    for s in [
        "DROP DATABASE IF EXISTS sonda_dono WITH (FORCE)",
        "DROP DATABASE IF EXISTS sonda_dono_volta WITH (FORCE)",
        "DROP ROLE IF EXISTS sonda_fraco",
    ] {
        pg.run(s, no_schema()).await;
    }
}

#[tokio::test]
async fn safe_backup_in_mysql_and_sqlite_needs_no_program() {
    if !enabled() {
        return;
    }
    let root = Db::open(json!({
        "id": "", "name": "root", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
        "database": "loja", "user": "root", "password": "sonda", "savePassword": false,
        "sslMode": "disable", "readOnly": false
    }))
    .await;
    for n in ["loja_restaurado", "loja_restored"] {
        root.run(&format!("DROP DATABASE IF EXISTS {n}"), no_schema())
            .await;
    }
    let r = safe_cycle(&root, "my.sql.gz", "loja", MY_LIST).await;
    let name = r["database"].as_str().unwrap();
    let sum = "select sum(total), max(feito_em) from {}.pedidos";
    assert_eq!(
        root.rows(&sum.replace("{}", "loja"), no_schema()).await,
        root.rows(&sum.replace("{}", name), no_schema()).await
    );
    root.run(&format!("DROP DATABASE {name}"), no_schema())
        .await;

    // The app's user can't create databases: the backup is there, untested.
    let my = Db::mysql().await;
    let path = temp_dir().join("fraco.sql.gz").display().to_string();
    let _ = std::fs::remove_file(&path);
    let started = my
        .call(
            "safeBackup",
            json!({ "path": path, "database": "loja", "test": true }),
        )
        .await;
    let p = safe_wait(&my, started).await;
    assert_eq!(p["state"], "done", "{p}");
    assert_eq!(p["backup"]["test"]["ok"], false, "{p}");
    assert!(
        !p["backup"]["test"]["problem"]["advice"]
            .as_str()
            .unwrap()
            .is_empty(),
        "{p}"
    );

    // A script that would escape to another database stays in the new one.
    let script = temp_dir().join("foge.sql").display().to_string();
    std::fs::write(&script, "CREATE DATABASE IF NOT EXISTS `loja`;\nUSE `loja`;\nDROP TABLE IF EXISTS pedidos;\nCREATE TABLE pedidos (a int);\nDELIMITER ;;\nCREATE TRIGGER x BEFORE INSERT ON pedidos FOR EACH ROW BEGIN SET NEW.a = 5; END;;\nDELIMITER ;\nINSERT INTO pedidos VALUES (1);\n").unwrap();
    let was = count(&root, "loja.pedidos").await;
    let started = root
        .call(
            "safeRestore",
            json!({ "path": script, "database": "sonda_foge" }),
        )
        .await;
    let p = safe_wait(&root, started).await;
    assert_eq!(p["state"], "done", "{p}");
    assert_eq!(count(&root, "loja.pedidos").await, was);
    assert_eq!(count(&root, "sonda_foge.pedidos").await, 1);
    root.run("DROP DATABASE sonda_foge", no_schema()).await;

    let file = temp_dir().join("seguro.sqlite");
    let _ = std::fs::remove_file(&file);
    std::fs::write(&file, b"").unwrap();
    let lite = Db::open(json!({
        "id": "", "name": "lite", "driver": "sqlite", "host": "", "database": "", "user": "",
        "savePassword": false, "file": file.to_string_lossy(), "readOnly": false
    }))
    .await;
    lite.run("CREATE TABLE a (x int); INSERT INTO a VALUES (1), (2); CREATE TABLE b (x int); CREATE TABLE \"c d\" (x int)", no_schema()).await;
    let path = temp_dir().join("copia.sqlite").display().to_string();
    let _ = std::fs::remove_file(&path);
    let started = lite
        .call("safeBackup", json!({ "path": path, "test": true }))
        .await;
    let p = safe_wait(&lite, started).await;
    assert_eq!(p["backup"]["test"]["ok"], true, "{p}");
    let c = lite.call("safeCheck", json!({ "path": path })).await;
    let to = c["suggested"].as_str().unwrap().to_string();
    let started = lite
        .call("safeRestore", json!({ "path": path, "database": to }))
        .await;
    let p = safe_wait(&lite, started).await;
    assert_eq!(p["restored"]["rows"], 2, "{p}");
    assert_eq!(p["restored"]["compared"], true, "{p}");
    let started = lite
        .call("safeRestore", json!({ "path": path, "database": to }))
        .await;
    assert_eq!(safe_wait(&lite, started).await["state"], "failed");
}

/// The heavy queries of the administration, taken from the screen's own file.
fn heavy_sql(engine: &str) -> String {
    let ts = include_str!("../../../frontend/src/features/admin/serverSql.ts");
    let list = ts.split("export const HEAVY:").nth(1).unwrap();
    let sql = list.split(&format!("\n  {engine}: `")).nth(1).unwrap();
    sql[..sql.find('`').unwrap()].to_string()
}

#[tokio::test]
async fn heavy_queries_are_counted_by_each_server() {
    if !enabled() {
        return;
    }
    let pg = Db::pg(55432, false).await;
    pg.rows(
        "CREATE EXTENSION IF NOT EXISTS pg_stat_statements",
        no_schema(),
    )
    .await;
    let my = Db::open(json!({
        "id": "", "name": "my", "driver": "mysql", "host": "127.0.0.1", "port": 53306,
        "database": "loja", "user": "root", "password": "sonda", "savePassword": false,
        "sslMode": "disable", "readOnly": false
    }))
    .await;
    let ch = Db::clickhouse(false).await;
    for (db, engine) in [(&pg, "postgres"), (&my, "mysql"), (&ch, "clickhouse")] {
        db.rows("SELECT 41 + 1 AS sonda_heavy", no_schema()).await;
        if engine == "clickhouse" {
            db.run("SYSTEM FLUSH LOGS", no_schema()).await;
        }
        // A light query isn't among the first hundred of a server with others.
        let sql = heavy_sql(engine).replace("LIMIT 100", "LIMIT 100000");
        let rows = db.rows(&sql, json!({ "limit": 100000 })).await;
        let ours = rows
            .iter()
            .any(|r| r[1].as_str().is_some_and(|q| q.contains("sonda_heavy")));
        assert!(ours, "{engine}: {rows:?}");
    }
    pg.rows("DROP EXTENSION pg_stat_statements", no_schema())
        .await;

    // The charts the server describes itself.
    let charts = ch
        .rows(
            "SELECT title, query FROM system.dashboards WHERE dashboard = 'Overview'",
            no_schema(),
        )
        .await;
    assert!(charts.len() > 10, "{charts:?}");
}
