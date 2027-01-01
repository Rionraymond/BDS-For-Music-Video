import init, { WasmBdsStreamEncoder, WasmDsdBdsBlockEncoder, WasmBdsBlockDecoder } from "../pkg/bds_core.js";
import { FLACDecoder } from "@wasm-audio-decoders/flac";
import { parseFlacMetadata, downmixFlacChannels } from "./flac.js";
import { parseWavHeader, decodePcmChunk } from "./wav.js";
import { parseDsfHeader, readDsfChannelBlockPair } from "./dsf.js";
import { parseBdsHeader } from "./bds.js";
import { BdsPlaybackIntegrity } from "./playback-integrity.js";
import { makePcmWavHeader, encodePcmBlock, finalizeWavFile, TpdfDither } from "./wav-output.js";
import { finalizeBdsFile, patchBdsPrefix } from "./output.js";

let cancelRequested = false;
let playbackState = null;
let playbackChain = Promise.resolve();
let playbackErrorReported = false;

async function inspectWav(file) {
  const headerBytes = await file.slice(0, Math.min(file.size, 1024 * 1024)).arrayBuffer();
  return parseWavHeader(headerBytes, file.size);
}

async function inspectDsf(file) {
  const headerBytes = await file.slice(0, 92).arrayBuffer();
  return parseDsfHeader(headerBytes, file.size);
}

async function inspectBds(file) {
  const headerBytes = new Uint8Array(await file.slice(0, 44).arrayBuffer());
  if (headerBytes.byteLength !== 44) throw new Error("BDS1 header is truncated.");
  const metadataSize = new DataView(headerBytes.buffer, headerBytes.byteOffset, 44).getUint32(40, true);
  if (metadataSize === 0 || metadataSize > 16 * 1024 * 1024) {
    throw new Error("BDS1 metadata size is invalid.");
  }
  const metadataBytes = new Uint8Array(await file.slice(44, 44 + metadataSize).arrayBuffer());
  return parseBdsHeader(headerBytes, metadataBytes, file.size);
}

function formatBytes(bytes) {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
}


function abortPlaybackState() {
  try { playbackState?.decoder?.abort?.(); } catch (_) { /* best-effort cleanup */ }
  playbackState = null;
}

function toPlaybackBlock(pcm) {
  if (!(pcm instanceof Float64Array) || pcm.length % 2 !== 0) {
    throw new Error("BDS decoder returned an invalid stereo PCM block.");
  }
  const output = new Float32Array(pcm.length);
  let clippedSamples = 0;
  for (let index = 0; index < pcm.length; index += 1) {
    const sample = pcm[index];
    if (!Number.isFinite(sample)) throw new Error("BDS decoder produced non-finite audio.");
    if (sample > 1 || sample < -1) clippedSamples += 1;
    output[index] = Math.max(-1, Math.min(1, sample));
  }
  return { pcm: output, frames: output.length / 2, clippedSamples };
}

async function initializePlayback({ file, generation }) {
  cancelRequested = false;
  playbackErrorReported = false;
  abortPlaybackState();
  await init();
  const bds = await inspectBds(file);
  if (cancelRequested) {
    const error = new Error("Playback cancelled.");
    error.name = "AbortError";
    throw error;
  }
  const decoder = new WasmBdsBlockDecoder(bds.headerBytes, bds.metadataBytes);
  playbackState = {
    file, bds, decoder, generation, framesEmitted: 0, clippedSamples: 0,
    integrity: new BdsPlaybackIntegrity({
      payloadSize: bds.payloadSize,
      expectedCrc32: bds.payloadCrc32,
      frameCount: bds.frameCount,
      channels: bds.channels,
      osr: bds.osr,
    }),
  };
  self.postMessage({
    type: "playback-ready",
    generation,
    info: {
      sampleRate: bds.sampleRate,
      bitDepth: bds.bitDepth,
      osr: bds.osr,
      frameCount: bds.frameCount,
      payloadSize: bds.payloadSize,
    },
  });
}

async function decodePlaybackChunk({ generation, jobId, offset, count, bytes: suppliedBytes }) {
  const state = playbackState;
  if (!state || state.generation !== generation) throw new Error("Playback decoder is not initialized.");
  if (cancelRequested) {
    const error = new Error("Playback cancelled.");
    error.name = "AbortError";
    throw error;
  }
  const bytes = suppliedBytes instanceof Uint8Array
    ? suppliedBytes
    : new Uint8Array(await state.file.slice(
      state.bds.payloadOffset + offset,
      state.bds.payloadOffset + offset + count,
    ).arrayBuffer());
  if (cancelRequested) {
    const error = new Error("Playback cancelled.");
    error.name = "AbortError";
    throw error;
  }
  if (bytes.length !== count) throw new Error("BDS1 payload became truncated during playback.");
  state.integrity.update(offset, bytes);
  const decoded = state.decoder.process_payload_chunk(bytes);
  const block = toPlaybackBlock(decoded);
  state.framesEmitted += block.frames;
  state.clippedSamples += block.clippedSamples;
  self.postMessage({
    type: "playback-chunk",
    generation,
    jobId,
    payloadBytes: count,
    frames: block.frames,
    pcm: block.pcm,
    clippedSamples: block.clippedSamples,
  }, [block.pcm.buffer]);
  const percent = Math.min(100, Math.floor(((offset + count) / state.bds.payloadSize) * 100));
  self.postMessage({
    type: "playback-progress", generation, phase: "decode", percent,
  });
  self.postMessage({
    type: "playback-progress", generation, phase: "integrity", percent,
  });
}

