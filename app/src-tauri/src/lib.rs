mod ble;
mod history;
mod known_boards;
mod snapshot;
mod trip;

use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

use tauri::{AppHandle, Manager, State};

use crate::{history::History, trip::Trip};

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

/// Called from the page with `invoke("restart_trip")`.
#[tauri::command]
fn restart_trip(history: State<'_, Mutex<History>>) {
    history
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .restart_trip();
}

/// Called from the page with `invoke("continue_previous_trip")`.
#[tauri::command]
fn continue_previous_trip(history: State<'_, Mutex<History>>) -> Result<(), String> {
    history
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .continue_previous_trip()
        .map_err(|error| error.to_string())
}

/// Called from the page with `invoke("can_continue_trip")`.
#[tauri::command]
fn can_continue_trip(history: State<'_, Mutex<History>>) -> Result<bool, String> {
    history
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .can_continue_trip()
        .map_err(|error| error.to_string())
}

/// Called from the page with `invoke("trips")`.
#[tauri::command]
fn trips(history: State<'_, Mutex<History>>) -> Result<Vec<Trip>, String> {
    history
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .trips()
        .map_err(|error| error.to_string())
}

fn open_history(app: &AppHandle) -> anyhow::Result<History> {
    let directory: PathBuf = app.path().app_data_dir()?;
    fs::create_dir_all(&directory)?;
    Ok(History::open(&directory.join("history.db"))?)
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
            match open_history(&app) {
                Ok(history) => {
                    app.manage(Mutex::new(history));
                }
                Err(error) => log::error!("can't open the history: {error:#}"),
            }
            tauri::async_runtime::spawn(async move {
                if let Err(error) = ble::connect_to_known_board(app).await {
                    log::warn!("can't look for the known boards: {error:#}");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            connect,
            disconnect,
            restart_trip,
            continue_previous_trip,
            can_continue_trip,
            trips
        ])
        .run(tauri::generate_context!())
        .expect("the Tauri application starts");
}
