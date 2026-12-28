use std::time::Duration;

use esp_idf_svc::hal::{
    gpio::{Gpio0, Gpio1, Gpio17, Gpio18},
    peripherals::Peripherals,
    uart::{UartConfig, UartDriver},
    units::Hertz,
};
use firmware::{ble::BleServer, log_event, transport::uart::UartTransport};
use obdient::{
    error::ObdError,
    session::{self, SessionConfig, SessionEvent},
    status::DeviceStatus,
};

const READ_TIMEOUT: Duration = Duration::from_millis(100);
const SESSION_RESTART_DELAY: Duration = Duration::from_secs(5);

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals: Peripherals = Peripherals::take()?;
    let tx: Gpio17 = peripherals.pins.gpio17;
    let rx: Gpio18 = peripherals.pins.gpio18;
    let uart_config: UartConfig = UartConfig::new().baudrate(Hertz(38_400));
    let uart: UartDriver = UartDriver::new(
        peripherals.uart1,
        tx,
        rx,
        Option::<Gpio0>::None,
        Option::<Gpio1>::None,
        &uart_config,
    )?;

    let mut uart_transport: UartTransport = UartTransport::new(uart, READ_TIMEOUT);
    let session_config: SessionConfig = SessionConfig::default();

    let mut device_status: DeviceStatus = DeviceStatus::default();
    let mut ble_server: BleServer = BleServer::start(&device_status)?;

    loop {
        let result: Result<(), ObdError> =
            session::run(&mut uart_transport, &session_config, |event| {
                handle_event(event, &mut device_status, &mut ble_server)
            });

        if device_status.apply_session_end(&result) {
            ble_server.notify_status(&device_status);
        }

        match result {
            Ok(()) => log::warn!("no PIDs left to poll, restarting in {SESSION_RESTART_DELAY:?}"),
            Err(error) => {
                log::error!("session ended: {error}, restarting in {SESSION_RESTART_DELAY:?}")
            }
        }
        std::thread::sleep(SESSION_RESTART_DELAY);
    }
}

fn handle_event(event: SessionEvent, device_status: &mut DeviceStatus, ble_server: &mut BleServer) {
    if device_status.apply_event(&event) {
        ble_server.notify_status(device_status);
    }
    if let SessionEvent::Report(report) = &event {
        ble_server.notify_readings(&report.readings);
    }
    log_event(event);
}