async function finishPlayback({ generation }) {
  const state = playbackState;
  if (!state || state.generation !== generation) throw new Error("Playback decoder is not initialized.");
  if (cancelRequested) {
    const error = new Error("Playback cancelled.");
    error.name = "AbortError";
    throw error;
  }
  const actualCrc = state.integrity.finalize();
  const tail = state.decoder.finish();
  const block = toPlaybackBlock(tail);
  state.framesEmitted += block.frames;
  state.clippedSamples += block.clippedSamples;
  if (block.frames > 0) {
    self.postMessage({
      type: "playback-tail",
      generation,
      frames: block.frames,
      pcm: block.pcm,
      clippedSamples: block.clippedSamples,
    }, [block.pcm.buffer]);
  }
  const decoderFrames = state.decoder.frames_emitted();
  if (state.framesEmitted !== state.bds.frameCount
      || decoderFrames !== BigInt(state.bds.frameCount)) {
    throw new Error("BDS decoder emitted a frame count different from the BDS1 header.");
  }
  self.postMessage({
    type: "playback-done",
    generation,
    framesEmitted: state.framesEmitted,
    clippedSamples: state.clippedSamples,
    crcVerified: true,
    crc32: actualCrc,
  });
  playbackState = null;
}

function queuePlaybackTask(task, generation) {
  playbackChain = playbackChain.then(task).catch((error) => {
    if (playbackErrorReported) return;
    playbackErrorReported = true;
    abortPlaybackState();
    if (cancelRequested || error?.name === "AbortError") {
      self.postMessage({ type: "playback-cancelled", generation });
    } else {
      self.postMessage({ type: "error", generation, message: error?.message || String(error) });
    }
  });
}

