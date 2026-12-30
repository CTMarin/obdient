mod ble;
mod snapshot;

use tauri::AppHandle;

/// Called from the page with `invoke("connect")`. An `Err` rejects the promise there.
#[tauri::command]
async fn connect(app: AppHandle) -> Result<(), String> {
    ble::connect(app)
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
        .invoke_handler(tauri::generate_handler![connect])
        .run(tauri::generate_context!())
        .expect("the Tauri application starts");
}
