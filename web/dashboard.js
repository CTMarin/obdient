// @ts-check

// What the page shows, without the DOM or WebAssembly, so Node can test it.

/** A reading older than this is not live. The device polls about once per second. */
export const MAX_AGE_MS = 3000;

const NOT_LIVE_STATES = ["Connecting", "AdapterUnavailable", "VehicleUnavailable"];

/**
 * @typedef {object} Dashboard
 * @property {boolean} connected Whether the page is connected to the device.
 * @property {boolean} hasStatus Whether a status has arrived in this connection.
 * @property {string | undefined} deviceState `undefined` if it is unknown.
 * @property {string[]} offeredMetrics
 * @property {Map<string, { value: number, receivedAt: number }>} lastReadings
 * @property {number | undefined} lastMessageAt
 */

/** @returns {Dashboard} */
export function newDashboard() {
  return {
    connected: false,
    hasStatus: false,
    deviceState: undefined,
    offeredMetrics: [],
    lastReadings: new Map(),
    lastMessageAt: undefined,
  };
}

/**
 * @param {Dashboard} dashboard
 * @param {{ metric: string, value: number }[]} readings
 * @param {number} now
 */
export function applyReadings(dashboard, readings, now) {
  dashboard.lastMessageAt = now;
  for (const { metric, value } of readings) {
    dashboard.lastReadings.set(metric, { value, receivedAt: now });
  }
}

/**
 * @param {Dashboard} dashboard
 * @param {string | undefined} deviceState
 * @param {string[]} offeredMetrics
 */
export function applyStatus(dashboard, deviceState, offeredMetrics) {
  dashboard.hasStatus = true;
  dashboard.deviceState = deviceState;
  dashboard.offeredMetrics = offeredMetrics;
}

/**
 * @param {Dashboard} dashboard
 * @param {string} metric
 * @param {number} now
 * @returns {{ condition: "waiting" | "live" | "old" | "unavailable", value?: number }}
 */
export function metricView(dashboard, metric, now) {
  // An empty list only means "no values" when the vehicle answers.
  const listIsKnown =
    dashboard.offeredMetrics.length > 0 || dashboard.deviceState === "Connected";
  if (listIsKnown && !dashboard.offeredMetrics.includes(metric)) {
    return { condition: "unavailable" };
  }

  const reading = dashboard.lastReadings.get(metric);
  if (reading === undefined) {
    return { condition: "waiting" };
  }

  const isLive =
    dashboard.connected &&
    !NOT_LIVE_STATES.includes(dashboard.deviceState ?? "") &&
    reading.receivedAt === dashboard.lastMessageAt &&
    now - reading.receivedAt < MAX_AGE_MS;
  return { condition: isLive ? "live" : "old", value: reading.value };
}

/**
 * @param {Dashboard} dashboard
 * @returns {string}
 */
export function stateText(dashboard) {
  if (!dashboard.connected) return "Disconnected";
  if (!dashboard.hasStatus) return "Waiting for the device";
  switch (dashboard.deviceState) {
    case "Connecting":
      return "Looking for the vehicle";
    case "AdapterUnavailable":
      return "The adapter doesn't answer";
    case "VehicleUnavailable":
      return "The vehicle doesn't answer. Is the ignition on?";
    case "Connected":
      return "Connected to the vehicle";
    default:
      return "Unknown device state";
  }
}
