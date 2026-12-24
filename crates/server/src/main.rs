//! Sonda web mode: serves the same interface as the desktop app in a browser,
//! backed by the same core. Listens on 127.0.0.1 only.
//!
//!   sonda-server [--port 7878] [--dist path/to/frontend/dist] [--store connections.json] [--keychain]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use sonda_core::application::backup::DumpArg;
use sonda_core::domain::export::ExportArg;
use sonda_core::Service;
use tower_http::services::{ServeDir, ServeFile};

type App = Arc<Service>;

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

/// Rejects requests whose Host or Origin is not local (DNS rebinding and
/// cross-site requests from other pages open in the browser).
fn local_only(headers: &HeaderMap) -> Result<(), Response> {
    let ok = |v: &str| {
        let host = v
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        let host = host.split('/').next().unwrap_or("");
        let name = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host);
        matches!(name, "localhost" | "127.0.0.1" | "[::1]")
    };
    let host_ok = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(ok)
        .unwrap_or(false);
    let origin_ok = headers
        .get(header::ORIGIN)
        .and_then(|h| h.to_str().ok())
        .map(ok)
        .unwrap_or(true);
    let json_ok = headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .map(|c| c.starts_with("application/json"))
        .unwrap_or(false);
    if host_ok && origin_ok && json_ok {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, "forbidden").into_response())
    }
}

async fn rpc(
    State(app): State<App>,
    Path(method): Path<String>,
    headers: HeaderMap,
    Json(params): Json<Value>,
) -> Response {
    if let Err(r) = local_only(&headers) {
        return r;
    }
    match app.call(&method, params).await {
        Ok(v) => Json(json!({ "ok": true, "result": v })).into_response(),
        Err(e) => Json(json!({ "ok": false, "error": format!("{e:#}") })).into_response(),
    }
}

async fn export(State(app): State<App>, headers: HeaderMap, Json(params): Json<Value>) -> Response {
    if let Err(r) = local_only(&headers) {
        return r;
    }
    let req: ExportArg = match serde_json::from_value(params) {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let mut buf: Vec<u8> = Vec::new();
    match app.export(&req, &mut buf).await {
        Ok(_) => Response::builder()
            .header(header::CONTENT_TYPE, req.format.mime())
            .header(
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"resultado.{}\"",
                    req.format.extension()
                ),
            )
            .body(Body::from(buf))
            .unwrap(),
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    }
}

/// Header values must be ASCII; the page reads this back with decodeURIComponent.
fn percent(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The schema copy comes back as a file; its counts ride in headers.
async fn dump(State(app): State<App>, headers: HeaderMap, Json(params): Json<Value>) -> Response {
    if let Err(r) = local_only(&headers) {
        return r;
    }
    let req: DumpArg = match serde_json::from_value(params) {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let mut buf: Vec<u8> = Vec::new();
    match app.dump(&req, &mut buf).await {
        Ok(sum) => Response::builder()
            .header(header::CONTENT_TYPE, "application/sql; charset=utf-8")
            .header(
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"copia.sql\"",
            )
            .header("x-sonda-tables", sum.tables)
            .header("x-sonda-rows", sum.rows)
            .header("x-sonda-other", sum.other)
            .header(
                "x-sonda-notes",
                percent(&serde_json::to_string(&sum.notes).unwrap_or_default()),
            )
            .body(Body::from(buf))
            .unwrap(),
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    }
}

/// Where the frame of a report starts.
async fn report_shell() -> Response {
    use sonda_core::domain::report::{POLICY, SHELL};
    let mut r = axum::response::Html(SHELL).into_response();
    r.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static(POLICY),
    );
    r
}

#[tokio::main]
async fn main() {
    // `sonda-server --mcp-db --store <file> <id>`: the assistant's read-only
    // database server, over stdin and stdout.
    if std::env::args().nth(1).as_deref() == Some("--mcp-db") {
        let store = arg("--store").map(PathBuf::from).expect("--store");
        let id = std::env::args().next_back().expect("id");
        if let Err(e) =
            sonda_core::mcp::run_from_env(store, arg("--bundled").map(PathBuf::from), id).await
        {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
        return;
    }
    let port: u16 = arg("--port").and_then(|p| p.parse().ok()).unwrap_or(7878);
    let dist = arg("--dist")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("frontend/dist"));
    let store = arg("--store").map(PathBuf::from);
    let mut service = Service::new(store);
    let bundled = arg("--bundled").map(PathBuf::from);
    if let Some(folder) = &bundled {
        service = service.with_bundled(folder);
    }
    if std::env::args().any(|a| a == "--keychain") {
        service = service.with_vault(sonda_core::infrastructure::vault::Vault::system());
    }
    if let Ok(exe) = std::env::current_exe() {
        let store = service.store_path().display().to_string();
        let mut args = vec!["--mcp-db".into(), "--store".into(), store];
        if let Some(folder) = &bundled {
            args.extend(["--bundled".into(), folder.display().to_string()]);
        }
        service = service.with_mcp_command(exe, args);
    }
    let app: App = Arc::new(service);

    let static_files = ServeDir::new(&dist).fallback(ServeFile::new(dist.join("index.html")));
    let router = Router::new()
        .route("/api/rpc/{method}", post(rpc))
        .route("/api/export", post(export))
        .route("/api/dump", post(dump))
        .route("/report-shell", axum::routing::get(report_shell))
        // CSV imports arrive in the request body.
        .layer(DefaultBodyLimit::max(256 << 20))
        .fallback_service(static_files)
        // The same limits as the desktop window: nothing from other sites, except the maps.
        .layer(axum::middleware::map_response(|mut r: Response| async move {
            // The frame of a report brings its own, which is stricter.
            r.headers_mut().entry(header::CONTENT_SECURITY_POLICY).or_insert(
                axum::http::HeaderValue::from_static("default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https://tile.openstreetmap.org; font-src 'self' data:; worker-src 'self' blob:; frame-ancestors 'none'"),
            );
            r
        }))
        .with_state(app);

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("porta em uso");
    println!("Sonda em http://{addr}");
    axum::serve(listener, router).await.unwrap();
}
