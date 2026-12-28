# Wire format

The bytes a device running `obdient` sends to its clients, such as a phone app. The code is in `obdient/src/wire_format.rs`.

So far there is one message, with the readings of a polling cycle. The firmware sends it over BLE, one message per notification (see [firmware](firmware.md#ble)). The format itself doesn't depend on BLE.

## Readings message, version 1

All numbers are little-endian.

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

## Reading it in a client

1. Check the version. Reject the message if it isn't one you know.
2. The number of records is `(length - 3) / 5`. If the division leaves a remainder, the message is malformed.
3. Skip the records whose ID you don't know. A newer firmware can add values without changing the version.

- **Missing values.** A value that wasn't read in the cycle is left out, so don't expect the same values or the same order in every message. A message with no records is valid.
- **Lost messages.** The sequence number goes up by one per message and wraps from 65535 to 0. A gap means that messages were lost. It starts again at 0 when the device restarts.
- **Time.** The message has no timestamp, because the device has no clock with the real time. Use the arrival time.
- **Size over BLE.** The five values take 28 bytes, and a notification carries the MTU minus 3 bytes, so the client needs an MTU of at least 31. The default of 23 isn't enough: the Bluetooth stack cuts the message, and the client gets a malformed one or one with fewer values.

## Changing it

- A new value gets a new ID, and the version stays the same.
- The meaning and the unit of an ID never change. A different unit is a new ID.
- Any change to the layout gets a new version.
