use std::{sync::Arc, time::Duration};

use esp32_nimble::{
    BLEAdvertisementData, BLEAdvertising, BLECharacteristic, BLEDevice, BLEServer, BLEService,
    NimbleProperties,
    utilities::{BleUuid, mutex::Mutex},
    uuid128,
};

const DEVICE_NAME: &str = "obdient";
const SERVICE_UUID: BleUuid = uuid128!("EEA10001-75B0-4912-A0B6-D5C23B017CC6");
const COUNTER_UUID: BleUuid = uuid128!("EEA100FF-75B0-4912-A0B6-D5C23B017CC6");

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    // BLE init
    let ble_device: &mut BLEDevice = BLEDevice::take();
    BLEDevice::set_device_name(DEVICE_NAME)?;

    // GATT
    let server: &mut BLEServer = ble_device.get_server();
    let service: Arc<Mutex<BLEService>> = server.create_service(SERVICE_UUID);
    let counter_characteristic: Arc<Mutex<BLECharacteristic>> =
        service.lock().create_characteristic(
            COUNTER_UUID,
            NimbleProperties::READ | NimbleProperties::NOTIFY,
        );
    counter_characteristic.lock().set_value(&0u32.to_le_bytes());
    counter_characteristic
        .lock()
        .on_subscribe(|_characteristic, desc, subscription| {
            log::info!(
                "subscribe: conn_handle={} flags={:?} mtu={}",
                desc.conn_handle(),
                subscription,
                desc.mtu()
            )
        });
    server.on_connect(|_server, desc| {
        log::info!(
            "connect: conn_handle={} address={} interval={} latency={} timeout={}",
            desc.conn_handle(),
            desc.address(),
            desc.interval(),
            desc.latency(),
            desc.timeout()
        )
    });
    server.on_disconnect(|desc, reason| {
        log::info!(
            "disconnect: conn_handle={} reason={reason:?}",
            desc.conn_handle()
        )
    });
    server.start()?;
    server.ble_gatts_show_local();

    // GAP
    let ble_advertising: &Mutex<BLEAdvertising> = ble_device.get_advertising();
    ble_advertising.lock().set_data(
        BLEAdvertisementData::new()
            .name(DEVICE_NAME)
            .add_service_uuid(SERVICE_UUID),
    )?;
    ble_advertising.lock().start()?;

    let mut counter: u32 = 0;
    loop {
        std::thread::sleep(Duration::from_secs(1));

        counter += 1;
        counter_characteristic
            .lock()
            .set_value(&counter.to_le_bytes())
            .notify();
    }
}
