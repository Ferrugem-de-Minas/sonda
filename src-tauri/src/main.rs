// Sonda desktop: the same interface as the web mode, with the core called
// directly through Tauri commands instead of HTTP.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod mcp;
mod updater;

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use sonda_core::application::backup::DumpArg;
use sonda_core::domain::export::ExportArg;
use sonda_core::Service;
use tauri::{Manager, State};

type App = Arc<Service>;

#[tauri::command]
async fn rpc(app: State<'_, App>, method: String, params: Value) -> Result<Value, String> {
    app.call(&method, params)
        .await
        .map_err(|e| format!("{e:#}"))
}

/// Writes the complete result of a query to `path`. The path comes from
/// the save dialog, which only the user can fill in.
#[tauri::command]
async fn export_file(app: State<'_, App>, req: Value, path: PathBuf) -> Result<u64, String> {
    let req: ExportArg = serde_json::from_value(req).map_err(|e| e.to_string())?;
    let file = File::create(&path).map_err(|e| {
        sonda_core::trf!(
            "Não consegui criar o arquivo: {e}",
            "Couldn't create the file: {e}"
        )
    })?;
    let result = app.export(&req, BufWriter::new(file)).await;
    result.map_err(|e| {
        // Don't leave a half-written file behind.
        let _ = std::fs::remove_file(&path);
        format!("{e:#}")
    })
}

/// Writes the schema copy straight to the file the user picked.
#[tauri::command]
async fn dump_file(app: State<'_, App>, req: Value, path: PathBuf) -> Result<Value, String> {
    let req: DumpArg = serde_json::from_value(req).map_err(|e| e.to_string())?;
    let file = File::create(&path).map_err(|e| {
        sonda_core::trf!(
            "Não consegui criar o arquivo: {e}",
            "Couldn't create the file: {e}"
        )
    })?;
    match app.dump(&req, BufWriter::new(file)).await {
        Ok(sum) => serde_json::to_value(sum).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(format!("{e:#}"))
        }
    }
}

