# ESP32-S3 firmware

Back to the [README](../README.md).

`firmware/` runs the same driver on an ESP32-S3 (ESP32-S3-DevKitC-1) with ESP-IDF (Rust std). It polls the adapter over the board's UART with the same polling loop as the CLI (`session::run`), writes the readings to the ESP-IDF log and sends them to a phone over [BLE](#ble), with the status of the adapter and the vehicle. On the bench a USB-UART adapter stands in for a UART ELM327, so the board talks UART and the emulator answers from the computer at the other end of the cable. In the car, the laptop bridges that same adapter to a USB ELM327 (see [Real car through the laptop](#real-car-through-the-laptop)).

It needs the Xtensa Rust toolchain and two tools:

```sh
cargo install --locked espup ldproxy cargo-espflash
espup install                      # then load ~/export-esp.sh in your shell profile
```

## Wiring

UART0 is the console and the flashing port, so the firmware uses UART1, at 38400 baud (the ELM327 default):

| ESP32-S3    | USB-UART adapter |
|-------------|------------------|
| GPIO17 (TX) | RX               |
| GPIO18 (RX) | TX               |
| GND         | GND              |

The ESP32-S3 pins are 3.3 V only. Set the adapter to 3.3 V logic (mine, an FT232RL board, has a jumper for it) and leave its VCC pin unconnected. On the bench the board and the adapter also share ground through the laptop's USB ports, so a missing GND wire goes unnoticed there, and wiring the board's GND to the adapter's VCC by mistake shorts the adapter's 3.3 V output, so it stops transmitting. In the car the GND wire is the only common ground.

## Running it

Start the emulator on the adapter's serial port:

```sh
elm -p /dev/cu.usbserial-XXXX -a 38400
```

On macOS use the `/dev/cu.*` device: opening `/dev/tty.*` waits for the carrier-detect line.

Then build, flash and open the monitor:

```sh
cd firmware
cargo espflash flash --monitor --baud 921600
```

```
W (4107) firmware: PID FuelTankLevel: not supported by vehicle
I (4167) firmware: 620 rpm
I (4177) firmware: 4 km/h
I (4177) firmware: 83 °C
I (4177) firmware: 100.0 %
I (4177) firmware: ----------------
```

- The first build downloads ESP-IDF v6.1 and its tools into `firmware/.embuild/`, so it takes a while.
- Flash with `cargo espflash`, not `cargo run`. It writes the bootloader and partition table built by ESP-IDF together with the app. With Wi-Fi the app is bigger than 1 MB, so the firmware uses ESP-IDF's large single-app partition table.
- If a session ends, because the AT setup fails, the reconnect attempts run out or no PID is left to poll, the firmware logs it and starts a new session 5 s later. The board never stops polling on its own.

## Examples

`firmware/examples/` has four more programs. Flash one with `--example`, for example `cargo espflash flash --monitor --baud 921600 --example uart_at`.

