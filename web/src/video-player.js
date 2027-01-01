import { BlobSource, Input, MP4, VideoSampleSink } from "mediabunny";

const byId = (id) => document.getElementById(id);
const fileInput = byId("file");
const video = byId("video");
const status = byId("status");
const scanButton = byId("scan-frames");
const scanStatus = byId("frame-scan");
let activeUrl = null;
let selectedFile = null;
let frameCount = 0;
let previousCallbackMs = null;
let callbackToken = 0;
let inspectionGeneration = 0;
let scanGeneration = 0;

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
    scanButton.disabled = videos.length === 0;
    status.textContent = `MP4 parsed · ${videos.length} video track(s) · ${audios.length} audio track(s) · ${mimeType} · metadata duration ${formatSeconds(duration)}`;
  } finally {
    input.dispose();
  }
}

// Decode a bounded five-second window through Mediabunny. This validates real
// decoded presentation timestamps without retaining frame pixel buffers.
async function scanVideoTimestamps(file) {
  const generation = ++scanGeneration;
  scanButton.disabled = true;
  scanStatus.textContent = "Decoding the first five seconds (maximum 600 frames)…";
  const input = new Input({ source: new BlobSource(file), formats: [MP4] });
  try {
    if (!(await input.canRead())) throw new Error("The MP4 could not be parsed.");
    const track = await input.getPrimaryVideoTrack();
    if (!track) throw new Error("No primary video track was found.");
    if (!(await track.canDecode())) throw new Error("This browser cannot decode the selected video codec.");
    const sink = new VideoSampleSink(track);
    let count = 0;
    let negativeTimestamps = 0;
    let previousPts = null;
    let minDelta = Infinity;
    let maxDelta = 0;
    for await (const sample of sink.samples(0, 5)) {
      try {
        const pts = sample.timestamp;
        if (Number.isFinite(pts)) {
          if (pts < 0) negativeTimestamps += 1;
          if (previousPts !== null) {
            const delta = pts - previousPts;
            if (delta > 0) {
              minDelta = Math.min(minDelta, delta);
              maxDelta = Math.max(maxDelta, delta);
            }
          }
          previousPts = pts;
        }
        count += 1;
      } finally {
        sample.close();
      }
      if (count >= 600) break;
    }
    if (generation !== scanGeneration) return;
    const cadence = count > 1
      ? `PTS interval ${(minDelta * 1000).toFixed(2)}–${(maxDelta * 1000).toFixed(2)} ms`
      : "Not enough frames to estimate cadence";
    scanStatus.textContent = `Decoded ${count} frame(s) · first 5 seconds · ${cadence} · negative PTS: ${negativeTimestamps}${count >= 600 ? " · stopped at safety limit" : ""}`;
  } catch (error) {
    if (generation === scanGeneration) scanStatus.textContent = `Timestamp scan unavailable: ${error?.message ?? error}`;
  } finally {
    input.dispose();
    if (generation === scanGeneration) scanButton.disabled = !selectedFile;
  }
}

scanButton.addEventListener("click", () => {
  if (selectedFile) void scanVideoTimestamps(selectedFile);
});

fileInput.addEventListener("change", async () => {
  const file = fileInput.files?.[0];
  if (!file) return;
  selectedFile = file;
  scanGeneration += 1;
  scanButton.disabled = true;
  scanStatus.textContent = "Choose a video and run the bounded timestamp scan.";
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
