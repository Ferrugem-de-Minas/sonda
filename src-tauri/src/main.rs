// Sonda desktop: the same interface as the web mode, with the core called
// directly through Tauri commands instead of HTTP.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use sonda_core::Service;
use tauri::{Manager, State};

type App = Arc<Service>;

#[tauri::command]
async fn rpc(app: State<'_, App>, method: String, params: Value) -> Result<Value, String> {
    app.call(&method, params)
        .await
        .map_err(|e| format!("{e:#}"))
}

/// Writes the complete result of `sql` to `path`. The path comes from the
/// save dialog, which only the user can fill in.
#[tauri::command]
async fn export_csv(
    app: State<'_, App>,
    id: String,
    sql: String,
    schema: Option<String>,
    path: PathBuf,
) -> Result<u64, String> {
    let file = File::create(&path).map_err(|e| format!("Não consegui criar o arquivo: {e}"))?;
    let result = app
        .export_csv(&id, &sql, schema.as_deref(), BufWriter::new(file))
        .await;
    result.map_err(|e| {
        // Don't leave a half-written file behind.
        let _ = std::fs::remove_file(&path);
        format!("{e:#}")
    })
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            let service: App = Arc::new(Service::new(Some(dir.join("connections.json"))));
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![rpc, export_csv])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Sonda");
}
