const byId = (id) => document.getElementById(id);
const fileInput = byId("file");
const video = byId("video");
const status = byId("status");
let activeUrl = null;
let frameCount = 0;
let previousCallbackMs = null;
let callbackToken = 0;

function formatSeconds(value) {
  if (!Number.isFinite(value)) return "—";
  const minutes = Math.floor(value / 60);
  const seconds = value - minutes * 60;
  return `${String(minutes).padStart(2, "0")}:${seconds.toFixed(2).padStart(5, "0")}`;
}

function stopFrameDiagnostics() {
  if (callbackToken && typeof video.cancelVideoFrameCallback === "function") {
    video.cancelVideoFrameCallback(callbackToken);
  }
  callbackToken = 0;
}

function watchFrames() {
  if (typeof video.requestVideoFrameCallback !== "function") {
    byId("state").textContent = "Frame callback unavailable";
    return;
  }
  const tick = (now, metadata) => {
    frameCount += 1;
    byId("frames").textContent = String(frameCount);
    byId("pts").textContent = formatSeconds(metadata.mediaTime);
    if (previousCallbackMs !== null) {
      byId("interval").textContent = `${(now - previousCallbackMs).toFixed(1)} ms`;
    }
    previousCallbackMs = now;
    if (!video.paused && !video.ended) callbackToken = video.requestVideoFrameCallback(tick);
  };
  callbackToken = video.requestVideoFrameCallback(tick);
}

fileInput.addEventListener("change", () => {
  const file = fileInput.files?.[0];
  if (!file) return;
  if (activeUrl) URL.revokeObjectURL(activeUrl);
  stopFrameDiagnostics();
  activeUrl = URL.createObjectURL(file);
  frameCount = 0;
  previousCallbackMs = null;
  byId("frames").textContent = "0";
  byId("pts").textContent = "—";
  byId("interval").textContent = "—";
  byId("state").textContent = "Loading";
  video.src = activeUrl;
  video.load();
  status.textContent = `Loaded file: ${file.name} (${(file.size / 1048576).toFixed(1)} MiB)`;
});

video.addEventListener("loadedmetadata", () => {
  byId("resolution").textContent = `${video.videoWidth} × ${video.videoHeight}`;
  byId("duration").textContent = formatSeconds(video.duration);
  byId("state").textContent = "Ready";
});
video.addEventListener("play", () => { byId("state").textContent = "Playing"; watchFrames(); });
video.addEventListener("pause", () => { byId("state").textContent = video.ended ? "Ended" : "Paused"; stopFrameDiagnostics(); });
video.addEventListener("ended", () => { byId("state").textContent = "Ended"; stopFrameDiagnostics(); });
video.addEventListener("error", () => {
  const code = video.error?.code ?? "unknown";
  status.textContent = `Browser could not decode this file (media error ${code}).`;
  byId("state").textContent = "Error";
});
