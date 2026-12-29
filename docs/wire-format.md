# Wire format

The bytes a device running `obdient` sends to its clients, such as a phone app. The code is in `obdient/src/wire_format.rs`.

There are two messages. The firmware sends both over BLE, one message per notification (see [firmware](firmware.md#ble)). The format itself doesn't depend on BLE.

- **Readings:** the values of one polling cycle.
- **Status:** whether the adapter and the vehicle answer, and which values the vehicle offers.

All numbers are little-endian. Each message has its own version.

## Readings message, version 1

| Offset | Size  | Field           | Type      |
|--------|-------|-----------------|-----------|
| 0      | 1     | Format version  | `u8`, `1` |
| 1      | 2     | Sequence number | `u16`     |
| 3      | 5 × n | Readings        | n records |

Each record is 5 bytes:

| Offset | Size | Field    | Type             |
|--------|------|----------|------------------|
| 0      | 1    | Value ID | `u8`             |
| 1      | 4    | Value    | `f32` (IEEE 754) |

| Value ID | Value               | Unit |
|----------|---------------------|------|
| `0x01`   | Engine speed        | rpm  |
| `0x02`   | Vehicle speed       | km/h |
| `0x03`   | Coolant temperature | °C   |
| `0x04`   | Throttle position   | %    |
| `0x05`   | Fuel tank level     | %    |

The IDs are our own, not OBD PIDs, so a client doesn't need to know anything about OBD.

### Example

Sequence number 7, engine speed 1303.75 rpm, coolant temperature -40 °C:

```
01             version 1
07 00          sequence number 7
01             engine speed
00 F8 A2 44    1303.75
03             coolant temperature
00 00 20 C2    -40.0
```

## Status message, version 1

| Offset | Size | Field                              | Type      |
|--------|------|------------------------------------|-----------|
| 0      | 1    | Format version                     | `u8`, `1` |
| 1      | 1    | State                              | `u8`      |
| 2      | 1    | Number of value IDs, n             | `u8`      |
| 3      | n    | IDs of the values the vehicle offers | n × `u8` |

The value IDs are the ones of the Readings message.

| State  | Name                | Meaning |
|--------|---------------------|---------|
| `0x01` | Connecting          | The device is setting up the adapter or looking for the vehicle. No result yet. |
| `0x02` | Adapter unavailable | The adapter doesn't answer, or its setup failed. The device keeps trying. |
| `0x03` | Vehicle unavailable | The adapter answers but the vehicle doesn't, for example with the ignition off. The device keeps trying. |
| `0x04` | Connected           | The vehicle answers. |

### Example

Connected to a vehicle that offers everything but the fuel tank level:

```
01             version 1
04             connected
04             four value IDs
01 02 03 04    engine speed, vehicle speed, coolant temperature, throttle position
```

## Reading them in a client

A client in Rust, or one that can load WebAssembly, can use `decode_readings` and `decode_status` instead of writing its own decoder. The [web page](web.md) does that.

### Readings

1. Check the version. Reject the message if it isn't one you know.
2. The number of records is `(length - 3) / 5`. If the division leaves a remainder, the message is malformed.
3. Skip the records whose ID you don't know. A newer firmware can add values without changing the version.

- **Missing values.** A value that wasn't read in the cycle is left out, so don't expect the same values or the same order in every message. A message with no records is valid. If the value is in the Status list, the read failed in that cycle. If it isn't, the vehicle doesn't offer it.
- **Lost messages.** The sequence number goes up by one per message and wraps from 65535 to 0. A gap means that messages were lost. It starts again at 0 when the device restarts.
- **Time.** The message has no timestamp, because the device has no clock with the real time. Use the arrival time.
- **Size over BLE.** The five values take 28 bytes, and a notification carries the MTU minus 3 bytes, so the client needs an MTU of at least 31. The default of 23 isn't enough: the Bluetooth stack cuts the message, and the client gets a malformed one or one with fewer values.

### Status

1. Check the version, as with the readings.
2. Read the state. Treat one you don't know as unknown, and still read the rest.
3. Read as many value IDs as the third byte says, and ignore any bytes after them. A newer firmware can add fields there without changing the version.

- **When it's sent.** Only when it changes. Over BLE, subscribe first and then read it once, so a change in between isn't lost.
- **The list is the last one known.** It's empty until the vehicle has answered once, and it stays the same while the adapter or the vehicle is unavailable. An empty list means that the vehicle offers none of the values only when the state is Connected.
- **Size over BLE.** With the five values it takes 8 bytes, so it fits even with the default MTU.

## Changing them

- A new value gets a new ID, and the version stays the same.
- The meaning and the unit of an ID never change. A different unit is a new ID.
- A field added at the end of Status keeps the version. Any other change to a layout gets a new version for that message.
