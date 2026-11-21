mod image;
mod provision;

use std::path::PathBuf;

use tauri::{AppHandle, Emitter};

#[tauri::command]
async fn inspect_clip(path: PathBuf) -> Result<provision::Clip, String> {
    tauri::async_runtime::spawn_blocking(move || provision::inspect_clip(&path))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
async fn export_images(
    app: AppHandle,
    request: provision::ExportRequest,
) -> Result<provision::ExportResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        provision::export(request, |message| {
            let _ = app.emit("export-progress", message);
        })
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| format!("{error:#}"))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![inspect_clip, export_images])
        .run(tauri::generate_context!())
        .expect("run Video Sync Installer");
}
