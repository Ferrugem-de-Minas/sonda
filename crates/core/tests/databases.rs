//! Tests against real databases. They need the containers from
//! dev/docker-compose.yml and run only when SONDA_TEST_DATABASES is set:
//!
//!   docker compose -f dev/docker-compose.yml up -d --wait
//!   SONDA_TEST_DATABASES=1 cargo test -p sonda-core --test databases -- --test-threads=1

use std::path::PathBuf;

use serde_json::{json, Value};
use sonda_core::Service;

fn enabled() -> bool {
    let on = std::env::var_os("SONDA_TEST_DATABASES").is_some();
    if !on {
        eprintln!("pulado: defina SONDA_TEST_DATABASES=1 com os bancos de dev/docker-compose.yml no ar");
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
        let saved = svc.call("saveConnection", cfg).await.expect("saveConnection");
        let id = saved["id"].as_str().unwrap().to_string();
        svc.call("connect", json!({ "id": id })).await.expect("connect");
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

    async fn call(&self, method: &str, extra: Value) -> Value {
        let mut p = json!({ "id": self.id });
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        self.svc.call(method, p).await.unwrap_or_else(|e| panic!("{method}: {e:#}"))
    }
}

fn no_schema() -> Value {
    json!({})
}

// ---------------------------------------------------------------- PostgreSQL

#[tokio::test]
async fn pg_values_keep_their_precision_and_types() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let r = db.rows("select bigint_grande from public.grande order by id limit 1", no_schema()).await;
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
    let objects = db.call("objects", json!({ "schema": "Esquema Com Espaço" })).await;
    let names: Vec<&str> = objects.as_array().unwrap().iter().map(|o| o["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Tabela \"Estranha\""), "{names:?}");

    let t = db.call("table", json!({ "schema": "Esquema Com Espaço", "name": "Tabela \"Estranha\"" })).await;
    let cols: Vec<&str> = t["columns"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(cols, ["Coluna Com Espaço", "ação", "select", "x;y"]);
    assert!(t["ddl"].as_str().unwrap().contains("\"Esquema Com Espaço\".\"Tabela \"\"Estranha\"\"\""));

    let r = db.rows("select * from \"Tabela \"\"Estranha\"\"\"", json!({ "schema": "Esquema Com Espaço" })).await;
    assert_eq!(r[0][0], json!("olá; mundo"));
}

#[tokio::test]
async fn pg_editor_schema_decides_unqualified_names() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let r = db.rows("select count(*) from pedidos", json!({ "schema": "loja" })).await;
    assert_eq!(r[0][0], json!(20000));

    let rs = db.run("select count(*) from pedidos", json!({ "schema": "public" })).await;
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
    let first = db.run("select id from public.grande order by id", json!({ "limit": 1000 })).await;
    assert_eq!(first[0]["rows"].as_array().unwrap().len(), 1000);
    assert_eq!(first[0]["truncated"], json!(true));

    let next = db
        .run("select id from public.grande order by id", json!({ "limit": 1000, "offset": 1000, "mode": "exact" }))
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
    let find = |name: &str| objects.as_array().unwrap().iter().find(|o| o["name"] == name).cloned().unwrap();
    assert_eq!(find("eventos")["kind"], json!("partitioned"));
    assert_eq!(find("numero_nota")["kind"], json!("sequence"));
    assert_eq!(find("vendas_por_dia")["kind"], json!("matview"));

    let seq = db.call("table", json!({ "schema": "loja", "name": "numero_nota" })).await;
    let ddl = seq["ddl"].as_str().unwrap();
    assert!(ddl.contains("CREATE SEQUENCE loja.numero_nota"), "{ddl}");
    assert!(ddl.contains("START WITH 1000"), "{ddl}");

    let pedidos = db.call("table", json!({ "schema": "loja", "name": "pedidos" })).await;
    let idx: Vec<&str> = pedidos["indexes"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
    assert!(idx.contains(&"pedidos_status_parcial"), "{idx:?}");
}

#[tokio::test]
async fn pg_failed_statement_inside_a_transaction_can_be_rolled_back() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let rs = db.run("begin; update loja.produtos set nome = nome || '!' where id = 1; select 1/0; select 2", no_schema()).await;
    // The script stops at the first error.
    assert_eq!(rs.len(), 3);
    assert_eq!(rs[2]["error"]["code"], json!("22012"));
    let rs = db.run("rollback", no_schema()).await;
    assert!(rs[0]["error"].is_null(), "{}", rs[0]["error"]);
    let r = db.rows("select count(*) from loja.produtos where nome like '%!'", no_schema()).await;
    assert_eq!(r[0][0], json!(0));
}

