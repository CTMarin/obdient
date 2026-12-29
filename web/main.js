import init, {
  decode_readings,
  decode_status,
  DeviceState,
  MetricKind,
} from "./pkg/obdient_web.js";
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
const connectButton = document.querySelector("#connect");
const scenarioSelect = document.querySelector("#scenario");

let dashboard = newDashboard();

const source = createSimulator({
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
});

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
  stateElement.textContent = stateText(dashboard);
  connectButton.textContent = dashboard.connected ? "Stop simulation" : "Start simulation";

  for (const element of document.querySelectorAll("[data-metric]")) {
    const { condition, value } = metricView(dashboard, element.dataset.metric, Date.now());
    const digits = Number(element.dataset.digits);
    element.dataset.condition = condition;
    element.querySelector(".value").textContent = value?.toFixed(digits) ?? "–";
    element.querySelector(".note").textContent = NOTES[condition];
  }
}

connectButton.addEventListener("click", async () => {
  if (dashboard.connected) {
    await source.disconnect();
  } else {
    dashboard = newDashboard();
    dashboard.connected = true;
    await source.connect();
  }
});

for (const name of Object.keys(SCENARIOS)) {
  scenarioSelect.add(new Option(name));
}
scenarioSelect.addEventListener("change", () => source.setScenario(scenarioSelect.value));

await init();
connectButton.disabled = false;
render();
setInterval(render, RENDER_INTERVAL_MS);
