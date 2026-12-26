//! Databases reached through JDBC drivers. They need Java and the internet
//! the first time (the drivers are kept in target/test-jdbc) and run only
//! when SONDA_TEST_JDBC is set:
//!
//!   SONDA_TEST_JDBC=1 cargo test -p sonda-core --test jdbc -- --test-threads=1
//!
//! The ones of Oracle and SQL Server also need their containers:
//!
//!   docker compose -f dev/docker-compose.yml --profile jdbc up -d --wait
//!   SONDA_TEST_JDBC=servers cargo test …

use std::path::PathBuf;

use serde_json::{json, Value};
use sonda_core::Service;

fn enabled() -> bool {
    let on = std::env::var_os("SONDA_TEST_JDBC").is_some();
    if !on {
        eprintln!("skipped: set SONDA_TEST_JDBC=1");
    }
    on
}

fn servers() -> bool {
    std::env::var("SONDA_TEST_JDBC").is_ok_and(|v| v == "servers")
}

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sonda-jdbc-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    // The downloads are shared by every test and every run.
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from);
    let cache = target
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"))
        .join("test-jdbc");
    std::fs::create_dir_all(&cache).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(cache.canonicalize().unwrap(), dir.join("jdbc")).unwrap();
    dir
}

struct Db {
    svc: Service,
    id: String,
    dir: PathBuf,
}

impl Db {
    async fn open(mut cfg: Value) -> Db {
        let dir = temp_dir();
        // The Trevo of the installer, when src-tauri/bundle-trevo.mjs ran.
        let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/bundled");
        let svc = Service::new(Some(dir.join("connections.json"))).with_bundled(&bundled);
        if let Some(f) = cfg["file"].as_str() {
            cfg["file"] = json!(dir.join(f).display().to_string());
        }
        let mut db = Db {
            svc,
            id: String::new(),
            dir,
        };
        db.id = db.add(cfg).await;
        db
    }