/// Opens a .sql file the user picked in the open dialog.
#[tauri::command]
fn read_text_file(path: PathBuf) -> Result<String, String> {
    let bytes = std::fs::read(&path).map_err(|e| {
        sonda_core::trf!(
            "Não consegui abrir o arquivo: {e}",
            "Couldn't open the file: {e}"
        )
    })?;
    if bytes.len() > 50 << 20 {
        return Err(sonda_core::i18n::tr(
            "O arquivo tem mais de 50 MB.",
            "The file is larger than 50 MB.",
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads a file the terminal asked for, to import it.
#[tauri::command]
async fn read_file(path: PathBuf) -> Result<tauri::ipc::Response, String> {
    let fail = |e: std::io::Error| {
        sonda_core::trf!(
            "Não consegui abrir o arquivo: {e}",
            "Couldn't open the file: {e}"
        )
    };
    if std::fs::metadata(&path).map_err(fail)?.len() > 200 << 20 {
        return Err(sonda_core::i18n::tr(
            "O arquivo tem mais de 200 MB.",
            "The file is larger than 200 MB.",
        )
        .into());
    }
    Ok(tauri::ipc::Response::new(
        std::fs::read(&path).map_err(fail)?,
    ))
}

/// A piece of a file the terminal asked for, so that a large one is never whole in the memory.
#[tauri::command]
async fn read_file_part(path: PathBuf, from: u64, to: u64) -> Result<tauri::ipc::Response, String> {
    use std::io::{Read, Seek, SeekFrom};
    let read = || {
        let mut f = std::fs::File::open(&path)?;
        f.seek(SeekFrom::Start(from))?;
        let mut piece = vec![];
        f.take(to.saturating_sub(from).min(16 << 20))
            .read_to_end(&mut piece)?;
        Ok::<_, std::io::Error>(piece)
    };
    read()
        .map(tauri::ipc::Response::new)
        .map_err(|e| cannot_open(&e))
}

#[tauri::command]
fn file_size(path: PathBuf) -> Result<u64, String> {
    std::fs::metadata(path)
        .map(|m| m.len())
        .map_err(|e| cannot_open(&e))
}

fn cannot_open(e: &std::io::Error) -> String {
    sonda_core::trf!(
        "Não consegui abrir o arquivo: {e}",
        "Couldn't open the file: {e}"
    )
}

/// Whether saving to `path` would replace something.
#[tauri::command]
fn path_exists(path: PathBuf) -> bool {
    path.exists()
}

/// Saves the editor text to the path the user picked in the save dialog.
#[tauri::command]
fn write_text_file(path: PathBuf, text: String) -> Result<(), String> {
    std::fs::write(&path, text).map_err(|e| {
        sonda_core::trf!(
            "Não consegui salvar o arquivo: {e}",
            "Couldn't save the file: {e}"
        )
    })
}

/// Saves a picture made in the page (a `data:` URL, base64) to the picked path.
#[tauri::command]
fn write_data_url(path: PathBuf, url: String) -> Result<(), String> {
    use base64::Engine;
    let data = url
        .split_once(";base64,")
        .map(|(_, d)| d)
        .ok_or(sonda_core::i18n::tr(
            "Formato de imagem inesperado.",
            "Unexpected image format.",
        ))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| sonda_core::trf!("Imagem inválida: {e}", "Invalid image: {e}"))?;
    std::fs::write(&path, bytes).map_err(|e| {
        sonda_core::trf!(
            "Não consegui salvar o arquivo: {e}",
            "Couldn't save the file: {e}"
        )
    })
}

/// Opens a page saved by the app with the browser of the system.
#[tauri::command]
fn open_page(path: PathBuf) -> Result<(), String> {
    let page = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("html"));
    if !page || !path.is_absolute() || !path.is_file() {
        return Err(sonda_core::i18n::tr(
            "O arquivo não está mais lá.",
            "The file is no longer there.",
        )
        .into());
    }
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut c = std::process::Command::new(program);
    c.arg(&path);
    // The AppImage's own libraries would break the browser.
    if std::env::var_os("APPIMAGE").is_some() {
        for v in [
            "LD_LIBRARY_PATH",
            "GTK_PATH",
            "GIO_MODULE_DIR",
            "GDK_PIXBUF_MODULE_FILE",
            "GSETTINGS_SCHEMA_DIR",
        ] {
            c.env_remove(v);
        }
    }
    let mut child = c.spawn().map_err(|e| {
        sonda_core::trf!(
            "Não consegui abrir o navegador: {e}",
            "Couldn't open the browser: {e}"
        )
    })?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `sonda --mcp-db --store <file> <id>`: the read-only database server the
/// assistant's Claude Code process starts. Runs instead of the window.
fn mcp_mode() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--mcp-db") {
        return false;
    }
    let value = |name: &str| {
        let i = args.iter().position(|a| a == name)?;
        args.get(i + 1).map(PathBuf::from)
    };
    let (store, bundled) = (value("--store"), value("--bundled"));
    let (Some(store), Some(id)) = (store, args.last().cloned()) else {
        eprintln!("uso: sonda --mcp-db --store <arquivo> <id>");
        std::process::exit(2);
    };
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    if let Err(e) = rt.block_on(sonda_core::mcp::run_from_env(store, bundled, id)) {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
    true
}

fn main() {
    if mcp_mode() {
        return;
    }
    // `sonda mcp`: the server that lets Claude Code in the terminal use the open app.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return mcp::stdio();
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("report", |_, _| {
            tauri::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .header(
                    "Content-Security-Policy",
                    sonda_core::domain::report::POLICY,
                )
                .body(sonda_core::domain::report::SHELL.as_bytes().to_vec())
                .expect("a fixed answer")
        })
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            // Saved passwords go to the system keychain when there is one.
            let store = dir.join("connections.json");
            let mut service = Service::new(Some(store.clone()))
                .with_vault(sonda_core::infrastructure::vault::Vault::system());
            // What the installer brought.
            let bundled = app
                .path()
                .resource_dir()
                .unwrap_or_default()
                .join("bundled");
            service = service.with_bundled(&bundled);
            // The assistant starts this same program as its database server.
            if let Ok(exe) = std::env::current_exe() {
                service = service.with_mcp_command(
                    exe,
                    vec![
                        "--mcp-db".into(),
                        "--store".into(),
                        store.display().to_string(),
                        "--bundled".into(),
                        bundled.display().to_string(),
                    ],
                );
            }
            let service: App = Arc::new(service);
            app.manage(service);
            app.manage(mcp::McpState::default());
            mcp::start(app.handle());
            updater::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            rpc,
            export_file,
            dump_file,
            read_text_file,
            write_text_file,
            write_data_url,
            read_file,
            read_file_part,
            file_size,
            path_exists,
            open_page,
            mcp::mcp_command,
            mcp::mcp_attention,
            mcp::mcp_ready,
            mcp::mcp_reply
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o Sonda")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                mcp::stop();
                updater::install_on_exit(app);
            }
        });
}
