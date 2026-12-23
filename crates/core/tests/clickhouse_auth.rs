//! ClickHouse logins without a password, against a stand-in server that
//! answers like ClickHouse does: user `default` gets in only with an empty
//! key, and any other key is refused with code 194.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sonda_core::Service;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Starts the stand-in server and returns its port and the keys it received.
async fn server() -> (u16, Arc<Mutex<Vec<Option<String>>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let keys = Arc::new(Mutex::new(Vec::new()));
    let seen = keys.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                // Headers, then the body by its length.
                let head_end = loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let header = |name: &str| {
                    head.lines().skip(1).find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.trim()
                            .eq_ignore_ascii_case(name)
                            .then(|| v.trim().to_string())
                    })
                };
                let len: usize = header("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                while buf.len() < head_end + 4 + len {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let user = header("x-clickhouse-user").unwrap_or_else(|| "default".into());
                let key = header("x-clickhouse-key");
                seen.lock().unwrap().push(key.clone());
                let (status, body) = if user == "default" && key.as_deref().unwrap_or("").is_empty()
                {
                    (
                        "200 OK",
                        "version()\tcurrentDatabase()\tcurrentUser()\nString\tString\tString\n25.3.2.39\tdefault\tdefault\n"
                            .to_string(),
                    )
                } else {
                    (
                        "516 Unknown",
                        format!("Code: 194. DB::Exception: {user}: Authentication failed: password is incorrect, or there is no user with such name. (REQUIRED_PASSWORD) (version 25.3.2.39 (official build))\n"),
                    )
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/tab-separated-values; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (port, keys)
}

fn temp_store() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sonda-ch-auth-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("connections.json")
}

fn config(port: u16, password: Value, extra: Value) -> Value {
    let mut c = json!({
        "id": "", "name": "Clickhouse PRD/STG", "driver": "clickhouse", "host": "localhost",
        "port": port, "database": "", "user": "default", "password": password,
        "savePassword": true, "sslMode": "disable", "readOnly": true
    });
    for (k, v) in extra.as_object().unwrap() {
        c[k] = v.clone();
    }
    c
}

#[tokio::test]
async fn a_null_or_empty_password_logs_in_with_an_empty_key() {
    let (port, keys) = server().await;
    for password in [Value::Null, json!("")] {
        let svc = Service::new(Some(temp_store()));
        let cfg = config(port, password.clone(), json!({}));
        let info = svc
            .call("testConnection", cfg.clone())
            .await
            .unwrap_or_else(|e| panic!("test with {password}: {e:#}"));
        assert_eq!(info["user"], "default");

        let saved = svc.call("saveConnection", cfg).await.unwrap();
        let id = saved["id"].as_str().unwrap();
        svc.call("connect", json!({ "id": id, "password": null }))
            .await
            .unwrap_or_else(|e| panic!("connect with {password}: {e:#}"));
    }
    let keys = keys.lock().unwrap();
    assert!(!keys.is_empty());
    assert!(
        keys.iter().all(|k| k.as_deref().unwrap_or("").is_empty()),
        "a key was sent: {keys:?}"
    );
}

#[tokio::test]
async fn no_password_ignores_one_typed_earlier() {
    let (port, _) = server().await;
    let svc = Service::new(Some(temp_store()));
    // A wrong password typed for this run only stays in memory…
    let saved = svc
        .call(
            "saveConnection",
            config(port, json!("null"), json!({ "savePassword": false })),
        )
        .await
        .unwrap();
    let id = saved["id"].as_str().unwrap().to_string();
    let err = svc
        .call("connect", json!({ "id": id }))
        .await
        .expect_err("the typed password should be refused");
    assert!(format!("{err:#}").contains("Authentication failed"));

    // …and saying the user has no password stops it from being sent.
    let saved = svc
        .call(
            "saveConnection",
            config(port, Value::Null, json!({ "id": id, "noPassword": true })),
        )
        .await
        .unwrap();
    assert_eq!(saved["noPassword"], true);
    assert_eq!(saved["hasPassword"], false);
    svc.call("connect", json!({ "id": id }))
        .await
        .unwrap_or_else(|e| panic!("connect: {e:#}"));
    let test = config(port, Value::Null, json!({ "id": id, "noPassword": true }));
    svc.call("testConnection", test).await.unwrap();

    // It is kept in the file, so the next start knows it too.
    let listed = svc.call("listConnections", json!({})).await.unwrap();
    assert_eq!(listed[0]["noPassword"], true);
}

#[tokio::test]
async fn saving_the_password_keeps_the_one_typed_in_this_run() {
    let (port, _) = server().await;
    let svc = Service::new(Some(temp_store()));
    let saved = svc
        .call(
            "saveConnection",
            config(port, json!("s3cret"), json!({ "savePassword": false })),
        )
        .await
        .unwrap();
    assert_eq!(saved["hasPassword"], false);
    let id = saved["id"].as_str().unwrap();
    // Turning on "save password" without typing it again saves the typed one,
    // so the list says what will be used.
    let saved = svc
        .call(
            "saveConnection",
            config(port, Value::Null, json!({ "id": id })),
        )
        .await
        .unwrap();
    assert_eq!(saved["hasPassword"], true);
}
