use std::time::Duration;

use esp32_nimble::{BLEAdvertisementData, BLEDevice};

const DEVICE_NAME: &str = "obdient";

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let ble_device: &mut BLEDevice = BLEDevice::take();
    BLEDevice::set_device_name(DEVICE_NAME)?;
    let ble_advertising = ble_device.get_advertising();
    ble_advertising
        .lock()
        .set_data(BLEAdvertisementData::new().name(DEVICE_NAME))?;

    ble_device.get_server().start()?;
    ble_advertising.lock().start()?;

    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

