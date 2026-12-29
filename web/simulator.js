// @ts-check

// A fake device. It sends the bytes of docs/wire-format.md, as the board does over BLE.

const POLLING_INTERVAL_MS = 1000;

const ENGINE_SPEED = 0x01;
const VEHICLE_SPEED = 0x02;
const COOLANT_TEMPERATURE = 0x03;
const THROTTLE_POSITION = 0x04;
const FUEL_TANK_LEVEL = 0x05;
const ALL_IDS = [
  ENGINE_SPEED,
  VEHICLE_SPEED,
  COOLANT_TEMPERATURE,
  THROTTLE_POSITION,
  FUEL_TANK_LEVEL,
];

const CONNECTING = 0x01;
const ADAPTER_UNAVAILABLE = 0x02;
const VEHICLE_UNAVAILABLE = 0x03;
const CONNECTED = 0x04;
const STATE_OF_A_NEWER_FIRMWARE = 0x7f;

/**
 * `failing` lists the values that are offered but not read.
 * @type {Record<string, { state: number, offered: number[], failing?: number[], silent?: boolean }>}
 */
export const SCENARIOS = {
  Driving: { state: CONNECTED, offered: ALL_IDS },
  "Fuel level not offered": {
    state: CONNECTED,
    offered: ALL_IDS.filter((id) => id !== FUEL_TANK_LEVEL),
  },
  "Coolant reading fails": {
    state: CONNECTED,
    offered: ALL_IDS,
    failing: [COOLANT_TEMPERATURE],
  },
  "Messages stop": { state: CONNECTED, offered: ALL_IDS, silent: true },
  Connecting: { state: CONNECTING, offered: ALL_IDS },
  "Adapter unavailable": { state: ADAPTER_UNAVAILABLE, offered: ALL_IDS },
  "Vehicle unavailable": { state: VEHICLE_UNAVAILABLE, offered: ALL_IDS },
  "Unknown state": { state: STATE_OF_A_NEWER_FIRMWARE, offered: ALL_IDS },
};

/**
 * @param {object} listener
 * @param {(bytes: Uint8Array) => void} listener.onReadings
 * @param {(bytes: Uint8Array) => void} listener.onStatus
 * @param {() => void} listener.onDisconnect
 */
export function createSimulator({ onReadings, onStatus, onDisconnect }) {
  let scenario = SCENARIOS.Driving;
  let sequence = 0;
  /** @type {ReturnType<typeof setInterval> | undefined} */
  let timer;

  function sendStatus() {
    onStatus(new Uint8Array([1, scenario.state, scenario.offered.length, ...scenario.offered]));
  }

  function sendReadings() {
    const isPolling = [CONNECTED, STATE_OF_A_NEWER_FIRMWARE].includes(scenario.state);
    if (!isPolling || scenario.silent) return;
    const ids = scenario.offered.filter((id) => !scenario.failing?.includes(id));
    onReadings(encodeReadings(sequence, ids, drive(Date.now() / 1000)));
    sequence = (sequence + 1) % 65536;
  }

  return {
    async connect() {
      sendStatus();
      sendReadings();
      timer = setInterval(sendReadings, POLLING_INTERVAL_MS);
    },
    async disconnect() {
      clearInterval(timer);
      timer = undefined;
      onDisconnect();
    },
    /** @param {string} name */
    setScenario(name) {
      scenario = SCENARIOS[name];
      if (timer !== undefined) sendStatus();
    },
  };
}

/**
 * A made-up drive that speeds up and slows down every 40 seconds.
 * @param {number} seconds
 * @returns {Record<number, number>}
 */
function drive(seconds) {
  const phase = (seconds / 40) * 2 * Math.PI;
  const speed = Math.round(60 - 60 * Math.cos(phase));
  const throttle = Math.max(0, 40 * Math.sin(phase)) + 8;
  return {
    [ENGINE_SPEED]: 800 + speed * 16 + throttle * 10,
    [VEHICLE_SPEED]: speed,
    [COOLANT_TEMPERATURE]: 88 + Math.round(2 * Math.sin(phase / 3)),
    [THROTTLE_POSITION]: throttle,
    [FUEL_TANK_LEVEL]: 62.4,
  };
}

/**
 * @param {number} sequence
 * @param {number[]} ids
 * @param {Record<number, number>} values
 */
function encodeReadings(sequence, ids, values) {
  const bytes = new Uint8Array(3 + 5 * ids.length);
  const view = new DataView(bytes.buffer);
  view.setUint8(0, 1);
  view.setUint16(1, sequence, true);
  ids.forEach((id, index) => {
    view.setUint8(3 + 5 * index, id);
    view.setFloat32(4 + 5 * index, values[id], true);
  });
  return bytes;
}
