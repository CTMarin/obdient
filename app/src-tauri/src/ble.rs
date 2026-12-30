use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use obdient::wire_format::{DecodeError, decode_readings, decode_status};
use tauri::{AppHandle, Emitter};
use tauri_plugin_blec::{
    Connection, OnDisconnectHandler, get_handler,
    models::{BleDevice, ScanFilter},
};
use tokio::sync::mpsc;
use uuid::{Uuid, uuid};

use crate::snapshot::Snapshot;

const SERVICE_UUID: Uuid = uuid!("eea10001-75b0-4912-a0b6-d5c23b017cc6");
const READINGS_UUID: Uuid = uuid!("eea10002-75b0-4912-a0b6-d5c23b017cc6");
const STATUS_UUID: Uuid = uuid!("eea10003-75b0-4912-a0b6-d5c23b017cc6");
const SCAN_TIMEOUT_MS: u64 = 10_000;

/// Finds the device, connects to it and sends its messages to the page until it disconnects.
pub async fn connect(app: AppHandle) -> anyhow::Result<()> {
    let handler = get_handler()?;
    if handler.is_connected() {
        return Ok(());
    }

    let device: BleDevice = find_device().await?;
    log::info!("found: {} {}", device.name, device.address);

    let view: View = View::new(app);
    let disconnected_view: View = view.clone();
    let connection: Connection = handler
        .connect(
            &device.address,
            OnDisconnectHandler::from_sync(move || {
                log::info!("disconnected");
                disconnected_view.update(Snapshot::disconnect);
            }),
            false,
        )
        .await?;
    log::info!("connected: mtu={}", connection.mtu().await?);

    if let Err(error) = receive_messages(&connection, &view).await {
        connection.disconnect().await?;
        return Err(error);
    }
    Ok(())
}

async fn find_device() -> anyhow::Result<BleDevice> {
    let handler = get_handler()?;
    let (sender, mut receiver) = mpsc::channel::<Vec<BleDevice>>(1);
    handler
        .discover(
            Some(sender),
            SCAN_TIMEOUT_MS,
            ScanFilter::Service(SERVICE_UUID),
            false,
        )
        .await?;

    // The channel closes when the scan ends.
    while let Some(devices) = receiver.recv().await {
        if let Some(device) = devices.into_iter().next() {
            handler.stop_scan().await?;
            return Ok(device);
        }
    }
    anyhow::bail!("no obdient device found. Is it on, and is no other client connected to it?")
}

async fn receive_messages(connection: &Connection, view: &View) -> anyhow::Result<()> {
    // The status is only notified when it changes: subscribe before reading it, so a change in
    // between isn't lost.
    let status_view: View = view.clone();
    connection
        .subscribe(STATUS_UUID, Some(SERVICE_UUID), move |bytes: Vec<u8>| {
            status_view.show_status(&bytes);
        })
        .await?;
    view.show_status(
        &connection
            .recv_data(STATUS_UUID, Some(SERVICE_UUID))
            .await?,
    );

    let readings_view: View = view.clone();
    connection
        .subscribe(READINGS_UUID, Some(SERVICE_UUID), move |bytes: Vec<u8>| {
            readings_view.show_readings(&bytes);
        })
        .await?;
    Ok(())
}

/// The snapshot of one connection, sent to the page after every change.
#[derive(Clone)]
struct View {
    app: AppHandle,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl View {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            snapshot: Arc::new(Mutex::new(Snapshot::new())),
        }
    }

    fn show_status(&self, bytes: &[u8]) {
        match decode_status(bytes) {
            Ok(message) => {
                log::info!("status: {message:?}");
                self.update(|snapshot| snapshot.apply_status(&message));
            }
            Err(error) => log_malformed("status", error),
        }
    }

    fn show_readings(&self, bytes: &[u8]) {
        match decode_readings(bytes) {
            Ok(message) => {
                log::info!("readings: {message:?}");
                self.update(|snapshot| snapshot.apply_readings(&message));
            }
            Err(error) => log_malformed("readings", error),
        }
    }

    fn update(&self, change: impl FnOnce(&mut Snapshot)) {
        let mut snapshot: MutexGuard<'_, Snapshot> =
            self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut snapshot);
        if let Err(error) = self.app.emit("snapshot", &*snapshot) {
            log::warn!("can't update the page: {error}");
        }
    }
}

fn log_malformed(message_name: &str, error: DecodeError) {
    log::warn!("can't decode the {message_name}: {error}");
}
