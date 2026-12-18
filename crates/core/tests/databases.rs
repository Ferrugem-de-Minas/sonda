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
    let mut buf = Vec::new();
    let n = db
        .svc
        .export_csv(&db.id, "select * from pedidos", Some("loja"), &mut buf)
        .await
        .unwrap();
    assert_eq!(n, 20000);
    let text = String::from_utf8(buf).unwrap();
    assert_eq!(text.lines().count(), 20001);
    assert!(text.starts_with("id,cliente_id,status,total"));

    let err = db
        .svc
        .export_csv(&db.id, "select * from pedidos", Some("public"), Vec::new())
        .await
        .unwrap_err();
    assert_eq!(format!("{err:#}"), "relation \"pedidos\" does not exist");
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

    let mut buf = Vec::new();
    let n = db
        .svc
        .export_csv(
            &db.id,
            "SELECT id, obs, tags FROM pedidos ORDER BY id",
            None,
            &mut buf,
        )
        .await
        .unwrap();
    assert_eq!(n, 100000);
    let text = String::from_utf8(buf).unwrap();
    assert!(
        text.starts_with("id,obs,tags\n1,,\"['a','b;c']\"\n2,ok,[]\n"),
        "{}",
        &text[..60]
    );
    assert!(text.contains("\"linha 1\nlinha 2\""));
    let e = db
        .svc
        .export_csv(
            &db.id,
            "SELECT * FROM pedidos_x",
            Some("loja"),
            &mut Vec::new(),
        )
        .await
        .unwrap_err();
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
