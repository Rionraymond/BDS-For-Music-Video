import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { FLACDecoder } from "@wasm-audio-decoders/flac";
import init, { WasmBdsStreamEncoder, WasmBdsBlockDecoder } from "../pkg/bds_core.js";
import { parseFlacMetadata, downmixFlacChannels } from "../src/flac.js";
import { parseBdsHeader } from "../src/bds.js";
import { patchBdsPrefix } from "../src/output.js";
import { getAlbumArtDataUrl } from "../src/album-art.js";

function runFfmpeg(args) {
  const result = spawnSync("ffmpeg", ["-y", "-hide_banner", "-loglevel", "error", ...args], {
    encoding: "utf8",
    timeout: 30_000,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error("ffmpeg fixture generation failed: " + result.stderr);
}
function addFlacCoverArt(sourceBytes) {
  const parsed = parseFlacMetadata(sourceBytes);
  const blocks = [];
  let cursor = 4;
  while (cursor < parsed.audioOffset) {
    const size = (sourceBytes[cursor + 1] << 16) | (sourceBytes[cursor + 2] << 8) | sourceBytes[cursor + 3];
    const block = sourceBytes.slice(cursor, cursor + 4 + size);
    block[0] &= 0x7f;
    blocks.push(block);
    cursor += 4 + size;
  }
  if (cursor !== parsed.audioOffset || blocks.length === 0) throw new Error('Invalid FLAC metadata prefix.');
  const image = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC', 'base64');
  const mime = Buffer.from('image/png');
  const description = Buffer.from('BDS test cover');
  const u32 = (value) => { const b = Buffer.alloc(4); b.writeUInt32BE(value); return b; };
  const picture = Buffer.concat([u32(3), u32(mime.length), mime, u32(description.length), description,
    u32(1), u32(1), u32(8), u32(0), u32(image.length), image]);
  const header = Buffer.from([0x80 | 6, (picture.length >>> 16) & 255, (picture.length >>> 8) & 255, picture.length & 255]);
  const prefix = Buffer.concat([Buffer.from(sourceBytes.subarray(0, 4)), ...blocks.map((block) => Buffer.from(block)), header, picture]);
  return new Uint8Array(Buffer.concat([prefix, Buffer.from(sourceBytes.subarray(parsed.audioOffset))]));
}

function generateFixtures(directory) {
  const native = join(directory, "stereo-native.flac");
  const ogg = join(directory, "stereo.oga");
  const surround = join(directory, "surround-5_1.flac");
  const cover = join(directory, "stereo-cover.flac");
  const sine = "sine=frequency=997:sample_rate=48000:duration=0.12";
  runFfmpeg(["-f", "lavfi", "-i", sine, "-ac", "2", "-c:a", "flac", native]);
  writeFileSync(cover, addFlacCoverArt(new Uint8Array(readFileSync(native))));
  runFfmpeg(["-f", "lavfi", "-i", sine, "-ac", "2", "-c:a", "flac", "-f", "ogg", ogg]);
  runFfmpeg([
    "-f", "lavfi", "-i", "anullsrc=channel_layout=5.1:sample_rate=192000:duration=0.08",
    "-c:a", "flac", surround,
  ]);
  return [
    { path: native, container: "FLAC", channels: 2, rate: 48_000, profile: "BDS4" },
    { path: cover, container: "FLAC", channels: 2, rate: 48_000, profile: "BDS4", hasArtwork: true },
    { path: ogg, container: "Ogg FLAC", channels: 2, rate: 48_000, profile: "BDS4" },
    { path: surround, container: "FLAC", channels: 6, rate: 192_000, profile: "BDS8" },
  ];
}
function joinBytes(parts) {
  const size = parts.reduce((sum, part) => sum + part.byteLength, 0);
  const result = new Uint8Array(size);
  let offset = 0;
  for (const part of parts) {
    result.set(part, offset);
    offset += part.byteLength;
  }
  return result;
}

async function convertFixtureToBds(fixture) {
  const sourceBytes = new Uint8Array(readFileSync(fixture.path));
  const parsed = parseFlacMetadata(sourceBytes);
  assert.equal(parsed.sourceContainer, fixture.container);
  assert.equal(parsed.streamInfo.channels, fixture.channels);
  assert.equal(parsed.streamInfo.sample_rate, fixture.rate);
  if (fixture.hasArtwork) {
    assert.equal(parsed.metadata.album_art.mime_type, "image/png");
    assert.ok(getAlbumArtDataUrl(parsed.metadata)?.startsWith("data:image/png;base64,"));
  }

  const decoder = new FLACDecoder();
  await decoder.ready;
  let encoder = null;
  let decodedFrames = 0n;
  let encoderInputFrames = 0n;
  let maxAbs = 0;
  const encodedChunks = [];

  const outputBitDepth = parsed.streamInfo.bit_depth <= 16 ? 16 : 24;
  const profile = fixture.rate < 192_000 ? "BDS4" : "BDS8";
  const osr = profile === "BDS4" ? 32 : 64;
  let expectedFrames = BigInt(parsed.streamInfo.total_samples);
  if (expectedFrames === 0n) {
    // STREAMINFO may legally omit total_samples. Count with bounded streaming
    // reads, reset the decoder, and then encode in a second pass.
    let countedFrames = 0n;
    for (let offset = 0; offset < sourceBytes.length; offset += 257) {
      const result = await decoder.decode(sourceBytes.subarray(offset, Math.min(sourceBytes.length, offset + 257)));
      if (result?.errors?.length) throw new Error("FLAC count pass reported decoder errors.");
      countedFrames += BigInt(Number(result?.samplesDecoded || 0));
    }
    const countTail = await decoder.flush();
    countedFrames += BigInt(Number(countTail?.samplesDecoded || 0));
    assert.ok(countedFrames > 0n, "unknown STREAMINFO count is measured by the first pass");
    expectedFrames = countedFrames;
    await decoder.reset();
  }
  const metadata = {
    ...parsed.metadata,
    codec: "BDS", profile, osr,
    source: {
      container: parsed.sourceContainer,
      sample_rate_hz: fixture.rate,
      bit_depth: parsed.streamInfo.bit_depth,
      channels: fixture.channels,
      total_samples: Number(expectedFrames),
    },
    conversion: {
      output_bit_depth: outputBitDepth,
      output_channels: 2,
      downmix: fixture.channels === 2 ? "Stereo channels preserved." : "Multichannel mapped to stereo in test simulation.",
    },
  };
  const metadataJson = JSON.stringify(metadata);
  assert.ok(new TextEncoder().encode(metadataJson).byteLength <= 16 * 1024 * 1024);
  encoder = new WasmBdsStreamEncoder(profile, fixture.rate, outputBitDepth, expectedFrames, metadataJson);
  const prefix = encoder.prefix();
  encodedChunks.push(prefix);

  const consume = (result) => {
    if (!result) return;
    if (result.errors?.length) throw new Error("FLAC decoder reported frame errors: " + JSON.stringify(result.errors));
    const frames = Number(result.samplesDecoded || 0);
    if (!frames) return;
    assert.equal(result.channelData.length, fixture.channels);
    const mixed = downmixFlacChannels(result.channelData);
    assert.equal(mixed.left.length, frames);
    assert.equal(mixed.right.length, frames);
    for (let i = 0; i < frames; i += 1) {
      assert.ok(Number.isFinite(mixed.left[i]) && Number.isFinite(mixed.right[i]));
      maxAbs = Math.max(maxAbs, Math.abs(mixed.left[i]), Math.abs(mixed.right[i]));
    }
    const payload = encoder.process(mixed.left, mixed.right);
    if (payload.byteLength) encodedChunks.push(payload);
    decodedFrames += BigInt(frames);
    encoderInputFrames += BigInt(frames);
  };

  try {
    // Irregular 257-byte reads exercise streaming frame boundaries.
    for (let offset = 0; offset < sourceBytes.length; offset += 257) {
      consume(await decoder.decode(sourceBytes.subarray(offset, Math.min(sourceBytes.length, offset + 257))));
    }
    consume(await decoder.flush());
    assert.equal(decodedFrames, expectedFrames, "FLAC decoder sample count");
    assert.equal(encoderInputFrames, expectedFrames, "BDS encoder input frame count");
    assert.ok(maxAbs <= 1, "normalized/downmixed PCM remains within [-1, 1]");

    const dspTail = encoder.flush_dsp();
    if (dspTail.byteLength) encodedChunks.push(dspTail);
    const stats = JSON.parse(encoder.stats_json());
    assert.ok(stats && typeof stats === "object");
    const finalParts = encoder.finalize();
    const finalTail = patchBdsPrefix(prefix, finalParts);
    if (finalTail.byteLength) encodedChunks.push(finalTail);
  } finally {
    decoder.free();
    encoder?.free?.();
  }

  const bdsBytes = joinBytes(encodedChunks);
  const view = new DataView(bdsBytes.buffer, bdsBytes.byteOffset, bdsBytes.byteLength);
  const metadataLength = view.getUint32(40, true);
  const payloadOffset = 44 + metadataLength;
  const parsedBds = parseBdsHeader(
    bdsBytes.subarray(0, 44),
    bdsBytes.subarray(44, payloadOffset),
    bdsBytes.byteLength,
  );
  assert.equal(parsedBds.frameCount, Number(expectedFrames));
  assert.equal(parsedBds.osr, osr);
  assert.equal(parsedBds.metadata.source.channels, fixture.channels);
  assert.equal(parsedBds.metadata.conversion.output_channels, 2);
  if (fixture.hasArtwork) {
    assert.equal(parsedBds.metadata.album_art.mime_type, "image/png");
    assert.equal(getAlbumArtDataUrl(parsedBds.metadata), getAlbumArtDataUrl(parsed.metadata));
  }

  // Decode the generated BDS in ordered 1 KiB payload slices and verify frame parity.
  const bdsDecoder = new WasmBdsBlockDecoder(
    bdsBytes.subarray(0, 44),
    bdsBytes.subarray(44, payloadOffset),
  );
  let outputFrames = 0n;
  for (let offset = payloadOffset; offset < bdsBytes.length; offset += 1024) {
    const decoded = bdsDecoder.process_payload_chunk(
      bdsBytes.subarray(offset, Math.min(bdsBytes.length, offset + 1024)),
    );
    assert.equal(decoded.length % 2, 0);
    outputFrames += BigInt(decoded.length / 2);
  }
  const tail = bdsDecoder.finish();
  assert.equal(tail.length % 2, 0);
  outputFrames += BigInt(tail.length / 2);
  assert.equal(outputFrames, expectedFrames, "BDS decoder output frame count");
  assert.equal(bdsDecoder.frames_emitted(), expectedFrames);
  bdsDecoder.free?.();

  return { inputBytes: sourceBytes.length, outputBytes: bdsBytes.length, frames: Number(expectedFrames), channels: fixture.channels, profile };
}

test("streams native FLAC, FLAC with embedded cover art, Ogg FLAC and 5.1 FLAC through BDS round-trip", async () => {
  const directory = mkdtempSync(join(tmpdir(), "bds-flac-sim-"));
  try {
    const wasmBytes = new Uint8Array(readFileSync(new URL("../pkg/bds_core_bg.wasm", import.meta.url)));
    await init(wasmBytes);
    const fixtures = generateFixtures(directory);
    const outcomes = [];
    for (const fixture of fixtures) {
      outcomes.push(await convertFixtureToBds(fixture));
    }
    assert.equal(outcomes.length, 4);
    assert.equal(outcomes[1].profile, "BDS4");
    assert.equal(outcomes[2].profile, "BDS4");
    assert.equal(outcomes[3].profile, "BDS8");
    assert.equal(outcomes[3].channels, 6);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});
