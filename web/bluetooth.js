// @ts-check

const SERVICE_UUID = "eea10001-75b0-4912-a0b6-d5c23b017cc6";
const READINGS_UUID = "eea10002-75b0-4912-a0b6-d5c23b017cc6";
const STATUS_UUID = "eea10003-75b0-4912-a0b6-d5c23b017cc6";
const DEVICE_INFORMATION_SERVICE = 0x180a;
const FIRMWARE_VERSION = 0x2a26;

/**
 * @param {object} listener
 * @param {(bytes: Uint8Array) => void} listener.onReadings
 * @param {(bytes: Uint8Array) => void} listener.onStatus
 * @param {() => void} listener.onDisconnect
 */
export function createBluetooth({ onReadings, onStatus, onDisconnect }) {
  /** @type {BluetoothDevice | undefined} */
  let device;

  return {
    async connect() {
      device = await navigator.bluetooth.requestDevice({
        filters: [{ services: [SERVICE_UUID] }],
        optionalServices: [DEVICE_INFORMATION_SERVICE],
      });
      device.addEventListener("gattserverdisconnected", onDisconnect);

      const server = await device.gatt.connect();
      const service = await server.getPrimaryService(SERVICE_UUID);

      const status = await subscribe(service, STATUS_UUID, onStatus);
      await status.readValue();
      await subscribe(service, READINGS_UUID, onReadings);

      const information = await server.getPrimaryService(DEVICE_INFORMATION_SERVICE);
      const firmwareVersion = await information.getCharacteristic(FIRMWARE_VERSION);

      return new TextDecoder().decode(await firmwareVersion.readValue());
    },
    async disconnect() {
      device?.gatt.disconnect();
    },
  };
}

/** @param {DataView} view */
function toBytes(view) {
  return new Uint8Array(view.buffer, view.byteOffset, view.byteLength);
}

/**
 * @param {BluetoothRemoteGATTService} service
 * @param {string} uuid
 * @param {(bytes: Uint8Array) => void} onMessage
 */
async function subscribe(service, uuid, onMessage) {
  const characteristic = await service.getCharacteristic(uuid);

  characteristic.addEventListener("characteristicvaluechanged", (event) => {
    onMessage(toBytes(event.target.value));
  });
  await characteristic.startNotifications();

  return characteristic;
}
