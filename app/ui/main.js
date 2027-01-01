const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const STATES = {
  Disconnected: "Disconnected. Waiting for the board",
  Connecting: "Looking for the vehicle",
  AdapterUnavailable: "The adapter doesn't answer",
  VehicleUnavailable: "The vehicle doesn't answer. Is the ignition on?",
  Connected: "Connected to the vehicle",
  Unknown: "Unknown device state",
};
const NOTES = { Waiting: "Waiting", Live: "", Old: "Old reading", Unavailable: "Not available" };

const TRIPS_REFRESH_MS = 30_000;
/** The board sends a reading each second, and the new trip starts with the next one. */
const NEW_TRIP_DELAY_MS = 2_000;

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

const element = (id) => document.getElementById(id);

/** Whether the user disconnected. The last snapshot can arrive after that. */
let isReleased = false;
/** Whether live readings are arriving, which Rust saves in the newest trip. */
let isRecording = false;

function showButtons(hasBoard) {
  element("connect").hidden = hasBoard;
  element("disconnect").hidden = !hasBoard;
}

/** Rust decides what is live. The page only draws the `SnapshotView` of `snapshot.rs`. */
function render(snapshot) {
  // Snapshots only arrive once the app has a board, and then it connects again on its own.
  showButtons(!isReleased);
  element("state").textContent = isReleased ? "Not connected" : STATES[snapshot.state];
  for (const counter of ["received", "lost", "reconnections"]) {
    element(counter).textContent = snapshot[counter];
  }

  for (const article of document.querySelectorAll("[data-metric]")) {
    const { condition, value } = snapshot.metrics[article.dataset.metric];
    const digits = Number(article.dataset.digits);
    article.dataset.condition = condition;
    article.querySelector(".value").textContent = value?.toFixed(digits) ?? "–";
    article.querySelector(".note").textContent = NOTES[condition];
  }

  const metrics = Object.values(snapshot.metrics);
  setRecording(!isReleased && metrics.some(({ condition }) => condition === "Live"));
}

/** The first live reading can start a trip, so the mark waits for the new list. */
function setRecording(isLive) {
  if (isLive === isRecording) return;
  isRecording = isLive;
  if (isLive) setTimeout(showTrips, NEW_TRIP_DELAY_MS);
  else markTripInProgress();
}

/** The newest trip is the first one. */
function markTripInProgress() {
  const mark = document.querySelector("#trips .in-progress");
  if (mark) mark.hidden = !isRecording;
}

await listen("snapshot", ({ payload }) => render(payload));

element("connect").addEventListener("click", async () => {
  const button = element("connect");
  isReleased = false;
  button.disabled = true;
  button.textContent = "Connecting";
  element("error").textContent = "";
  try {
    await invoke("connect");
  } catch (error) {
    showButtons(false);
    element("error").textContent = `Can't connect: ${error}`;
  } finally {
    button.disabled = false;
    button.textContent = "Connect to the board";
  }
});

element("disconnect").addEventListener("click", async () => {
  const button = element("disconnect");
  button.disabled = true;
  element("error").textContent = "";
  try {
    await invoke("disconnect");
    isReleased = true;
    setRecording(false);
    showButtons(false);
    element("state").textContent = "Not connected";
  } catch (error) {
    element("error").textContent = `Can't disconnect: ${error}`;
  } finally {
    button.disabled = false;
  }
});

function formatDuration(milliseconds) {
  const seconds = Math.round(milliseconds / 1000);
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

const formatSpeed = (speed) => (speed === null ? "–" : `${speed.toFixed(0)} km/h`);

function tripItem({ started_at, summary }) {
  const item = element("trip").content.cloneNode(true);
  const fill = (selector, text) => (item.querySelector(selector).textContent = text);
  const start = new Date(started_at);
  item.querySelector("time").dateTime = start.toISOString();
  fill("time", dateFormat.format(start));
  fill(".duration", formatDuration(summary.duration_ms));
  fill(".distance", `${summary.distance_km.toFixed(1)} km`);
  fill(".average", formatSpeed(summary.average_speed));
  fill(".maximum", formatSpeed(summary.maximum_speed));
  return item;
}

async function showTrips() {
  try {
    const [trips, canContinue] = await Promise.all([invoke("trips"), invoke("can_continue_trip")]);
    element("trips").replaceChildren(...trips.map(tripItem));
    markTripInProgress();
    element("no-trips").hidden = trips.length > 0;
    element("continue-trip").hidden = !canContinue;
  } catch (error) {
    element("trip-note").textContent = `Can't read the trips: ${error}`;
  }
}

element("restart-trip").addEventListener("click", async () => {
  try {
    await invoke("restart_trip");
    element("trip-note").textContent = "The next reading starts a new trip.";
    element("continue-trip").hidden = true;
    setTimeout(showTrips, NEW_TRIP_DELAY_MS);
  } catch (error) {
    element("trip-note").textContent = `Can't start a new trip: ${error}`;
  }
});

element("continue-trip").addEventListener("click", async () => {
  try {
    await invoke("continue_previous_trip");
    element("trip-note").textContent = "Joined to the previous trip.";
    await showTrips();
  } catch (error) {
    element("trip-note").textContent = `Can't continue the previous trip: ${error}`;
  }
});

document.addEventListener("visibilitychange", () => {
  if (!document.hidden) showTrips();
});
setInterval(() => {
  if (!document.hidden) showTrips();
}, TRIPS_REFRESH_MS);
await showTrips();