async function encodeWav({ file, requestedProfile, outputHandle }) {
  cancelRequested = false;
  let encoder = null;
  let writable = null;
  let opfsDirectory = null;
  let opfsName = null;
  let opfsHandle = null;
  try {
    await init();
    const wav = await inspectWav(file);
    const profile = requestedProfile === "auto"
      ? (wav.sampleRate < 192_000 ? "BDS4" : wav.sampleRate < 384_000 ? "BDS8" : "BDS16")
      : requestedProfile;
    if (profile === "BDS4" && wav.sampleRate >= 192_000) {
      throw new Error("BDS4 / OSR32 is not valid at 192 kHz or above; select BDS8 / OSR64.");
    }
    const osr = profile === "BDS4" ? 32 : profile === "BDS8" ? 64 : 128;
    const metadata = {
      codec: "BDS",
      profile,
      osr,
      source: {
        container: "WAV",
        filename: file.name,
        sample_rate: wav.sampleRate,
        bit_depth: wav.bitDepth,
        channels: 2,
      },
      encoder: { name: "BDS-Next experimental Rust/WASM", version: "0.1.0" },
    };
    encoder = new WasmBdsStreamEncoder(
      profile, wav.sampleRate, wav.bitDepth, BigInt(wav.frameCount), JSON.stringify(metadata),
    );
    const prefix = encoder.prefix();
    const payloadSize = Math.ceil(wav.frameCount * 2 * osr / 5);
    const estimatedSize = prefix.byteLength + payloadSize;
    const chunks = [];
    if (outputHandle) {
      writable = await outputHandle.createWritable();
      await writable.write(prefix);
    } else if (navigator.storage && typeof navigator.storage.getDirectory === "function") {
      try {
        opfsDirectory = await navigator.storage.getDirectory();
        opfsName = `bds-next-${crypto.randomUUID()}.tmp`;
        opfsHandle = await opfsDirectory.getFileHandle(opfsName, { create: true });
        writable = await opfsHandle.createWritable();
        await writable.write(prefix);
      } catch (_) {
        if (writable) {
          try { await writable.abort(); } catch (_) { /* fall back to memory */ }
        }
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* no partial file remains */ }
        }
        writable = null;
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
      }
    }
    if (!writable) chunks.push(prefix);

    const chunkFrames = 2048;
    for (let first = 0; first < wav.frameCount; first += chunkFrames) {
      if (cancelRequested) {
        encoder.abort();
        if (writable) await writable.abort();
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort temp cleanup */ }
        }
        self.postMessage({ type: "cancelled" });
        return;
      }
      const frames = Math.min(chunkFrames, wav.frameCount - first);
      const startByte = wav.offset + first * wav.blockAlign;
      const endByte = startByte + frames * wav.blockAlign;
      const buffer = await file.slice(startByte, endByte).arrayBuffer();
      const channels = decodePcmChunk(buffer, wav.bitDepth, frames);
      const payloadChunk = encoder.process(channels.left, channels.right);
      if (writable) {
        if (payloadChunk.byteLength) await writable.write(payloadChunk);
      } else if (payloadChunk.byteLength) {
        chunks.push(payloadChunk);
      }
      const percent = ((first + frames) / wav.frameCount) * 100;
      self.postMessage({
        type: "progress", percent,
        detail: `${profile} · ${wav.sampleRate.toLocaleString()} Hz · PCM ${wav.bitDepth}-bit · ${first + frames}/${wav.frameCount} frames`,
      });
    }
    if (cancelRequested) {
      encoder.abort();
      if (writable) await writable.abort();
      if (opfsDirectory && opfsName) {
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort temp cleanup */ }
      }
      self.postMessage({ type: "cancelled" });
      return;
    }

    const interpolationTail = encoder.flush_dsp();
    if (writable) {
      if (interpolationTail.byteLength) await writable.write(interpolationTail);
    } else if (interpolationTail.byteLength) {
      chunks.push(interpolationTail);
    }
    const stats = JSON.parse(encoder.stats_json());
    const finalParts = encoder.finalize();
    if (writable) {
      await finalizeBdsFile(writable, finalParts);
      writable = null;
      if (outputHandle) {
        self.postMessage({
          type: "done",
          savedDirectly: true,
          fileName: outputHandle.name,
          sizeLabel: formatBytes(estimatedSize),
          stats,
          detail: `${profile} · ${wav.sampleRate.toLocaleString()} Hz · ${wav.bitDepth}-bit · ${wav.frameCount.toLocaleString()} frames · BDS1 v1 · streamed to selected file`,
        });
      } else {
        const blob = await opfsHandle.getFile();
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* File snapshot remains available */ }
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
        self.postMessage({
          type: "done",
          blob,
          sizeLabel: formatBytes(blob.size),
          stats,
          detail: `${profile} · ${wav.sampleRate.toLocaleString()} Hz · ${wav.bitDepth}-bit · ${wav.frameCount.toLocaleString()} frames · BDS1 v1 · streamed through temporary OPFS storage`,
        });
      }
    } else {
      const finalPayloadTail = patchBdsPrefix(chunks[0], finalParts);
      if (finalPayloadTail.byteLength) chunks.push(finalPayloadTail);
      const blob = new Blob(chunks, { type: "application/octet-stream" });
      self.postMessage({
        type: "done",
        blob,
        sizeLabel: formatBytes(blob.size),
        stats,
        detail: `${profile} · ${wav.sampleRate.toLocaleString()} Hz · ${wav.bitDepth}-bit · ${wav.frameCount.toLocaleString()} frames · BDS1 v1`,
      });
    }
  } catch (error) {
    encoder?.abort();
    if (writable) {
      try { await writable.abort(); } catch (_) { /* preserve original error */ }
    }
    if (opfsDirectory && opfsName) {
      try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort temp cleanup */ }
    }
    throw error;
  }
}


