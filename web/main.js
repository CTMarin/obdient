import init, {
  decode_readings,
  decode_status,
  DeviceState,
  MetricKind,
} from "./pkg/obdient_web.js";
import { createBluetooth } from "./bluetooth.js";
import {
  applyReadings,
  applyStatus,
  metricView,
  newDashboard,
  stateText,
} from "./dashboard.js";
import { createSimulator, SCENARIOS } from "./simulator.js";

const RENDER_INTERVAL_MS = 500;
const NOTES = { waiting: "Waiting", live: "", old: "Old reading", unavailable: "Not available" };

const stateElement = document.querySelector("#state");
const errorElement = document.querySelector("#error");
const originElement = document.querySelector("#origin");
const boardButton = document.querySelector("#board");
const simulatorButton = document.querySelector("#simulator");
const scenarioSelect = document.querySelector("#scenario");

const hasBluetooth = "bluetooth" in navigator;

let dashboard = newDashboard();
let origin = hasBluetooth
  ? "Connect to the board, or start the simulation."
  : "This browser can't connect to the board. Use Chrome on a computer or Android, on localhost or HTTPS.";
let isConnecting = false;
/** The source in use, or the last one used. */
let activeSource;

const listener = {
  onReadings: (bytes) =>
    decode(() => {
      const readings = decode_readings(bytes).values.map(({ kind, value }) => ({
        metric: MetricKind[kind],
        value,
      }));
      applyReadings(dashboard, readings, Date.now());
    }),
  onStatus: (bytes) =>
    decode(() => {
      const status = decode_status(bytes);
      const offeredMetrics = status.offered_metrics.map((kind) => MetricKind[kind]);
      applyStatus(dashboard, DeviceState[status.state], offeredMetrics);
    }),
  onDisconnect: () => {
    dashboard.connected = false;
    render();
  },
};
const board = createBluetooth(listener);
const simulator = createSimulator(listener);

function decode(apply) {
  try {
    apply();
    errorElement.textContent = "";
  } catch (error) {
    errorElement.textContent = `Can't read a message from the device: ${error.message}`;
  }
  render();
}

function render() {
  const isBusy = isConnecting || dashboard.connected;
  const usesBoard = dashboard.connected && activeSource === board;
  const usesSimulator = dashboard.connected && activeSource === simulator;

  stateElement.textContent = isConnecting ? "Connecting to the device" : stateText(dashboard);
  originElement.textContent = origin;
  boardButton.textContent = usesBoard ? "Disconnect" : "Connect to the board";
  boardButton.disabled = !hasBluetooth || (isBusy && !usesBoard);
  simulatorButton.textContent = usesSimulator ? "Stop simulation" : "Start simulation";
  simulatorButton.disabled = isBusy && !usesSimulator;
  scenarioSelect.disabled = isBusy && !usesSimulator;

  for (const element of document.querySelectorAll("[data-metric]")) {
    const { condition, value } = metricView(dashboard, element.dataset.metric, Date.now());
    const digits = Number(element.dataset.digits);
    element.dataset.condition = condition;
    element.querySelector(".value").textContent = value?.toFixed(digits) ?? "–";
    element.querySelector(".note").textContent = NOTES[condition];
  }
}

/** Connects to a source, or disconnects from it if it is in use. */
async function toggle(source, describeOrigin) {
  if (dashboard.connected) {
    await source.disconnect();
    return;
  }

  const previousDashboard = dashboard;
  dashboard = newDashboard();
  activeSource = source;
  isConnecting = true;
  errorElement.textContent = "";
  render();
  try {
    const firmwareVersion = await source.connect();
    dashboard.connected = true;
    origin = describeOrigin(firmwareVersion);
  } catch (error) {
    dashboard = previousDashboard;
    // Closing the device chooser is also an error, but not a problem.
    if (error.name !== "NotFoundError") {
      errorElement.textContent = `Can't connect: ${error.message}`;
      await source.disconnect();
    }
  } finally {
    isConnecting = false;
    render();
  }
}

boardButton.addEventListener("click", () =>
  toggle(board, (firmwareVersion) => `Data from the board, firmware ${firmwareVersion}.`),
);
simulatorButton.addEventListener("click", () =>
  toggle(simulator, () => "Simulated data. Not from a real device."),
);

for (const name of Object.keys(SCENARIOS)) {
  scenarioSelect.add(new Option(name));
}
scenarioSelect.addEventListener("change", () => simulator.setScenario(scenarioSelect.value));

await init();
render();
setInterval(render, RENDER_INTERVAL_MS);
