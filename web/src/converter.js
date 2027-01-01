const input = document.querySelector("#source-file");
const fileLabel = document.querySelector("#file-label");
const selectedFile = document.querySelector("#selected-file");
const convertButton = document.querySelector("#convert");
const status = document.querySelector("#status");
const progressFill = document.querySelector("#progress-fill");
const download = document.querySelector("#download");
const profileSelect = document.querySelector("#bds-profile");
const profileHelp = document.querySelector("#profile-help");
let activeUrl = null;
let busy = false;
const worker = new Worker(new URL("./encoder.worker.js", import.meta.url), { type: "module" });

function updateProfileControl(file) {
  const name = file.name.toLowerCase();
  const isDsf = name.endsWith(".dsf");
  const isBds = name.endsWith(".bds");
  profileSelect.disabled = isBds;
  if (isDsf) {
    profileSelect.value = "auto";
    profileHelp.textContent = "DSF DSD64–DSD512 maps to PCM 192 kHz–1.536 MHz. Automatic selects BDS8 at 192 kHz and BDS16 from 384 kHz; BDS16 is also available manually at every mapped rate.";
  } else if (isBds) {
    profileHelp.textContent = "BDS input is decoded to WAV; the profile selector does not apply.";
  } else {
    profileSelect.disabled = false;
    profileHelp.textContent = "Automatic selects BDS4 below 192 kHz, BDS8 from 192 kHz to below 384 kHz, and BDS16 from 384 kHz. Manual BDS16 is available from 44.1 kHz through 1.536 MHz.";
  }
}

function formatBytes(bytes) {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}
function outputName(file) {
  const ext = file.name.toLowerCase().endsWith(".bds") ? ".wav" : ".bds";
  return file.name.replace(/\.[^.]+$/, "") + ext;
}
input.addEventListener("change", () => {
  const file = input.files?.[0];
  if (!file) return;
  fileLabel.textContent = file.name;
  selectedFile.textContent = `${file.name} · ${formatBytes(file.size)}`;
  convertButton.disabled = busy;
  updateProfileControl(file);
  download.hidden = true;
  status.textContent = "Ready to convert.";
  progressFill.style.width = "0%";
  if (activeUrl) URL.revokeObjectURL(activeUrl);
  activeUrl = null;
});
convertButton.addEventListener("click", async () => {
  const file = input.files?.[0];
  if (!file || busy) return;
  busy = true;
  convertButton.disabled = true;
  download.hidden = true;
  status.textContent = "Preparing audio engine…";
  progressFill.style.width = "0%";

  let outputHandle = null;
  if (typeof window.showSaveFilePicker === "function") {
    try {
      outputHandle = await window.showSaveFilePicker({
        suggestedName: outputName(file),
        types: [{
          description: file.name.toLowerCase().endsWith(".bds") ? "WAVE audio" : "BDS audio",
          accept: file.name.toLowerCase().endsWith(".bds")
            ? { "audio/wav": [".wav"] }
            : { "application/octet-stream": [".bds"] },
        }],
      });
    } catch (error) {
      busy = false;
      convertButton.disabled = !input.files?.length;
      if (error?.name === "AbortError") {
        status.textContent = "Save dialog cancelled; no conversion was started.";
      } else {
        status.textContent = "Could not open the save dialog: " + (error?.message || String(error));
      }
      return;
    }
  }
  worker.postMessage({ type: "encode", file, outputHandle, requestedProfile: profileSelect.value });
});
worker.addEventListener("message", (event) => {
  const message = event.data;
  if (message.type === "progress") {
    progressFill.style.width = `${Math.max(0, Math.min(100, message.percent))}%`;
    status.textContent = message.detail || `Processing ${Math.round(message.percent)}%`;
  } else if (message.type === "done") {
    busy = false;
    convertButton.disabled = !input.files?.length;
    if (activeUrl) URL.revokeObjectURL(activeUrl);
    activeUrl = null;
    if (message.savedDirectly) {
      download.hidden = true;
      status.textContent = (message.detail || "Conversion complete.") + " · Saved directly to " + message.fileName;
    } else {
      activeUrl = URL.createObjectURL(message.blob);
      download.href = activeUrl;
      download.download = outputName(input.files[0]);
      download.textContent = `Download ${download.download} · ${message.sizeLabel}`;
      download.hidden = false;
      status.textContent = message.detail || "Conversion complete.";
    }
    progressFill.style.width = "100%";
  } else if (message.type === "cancelled") {
    busy = false;
    convertButton.disabled = !input.files?.length;
    status.textContent = "Conversion cancelled.";
  } else if (message.type === "error") {
    busy = false;
    convertButton.disabled = !input.files?.length;
    status.textContent = `Conversion failed: ${message.message}`;
  }
});
worker.addEventListener("error", (event) => {
  busy = false;
  convertButton.disabled = !input.files?.length;
  status.textContent = `Worker error: ${event.message}`;
});
window.addEventListener("beforeunload", () => {
  if (activeUrl) URL.revokeObjectURL(activeUrl);
  worker.terminate();
});
