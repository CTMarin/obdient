use std::{fs, io, path::PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "known-boards.json";

/// A board that the app connects to on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownBoard {
    pub address: String,
}

/// The list is empty until the first connection.
pub fn load(app: &AppHandle) -> anyhow::Result<Vec<KnownBoard>> {
    match fs::read(file_path(app)?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(error) => Err(error.into()),
    }
}

pub fn add(app: &AppHandle, address: &str) -> anyhow::Result<()> {
    let mut boards: Vec<KnownBoard> = load(app)?;

    if boards.iter().any(|board| board.address == address) {
        return Ok(());
    }

    boards.push(KnownBoard {
        address: address.to_string(),
    });

    fs::create_dir_all(app.path().app_data_dir()?)?;
    fs::write(file_path(app)?, serde_json::to_vec_pretty(&boards)?)?;
    Ok(())
}

fn file_path(app: &AppHandle) -> anyhow::Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join(FILE_NAME))
}
