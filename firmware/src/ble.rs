use std::sync::Arc;

use esp32_nimble::{
    BLEAdvertisementData, BLEAdvertising, BLECharacteristic, BLEConnDesc, BLEDevice, BLEServer,
    BLEService, NimbleProperties, NimbleSub,
    utilities::{BleUuid, mutex::Mutex},
    uuid128,
};
use obdient::{
    pid::Reading,
    status::DeviceStatus,
    wire_format::{encode_readings, encode_status},
};

const DEVICE_NAME: &str = "obdient";
const DEVICE_INFORMATION_SERVICE_UUID: BleUuid = BleUuid::Uuid16(0x180A);
const FIRMWARE_VERSION_UUID: BleUuid = BleUuid::Uuid16(0x2A26);
const FIRMWARE_VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVICE_UUID: BleUuid = uuid128!("EEA10001-75B0-4912-A0B6-D5C23B017CC6");
const READINGS_UUID: BleUuid = uuid128!("EEA10002-75B0-4912-A0B6-D5C23B017CC6");
const STATUS_UUID: BleUuid = uuid128!("EEA10003-75B0-4912-A0B6-D5C23B017CC6");
const MIN_MTU: u16 = 31;

pub struct BleServer {
    readings: Arc<Mutex<BLECharacteristic>>,
    status: Arc<Mutex<BLECharacteristic>>,
    sequence: u16,
}

impl BleServer {
    pub fn start(initial_status: &DeviceStatus) -> anyhow::Result<Self> {
        // BLE init
        let ble_device: &mut BLEDevice = BLEDevice::take();
        BLEDevice::set_device_name(DEVICE_NAME)?;

        // GATT
        let server: &mut BLEServer = ble_device.get_server();
        let service: Arc<Mutex<BLEService>> = server.create_service(SERVICE_UUID);

        let readings: Arc<Mutex<BLECharacteristic>> = service
            .lock()
            .create_characteristic(READINGS_UUID, NimbleProperties::NOTIFY);
        let status: Arc<Mutex<BLECharacteristic>> = service.lock().create_characteristic(
            STATUS_UUID,
            NimbleProperties::READ | NimbleProperties::NOTIFY,
        );

        status.lock().set_value(&encode_status(initial_status));
        readings
            .lock()
            .on_subscribe(|_characteristic, desc, subscription| {
                log_subscription("readings", desc, subscription);
                if !subscription.is_empty() && desc.mtu() < MIN_MTU {
                    log::warn!(
                        "MTU {} is below {MIN_MTU}, readings may arrive cut",
                        desc.mtu()
                    );
                }
            });
        status
            .lock()
            .on_subscribe(|_characteristic, desc, subscription| {
                log_subscription("status", desc, subscription);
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

        let device_information: Arc<Mutex<BLEService>> =
            server.create_service(DEVICE_INFORMATION_SERVICE_UUID);
        device_information
            .lock()
            .create_characteristic(FIRMWARE_VERSION_UUID, NimbleProperties::READ)
            .lock()
            .set_value(FIRMWARE_VERSION.as_bytes());

        server.start()?;

        // GAP
        let ble_advertising: &Mutex<BLEAdvertising> = ble_device.get_advertising();
        ble_advertising.lock().set_data(
            BLEAdvertisementData::new()
                .name(DEVICE_NAME)
                .add_service_uuid(SERVICE_UUID),
        )?;
        ble_advertising.lock().start()?;

        Ok(Self {
            readings,
            status,
            sequence: 0,
        })
    }

    pub fn notify_readings(&mut self, readings: &[Reading]) {
        let message: Vec<u8> = encode_readings(self.sequence, readings);
        self.readings.lock().set_value(&message).notify();
        self.sequence = self.sequence.wrapping_add(1);
    }

    pub fn notify_status(&self, status: &DeviceStatus) {
        log::info!("status: {status:?}");
        self.status
            .lock()
            .set_value(&encode_status(status))
            .notify();
    }
}

fn log_subscription(characteristic_name: &str, desc: &BLEConnDesc, subscription: NimbleSub) {
    log::info!(
        "subscribe: characteristic={characteristic_name} conn_handle={} flags={subscription:?} mtu={}",
        desc.conn_handle(),
        desc.mtu()
    );
}
