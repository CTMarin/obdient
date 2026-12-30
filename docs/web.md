# Web page

Back to the [README](../README.md).

`web/` is a page that shows the readings and the state of the device in a browser. The data comes from the board over BLE, with Web Bluetooth, or from a simulator in the page.

It is plain HTML and JavaScript, without Node or a bundler. The messages are decoded by `obdient` itself, compiled to WebAssembly, so the format has one implementation for the firmware and the page.

| Path             | What it is |
|------------------|------------|
| `web/index.html`, `web/style.css` | The page |
| `web/main.js`    | Decodes the messages and updates the page |
| `web/dashboard.js` | Decides what to show: which values are live, old or not available |
| `web/bluetooth.js` | Connects to the board and receives its messages |
| `web/simulator.js` | A fake device that sends the bytes of the [wire format](wire-format.md) |
| `web/wasm/`      | The `obdient-web` crate: exports the decoders of `obdient::wire_format` to JavaScript |
| `web/pkg/`       | The generated module. Not in git |

## Setup

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
```

The version of `wasm-bindgen-cli` has to be the same as the one of `wasm-bindgen` in `web/wasm/Cargo.lock`. When the crate is updated, install the matching CLI.

## Build and run

```sh
cd web/wasm
cargo build --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir ../pkg target/wasm32-unknown-unknown/debug/obdient_web.wasm
```

`cargo build` compiles the Rust code, and `wasm-bindgen` writes the JavaScript module that loads it. Run both after every change in Rust, or the page keeps the old code.

Then serve `web/`:

```sh
cd ..
python3 -m http.server 8000 --bind 127.0.0.1
```

Open `http://localhost:8000`. Opening the file directly doesn't work, because browsers don't load modules from `file://`. If the page fails after a change, reload it without the cache (`Cmd+Shift+R` on macOS): the browser can mix old and new files.

## What it shows

Press **Connect to the board**, or **Start simulation** if you don't have one. With the simulator, **Simulated situation** shows what the device can report: a value the vehicle doesn't offer, a reading that fails, messages that stop, or no adapter or vehicle.

- **Old reading:** the last value stays on the page, but it isn't live. It wasn't in the last message, no message has arrived for 3 seconds, or the vehicle, the adapter or the connection is gone.
- **Not available:** the vehicle doesn't offer the value.
- **Waiting:** no reading has arrived yet.

The tests of these rules need Node, but no packages:

```sh
cd web
node --test dashboard.test.js
```

## Connecting to the board

Web Bluetooth works in Chrome and Chromium on a computer, and in Chrome on Android. It doesn't work in Firefox or Safari, and Chrome on the iPhone doesn't have it either. Some iPhone apps, such as Bluefy, add it to their own browser; I haven't tried them. The page has to be on `localhost` or HTTPS; `http://` with the IP of the computer isn't enough. Without Web Bluetooth, only the simulator is available.

The browser opens a chooser with the devices that advertise the service of the [firmware](firmware.md#ble). After you choose the board, `bluetooth.js`:

1. Subscribes to the status and then reads it, so a change in between isn't lost.
2. Subscribes to the readings.
3. Reads the firmware version from the Device Information service.

When the board goes away, the page shows it as disconnected and keeps the last values as old. It doesn't reconnect on its own: press the button again.

## The JavaScript API

```js
import init, { decode_readings, decode_status, DeviceState, MetricKind } from "./pkg/obdient_web.js";

await init();
```

- **`decode_readings(bytes)`** takes a `Uint8Array` and returns `sequence` and `values`, a list of `kind` and `value`.
- **`decode_status(bytes)`** returns `state` and `offered_metrics`. `state` is `undefined` if this version doesn't know it.
- Both throw an `Error` if the message is malformed or has an unknown version. The module keeps working after that.
- `kind` and `state` are numbers. `MetricKind[kind]` and `DeviceState[state]` give their names.
- Each access to `values` or `offered_metrics` copies the list, so read it once and keep it.

The crate has its own types instead of exporting those of `obdient`, so the driver knows nothing about JavaScript. A new `Pid` or `DeviceState` in `obdient` doesn't compile here until it gets a name for the page.