async function encodeFlac({ file, outputHandle, requestedProfile = "auto" }) {
  cancelRequested = false;
  let encoder = null;
  let decoder = null;
  let writable = null;
  let opfsDirectory = null;
  let opfsName = null;
  let opfsHandle = null;
  try {
    if (!file || !Number.isSafeInteger(file.size) || file.size < 1) {
      throw new Error("Select a non-empty FLAC or Ogg FLAC file.");
    }
    await init();

    // FLAC metadata is parsed from a bounded prefix; audio itself is decoded incrementally.
    const metadataPrefix = new Uint8Array(
      await file.slice(0, Math.min(file.size, 32 * 1024 * 1024)).arrayBuffer(),
    );
    const parsed = parseFlacMetadata(metadataPrefix);
    const sourceChannels = parsed.streamInfo.channels;
    if (sourceChannels < 1 || sourceChannels > 8) {
      throw new Error("FLAC supports one to eight source channels in this converter.");
    }
    const sampleRateFromStreamInfo = parsed.streamInfo.sample_rate;
    if (sampleRateFromStreamInfo < 1) throw new Error("Invalid FLAC sample rate.");

    decoder = new FLACDecoder();
    await decoder.ready;
    const inputChunkBytes = 256 * 1024;

    let decodedSampleRate = null;
    let decodedSourceDepth = null;
    const collectDecoded = async (result, encode) => {
      if (!result) return 0;
      if (Array.isArray(result.errors) && result.errors.length) {
        const firstError = result.errors[0];
        throw new Error("FLAC decoder reported an audio-frame error: " + (firstError.message || "unknown decode error"));
      }
      const channels = result.channelData;
      const samples = Number(result.samplesDecoded || 0);
      if (!Number.isSafeInteger(samples) || samples < 0) {
        throw new Error("FLAC decoder returned an invalid decoded-sample count.");
      }
      if (samples === 0) return 0;
      if (!Array.isArray(channels) || channels.length !== sourceChannels
          || channels.some(channel => !(channel instanceof Float32Array) || channel.length !== samples)) {
        throw new Error("FLAC decoder returned channel buffers that do not match STREAMINFO.");
      }
      const resultRate = Number(result.sampleRate || sampleRateFromStreamInfo);
      const resultDepth = Number(result.bitDepth || parsed.streamInfo.bit_depth);
      if (!Number.isSafeInteger(resultRate) || resultRate < 1
          || resultRate !== sampleRateFromStreamInfo) {
        throw new Error("FLAC decoder sample rate conflicts with STREAMINFO.");
      }
      if (!Number.isSafeInteger(resultDepth) || resultDepth < 4 || resultDepth > 32) {
        throw new Error("FLAC decoder returned an unsupported source bit depth.");
      }
      if (decodedSampleRate !== null && decodedSampleRate !== resultRate) {
        throw new Error("FLAC sample rate changed during streaming decode.");
      }
      if (decodedSourceDepth !== null && decodedSourceDepth !== resultDepth) {
        throw new Error("FLAC source bit depth changed during streaming decode.");
      }
      decodedSampleRate = resultRate;
      decodedSourceDepth = resultDepth;
      if (encode) {
        const mixed = downmixFlacChannels(channels);
        for (let i = 0; i < samples; i += 1) {
          if (!Number.isFinite(mixed.left[i]) || !Number.isFinite(mixed.right[i])) {
            throw new Error("FLAC downmix produced non-finite PCM samples.");
          }
        }
        const payload = encoder.process(mixed.left, mixed.right);
        if (writable) {
          if (payload.byteLength) await writable.write(payload);
        } else if (payload.byteLength) {
          outputChunks.push(payload);
        }
        processedFrames += BigInt(samples);
        const expected = expectedFramesBigInt > 0n ? expectedFramesBigInt : processedFrames;
        const percent = expected > 0n
          ? Math.min(99, Number((processedFrames * 100n) / expected))
          : 0;
        self.postMessage({
          type: "progress",
          percent,
          detail: parsed.sourceContainer + " → PCM " + resultRate.toLocaleString()
            + " Hz · " + resultDepth + "-bit source · " + sourceChannels
            + " ch → stereo · " + processedFrames.toString() + " / "
            + (expectedFramesBigInt > 0n ? expectedFramesBigInt.toString() : "stream") + " frames",
        });
      }
      return samples;
    };

    const decodePass = async (encode) => {
      let frames = 0n;
      for (let offset = 0; offset < file.size; offset += inputChunkBytes) {
        if (cancelRequested) {
          const error = new Error("Conversion cancelled.");
          error.name = "AbortError";
          throw error;
        }
        const end = Math.min(file.size, offset + inputChunkBytes);
        const inputChunk = new Uint8Array(await file.slice(offset, end).arrayBuffer());
        const result = await decoder.decode(inputChunk);
        const samples = await collectDecoded(result, encode);
        frames += BigInt(samples);
      }
      const tail = await decoder.flush();
      const tailSamples = await collectDecoded(tail, encode);
      frames += BigInt(tailSamples);
      return frames;
    };

    let expectedFramesBigInt = BigInt(parsed.streamInfo.total_samples || 0);
    if (expectedFramesBigInt === 0n) {
      // Some valid FLAC streams omit the total sample count. Count in a first streaming
      // pass, then reset and encode in a second pass without retaining decoded PCM.
      const countedFrames = await decodePass(false);
      if (countedFrames < 1n) throw new Error("FLAC stream contains no decodable audio frames.");
      expectedFramesBigInt = countedFrames;
      await decoder.reset();
      decodedSampleRate = null;
      decodedSourceDepth = null;
    }
    if (expectedFramesBigInt > BigInt(Number.MAX_SAFE_INTEGER)) {
      throw new Error("FLAC duration exceeds the browser's safe frame-index range.");
    }

    const outputBitDepth = parsed.streamInfo.bit_depth <= 16 ? 16 : 24;
    const profile = requestedProfile === "auto"
      ? (sampleRateFromStreamInfo < 192_000 ? "BDS4" : sampleRateFromStreamInfo < 384_000 ? "BDS8" : "BDS16")
      : requestedProfile;
    if (!["BDS4", "BDS8", "BDS16"].includes(profile)) {
      throw new Error("Select a valid BDS4, BDS8 or BDS16 encoding profile.");
    }
    if (profile === "BDS4" && sampleRateFromStreamInfo >= 192_000) {
      throw new Error("BDS4 / OSR32 is not valid at 192 kHz or above; select BDS8 / OSR64.");
    }
    const osr = profile === "BDS4" ? 32 : profile === "BDS8" ? 64 : 128;
    const metadata = {
      ...parsed.metadata,
      codec: "BDS",
      profile,
      osr,
      source: {
        container: parsed.sourceContainer,
        filename: file.name,
        sample_rate_hz: sampleRateFromStreamInfo,
        bit_depth: parsed.streamInfo.bit_depth,
        channels: sourceChannels,
        total_samples: Number(expectedFramesBigInt),
      },
      conversion: {
        decoder: "@wasm-audio-decoders/flac",
        output_bit_depth: outputBitDepth,
        output_channels: 2,
        downmix: sourceChannels === 1
          ? "Mono duplicated to left and right."
          : sourceChannels === 2
            ? "Stereo channels preserved."
            : "Vorbis-order speaker layout; center/surround weighted at -3 dB, LFE omitted, fixed headroom normalization applied.",
        note: "FLAC decoded incrementally to normalized PCM before BDS encoding. No source sample-rate conversion is applied.",
      },
      encoder: { name: "BDS-Next experimental Rust/WASM", version: "0.1.0" },
    };
    const metadataJson = JSON.stringify(metadata);
    const metadataBytes = new TextEncoder().encode(metadataJson);
    if (metadataBytes.byteLength > 16 * 1024 * 1024) {
      throw new Error("Extracted FLAC metadata exceeds the BDS1 16 MiB limit.");
    }

    encoder = new WasmBdsStreamEncoder(
      profile, sampleRateFromStreamInfo, outputBitDepth, expectedFramesBigInt, metadataJson,
    );
    const prefix = encoder.prefix();
    const estimateBig = BigInt(prefix.byteLength)
      + ((expectedFramesBigInt * 2n * BigInt(osr) + 4n) / 5n);
    const estimatedSize = Number(estimateBig);
    const outputChunks = [prefix];

    if (outputHandle) {
      writable = await outputHandle.createWritable();
      await writable.write(prefix);
    } else if (navigator.storage && typeof navigator.storage.getDirectory === "function") {
      try {
        opfsDirectory = await navigator.storage.getDirectory();
        opfsName = "bds-flac-" + crypto.randomUUID() + ".tmp";
        opfsHandle = await opfsDirectory.getFileHandle(opfsName, { create: true });
        writable = await opfsHandle.createWritable();
        await writable.write(prefix);
      } catch (_) {
        if (writable) {
          try { await writable.abort(); } catch (_) { /* continue with memory fallback */ }
        }
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort cleanup */ }
        }
        writable = null;
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
      }
    }

    if (!writable) {
      outputChunks.length = 0;
      outputChunks.push(prefix);
    }
    let processedFrames = 0n;
    const encodedFrames = await decodePass(true);
    if (encodedFrames !== expectedFramesBigInt || processedFrames !== expectedFramesBigInt) {
      throw new Error(
        "Decoded FLAC sample count does not match STREAMINFO: expected "
        + expectedFramesBigInt.toString() + ", got " + processedFrames.toString() + ".",
      );
    }
    if (parsed.streamInfo.total_samples > 0
        && BigInt(parsed.streamInfo.total_samples) !== processedFrames) {
      throw new Error("Decoded FLAC sample count conflicts with STREAMINFO.");
    }

    const interpolationTail = encoder.flush_dsp();
    if (writable) {
      if (interpolationTail.byteLength) await writable.write(interpolationTail);
    } else if (interpolationTail.byteLength) {
      outputChunks.push(interpolationTail);
    }
    const stats = JSON.parse(encoder.stats_json());
    const finalParts = encoder.finalize();

    if (writable) {
      await finalizeBdsFile(writable, finalParts);
      writable = null;
      if (outputHandle) {
        self.postMessage({
          type: "done",
          savedDirectly: true,
          fileName: outputHandle.name,
          sizeLabel: formatBytes(estimatedSize),
          stats,
          detail: parsed.sourceContainer + " → BDS1 v1 · " + profile + "/OSR" + osr
            + " · " + sampleRateFromStreamInfo.toLocaleString() + " Hz · "
            + outputBitDepth + "-bit · " + sourceChannels + " channel(s) mixed to stereo · metadata imported",
        });
      } else {
        const blob = await opfsHandle.getFile();
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* File snapshot remains available */ }
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
        self.postMessage({
          type: "done",
          blob,
          sizeLabel: formatBytes(blob.size),
          stats,
          detail: parsed.sourceContainer + " → BDS1 v1 · " + profile + "/OSR" + osr
            + " · " + sampleRateFromStreamInfo.toLocaleString() + " Hz · "
            + outputBitDepth + "-bit · " + sourceChannels + " channel(s) mixed to stereo · metadata imported",
        });
      }
    } else {
      const finalPayloadTail = patchBdsPrefix(outputChunks[0], finalParts);
      if (finalPayloadTail.byteLength) outputChunks.push(finalPayloadTail);
      const blob = new Blob(outputChunks, { type: "application/octet-stream" });
      self.postMessage({
        type: "done",
        blob,
        sizeLabel: formatBytes(blob.size),
        stats,
        detail: parsed.sourceContainer + " → BDS1 v1 · " + profile + "/OSR" + osr
          + " · " + sampleRateFromStreamInfo.toLocaleString() + " Hz · "
          + outputBitDepth + "-bit · " + sourceChannels + " channel(s) mixed to stereo · metadata imported",
      });
    }
  } catch (error) {
    encoder?.abort();
    if (writable) {
      try { await writable.abort(); } catch (_) { /* preserve original error */ }
    }
    if (opfsDirectory && opfsName) {
      try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort cleanup */ }
    }
    if (error?.name === "AbortError" || cancelRequested) {
      self.postMessage({ type: "cancelled" });
      return;
    }
    throw error;
  } finally {
    decoder?.free?.();
  }
}
async function encodeDsf({ file, outputHandle, requestedProfile = "auto" }) {
  cancelRequested = false;
  let encoder = null;
  let writable = null;
  let opfsDirectory = null;
  let opfsName = null;
  let opfsHandle = null;
  try {
    await init();
    const dsf = await inspectDsf(file);
    const pcmRates = new Map([
      [2_822_400, 192_000],
      [5_644_800, 384_000],
      [11_289_600, 768_000],
      [22_579_200, 1_536_000],
    ]);
    const pcmRate = pcmRates.get(dsf.sampleRate);
    if (!pcmRate) throw new Error("Unsupported DSF DSD rate.");
    const profile = requestedProfile === "auto"
      ? (pcmRate < 384_000 ? "BDS8" : "BDS16")
      : requestedProfile;
    if (!["BDS4", "BDS8", "BDS16"].includes(profile)) {
      throw new Error("Select a valid BDS4, BDS8 or BDS16 encoding profile.");
    }
    if (profile === "BDS4" && pcmRate >= 192_000) {
      throw new Error("BDS4 / OSR32 is not valid for DSF-derived PCM at 192 kHz or above.");
    }
    const osr = profile === "BDS4" ? 32 : profile === "BDS8" ? 64 : 128;
    const metadata = {
      source_name: file.name,
      encoder: { name: "BDS-Next experimental Rust/WASM", version: "0.1.0" },
    };
    encoder = new WasmDsdBdsBlockEncoder(
      dsf.sampleRate, dsf.sampleCountBig, 24, profile, JSON.stringify(metadata),
    );
    const prefix = encoder.prefix();
    const payloadSize = Math.ceil(dsf.nominalPcmFrames * 2 * osr / 5);
    const estimatedSize = prefix.byteLength + payloadSize;
    const chunks = [];
    if (outputHandle) {
      writable = await outputHandle.createWritable();
      await writable.write(prefix);
    } else if (navigator.storage && typeof navigator.storage.getDirectory === "function") {
      try {
        opfsDirectory = await navigator.storage.getDirectory();
        opfsName = `bds-next-${crypto.randomUUID()}.tmp`;
        opfsHandle = await opfsDirectory.getFileHandle(opfsName, { create: true });
        writable = await opfsHandle.createWritable();
        await writable.write(prefix);
      } catch (_) {
        if (writable) {
          try { await writable.abort(); } catch (_) { /* fall back to memory */ }
        }
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* no partial file remains */ }
        }
        writable = null;
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
      }
    }
    if (!writable) {
      if (estimatedSize > memoryLimit) {
        throw new Error(
          `Estimated BDS output is ${formatBytes(estimatedSize)}. This browser has no file-save or OPFS spool API; memory fallback is limited to 256 MiB.`,
        );
      }
      chunks.push(prefix);
    }

    for (let blockIndex = 0; blockIndex < dsf.blockCount; blockIndex++) {
      if (cancelRequested) {
        encoder.abort();
        if (writable) await writable.abort();
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort temp cleanup */ }
        }
        self.postMessage({ type: "cancelled" });
        return;
      }
      const { left, right, validBits } = await readDsfChannelBlockPair(file, dsf, blockIndex);
      const payloadChunk = encoder.process_dsf_block(left, right, validBits);
      if (writable) {
        if (payloadChunk.byteLength) await writable.write(payloadChunk);
      } else if (payloadChunk.byteLength) {
        chunks.push(payloadChunk);
      }
      const percent = ((blockIndex + 1) / dsf.blockCount) * 100;
      self.postMessage({
        type: "progress", percent,
        detail: `DSF ${dsf.sampleRate.toLocaleString()} Hz → PCM ${pcmRate.toLocaleString()} Hz · ${profile} OSR${osr} · block ${blockIndex + 1}/${dsf.blockCount}`,
      });
    }

    if (cancelRequested) {
      encoder.abort();
      if (writable) await writable.abort();
      if (opfsDirectory && opfsName) {
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort temp cleanup */ }
      }
      self.postMessage({ type: "cancelled" });
      return;
    }

    const dsdTail = encoder.flush_dsd();
    if (writable) {
      if (dsdTail.byteLength) await writable.write(dsdTail);
    } else if (dsdTail.byteLength) {
      chunks.push(dsdTail);
    }
    const dspTail = encoder.flush_dsp();
    if (writable) {
      if (dspTail.byteLength) await writable.write(dspTail);
    } else if (dspTail.byteLength) {
      chunks.push(dspTail);
    }
    const stats = JSON.parse(encoder.stats_json());
    if (stats.processed_frames !== dsf.nominalPcmFrames) {
      throw new Error("DSF conversion did not produce the declared PCM frame count.");
    }
    const finalParts = encoder.finalize();
    const detail = `DSF ${dsf.sampleRate.toLocaleString()} Hz → PCM ${pcmRate.toLocaleString()} Hz · 24-bit · ${profile} OSR${osr} · ${dsf.nominalPcmFrames.toLocaleString()} frames · BDS1 v1`;
    if (writable) {
      await finalizeBdsFile(writable, finalParts);
      writable = null;
      if (outputHandle) {
        self.postMessage({
          type: "done", savedDirectly: true, fileName: outputHandle.name,
          sizeLabel: formatBytes(estimatedSize), stats, detail: `${detail} · streamed to selected file`,
        });
      } else {
        const blob = await opfsHandle.getFile();
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* File snapshot remains available */ }
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
        self.postMessage({
          type: "done", blob, sizeLabel: formatBytes(blob.size), stats,
          detail: `${detail} · streamed through temporary OPFS storage`,
        });
      }
    } else {
      const finalPayloadTail = patchBdsPrefix(chunks[0], finalParts);
      if (finalPayloadTail.byteLength) chunks.push(finalPayloadTail);
      const blob = new Blob(chunks, { type: "application/octet-stream" });
      self.postMessage({ type: "done", blob, sizeLabel: formatBytes(blob.size), stats, detail });
    }
  } catch (error) {
    encoder?.abort();
    if (writable) {
      try { await writable.abort(); } catch (_) { /* preserve original error */ }
    }
    if (opfsDirectory && opfsName) {
      try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort temp cleanup */ }
    }
    throw error;
  }
}