| Example     | What it does |
|-------------|--------------|
| `uart_echo` | Checks the wiring. It echoes every byte it receives and sends `esp32 alive` when nothing arrives for 1 s. Open the adapter's port with a serial terminal (`screen /dev/cu.usbserial-XXXX 38400`) and type: the text shows up in the board's log and comes back to the terminal. |
| `uart_at`   | Checks the link to the emulator or an adapter. It sends `ATI` every 2 s and logs the answer. |
| `wifi_tcp`  | Polls the emulator over Wi-Fi and TCP instead, with obdient's `TcpTransport`. |
| `ble_counter` | Checks BLE. It advertises as `obdient`, serves one custom GATT service and sends a test counter to the phone once per second. See [BLE](#ble). |

`wifi_tcp` reads the Wi-Fi credentials and the emulator's address at compile time from the environment. Put them in `firmware/.env`, which git ignores:

```sh
WIFI_SSID=...
WIFI_PASS=...
OBD_TCP_ADDRESS=192.168.1.20:35000   # the computer running the emulator
```

Start the emulator with `elm -n 35000`, then:

```sh
cd firmware
set -a; source .env; set +a
cargo espflash flash --monitor --baud 921600 --example wifi_tcp
```

The ESP32-S3 only does 2.4 GHz Wi-Fi, and the emulator has to accept connections from the network, not only from `localhost`.

## Real car through the laptop

A USB ELM327 can't be wired to the board, since both are USB devices. So in the car the laptop joins the two serial ports with `socat`: the board talks UART to the FT232RL at 38400 baud, and `socat` forwards every byte to the vLinker at 115200.

```sh
socat -d -d -v /dev/cu.usbserial-<FT232RL>,ispeed=38400,ospeed=38400,rawer,clocal=1 /dev/cu.usbserial-<vLinker>,ispeed=115200,ospeed=115200,rawer,clocal=1
```

- Each side keeps its own baud rate.
- socat 1.8 on macOS has no `b38400` option, so use `ispeed` and `ospeed`.
- `-v` prints the bytes in each direction (`>` board to adapter, `<` adapter to board). `-d -d` only prints notices.
- Start `socat` before the board, because the AT setup runs right after boot.
- `socat` exits if one of the devices disappears.

## UART transport

`UartTransport` (`firmware/src/transport/uart.rs`) implements obdient's `Transport` trait over the ESP-IDF UART driver, so the protocol, poller and session code didn't change. It lives in the firmware because that driver only exists on the ESP32. A read that gets nothing within the timeout (`ESP_ERR_TIMEOUT`) becomes `TransportError::Timeout`. There's no connection to reopen, so `reconnect` only clears the receive buffer.

## BLE

BLE goes through NimBLE, the ESP-IDF Bluetooth host Espressif recommends when only BLE is needed (the ESP32-S3 has no Bluetooth Classic anyway), with the `esp32-nimble` crate. It's enabled in `sdkconfig.defaults`, so every binary is built with it, and the linker drops it from the ones that don't use it.

The board is the GATT server and the phone the client. It serves one custom service with two characteristics, and the standard Device Information service:

| UUID                                   | What                                   | Properties |
|----------------------------------------|----------------------------------------|------------|
| `EEA10001-75B0-4912-A0B6-D5C23B017CC6` | The custom service                     |            |
| `EEA10002-75B0-4912-A0B6-D5C23B017CC6` | Readings, in the [wire format](wire-format.md) | Notify |
| `EEA10003-75B0-4912-A0B6-D5C23B017CC6` | Status, in the [wire format](wire-format.md) | Read, notify |
| `0x180A`                               | Device Information                     |            |
| `0x2A26`                               | Firmware version, as text              | Read       |

The custom UUIDs share one random base and only differ in digits 5 to 8, so the ones that belong together are easy to spot. The short ones are assigned by the Bluetooth SIG, so any BLE app knows what they mean. The advertising packet carries the name and the service UUID, and the board advertises again after every disconnect. It takes one phone at a time: while one is connected, it doesn't advertise.

After each polling cycle the board sends the readings as one notification, if the phone is subscribed to them. When the vehicle or the adapter stops answering, there are no readings and the notifications stop. Readings can't be read on demand, because the last value could be old and the message has no timestamp to tell.

Status tells the phone why there are no readings: the adapter doesn't answer, or the vehicle doesn't. The board keeps it up to date, so a phone that has just connected can read it, and notifies it only when it changes. A session that fails again and again while the adapter is away doesn't repeat it.

The polling doesn't depend on the phone, which can leave at any moment. A client has to do this each time it connects:

1. Subscribe to Readings and Status. The board doesn't remember the subscriptions of the last connection.
2. Read Status, to know the current state without waiting for a change.
3. Look at the sequence number of the readings. A jump is the number of messages missed while it was away. If it starts again near 0, the board has restarted.

The firmware version is the one in `firmware/Cargo.toml`. The code is in `firmware/src/ble.rs`.

The `ble_counter` example checks BLE without an adapter. It serves the same service with a test counter instead, `EEA100FF-…`: a `u32` in little-endian that the phone can read, and that the board notifies once per second.

To try it with nRF Connect on a phone:

```sh
cd firmware
cargo espflash flash --monitor --baud 921600                         # live readings
cargo espflash flash --monitor --baud 921600 --example ble_counter   # test counter
```

1. Find `obdient` in the scanner and connect.
2. Open the custom service and subscribe to a characteristic (the icon with several down arrows). nRF Connect shows Readings and Status as raw bytes, because it doesn't know the format. For the counter, show the value as UInt32 to read it as a number.
3. The board logs each status change, and each connect, subscription and disconnect, with the connection parameters, the MTU and the disconnect reason. It warns if the MTU is too small for a message with all the readings.

- iOS caches the services of a device. If nRF Connect shows old services after a reflash, turn Bluetooth off and on in the phone's settings.
- The address in the connect log is a random one that iOS changes over time, so it doesn't identify the phone.
- Known gap: if a connection fails before it's complete, the board may not advertise again until it's reset. I found it by reading the source of NimBLE and `esp32-nimble` 0.14.0 and have never seen it happen. The fix belongs in the crate.

## What I checked on the board

- Over UART it logs the same readings as `wifi_tcp` against the same emulator, cycle by cycle, and reports when the vehicle stops responding (`engineoff`).
- Over Wi-Fi it also reads the same values as the CLI, reconnects when the emulator is stopped and started again, and gives up on a connect after 5 s.
- A UART has no connection, so a gone adapter only makes the line go silent. The driver counts a command that gets no byte at all within 2 s as a lost connection (see Silent adapter in [design](design.md#decisions)). With the emulator stopped:
  - `connection lost: adapter sent nothing before the response timeout` 2.1 s after the first unanswered command.
  - Four failed reconnect attempts, each a silent `ATI` (2.1 s) plus the backoff, and `session ended: ..., restarting in 5s` 25.5 s after the loss. There's no "attempt 5/5" line: the last attempt's error is the one `session ended` shows.
  - Then a new session every 7.1 s (the 5 s wait plus the silent `ATI`), without a reset.
  - With the emulator back, the next session read again 3.8 s after it started.
- If the adapter answers again during the reconnect attempts, the session carries on and logs `reconnected`. On the board, the emulator came back during the last attempt and the readings followed 1 s later.
- The emulator doesn't exit when its serial device disappears: it keeps looping on read errors. After plugging the adapter back in, stop it and start it again.
- On the 2012 Volkswagen, through the laptop bridge, it reads the same values as the CLI: idle around 780 rpm, revs up to 2432 rpm, one cycle about every 1.27 s. Unplugging the adapter from the car gives `CAN ERROR` on every PID for two cycles, then the readings come back without a reset. Since then a cycle like that is reported as the vehicle not responding; I haven't re-checked it in the car. With the ignition off it reports that the vehicle is not responding, and it picks up again once the engine starts.
- Every board reset puts one stray byte on the TX line. The emulator ignores it, but a real ELM327 keeps it until the next CR, so it read `<byte>ATZ` and answered `?`, and the session ended. The driver now sends a throwaway `ATI` before `ATZ` to absorb it (see [design](design.md#decisions)).
- Over BLE, nRF Connect on an iPhone finds `ble_counter` as `obdient` with its service UUID. After subscribing, the counter goes up once per second, and it stops after unsubscribing. When the phone disconnects, from the app or by turning Bluetooth off (`Remote User Terminated Connection` and `Connection Timeout` in the log), the board advertises again and the phone reconnects without a reset. The MTU is 256, negotiated about 330 ms after connecting.
- Live readings over BLE, with the emulator over UART: two notifications, once decoded, matched the values in the board's log for the same cycle. The sequence number kept counting through a session restart and while the phone was disconnected, and the polling kept its pace (about 1.08 s per cycle) with and without a phone.
- Status over BLE, with the emulator over UART and nRF Connect:
  - It went from connected to vehicle unavailable with `engineoff`, and back when the engine started. A phone that connected in between read the right state.
  - With the emulator stopped, the status changed to adapter unavailable once, while three sessions in a row failed. With the emulator back, it went to connecting and then to connected, just before the first readings.
  - The fuel tank level, which the emulator doesn't support, wasn't in the list.
- A phone that goes away, with the emulator over UART:
  - Without a goodbye (I forced a restart of the iPhone), the board logged `Connection Timeout` and the polling kept its pace. The phone then connected again without a reset of the board.
  - `ble_counter`, changed to send about 1000 notifications per second, didn't panic or reset when the phone disconnected while it was sending. The `resource exhaustion` warnings it logs only mean that the radio can't keep up with that rate.
- nRF Connect read the firmware version (`0.1.0`), and showed it as raw bytes.
