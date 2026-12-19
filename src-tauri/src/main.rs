// Sonda desktop: the same interface as the web mode, with the core called
// directly through Tauri commands instead of HTTP.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use sonda_core::service::{DumpArg, ExportArg};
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
    let file = File::create(&path).map_err(|e| format!("Não consegui criar o arquivo: {e}"))?;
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
    let file = File::create(&path).map_err(|e| format!("Não consegui criar o arquivo: {e}"))?;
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
    let bytes = std::fs::read(&path).map_err(|e| format!("Não consegui abrir o arquivo: {e}"))?;
    if bytes.len() > 50 << 20 {
        return Err("O arquivo tem mais de 50 MB.".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Saves the editor text to the path the user picked in the save dialog.
#[tauri::command]
fn write_text_file(path: PathBuf, text: String) -> Result<(), String> {
    std::fs::write(&path, text).map_err(|e| format!("Não consegui salvar o arquivo: {e}"))
}

/// Saves a picture made in the page (a `data:` URL, base64) to the picked path.
#[tauri::command]
fn write_data_url(path: PathBuf, url: String) -> Result<(), String> {
    use base64::Engine;
    let data = url
        .split_once(";base64,")
        .map(|(_, d)| d)
        .ok_or("Formato de imagem inesperado.")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("Imagem inválida: {e}"))?;
    std::fs::write(&path, bytes).map_err(|e| format!("Não consegui salvar o arquivo: {e}"))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            // Saved passwords go to the system keychain when there is one.
            let service: App = Arc::new(
                Service::new(Some(dir.join("connections.json")))
                    .with_vault(sonda_core::vault::Vault::system()),
            );
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            rpc,
            export_file,
            dump_file,
            read_text_file,
            write_text_file,
            write_data_url
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Sonda");
}