async function decodeBds({ file, outputHandle }) {
  cancelRequested = false;
  let decoder = null;
  let writable = null;
  let opfsDirectory = null;
  let opfsName = null;
  let opfsHandle = null;
  try {
    await init();
    const bds = await inspectBds(file);
    const wavHeader = makePcmWavHeader(bds.sampleRate, bds.bitDepth, bds.frameCount);
    const dataBytes = bds.frameCount * 2 * (bds.bitDepth / 8);
    const estimatedSize = wavHeader.byteLength + dataBytes;
    const chunks = [];
    if (outputHandle) {
      writable = await outputHandle.createWritable();
      await writable.write(wavHeader);
    } else if (navigator.storage && typeof navigator.storage.getDirectory === "function") {
      try {
        opfsDirectory = await navigator.storage.getDirectory();
        opfsName = `bds-next-${crypto.randomUUID()}.wav.tmp`;
        opfsHandle = await opfsDirectory.getFileHandle(opfsName, { create: true });
        writable = await opfsHandle.createWritable();
        await writable.write(wavHeader);
      } catch (_) {
        if (writable) {
          try { await writable.abort(); } catch (_) { /* fall back to memory */ }
        }
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort cleanup */ }
        }
        writable = null;
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
      }
    }
    if (!writable) chunks.push(wavHeader);

    decoder = new WasmBdsBlockDecoder(bds.headerBytes, bds.metadataBytes);
    const ditherSeed = (bds.payloadCrc32 ^ bds.sampleRate ^ (bds.bitDepth << 16)) >>> 0;
    const dither = new TpdfDither(ditherSeed);
    const payloadChunkSize = 64 * 1024;
    let framesWritten = 0;
    for (let offset = 0; offset < bds.payloadSize; offset += payloadChunkSize) {
      if (cancelRequested) {
        decoder.abort();
        if (writable) await writable.abort();
        if (opfsDirectory && opfsName) {
          try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort cleanup */ }
        }
        self.postMessage({ type: "cancelled" });
        return;
      }
      const count = Math.min(payloadChunkSize, bds.payloadSize - offset);
      const bytes = new Uint8Array(await file.slice(
        bds.payloadOffset + offset, bds.payloadOffset + offset + count,
      ).arrayBuffer());
      if (bytes.byteLength !== count) throw new Error("BDS1 payload is truncated.");
      const pcm = decoder.process_payload_chunk(bytes);
      if (pcm.length % 2 !== 0) throw new Error("BDS decoder returned an incomplete stereo PCM frame.");
      const pcmBytes = encodePcmBlock(pcm, bds.bitDepth, dither);
      framesWritten += pcm.length / 2;
      if (framesWritten > bds.frameCount) throw new Error("BDS decoder exceeded the declared frame count.");
      if (writable) {
        if (pcmBytes.byteLength) await writable.write(pcmBytes);
      } else if (pcmBytes.byteLength) {
        chunks.push(pcmBytes);
      }
      const percent = ((offset + count) / bds.payloadSize) * 100;
      self.postMessage({
        type: "progress", percent,
        operation: "decode",
        detail: `BDS1 v1 · ${bds.osr === 32 ? "BDS4" : bds.osr === 64 ? "BDS8" : "BDS16"} · ${bds.sampleRate.toLocaleString()} Hz · payload ${offset + count}/${bds.payloadSize} bytes`,
      });
    }

    if (cancelRequested) {
      decoder.abort();
      if (writable) await writable.abort();
      if (opfsDirectory && opfsName) {
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort cleanup */ }
      }
      self.postMessage({ type: "cancelled" });
      return;
    }

    const tail = decoder.finish();
    if (tail.length % 2 !== 0) throw new Error("BDS decoder returned an incomplete final stereo frame.");
    const tailBytes = encodePcmBlock(tail, bds.bitDepth, dither);
    framesWritten += tail.length / 2;
    if (framesWritten !== bds.frameCount
        || decoder.frames_emitted() !== BigInt(bds.frameCount)) {
      throw new Error("BDS decoder output frame count does not match the BDS1 header.");
    }
    if (writable) {
      if (tailBytes.byteLength) await writable.write(tailBytes);
      await finalizeWavFile(writable, wavHeader);
      writable = null;
      const detail = `Decoded to stereo PCM WAV · ${bds.sampleRate.toLocaleString()} Hz · ${bds.bitDepth}-bit · ${bds.frameCount.toLocaleString()} frames · BDS1 CRC32 verified · deterministic TPDF dither`;
      if (outputHandle) {
        self.postMessage({
          type: "done", operation: "decode", savedDirectly: true,
          fileName: outputHandle.name, sizeLabel: formatBytes(estimatedSize), detail,
        });
      } else {
        const blob = await opfsHandle.getFile();
        try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* File snapshot remains available */ }
        opfsDirectory = null;
        opfsName = null;
        opfsHandle = null;
        self.postMessage({
          type: "done", operation: "decode", blob,
          sizeLabel: formatBytes(blob.size), detail: `${detail} · streamed through temporary OPFS storage`,
        });
      }
    } else {
      const blob = new Blob(chunks, { type: "audio/wav" });
      self.postMessage({
        type: "done", operation: "decode", blob,
        sizeLabel: formatBytes(blob.size),
        detail: `Decoded to stereo PCM WAV · ${bds.sampleRate.toLocaleString()} Hz · ${bds.bitDepth}-bit · ${bds.frameCount.toLocaleString()} frames · BDS1 CRC32 verified · deterministic TPDF dither`,
      });
    }
  } catch (error) {
    decoder?.abort();
    if (writable) {
      try { await writable.abort(); } catch (_) { /* preserve original error */ }
    }
    if (opfsDirectory && opfsName) {
      try { await opfsDirectory.removeEntry(opfsName); } catch (_) { /* best-effort cleanup */ }
    }
    throw error;
  }
}

