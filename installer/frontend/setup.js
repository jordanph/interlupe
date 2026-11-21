const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { open } = window.__TAURI__.dialog;
const byId = (id) => document.getElementById(id);
const players = [];
const status = byId("status");
const boards = { zero2w: "Zero 2 W", pi4: "Pi 4 Model B" };
const baseImages = {};
let destination;
let exporting = false;

function showStatus(message, error = false) {
  status.textContent = message;
  status.classList.toggle("error", error);
}

function selectionPath(id, path) {
  const element = byId(id);
  element.textContent = path;
  element.title = path;
}

async function pick(options, selected) {
  try {
    const path = await open(options);
    if (path) await selected(path);
  } catch (error) {
    showStatus(String(error), true);
  }
}

function updateReadiness() {
  if (exporting) return;
  const count = players.length;
  byId("export").textContent = `Create ${count} ${count === 1 ? "image" : "images"}`;
  const clips = players.map(({ clip }) => clip);
  const complete = clips.every(Boolean);
  const aligned = complete && clips.every((clip) => clip.frames === clips[0].frames);
  const requiredBoards = new Set(players.map(({ board }) => board.value));
  for (const board of Object.keys(boards)) byId(`${board}-base`).hidden = !requiredBoards.has(board);
  const missingBase = [...requiredBoards].find((board) => !baseImages[board]);
  byId("export").disabled = !(aligned && !missingBase && destination);
  if (aligned) {
    const { frames, fps } = clips[0];
    const missing = missingBase ? ` Choose a ${boards[missingBase]} base image.` : !destination ? " Choose an export folder." : "";
    showStatus(`${frames.toLocaleString()} matching frames at ${fps} fps.${missing}`);
  } else if (complete) {
    showStatus("Frame counts differ. Choose clips with matching durations.", true);
  } else {
    showStatus("Select a compatible video for each Pi.");
  }
}

function addPlayer() {
  const row = byId("player-row").content.firstElementChild.cloneNode(true);
  const name = row.querySelector(".name");
  const board = row.querySelector(".board");
  name.value = `video-${String.fromCharCode(97 + players.length)}`;
  const videoLabel = row.querySelector(".clip-name");
  const clipStatus = row.querySelector(".clip-status");
  const button = row.querySelector(".video-picker");
  const player = { row, name, board, video: null, clip: null };
  players.push(player);
  byId("players").append(row);
  board.addEventListener("change", updateReadiness);
  button.addEventListener("click", async () => {
    await pick({ title: `Choose a video for ${name.value}`, filters: [{ name: "MP4 video", extensions: ["mp4"] }] }, async (path) => {
      player.video = path;
      player.clip = null;
      videoLabel.textContent = path.split("/").pop();
      videoLabel.title = path;
      button.disabled = true;
      clipStatus.classList.remove("error");
      clipStatus.textContent = "Checking every frame…";
      updateReadiness();
      try {
        const clip = await invoke("inspect_clip", { path });
        player.clip = clip;
        clipStatus.textContent = `${clip.width} × ${clip.height} · ${clip.frames.toLocaleString()} frames · ${clip.fps} fps`;
      } catch (error) {
        clipStatus.classList.add("error");
        clipStatus.textContent = String(error);
      } finally {
        button.disabled = false;
        updateReadiness();
      }
    });
  });
}

function updateWifi() {
  const single = players.length === 1;
  byId("standalone").hidden = !single;
  if (!single) byId("offline").checked = false;
  const offline = single && byId("offline").checked;
  byId("wifi").hidden = offline;
  for (const id of ["ssid", "password", "country"]) byId(id).required = !offline;
}

function updatePlayers() {
  const count = byId("count").valueAsNumber;
  if (!Number.isInteger(count) || count < 1 || count > 16) return;
  while (players.length > count) players.pop().row.remove();
  while (players.length < count) addPlayer();
  updateWifi();
  updateReadiness();
}

byId("count").addEventListener("change", updatePlayers);
byId("offline").addEventListener("change", updateWifi);
for (const [board, label] of Object.entries(boards)) {
  byId(`${board}-picker`).addEventListener("click", () => pick({
    title: `Select the ${label} base image`,
    filters: [{ name: "SD card image", extensions: ["img"] }],
  }, (path) => {
    baseImages[board] = path;
    selectionPath(`${board}-selection`, path);
    updateReadiness();
  }));
}
byId("folder-picker").addEventListener("click", () => pick({
  title: "Select an export folder", directory: true,
}, (path) => {
  destination = path;
  selectionPath("folder-selection", path);
  updateReadiness();
}));

function showImages(result) {
  byId("result-folder").textContent = result.directory;
  const list = byId("images");
  list.replaceChildren();
  for (const image of result.images) {
    const item = document.createElement("li");
    const name = document.createElement("strong");
    const details = document.createElement("span");
    name.textContent = image.filename;
    details.textContent = `${boards[image.board]} · ${image.hostname} · ${(image.bytes / 1024 ** 2).toLocaleString(undefined, { maximumFractionDigits: 1 })} MiB`;
    item.append(name, details);
    list.append(item);
  }
  byId("results").hidden = false;
  byId("results").scrollIntoView({ block: "nearest" });
}

await listen("export-progress", ({ payload }) => {
  if (exporting) showStatus(payload);
});

byId("setup").addEventListener("submit", async (event) => {
  event.preventDefault();
  const exportButton = byId("export");
  if (exporting || exportButton.disabled) return;
  const request = {
    baseImages, destination,
    players: players.map(({ name, board, video }) => ({ name: name.value, board: board.value, video })),
    wifi: byId("offline").checked ? null : {
      ssid: byId("ssid").value,
      password: byId("password").value,
      country: byId("country").value,
      hidden: byId("hidden-network").checked,
    },
  };
  exporting = true;
  byId("configuration").disabled = true;
  exportButton.disabled = true;
  exportButton.textContent = "Creating images…";
  showStatus("Preparing export…");
  let message;
  let failed = false;
  try {
    const result = await invoke("export_images", { request });
    showImages(result);
    byId("password").value = "";
    message = `Exported ${result.images.length} ${result.images.length === 1 ? "image" : "images"}.`;
  } catch (error) {
    failed = true;
    message = String(error);
  } finally {
    exporting = false;
    byId("configuration").disabled = false;
    updateReadiness();
    showStatus(message, failed);
  }
});
updatePlayers();
