import { BlobSource, Input, MP4 } from "mediabunny";

const byId = (id) => document.getElementById(id);
const fileInput = byId("file");
const video = byId("video");
const status = byId("status");
let activeUrl = null;
let frameCount = 0;
let previousCallbackMs = null;
let callbackToken = 0;
let inspectionGeneration = 0;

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

function renderTracks(metadata) {
  const root = byId("track-list");
  root.replaceChildren();
  const tracks = [...metadata.videoTracks, ...metadata.audioTracks];
  if (!tracks.length) {
    root.textContent = "No recognized video or audio tracks.";
    return;
  }
  for (const track of tracks) {
    const row = document.createElement("p");
    const details = track.type === "video"
      ? `${track.width} × ${track.height}`
      : `${track.channels ?? "?"} ch · ${track.sampleRate ? track.sampleRate + " Hz" : "sample rate unknown"}`;
    row.textContent = `${track.type.toUpperCase()} #${track.id}: ${track.codec ?? track.codecParameter ?? "unknown codec"} · ${details}`;
    root.append(row);
  }
}

async function inspectMp4(file, generation) {
  const input = new Input({ source: new BlobSource(file), formats: [MP4] });
  try {
    if (!(await input.canRead())) throw new Error("Mediabunny could not parse this MP4.");
    const [mimeType, duration, videoTracks, audioTracks] = await Promise.all([
      input.getMimeType(),
      input.getDurationFromMetadata(),
      input.getVideoTracks(),
      input.getAudioTracks(),
    ]);
    const [videos, audios] = await Promise.all([
      Promise.all(videoTracks.map(async (track) => ({
        type: "video",
        id: track.id,
        codec: await track.getCodec(),
        codecParameter: await track.getCodecParameterString(),
        width: await track.getDisplayWidth(),
        height: await track.getDisplayHeight(),
      }))),
      Promise.all(audioTracks.map(async (track) => ({
        type: "audio",
        id: track.id,
        codec: await track.getCodec(),
        codecParameter: await track.getCodecParameterString(),
        channels: await track.getNumberOfChannels(),
        sampleRate: await track.getSampleRate(),
      }))),
    ]);
    if (generation !== inspectionGeneration) return;
    renderTracks({ videoTracks: videos, audioTracks: audios });
    status.textContent = `MP4 parsed · ${videos.length} video track(s) · ${audios.length} audio track(s) · ${mimeType} · metadata duration ${formatSeconds(duration)}`;
  } finally {
    input.dispose();
  }
}

fileInput.addEventListener("change", async () => {
  const file = fileInput.files?.[0];
  if (!file) return;
  const generation = ++inspectionGeneration;
  if (activeUrl) URL.revokeObjectURL(activeUrl);
  stopFrameDiagnostics();
  activeUrl = URL.createObjectURL(file);
  frameCount = 0;
  previousCallbackMs = null;
  byId("frames").textContent = "0";
  byId("pts").textContent = "—";
  byId("interval").textContent = "—";
  byId("state").textContent = "Loading";
  byId("track-list").textContent = "Inspecting MP4 tracks…";
  video.src = activeUrl;
  video.load();
  status.textContent = `Loaded file: ${file.name} (${(file.size / 1048576).toFixed(1)} MiB)`;
  try {
    await inspectMp4(file, generation);
  } catch (error) {
    if (generation === inspectionGeneration) {
      byId("track-list").textContent = "Track inspection failed.";
      status.textContent = `MP4 metadata inspection error: ${error?.message ?? error}`;
    }
  }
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