async function encode(message) {
  const fileName = message.file?.name?.toLowerCase() ?? "";
  if (fileName.endsWith(".bds")) return decodeBds(message);
  if (fileName.endsWith(".dsf")) return encodeDsf(message);
  if (fileName.endsWith(".flac") || fileName.endsWith(".ogg") || fileName.endsWith(".oga")) return encodeFlac(message);
  return encodeWav(message);
}

self.addEventListener("message", (event) => {
  const message = event.data;
  if (message?.type === "cancel") {
    cancelRequested = true;
    abortPlaybackState();
  } else if (message?.type === "play-init") {
    playbackChain = Promise.resolve().then(() => initializePlayback(message)).catch((error) => {
      if (playbackErrorReported) return;
      playbackErrorReported = true;
      abortPlaybackState();
      if (cancelRequested || error?.name === "AbortError") {
        self.postMessage({ type: "playback-cancelled", generation: message.generation });
      } else {
        self.postMessage({ type: "error", generation: message.generation, message: error?.message || String(error) });
      }
    });
  } else if (message?.type === "play-decode") {
    queuePlaybackTask(() => decodePlaybackChunk(message), message.generation);
  } else if (message?.type === "play-finish") {
    queuePlaybackTask(() => finishPlayback(message), message.generation);
  } else if (message?.type === "encode") {
    encode(message).catch((error) => {
      self.postMessage({ type: "error", message: error?.message || String(error) });
    });
  }
});
