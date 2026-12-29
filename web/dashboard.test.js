import assert from "node:assert/strict";
import test from "node:test";
import {
  applyReadings,
  applyStatus,
  MAX_AGE_MS,
  metricView,
  newDashboard,
  stateText,
} from "./dashboard.js";

const NOW = 10_000;

function connectedWith(offeredMetrics) {
  const dashboard = newDashboard();
  dashboard.connected = true;
  applyStatus(dashboard, "Connected", offeredMetrics);
  return dashboard;
}

function withSpeedReading() {
  const dashboard = connectedWith(["VehicleSpeed", "EngineSpeed"]);
  applyReadings(dashboard, [{ metric: "VehicleSpeed", value: 50 }], NOW);
  return dashboard;
}

test("a value of the last message is live", () => {
  assert.deepEqual(metricView(withSpeedReading(), "VehicleSpeed", NOW), {
    condition: "live",
    value: 50,
  });
});

test("an offered value without readings is waiting", () => {
  assert.deepEqual(metricView(withSpeedReading(), "EngineSpeed", NOW), {
    condition: "waiting",
  });
});

test("a value that is not offered is unavailable", () => {
  assert.deepEqual(metricView(withSpeedReading(), "FuelTankLevel", NOW), {
    condition: "unavailable",
  });
});

test("a value missing from the last message is old", () => {
  const dashboard = withSpeedReading();
  applyReadings(dashboard, [], NOW + 1000);
  assert.deepEqual(metricView(dashboard, "VehicleSpeed", NOW + 1000), {
    condition: "old",
    value: 50,
  });
});

test("a value is old when messages stop", () => {
  const dashboard = withSpeedReading();
  const lastLive = metricView(dashboard, "VehicleSpeed", NOW + MAX_AGE_MS - 1);
  const firstOld = metricView(dashboard, "VehicleSpeed", NOW + MAX_AGE_MS);
  assert.equal(lastLive.condition, "live");
  assert.equal(firstOld.condition, "old");
});

test("a value is old when the vehicle or the adapter goes away", () => {
  for (const state of ["Connecting", "AdapterUnavailable", "VehicleUnavailable"]) {
    const dashboard = withSpeedReading();
    applyStatus(dashboard, state, ["VehicleSpeed"]);
    assert.equal(metricView(dashboard, "VehicleSpeed", NOW).condition, "old", state);
  }
});

test("a value is old when the connection is lost", () => {
  const dashboard = withSpeedReading();
  dashboard.connected = false;
  assert.equal(metricView(dashboard, "VehicleSpeed", NOW).condition, "old");
  assert.equal(stateText(dashboard), "Disconnected");
});

test("a value stays live in an unknown device state", () => {
  const dashboard = withSpeedReading();
  applyStatus(dashboard, undefined, ["VehicleSpeed"]);
  assert.equal(metricView(dashboard, "VehicleSpeed", NOW).condition, "live");
  assert.equal(stateText(dashboard), "Unknown device state");
});

test("an empty list means no values only when the vehicle answers", () => {
  const dashboard = connectedWith([]);
  assert.equal(metricView(dashboard, "VehicleSpeed", NOW).condition, "unavailable");
  applyStatus(dashboard, "Connecting", []);
  assert.equal(metricView(dashboard, "VehicleSpeed", NOW).condition, "waiting");
});