    /// Saves another connection in the same Sonda, and connects.
    async fn add(&self, cfg: Value) -> String {
        let saved = self.svc.call("saveConnection", cfg).await.expect("save");
        let id = saved["id"].as_str().unwrap().to_string();
        self.svc
            .call("connect", json!({ "id": id }))
            .await
            .unwrap_or_else(|e| panic!("connect: {e:#}"));
        id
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

    async fn run(&self, sql: &str, extra: Value) -> Vec<Value> {
        let mut p = json!({ "session": "t", "sql": sql, "mode": "all" });
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        self.call("query", p).await["results"]
            .as_array()
            .unwrap()
            .clone()
    }

    /// Runs a script that must work, and gives the rows of its last statement.
    async fn rows(&self, sql: &str) -> Value {
        let rs = self.run(sql, json!({})).await;
        for r in &rs {
            assert!(r["error"].is_null(), "{}: {}", r["statement"], r["error"]);
        }
        rs.last().expect("no result")["rows"].clone()
    }

    async fn dump(&self, schema: &str, drop: bool) -> String {
        let req = serde_json::from_value(json!({ "id": self.id, "schema": schema, "drop": drop }))
            .unwrap();
        let mut buf = Vec::new();
        let sum = self.svc.dump(&req, &mut buf).await.expect("dump");
        // Besides the warning that the schema must exist.
        let notes = serde_json::to_value(&sum).unwrap()["notes"].clone();
        assert!(notes.as_array().unwrap().len() <= 1, "{notes}");
        String::from_utf8(buf).unwrap()
    }

    async fn save(&self, schema: &str, table: &str, columns: Value, changes: Value) -> Value {
        self.call(
            "saveChanges",
            json!({ "schema": schema, "table": table, "columns": columns, "changes": changes }),
        )
        .await
    }

    fn done(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn file(driver: &str, file: &str) -> Value {
    json!({ "name": driver, "driver": "ansi", "file": file, "noPassword": true, "jdbc": { "driver": driver } })
}

const SHOP: &str = "
CREATE TABLE customers (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(60) NOT NULL, born DATE);
CREATE TABLE orders (id INTEGER NOT NULL PRIMARY KEY, customer_id INTEGER REFERENCES customers(id), total DECIMAL(10,2) DEFAULT 0, paid BOOLEAN);
CREATE INDEX orders_total ON orders (total);
INSERT INTO customers VALUES (1, 'Ana', DATE '1990-01-02'), (2, 'João', NULL);
INSERT INTO orders VALUES (1, 1, 32.90, TRUE), (2, 1, 10, FALSE), (3, 2, 5.5, NULL);";

/// What every database must do, whatever its driver.
async fn everything(db: &Db, schema: &str, upper: bool) {
    everything_with(db, schema, upper, SHOP).await
}

async fn everything_with(db: &Db, schema: &str, upper: bool, shop: &str) {
    let n = |s: &str| {
        if upper {
            s.to_uppercase()
        } else {
            s.to_string()
        }
    };
    db.rows(shop).await;
    let names: Vec<String> = db
        .call("schemas", json!({}))
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap().into())
        .collect();
    assert!(names.contains(&schema.to_string()), "{names:?}");
    let objects = db.call("objects", json!({ "schema": schema })).await;
    let table = |name: &str| {
        objects
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["name"] == n(name) && o["kind"] == "table")
    };
    assert!(table("orders") && table("customers"), "{objects}");

    let t = db
        .call("table", json!({ "schema": schema, "name": n("orders") }))
        .await;
    assert_eq!(t["columns"].as_array().unwrap().len(), 4, "{t}");
    assert_eq!(t["columns"][0]["primaryKey"], true);
    assert_eq!(t["columns"][0]["nullable"], false);
    let ddl = t["ddl"].as_str().unwrap();
    assert!(
        ddl.contains("CREATE TABLE") && ddl.contains("PRIMARY KEY"),
        "{ddl}"
    );
    let fk = t["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "foreign");
    if let Some(fk) = fk {
        assert_eq!(fk["refTable"], n("customers"));
        assert_eq!(fk["columns"], json!([n("customer_id")]));
    }
    let words = db.call("completion", json!({ "schema": schema })).await;
    assert_eq!(
        words[n("customers")],
        json!([n("id"), n("name"), n("born")])
    );

    // Values, pages and errors.
    assert_eq!(
        db.rows("select name, born from customers order by id")
            .await,
        json!([["Ana", "1990-01-02"], ["João", null]])
    );
    let r = db
        .run(
            "select total, paid from orders order by id",
            json!({ "limit": 2 }),
        )
        .await;
    assert_eq!(
        r[0]["rows"],
        json!([["32.90", true], ["10.00", false]]),
        "{}",
        r[0]["columns"]
    );
    assert_eq!(r[0]["truncated"], true);
    assert_eq!(r[0]["columns"][0]["kind"], "number");
    let r = db
        .run(
            "select id from orders order by id",
            json!({ "limit": 2, "offset": 2 }),
        )
        .await;
    assert_eq!(
        (&r[0]["rows"], &r[0]["truncated"]),
        (&json!([[3]]), &json!(false))
    );
    let r = db
        .run("select id from orders where id > 99", json!({}))
        .await;
    assert_eq!(r[0]["columns"].as_array().unwrap().len(), 1);
    assert_eq!(r[0]["isQuery"], true);
    let r = db.run("select nothing_here from orders", json!({})).await;
    assert!(r[0]["error"]["message"]
        .as_str()
        .is_some_and(|m| m.len() > 5));
    let r = db
        .run(
            "update orders set total = total + 1 where customer_id = 1",
            json!({}),
        )
        .await;
    assert_eq!(r[0]["rowsAffected"], 2, "{}", r[0]);

    // Manual commit.
    db.run(
        "delete from orders where id = 3",
        json!({ "manualCommit": true }),
    )
    .await;
    assert_eq!(db.rows("select count(*) from orders").await, json!([[2]]));
    db.call("endTransaction", json!({ "session": "t", "commit": false }))
        .await;
    assert_eq!(db.rows("select count(*) from orders").await, json!([[3]]));

    // The grid: an edit, a new row and one removed, all or nothing.
    let columns = json!([
        { "name": n("id"), "typeName": "INTEGER", "kind": "number" },
        { "name": n("name"), "typeName": "VARCHAR", "kind": "text" },
        { "name": n("born"), "typeName": "DATE", "kind": "date" }
    ]);
    let key = |v: i32| json!([{ "column": n("id"), "value": v }]);
    let r = db.save(schema, &n("customers"), columns.clone(), json!([
        { "kind": "update", "key": key(1), "values": [{ "column": n("name"), "value": "O'Hara ação" }, { "column": n("born"), "value": "2001-02-03" }] },
        { "kind": "insert", "values": [{ "column": n("id"), "value": 9 }, { "column": n("name"), "value": "Nova" }] }
    ])).await;
    assert_eq!(r["saved"], true, "{r}");
    let r = db
        .save(
            schema,
            &n("customers"),
            columns,
            json!([
                { "kind": "delete", "key": key(9) },
                { "kind": "delete", "key": key(77) }
            ]),
        )
        .await;
    assert_eq!(
        (&r["saved"], &r["failed"]),
        (&json!(false), &json!(1)),
        "{r}"
    );
    assert_eq!(
        db.rows("select id, name, born from customers order by id")
            .await,
        json!([
            [1, "O'Hara ação", "2001-02-03"],
            [2, "João", null],
            [9, "Nova", null]
        ])
    );

    // A backup puts back what was lost.
    // Derby has no IF EXISTS.
    let drop = shop.contains("DATE '");
    let script = db.dump(schema, drop).await;
    db.rows(if drop {
        "delete from orders; delete from customers where id > 1"
    } else {
        "drop table orders; drop table customers"
    })
    .await;
    db.rows(&script).await;
    assert_eq!(
        db.rows("select count(*), sum(total) from orders").await,
        json!([[3, "50.40"]]),
        "{script}"
    );
    let hit = db
        .call(
            "searchTable",
            json!({ "schema": schema, "table": n("customers"), "text": "HARA" }),
        )
        .await;
    assert_eq!(hit["count"], 1, "{hit}");
}

#[tokio::test]
async fn h2_does_everything() {
    if !enabled() {
        return;
    }
    let db = Db::open(file("h2", "shop")).await;
    everything(&db, "PUBLIC", true).await;

    // A view's code and a comment.
    db.rows("CREATE VIEW big AS SELECT * FROM orders WHERE total > 20; COMMENT ON TABLE orders IS 'Sales'").await;
    let v = db
        .call("table", json!({ "schema": "PUBLIC", "name": "BIG" }))
        .await;
    assert_eq!(v["kind"], "view");
    assert!(
        v["ddl"].as_str().unwrap().contains("SELECT"),
        "{}",
        v["ddl"]
    );

    // The table editor.
    let mut d = db
        .call(
            "tableDesign",
            json!({ "schema": "PUBLIC", "name": "CUSTOMERS" }),
        )
        .await;
    assert_eq!(d["original"], "CUSTOMERS");
    d["columns"][1]["name"] = json!("FULL_NAME");
    d["columns"][1]["dataType"] = json!("CHARACTER VARYING(90)");
    d["columns"][1]["nullable"] = json!(true);
    d["columns"].as_array_mut().unwrap().push(
        json!({ "name": "CITY", "dataType": "VARCHAR(40)", "nullable": false, "default": "'BH'" }),
    );
    d["comment"] = json!("People");
    let r = db.call("designTable", json!({ "design": d })).await;
    assert_eq!(r["saved"], true, "{r}");
    assert_eq!(
        db.rows("select full_name, city from customers where id = 2")
            .await,
        json!([["João", "BH"]])
    );

    // A copy to another database of another kind.
    let other = db
        .add(file("hsqldb", db.dir.join("copy").to_str().unwrap()))
        .await;
    let r = db.svc.call("copyTables", json!({ "sourceId": db.id, "sourceSchema": "PUBLIC", "targetId": other, "targetSchema": "PUBLIC", "tables": ["CUSTOMERS", "ORDERS"], "mode": "create" })).await.unwrap();
    for t in r.as_array().unwrap() {
        assert!(t["result"]["error"].is_null(), "{t}");
        assert_eq!(t["result"]["rows"], 3, "{t}");
    }
    db.done();
}

#[tokio::test]
async fn duckdb_does_everything() {
    if !enabled() {
        return;
    }
    let db = Db::open(file("duckdb", "shop.duckdb")).await;
    everything(&db, "main", false).await;
    let r = db.rows("select [1,2,3] as l, {'a': 1} as s, 170141183460469231731687303715884105727::hugeint as h, 1e300::double as d, 'ab'::blob as b").await;
    assert_eq!(r[0][0], "[1,2,3]");
    assert_eq!(r[0][2], "170141183460469231731687303715884105727");
    assert_eq!(r[0][4], "X'6162'");
    db.done();
}

#[tokio::test]
async fn hsqldb_does_everything() {
    if !enabled() {
        return;
    }
    let mut cfg = file("hsqldb", "shop");
    cfg["user"] = json!("SA");
    let db = Db::open(cfg).await;
    everything(&db, "PUBLIC", true).await;
    db.done();
}

#[tokio::test]
async fn derby_does_everything() {
    if !enabled() {
        return;
    }
    // In memory: a new database on disk is hundreds of synchronous writes.
    let mut cfg = file("derby", "shop");
    cfg["user"] = json!("app");
    cfg["jdbc"]["url"] = json!("jdbc:derby:memory:shop");
    cfg["jdbc"]["properties"] = json!({ "create": "true" });
    let db = Db::open(cfg).await;
    db.rows("select 1 from sysibm.sysdummy1").await;
    // Derby writes dates as plain text.
    everything_with(&db, "APP", true, &SHOP.replace("DATE '", "'")).await;
    db.done();
}

#[tokio::test]
async fn csv_files_are_tables() {
    if !enabled() {
        return;
    }
    let dir = temp_dir();
    std::fs::write(dir.join("goals.csv"), "customer,goal\n1,50\n2,70\n").unwrap();
    let db = Db::open(file("csv", dir.to_str().unwrap())).await;
    let schemas = db.call("schemas", json!({})).await;
    let schema = schemas[0]["name"].as_str().unwrap().to_string();
    let objects = db.call("objects", json!({ "schema": schema })).await;
    assert!(objects.to_string().contains("goals"), "{objects}");
    assert_eq!(
        db.rows("select goal from goals").await,
        json!([["50"], ["70"]])
    );
    db.done();
}

#[tokio::test]
async fn trevo_joins_saved_connections() {
    if !enabled() {
        return;
    }
    let db = Db::open(file("h2", "shop")).await;
    db.rows(SHOP).await;
    let lite = db.dir.join("goals.db");
    std::fs::File::create(&lite).unwrap();
    let goals = db
        .add(json!({ "name": "goals", "driver": "sqlite", "file": lite.to_str().unwrap() }))
        .await;
    let q = json!({ "id": goals, "session": "g", "mode": "all", "sql": "create table goals (customer integer primary key, goal real); insert into goals values (1, 50), (2, 70)" });
    db.svc.call("query", q).await.unwrap();
    let joined = db.add(json!({ "name": "all", "driver": "ansi", "noPassword": true, "jdbc": { "driver": "trevo", "sources": [
        { "alias": "shop", "connectionId": db.id },
        { "alias": "goals", "connectionId": goals, "writable": true }
    ] } })).await;
    let all = Db { id: joined, ..db };
    let schemas = all.call("schemas", json!({})).await;
    assert!(schemas.to_string().contains("shop.public"), "{schemas}");
    let sql = "select c.name, sum(o.total) as total, g.goal from shop.customers c join shop.orders o on o.customer_id = c.id join goals.goals g on g.customer = c.id group by c.name, g.goal order by c.name";
    let r = all.rows(sql).await;
    assert_eq!(r[0][0], "Ana");
    assert_eq!(r[0][1], "42.90");
    assert_eq!(r.as_array().unwrap().len(), 2);
    all.rows("update goals.goals set goal = 99 where customer = 2")
        .await;
    let refused = all.run("delete from shop.orders", json!({})).await;
    assert!(!refused[0]["error"].is_null(), "shop is not writable");
    all.done();
}

/// A transaction of the editor across two databases: both save, or neither does.
#[tokio::test]
async fn trevo_saves_in_every_database_or_in_none() {
    if !enabled() || !(servers() || std::env::var_os("SONDA_TEST_DATABASES").is_some()) {
        return;
    }
    let server = |driver: &str, port: u16| json!({ "name": driver, "driver": driver, "host": "localhost", "port": port, "database": "loja", "user": "sonda", "password": "sonda", "savePassword": true });
    let db = Db::open(server("postgres", 55432)).await;
    let mysql = db.add(server("mysql", 53306)).await;
    let table = "drop table if exists trevo_goals; create table trevo_goals (id int primary key, goal int); insert into trevo_goals values (1, 50)";
    db.rows(table).await;
    let q = json!({ "id": mysql, "session": "m", "mode": "all", "schema": "loja", "sql": table });
    db.svc.call("query", q).await.unwrap();
    let joined = db.add(json!({ "name": "all", "driver": "ansi", "noPassword": true, "jdbc": { "driver": "trevo", "sources": [
        { "alias": "pg", "connectionId": db.id, "writable": true },
        { "alias": "my", "connectionId": mysql, "writable": true }
    ] } })).await;
    let all = Db { id: joined, ..db };
    let both = "select p.goal, m.goal from pg.trevo_goals p join my.trevo_goals m on m.id = p.id";
    let change = "update pg.trevo_goals set goal = 99 where id = 1; update my.trevo_goals set goal = 99 where id = 1";
    let before = all.rows(both).await;
    for (end, saved) in [("rollback", false), ("commit", true)] {
        let changed = all.run(change, json!({ "manualCommit": true })).await;
        assert!(changed.iter().all(|r| r["error"].is_null()), "{changed:?}");
        // Another connection only sees what was saved.
        let other = json!({ "session": "other" });
        assert_eq!(all.run(both, other.clone()).await[0]["rows"], before);
        all.call("endTransaction", json!({ "session": "t", "commit": saved }))
            .await;
        let now = all.run(both, other).await[0]["rows"].clone();
        assert_eq!(now != before, saved, "{end}: {now}");
        assert_eq!(now[0][0], now[0][1], "{end}: {now}");
    }
    all.rows("execute on pg drop table trevo_goals; execute on my drop table trevo_goals")
        .await;
    all.done();
}

#[tokio::test]
async fn a_running_query_can_be_cancelled_and_mistakes_are_explained() {
    if !enabled() {
        return;
    }
    let db = std::sync::Arc::new(Db::open(file("h2", "slow")).await);
    let running = db.clone();
    let slow = tokio::spawn(async move {
        running
            .run(
                "select count(*) from system_range(1, 100000000) a, system_range(1, 1000) b",
                json!({}),
            )
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    db.call("cancel", json!({ "session": "t" })).await;
    let r = tokio::time::timeout(std::time::Duration::from_secs(20), slow)
        .await
        .expect("still running")
        .unwrap();
    assert!(!r[0]["error"].is_null());
    // The same tab goes on.
    assert_eq!(db.rows("select 1").await, json!([[1]]));

    // A server that doesn't answer says so, without a stack trace.
    let bad = json!({ "name": "x", "driver": "oracle", "host": "127.0.0.1", "port": 1, "database": "x", "user": "u", "password": "p", "jdbc": { "driver": "oracle" } });
    let e = db
        .svc
        .call("testConnection", bad)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("refused") || e.contains("ORA-"), "{e}");
    // A driver that was removed.
    let e = db
        .svc
        .call(
            "testConnection",
            json!({ "name": "x", "driver": "ansi", "jdbc": { "driver": "gone" } }),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("gone"), "{e}");
}

#[tokio::test]
async fn a_driver_of_ones_own() {
    if !enabled() {
        return;
    }
    let db = Db::open(file("h2", "first")).await;
    let jar = db
        .dir
        .join("jdbc/drivers/h2-2.4.240.jar")
        .display()
        .to_string();
    let classes = db
        .svc
        .call("driverClasses", json!({ "jars": [jar] }))
        .await
        .unwrap();
    assert_eq!(classes, json!(["org.h2.Driver"]));
    let d = db.svc.call("saveDriver", json!({ "name": "Mine", "dialect": "ansi", "kind": "file", "class": "org.h2.Driver", "url": "jdbc:h2:{file}", "files": [{ "path": jar }] })).await.unwrap();
    let id = db
        .add(file(
            d["id"].as_str().unwrap(),
            db.dir.join("mine").to_str().unwrap(),
        ))
        .await;
    let mine = Db { id, ..db };
    assert_eq!(mine.rows("select 41 + 1").await, json!([[42]]));
    let props = mine
        .svc
        .call("driverProperties", json!({ "id": "hsqldb" }))
        .await
        .unwrap();
    assert!(
        props
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "ifexists"),
        "{props}"
    );
    // Secrets among the settings never leave.
    let saved = mine.svc.call("saveConnection", json!({ "name": "s", "driver": "ansi", "savePassword": true, "jdbc": { "driver": "h2", "properties": { "accessToken": "s3cret", "MODE": "Oracle" } } })).await.unwrap();
    assert_eq!(
        saved["jdbc"]["properties"],
        json!({ "accessToken": "", "MODE": "Oracle" })
    );
    mine.done();
}

#[tokio::test]
async fn oracle_does_everything() {
    if !enabled() || !servers() {
        return;
    }
    let db = Db::open(json!({ "name": "ora", "driver": "oracle", "host": "127.0.0.1", "port": 51521, "database": "FREEPDB1", "user": "sonda", "password": "sonda", "jdbc": { "driver": "oracle" } })).await;
    // Whatever an earlier run left.
    db.rows("BEGIN\n  FOR o IN (SELECT object_name n, object_type t FROM user_objects WHERE object_type IN ('TABLE','VIEW','SEQUENCE','PROCEDURE','PACKAGE','MATERIALIZED VIEW')) LOOP\n    BEGIN EXECUTE IMMEDIATE 'DROP ' || o.t || ' \"' || o.n || '\"' || CASE WHEN o.t = 'TABLE' THEN ' CASCADE CONSTRAINTS PURGE' END; EXCEPTION WHEN OTHERS THEN NULL; END;\n  END LOOP;\nEND;\n/").await;
    db.rows("
CREATE TABLE customers (id NUMBER(10) PRIMARY KEY, name VARCHAR2(60 CHAR) NOT NULL, born DATE, notes CLOB, at TIMESTAMP WITH TIME ZONE);
COMMENT ON TABLE customers IS 'People';
INSERT INTO customers VALUES (1, 'Ana', DATE '1990-01-02', 'olá', TIMESTAMP '2024-01-02 03:04:05 -03:00');
CREATE SEQUENCE seq_x;
CREATE OR REPLACE PROCEDURE rename_it(p_id NUMBER) AS
BEGIN
  UPDATE customers SET name = 'Bia' WHERE id = p_id;
  IF SQL%ROWCOUNT = 0 THEN raise_application_error(-20001, 'nobody'); END IF;
END;
/
CREATE OR REPLACE PACKAGE pk AS
  FUNCTION f RETURN NUMBER;
END pk;
/
BEGIN rename_it(1); END;
/").await;
    let objects = db.call("objects", json!({ "schema": "SONDA" })).await;
    for (name, kind) in [
        ("CUSTOMERS", "table"),
        ("SEQ_X", "sequence"),
        ("RENAME_IT", "procedure"),
        ("PK", "package"),
    ] {
        assert!(
            objects
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["name"] == name && o["kind"] == kind),
            "{name}: {objects}"
        );
    }
    let t = db
        .call("table", json!({ "schema": "SONDA", "name": "CUSTOMERS" }))
        .await;
    assert_eq!(t["comment"], "People");
    assert!(
        t["ddl"]
            .as_str()
            .unwrap()
            .contains("CREATE TABLE \"SONDA\".\"CUSTOMERS\""),
        "{}",
        t["ddl"]
    );
    let p = db
        .call("table", json!({ "schema": "SONDA", "name": "RENAME_IT" }))
        .await;
    assert!(p["ddl"]
        .as_str()
        .unwrap()
        .contains("raise_application_error"));
    let r = db
        .rows("select id, name, born, notes, at from customers")
        .await;
    assert_eq!(
        r,
        json!([[
            1,
            "Bia",
            "1990-01-02 00:00:00",
            "olá",
            "2024-01-02 03:04:05 -03:00"
        ]])
    );
    let r = db
        .run(
            "BEGIN DBMS_OUTPUT.PUT_LINE('hello'); DBMS_OUTPUT.PUT_LINE('ação'); END;\n/",
            json!({}),
        )
        .await;
    assert_eq!(r[0]["messages"], json!(["hello", "ação"]), "{r:?}");
    // What the grid shows can be written back.
    let columns = json!([{ "name": "ID", "typeName": "NUMBER", "kind": "number" }, { "name": "BORN", "typeName": "DATE", "kind": "date" }, { "name": "AT", "typeName": "TIMESTAMP WITH TIME ZONE", "kind": "date" }, { "name": "NOTES", "typeName": "CLOB", "kind": "text" }]);
    let long = "é'".repeat(5000);
    let s = db.save("SONDA", "CUSTOMERS", columns, json!([{ "kind": "update", "key": [{ "column": "ID", "value": 1 }], "values": [
        { "column": "BORN", "value": "1991-05-06 07:08:09" }, { "column": "AT", "value": "2024-02-02 03:04:05 -03:00" }, { "column": "NOTES", "value": long }] }])).await;
    assert_eq!(s["saved"], true, "{}", s["error"]);
    assert_eq!(
        db.rows("select born, length(notes) from customers").await,
        json!([["1991-05-06 07:08:09", 10000]])
    );
    let mut d = db
        .call(
            "tableDesign",
            json!({ "schema": "SONDA", "name": "CUSTOMERS" }),
        )
        .await;
    d["columns"][1]["dataType"] = json!("VARCHAR2(90 CHAR)");
    d["columns"].as_array_mut().unwrap().push(
        json!({ "name": "CITY", "dataType": "VARCHAR2(40)", "nullable": false, "default": "'BH'" }),
    );
    let r = db.call("designTable", json!({ "design": d })).await;
    assert_eq!(r["saved"], true, "{r}");
    // Many rows at once, from CSV.
    let text: String = std::iter::once("n,d\n".to_string())
        .chain((0..250).map(|i| format!("{i},2024-01-01\n")))
        .collect();
    let r = db.call("importCsv", json!({ "schema": "SONDA", "table": "LOTS", "create": true, "text": text, "options": { "header": true }, "columns": [{ "source": 0, "target": "N", "sqlType": "NUMBER(10)" }, { "source": 1, "target": "D", "sqlType": "DATE" }] })).await;
    assert_eq!(
        (&r["rows"], &r["error"]),
        (&json!(250), &Value::Null),
        "{r}"
    );
    let hit = db
        .call(
            "searchTable",
            json!({ "schema": "SONDA", "table": "CUSTOMERS", "text": "bi" }),
        )
        .await;
    assert_eq!(hit["count"], 1, "{hit}");
    let plan = db.rows("EXPLAIN PLAN FOR select * from customers;\nSELECT plan_table_output AS plan FROM TABLE(DBMS_XPLAN.DISPLAY())").await;
    assert!(plan.to_string().contains("CUSTOMERS"), "{plan}");
    let script = db.dump("SONDA", true).await;
    db.rows(&script).await;
    // The views of the server are for its administrators.
    let dba = Db::open(json!({ "name": "dba", "driver": "oracle", "host": "127.0.0.1", "port": 51521, "database": "FREEPDB1", "user": "system", "password": "sonda", "jdbc": { "driver": "oracle" } })).await;
    administration(&dba, "oracle", "SONDA.CUSTOMERS", true).await;
    make_objects(&db, "oracle").await;
    dba.done();
    db.rows("BEGIN rename_it(1); END;\n/").await;
    assert_eq!(db.rows("select count(*) from lots").await, json!([[250]]));
    db.done();
}

#[tokio::test]
async fn sqlserver_does_everything() {
    if !enabled() || !servers() {
        return;
    }
    let db = Db::open(json!({ "name": "ms", "driver": "sqlserver", "host": "127.0.0.1", "port": 51433, "database": "master", "user": "sa", "password": "Sonda-2026", "jdbc": { "driver": "sqlserver" } })).await;
    db.rows("IF DB_ID('loja') IS NOT NULL DROP DATABASE loja\nGO\nCREATE DATABASE loja\nGO\nUSE loja\nGO\n
CREATE TABLE customers (id int IDENTITY PRIMARY KEY, name nvarchar(60) NOT NULL, born date, at datetime2, guid uniqueidentifier, bin varbinary(10), big bigint, b bit DEFAULT 1);
INSERT INTO customers (name, born, at, bin, big) VALUES (N'João 🍀', '1990-01-02', '2024-01-02 03:04:05', 0x01FF, 9007199254740994);
CREATE TABLE orders (id int PRIMARY KEY, customer_id int REFERENCES customers(id), total decimal(10,2));
GO
CREATE PROCEDURE totals AS
  SELECT 1 AS a;
  SELECT 2 AS b;
GO
CREATE VIEW v AS SELECT name FROM customers;
GO").await;
    let r = db.run("EXEC totals\nGO\nPRINT 'hello'", json!({})).await;
    assert_eq!(
        r.iter().map(|x| x["rows"].clone()).collect::<Vec<_>>(),
        [json!([[1]]), json!([[2]]), json!([])]
    );
    assert_eq!(r[2]["messages"], json!(["hello"]), "{r:?}");
    let schemas = db.call("schemas", json!({})).await;
    assert!(schemas.to_string().contains("\"loja.dbo\""), "{schemas}");
    let objects = db.call("objects", json!({ "schema": "loja.dbo" })).await;
    for (name, kind) in [
        ("customers", "table"),
        ("v", "view"),
        ("totals", "procedure"),
    ] {
        assert!(
            objects
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["name"] == name && o["kind"] == kind),
            "{objects}"
        );
    }
    let t = db
        .call("table", json!({ "schema": "loja.dbo", "name": "orders" }))
        .await;
    let fk = t["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "foreign")
        .unwrap()
        .clone();
    assert_eq!(
        (&fk["refSchema"], &fk["refTable"]),
        (&json!("loja.dbo"), &json!("customers"))
    );
    for name in ["totals", "v"] {
        let p = db
            .call("table", json!({ "schema": "loja.dbo", "name": name }))
            .await;
        assert!(p["ddl"].as_str().unwrap().contains("CREATE"), "{p}");
    }
    let r = db
        .run(
            "select name, born, at, bin, big, b from customers",
            json!({ "schema": "loja.dbo" }),
        )
        .await;
    assert_eq!(
        r[0]["rows"],
        json!([[
            "João 🍀",
            "1990-01-02",
            "2024-01-02 03:04:05.0000000",
            "X'01FF'",
            "9007199254740994",
            true
        ]]),
        "{}",
        r[0]["error"]
    );
    assert_eq!(
        db.rows("DECLARE @n int = 3; SET @n = @n + 1; SELECT @n")
            .await,
        json!([[4]])
    );
    let columns = json!([{ "name": "id", "typeName": "int identity", "kind": "number" }, { "name": "name", "typeName": "nvarchar", "kind": "text" }]);
    let s = db.save("loja.dbo", "customers", columns, json!([{ "kind": "update", "key": [{ "column": "id", "value": 1 }], "values": [{ "column": "name", "value": "Zé ação" }] }])).await;
    assert_eq!(s["saved"], true, "{}", s["error"]);
    let mut d = db
        .call(
            "tableDesign",
            json!({ "schema": "loja.dbo", "name": "orders" }),
        )
        .await;
    d["columns"][2]["dataType"] = json!("decimal(12,3)");
    d["columns"][2]["default"] = json!("5");
    d["columns"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": "note", "dataType": "nvarchar(40)", "nullable": true }));
    db.rows("use loja").await;
    let r = db.call("designTable", json!({ "design": d })).await;
    assert_eq!(r["saved"], true, "{r}");
    let hit = db
        .call(
            "searchTable",
            json!({ "schema": "loja.dbo", "table": "customers", "text": "AÇÃO" }),
        )
        .await;
    assert_eq!(hit["count"], 1, "{hit}");
    let plan = db
        .run(
            "SET SHOWPLAN_ALL ON\nGO\nselect * from loja.dbo.customers\nGO\nSET SHOWPLAN_ALL OFF",
            json!({}),
        )
        .await;
    let plan = plan.iter().find(|r| r["isQuery"] == true).expect("plan");
    assert!(
        plan["rows"].to_string().contains("Clustered Index Scan"),
        "{plan}"
    );
    // The limit of rows to show must not reach what a statement changes.
    for (sql, left) in [
        (
            "SELECT TOP 40 1 AS n INTO loja.dbo.many FROM sys.all_columns",
            40,
        ),
        (
            "INSERT INTO loja.dbo.many SELECT TOP 40 1 AS n FROM sys.all_columns",
            80,
        ),
        ("WITH m AS (SELECT * FROM loja.dbo.many) DELETE FROM m", 0),
    ] {
        db.run(sql, json!({ "limit": 5 })).await;
        assert_eq!(
            db.rows("SELECT count(*) FROM loja.dbo.many").await,
            json!([[left]]),
            "{sql}"
        );
    }
    db.rows("DROP TABLE loja.dbo.many").await;
    // Rows with their own numbers, in a table that numbers by itself.
    let r = db.call("importCsv", json!({ "schema": "loja.dbo", "table": "customers", "create": false, "text": "id,name\n70,Caio\n71,Duda\n", "options": { "header": true }, "columns": [{ "source": 0, "target": "id", "sqlType": "int" }, { "source": 1, "target": "name", "sqlType": "nvarchar(50)" }] })).await;
    assert_eq!((&r["rows"], &r["error"]), (&json!(2), &Value::Null), "{r}");
    assert_eq!(
        db.rows("select name from loja.dbo.customers where id = 71")
            .await,
        json!([["Duda"]])
    );
    let script = db.dump("loja.dbo", true).await;
    db.rows(&script).await;
    assert_eq!(db.rows("EXEC totals").await, json!([[2]]));
    administration(&db, "sqlserver", "loja.dbo.customers", true).await;
    make_objects(&db, "sqlserver").await;
    db.done();
}

/// The queries the administration screens use, taken from where they are.
fn screen_sql(list: &str, engine: &str) -> Option<String> {
    let ts = include_str!("../../../frontend/src/lib/sql/serverSql.ts");
    let list = ts.split(&format!("export const {list}:")).nth(1)?;
    let list = &list[..list.find("\n};")?];
    let sql = list.split(&format!("\n  {engine}: `")).nth(1)?;
    Some(sql[..sql.find('`')?].replace("\\\\", "\\"))
}

/// The panel, the sessions, the locks and the accounts of a server.
async fn administration(db: &Db, engine: &str, table: &str, settings: bool) {
    for list in ["SESSIONS", "WAITS", "HELD", "HEAVY"] {
        if let Some(sql) = screen_sql(list, engine) {
            db.rows(&sql).await;
        }
    }
    if let Some(sql) = screen_sql("HEAVY", &format!("{engine}_store")) {
        db.rows(&sql).await;
    }
    let st = db.call("serverStats", json!({})).await;
    assert_eq!(st["notes"], json!([]), "{engine}");
    let metrics = st["metrics"].as_array().unwrap();
    assert!(metrics.iter().all(|m| m["label"] != ""), "{st}");
    assert!(metrics.len() > 1, "{st}");
    assert_eq!(!st["settings"].as_array().unwrap().is_empty(), settings);

    let change = |c: Value| db.call("changeUser", json!({ "change": c, "dryRun": false }));
    let names = |l: &Value| -> Vec<String> {
        l["users"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| u["name"].as_str().unwrap().to_string())
            .collect()
    };
    let list = db.call("users", json!({})).await;
    assert_eq!(list["limited"], false, "{list}");
    for (name, role) in [("sonda_ana", false), ("sonda_team", true)] {
        let old = names(&list)
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(name));
        if let Some(old) = old {
            change(json!({ "action": "drop", "name": old, "role": role })).await;
        }
    }
    let r = change(json!({ "action": "create", "name": "sonda_ana", "password": "Passw0rd'x", "login": true, "options": [] })).await;
    assert!(!r["statements"].to_string().contains("Passw0rd"), "{r}");
    change(json!({ "action": "create", "name": "sonda_team", "login": false, "options": [] }))
        .await;
    let list = db.call("users", json!({})).await;
    let find = |n: &str| {
        names(&list)
            .into_iter()
            .find(|x| x.eq_ignore_ascii_case(n))
            .unwrap_or_else(|| panic!("{n}: {list}"))
    };
    let (ana, team) = (find("sonda_ana"), find("sonda_team"));
    assert!(
        list["users"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["current"] == true),
        "{list}"
    );
    change(json!({ "action": "password", "name": ana, "password": "Other-pass-2" })).await;
    change(json!({ "action": "grant", "name": ana, "privileges": ["SELECT", "INSERT"], "scope": "table", "object": table, "grantable": engine != "h2", "revoke": false })).await;
    change(json!({ "action": "role", "name": ana, "role": team, "revoke": false })).await;
    let p = db.call("userPrivileges", json!({ "name": ana })).await;
    let on_table = |p: &Value| {
        p.as_array()
            .unwrap()
            .iter()
            .filter(|x| {
                x["scope"] == "table" && x["object"].as_str().unwrap().eq_ignore_ascii_case(table)
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(
        on_table(&p)[0]["privileges"].to_string().contains("SELECT"),
        "{p}"
    );
    let list = db.call("users", json!({})).await;
    let of = list["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["name"] == ana.as_str())
        .unwrap();
    assert_eq!(of["memberOf"], json!([team]), "{of}");
    change(json!({ "action": "grant", "name": ana, "privileges": ["SELECT", "INSERT"], "scope": "table", "object": table, "grantable": engine == "sqlserver", "revoke": true })).await;
    change(json!({ "action": "role", "name": ana, "role": team, "revoke": true })).await;
    let p = db.call("userPrivileges", json!({ "name": ana })).await;
    assert!(on_table(&p).is_empty(), "{p}");
    change(json!({ "action": "drop", "name": team, "role": true })).await;
    change(json!({ "action": "drop", "name": ana })).await;
}

#[tokio::test]
async fn small_databases_have_administration() {
    if !enabled() {
        return;
    }
    let mut cfg = file("h2", "admin");
    cfg["user"] = json!("SA");
    let db = Db::open(cfg).await;
    db.rows("CREATE TABLE t (id INTEGER PRIMARY KEY)").await;
    administration(&db, "h2", "PUBLIC.T", true).await;
    db.done();
    let mut cfg = file("hsqldb", "admin");
    cfg["user"] = json!("SA");
    let db = Db::open(cfg).await;
    db.rows("CREATE TABLE t (id INTEGER PRIMARY KEY)").await;
    administration(&db, "hsqldb", "PUBLIC.T", true).await;
    db.done();
    for id in ["derby", "duckdb"] {
        let mut cfg = file(id, "admin");
        if id == "derby" {
            cfg["jdbc"]["url"] = json!("jdbc:derby:memory:admin");
            cfg["jdbc"]["properties"] = json!({ "create": "true" });
        }
        let db = Db::open(cfg).await;
        db.rows("CREATE TABLE t (id INTEGER PRIMARY KEY)").await;
        let st = db.call("serverStats", json!({})).await;
        assert_eq!(st["notes"], json!([]), "{id}");
        assert!(!st["metrics"].as_array().unwrap().is_empty(), "{st}");
        db.done();
    }
}

/// Every change of the table editor, then the code of what isn't a table.
async fn structure(db: &Db, schema: &str, upper: bool, extra: &str, objects: &[(&str, &str)]) {
    let n = |s: &str| {
        if upper {
            s.to_uppercase()
        } else {
            s.to_string()
        }
    };
    db.rows("CREATE TABLE things (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(20), qty INTEGER DEFAULT 1 NOT NULL, gone INTEGER)").await;
    db.rows("INSERT INTO things VALUES (1, 'a', 5, 0)").await;
    let design = |table: String| async move {
        db.call("tableDesign", json!({ "schema": schema, "name": table }))
            .await
    };
    let save = |d: Value| async move {
        let r = db.call("designTable", json!({ "design": d })).await;
        assert_eq!(r["saved"], true, "{r}");
    };
    let mut d = design(n("things")).await;
    let cols = d["columns"].as_array_mut().unwrap();
    cols.remove(3);
    cols[1]["name"] = json!(n("title"));
    cols[1]["dataType"] = json!("VARCHAR(50)");
    cols[1]["nullable"] = json!(false);
    cols[2]["nullable"] = json!(true);
    cols[2]["default"] = json!("7");
    cols.push(json!({ "name": n("city"), "dataType": "VARCHAR(10)", "nullable": true, "default": "'BH'" }));
    save(d).await;
    db.rows("INSERT INTO things (id, title) VALUES (2, 'a longer title than twenty')")
        .await;
    assert_eq!(
        db.rows("SELECT id, title, qty, city FROM things ORDER BY id")
            .await,
        json!([
            [1, "a", 5, "BH"],
            [2, "a longer title than twenty", 7, "BH"]
        ])
    );
    let mut d = design(n("things")).await;
    let cols = d["columns"].as_array().unwrap();
    assert_eq!(
        (&cols[1]["nullable"], &cols[2]["nullable"]),
        (&json!(false), &json!(true))
    );
    d["name"] = json!(n("stuff"));
    d["columns"][2]["default"] = Value::Null;
    save(d).await;
    assert_eq!(db.rows("SELECT count(*) FROM stuff").await, json!([[2]]));

    db.rows(extra).await;
    let list = db.call("objects", json!({ "schema": schema })).await;
    for (name, kind) in objects {
        let name = n(name);
        let has = |o: &Value| o["name"] == name.as_str() && o["kind"] == *kind;
        assert!(list.as_array().unwrap().iter().any(has), "{name}: {list}");
        let t = db
            .call("table", json!({ "schema": schema, "name": name }))
            .await;
        let ddl = t["ddl"].as_str().unwrap();
        assert!(ddl.starts_with("CREATE"), "{t}");
        // The code shown must work when it is run again.
        let drop = json!([format!(
            "DROP {} {name}",
            if *kind == "function" { "MACRO" } else { kind }
        )]);
        db.rows(drop[0].as_str().unwrap()).await;
        db.rows(ddl).await;
    }
}

#[tokio::test]
async fn small_databases_change_their_structure() {
    if !enabled() {
        return;
    }
    let db = Db::open(file("h2", "s")).await;
    structure(
        &db,
        "PUBLIC",
        true,
        "CREATE SEQUENCE sq START WITH 5; CREATE VIEW vw AS SELECT id FROM stuff",
        &[("sq", "sequence"), ("vw", "view")],
    )
    .await;
    db.done();
    let mut cfg = file("hsqldb", "s");
    cfg["user"] = json!("SA");
    let db = Db::open(cfg).await;
    structure(&db, "PUBLIC", true, "CREATE SEQUENCE sq START WITH 5; CREATE VIEW vw AS SELECT id FROM stuff;\nCREATE TRIGGER tg AFTER INSERT ON stuff DELETE FROM stuff WHERE id > 99", &[("sq", "sequence"), ("tg", "trigger"), ("vw", "view")]).await;
    db.done();
    let mut cfg = file("derby", "s");
    cfg["user"] = json!("APP");
    cfg["jdbc"]["url"] = json!("jdbc:derby:memory:s");
    cfg["jdbc"]["properties"] = json!({ "create": "true" });
    let db = Db::open(cfg).await;
    structure(&db, "APP", true, "CREATE SEQUENCE sq START WITH 5; CREATE VIEW vw AS SELECT id FROM stuff;\nCREATE TRIGGER tg AFTER INSERT ON stuff FOR EACH STATEMENT DELETE FROM stuff WHERE id > 99", &[("tg", "trigger"), ("vw", "view")]).await;
    db.done();
    let db = Db::open(file("duckdb", "s")).await;
    structure(&db, "main", false, "CREATE SEQUENCE sq START WITH 5; CREATE VIEW vw AS SELECT id FROM stuff; CREATE MACRO twice(x) AS x * 2", &[("sq", "sequence"), ("vw", "view"), ("twice", "function")]).await;
    db.done();
}

/// Creates what the "create" window writes, the file being kept by its tests.
async fn make_objects(db: &Db, engine: &str) {
    let all: Value =
        serde_json::from_str(include_str!("../../../dev/fixtures/new_objects.json")).unwrap();
    let case = &all[engine];
    let mut all = vec![case["table"].as_str().unwrap()];
    for m in case["made"].as_array().unwrap() {
        all.extend(
            m["sql"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap()),
        );
    }
    for sql in all {
        let r = db.run(sql, json!({ "mode": "exact" })).await;
        assert!(
            r[0]["error"].is_null(),
            "{engine}: {sql}\n{}",
            r[0]["error"]
        );
    }
    let list = db
        .call("objects", json!({ "schema": case["schema"] }))
        .await;
    for m in case["made"].as_array().unwrap() {
        let kind = m["kind"].as_str().unwrap();
        // Derby's own catalog of sequences isn't listed by the driver.
        if kind == "schema" || (engine == "derby" && kind == "sequence") {
            continue;
        }
        let found = list
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["name"] == m["name"] && o["kind"] == kind);
        assert!(found, "{engine}: {kind} {} is not in {list}", m["name"]);
    }
}

#[tokio::test]
async fn small_databases_create_objects() {
    if !enabled() {
        return;
    }
    for id in ["h2", "hsqldb", "derby", "duckdb"] {
        let mut cfg = file(id, "m");
        match id {
            "hsqldb" => cfg["user"] = json!("SA"),
            "derby" => {
                cfg["user"] = json!("APP");
                cfg["jdbc"]["url"] = json!("jdbc:derby:memory:m");
                cfg["jdbc"]["properties"] = json!({ "create": "true" });
            }
            _ => {}
        }
        let db = Db::open(cfg).await;
        make_objects(&db, id).await;
        db.done();
    }
}

/// PostgreSQL through its Java driver, with a key instead of a password. The
/// rest of Sonda has to treat it as the PostgreSQL it already knows.
#[tokio::test]
async fn kerberos_logs_in_to_postgres() {
    if !enabled() || !(servers() || std::env::var_os("SONDA_TEST_DATABASES").is_some()) {
        return;
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dev/company");
    let db = Db::open(json!({
        "name": "krb", "driver": "postgres", "host": "localhost", "port": 55434, "database": "loja", "user": "", "noPassword": true,
        "jdbc": { "driver": "postgresql", "kerberos": { "principal": "ana@SONDA.TEST", "keytab": dev.join("out/ana.keytab"), "conf": dev.join("krb5.conf") } }
    }))
    .await;
    assert_eq!(db.rows("SELECT current_user::text").await, json!([["ana"]]));
    db.rows("DROP SCHEMA IF EXISTS krb CASCADE; CREATE SCHEMA krb; CREATE TABLE krb.people (id int PRIMARY KEY, name text); INSERT INTO krb.people VALUES (1, 'A'), (2, 'B'), (3, 'C'); CREATE TYPE krb.mood AS ENUM ('ok', 'bad'); CREATE FUNCTION krb.one() RETURNS int LANGUAGE sql AS 'SELECT 1'; CREATE VIEW krb.v AS SELECT id FROM krb.people; CREATE TABLE krb.pets (id serial PRIMARY KEY, name text NOT NULL, owner int REFERENCES krb.people, mood krb.mood DEFAULT 'ok', born date, tags text[], extra jsonb); INSERT INTO krb.pets (name, owner, tags, extra) VALUES ('Rex', 1, '{a,b}', '{\"k\": 1}')").await;
    let r = db
        .run("DO $$ BEGIN RAISE NOTICE 'hello'; END $$", json!({}))
        .await;
    assert!(r[0]["messages"].to_string().contains("hello"), "{r:?}");
    let list = db.call("objects", json!({ "schema": "krb" })).await;
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|o| o["name"] == "pets" && o["kind"] == "table"),
        "{list}"
    );
    for (name, kind) in [
        ("mood", "type"),
        ("one", "function"),
        ("v", "view"),
        ("pets_id_seq", "sequence"),
    ] {
        assert!(
            list.as_array()
                .unwrap()
                .iter()
                .any(|o| o["name"] == name && o["kind"] == kind),
            "{name}: {list}"
        );
        let ddl = db
            .call("table", json!({ "schema": "krb", "name": name }))
            .await["ddl"]
            .to_string();
        assert!(ddl.contains("CREATE"), "{ddl}");
    }
    let t = db
        .call("table", json!({ "schema": "krb", "name": "pets" }))
        .await;
    assert_eq!(t["columns"].as_array().unwrap().len(), 7, "{t}");
    assert!(t["constraints"].to_string().contains("people"), "{t}");
    let page = db
        .run(
            "SELECT * FROM krb.people ORDER BY id",
            json!({ "limit": 2 }),
        )
        .await;
    assert_eq!(page[0]["rows"], json!([[1, "A"], [2, "B"]]), "{page:?}");
    assert_eq!(page[0]["truncated"], true);
    // The values read as they do without the driver.
    let values = "SELECT true, 1::int8, 9007199254740993, 1.50, 1.5::float8, 'NaN'::float8, '{a,b}'::text[], '\\x01ff'::bytea, '2024-01-02 03:04:05+00'::timestamptz AT TIME ZONE 'UTC', '1 day 02:00'::interval, '{\"k\": 1}'::jsonb, 'x'::char(3), B'101', '[1,5)'::int4range, 12.5::money, '10.0.0.1'::inet, NULL::int";
    let direct = Db::open(json!({ "name": "d", "driver": "postgres", "host": "127.0.0.1", "port": 55434, "database": "loja", "user": "sonda", "password": "sonda", "sslMode": "disable" })).await;
    let (a, b) = (
        db.run(values, json!({})).await,
        direct.run(values, json!({})).await,
    );
    assert_eq!(a[0]["rows"], b[0]["rows"]);
    assert_eq!(a[0]["columns"], b[0]["columns"]);
    direct.done();
    let script = db.dump("krb", true).await;
    db.rows(&script).await;
    assert_eq!(
        db.rows("SELECT name, tags::text, extra->>'k' FROM krb.pets")
            .await,
        json!([["Rex", "{a,b}", "1"]])
    );
    db.rows("DROP SCHEMA krb CASCADE").await;
    db.done();
}
