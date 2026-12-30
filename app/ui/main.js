const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const element = (id) => document.getElementById(id);

// The Rust side sends the whole state of the page after every BLE message.
await listen("snapshot", ({ payload }) => {
  element("state").textContent = payload.state ?? "Unknown";
  element("received").textContent = payload.received;
  element("lost").textContent = payload.lost;
  element("reconnections").textContent = payload.reconnections;
  element("readings").replaceChildren(
    ...payload.readings.flatMap(({ name, value }) => {
      const term = document.createElement("dt");
      const detail = document.createElement("dd");
      term.textContent = name;
      detail.textContent = value.toFixed(1);
      return [term, detail];
    }),
  );
});

element("connect").addEventListener("click", async () => {
  element("connect").disabled = true;
  element("error").textContent = "";
  try {
    await invoke("connect");
  } catch (error) {
    element("error").textContent = `Can't connect: ${error}`;
  } finally {
    element("connect").disabled = false;
  }
});
