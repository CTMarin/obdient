mod ble;
mod known_boards;
mod snapshot;

use tauri::AppHandle;

/// Called from the page with `invoke("connect")`. An `Err` rejects the promise there.
#[tauri::command]
async fn connect(app: AppHandle) -> Result<(), String> {
    ble::connect(app)
        .await
        .map_err(|error| format!("{error:#}"))
}

/// Called from the page with `invoke("disconnect")`.
#[tauri::command]
async fn disconnect() -> Result<(), String> {
    ble::disconnect()
        .await
        .map_err(|error| format!("{error:#}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_blec::init())
        .setup(|app| {
            let app: AppHandle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = ble::connect_to_known_board(app).await {
                    log::warn!("can't look for the known boards: {error:#}");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![connect, disconnect])
        .run(tauri::generate_context!())
        .expect("the Tauri application starts");
}
