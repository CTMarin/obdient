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

const element = (id) => document.getElementById(id);

/** Rust decides what is live. The page only draws the `SnapshotView` of `snapshot.rs`. */
function render(snapshot) {
  // Snapshots only arrive once the app has a board, and then it connects again on its own.
  element("connect").hidden = true;
  element("state").textContent = STATES[snapshot.state];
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
}

await listen("snapshot", ({ payload }) => render(payload));

element("connect").addEventListener("click", async () => {
  const button = element("connect");
  button.disabled = true;
  button.textContent = "Connecting";
  element("error").textContent = "";
  try {
    await invoke("connect");
  } catch (error) {
    button.hidden = false;
    element("error").textContent = `Can't connect: ${error}`;
  } finally {
    button.disabled = false;
    button.textContent = "Connect to the board";
  }
});