#[tokio::test]
async fn pg12_read_only_connection_refuses_writes() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55433, true).await;
    let r = db.rows("select count(*) from loja.pedidos", no_schema()).await;
    assert_eq!(r[0][0], json!(20000));
    let rs = db.run("delete from loja.pedidos", no_schema()).await;
    assert!(!rs[0]["error"].is_null(), "a conexão somente leitura aceitou um DELETE");
    let r = db.rows("select count(*) from loja.pedidos", no_schema()).await;
    assert_eq!(r[0][0], json!(20000));
    // Catalog queries written for 16 must still run on 12.
    let t = db.call("table", json!({ "schema": "loja", "name": "pedidos" })).await;
    assert!(!t["columns"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn pg_csv_export_has_every_row_and_follows_the_schema() {
    if !enabled() {
        return;
    }
    let db = Db::pg(55432, false).await;
    let mut buf = Vec::new();
    let n = db.svc.export_csv(&db.id, "select * from pedidos", Some("loja"), &mut buf).await.unwrap();
    assert_eq!(n, 20000);
    let text = String::from_utf8(buf).unwrap();
    assert_eq!(text.lines().count(), 20001);
    assert!(text.starts_with("id,cliente_id,status,total"));

    let err = db.svc.export_csv(&db.id, "select * from pedidos", Some("public"), Vec::new()).await.unwrap_err();
    assert_eq!(format!("{err:#}"), "relation \"pedidos\" does not exist");
}

// ---------------------------------------------------------------- MySQL

#[tokio::test]
async fn mysql_values_names_and_counts() {
    if !enabled() {
        return;
    }
    let db = Db::mysql().await;
    let r = db.rows("select * from `tabela com espaço`", no_schema()).await;
    assert_eq!(r[0][0], json!("a;b"));
    // BIGINT UNSIGNED max does not fit a signed 64-bit integer.
    assert_eq!(r[0][2], json!("18446744073709551615"));

    let r = db.rows("select count(*) from pedidos", json!({ "schema": "loja" })).await;
    assert_eq!(r[0][0], json!(10000));

    // A b'...' literal is a binary string, shown as hex.
    let r = db.rows("select b'101', cast('{\"a\": 1}' as json)", no_schema()).await;
    assert_eq!(r[0][0], json!("0x05"));
    assert_eq!(r[0][1], json!("{\"a\": 1}"));

    let t = db.call("table", json!({ "schema": "loja", "name": "tabela com espaço" })).await;
    assert_eq!(t["rowEstimate"], json!(1));
    assert!(t["ddl"].as_str().unwrap().starts_with("CREATE TABLE `tabela com espaço`"));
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
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dev/fixtures/sqlite.sql")).unwrap();
    let rs = db.run(&script, no_schema()).await;
    for r in &rs {
        assert!(r["error"].is_null(), "{}: {}", r["statement"], r["error"]);
    }
    // The trigger body (BEGIN ... END;) has to stay one statement.
    assert!(rs.iter().any(|r| r["statement"].as_str().unwrap().starts_with("CREATE TRIGGER") && r["statement"].as_str().unwrap().ends_with("END")));

    let r = db.rows("select count(*) from clientes", no_schema()).await;
    assert_eq!(r[0][0], json!(2000));
    let r = db.rows("select count(*) from pedidos where obs in ('grande', 'pequeno')", no_schema()).await;
    assert!(r[0][0].as_i64().unwrap() > 0, "o gatilho não rodou");
    let r = db.rows("select foto, nome_maiusculo from clientes where id = 10", no_schema()).await;
    // Blobs read as SQLite's own literal, so they can be pasted back.
    assert_eq!(r[0][0], json!("X'89504E47'"));
    assert_eq!(r[0][1], json!("CLIENTE 10"));
    let r = db.rows("select * from \"tabela [estranha]\"", no_schema()).await;
    assert_eq!(r[0], vec![json!("a;b"), json!(1)]);

    let t = db.call("table", json!({ "schema": "main", "name": "pedidos" })).await;
    let idx: Vec<&str> = t["indexes"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
    assert!(idx.contains(&"pedidos_expr"), "{idx:?}");
}
