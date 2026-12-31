export const MAX_BDS_METADATA_BYTES = 16 * 1024 * 1024;
const MAX_ARTWORK_SOURCE_BYTES = Math.floor(MAX_BDS_METADATA_BYTES * 0.72);
const MAX_METADATA_PREFIX_BYTES = 32 * 1024 * 1024;
const FLAC_SIGNATURE = new Uint8Array([0x66, 0x4c, 0x61, 0x43]);
const OGG_SIGNATURE = new Uint8Array([0x4f, 0x67, 0x67, 0x53]);

function readU24BE(view, offset) {
  return (view.getUint8(offset) << 16) | (view.getUint8(offset + 1) << 8) | view.getUint8(offset + 2);
}
function decodeUtf8(bytes) {
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}
function bytesEqual(bytes, expected, offset = 0) {
  if (bytes.length < offset + expected.length) return false;
  for (let i = 0; i < expected.length; i += 1) if (bytes[offset + i] !== expected[i]) return false;
  return true;
}
function concatBytes(parts, totalLength = parts.reduce((sum, part) => sum + part.length, 0)) {
  const result = new Uint8Array(totalLength);
  let cursor = 0;
  for (const part of parts) {
    result.set(part, cursor);
    cursor += part.length;
  }
  return result;
}
function readBlockString(view, bytes, cursor) {
  if (cursor + 4 > bytes.length) throw new Error("Truncated FLAC metadata string length.");
  const size = view.getUint32(cursor, true);
  cursor += 4;
  if (size > bytes.length - cursor) throw new Error("Truncated FLAC metadata string.");
  return { value: decodeUtf8(bytes.subarray(cursor, cursor + size)), next: cursor + size };
}
function parseVorbisComments(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 8) throw new Error("Truncated FLAC Vorbis comment block.");
  let cursor = 0;
  const vendor = readBlockString(view, bytes, cursor);
  cursor = vendor.next;
  if (cursor + 4 > bytes.length) throw new Error("Truncated FLAC Vorbis comment count.");
  const count = view.getUint32(cursor, true);
  cursor += 4;
  if (count > 100_000) throw new Error("FLAC contains an unreasonable number of comments.");
  const tags = {};
  for (let i = 0; i < count; i += 1) {
    const item = readBlockString(view, bytes, cursor);
    cursor = item.next;
    const split = item.value.indexOf("=");
    if (split <= 0) continue;
    const key = item.value.slice(0, split).trim().toUpperCase();
    const value = item.value.slice(split + 1);
    if (!key) continue;
    if (tags[key] === undefined) tags[key] = value;
    else if (Array.isArray(tags[key])) tags[key].push(value);
    else tags[key] = [tags[key], value];
  }
  if (cursor !== bytes.length) throw new Error("FLAC Vorbis comment block has trailing bytes.");
  return { vendor: vendor.value, tags };
}
function mergeTags(target, source) {
  for (const [key, value] of Object.entries(source)) {
    if (target[key] === undefined) target[key] = value;
    else {
      const oldValues = Array.isArray(target[key]) ? target[key] : [target[key]];
      const newValues = Array.isArray(value) ? value : [value];
      target[key] = [...oldValues, ...newValues];
    }
  }
}
function parsePicture(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let cursor = 0;
  const u32 = () => {
    if (cursor + 4 > bytes.length) throw new Error("Truncated FLAC picture block.");
    const value = view.getUint32(cursor, false);
    cursor += 4;
    return value;
  };
  const readText = () => {
    const size = u32();
    if (size > bytes.length - cursor) throw new Error("Truncated FLAC picture text.");
    const value = decodeUtf8(bytes.subarray(cursor, cursor + size));
    cursor += size;
    return value;
  };
  const type = u32();
  const mimeType = readText();
  const description = readText();
  const width = u32(), height = u32(), colorDepth = u32(), colors = u32();
  const dataSize = u32();
  if (dataSize !== bytes.length - cursor) throw new Error("FLAC picture data length is inconsistent.");
  if (dataSize > MAX_ARTWORK_SOURCE_BYTES) {
    return { omitted: true, reason: "Artwork cannot fit inside the 16 MiB BDS1 metadata budget." };
  }
  let binary = "";
  const data = bytes.subarray(cursor, cursor + dataSize);
  for (let offset = 0; offset < data.length; offset += 0x8000) {
    binary += String.fromCharCode(...data.subarray(offset, offset + 0x8000));
  }
  return {
    type,
    mime_type: mimeType,
    description,
    width,
    height,
    color_depth: colorDepth,
    colors,
    data_base64: btoa(binary),
  };
}
function readMetadataBlockHeader(bytes) {
  if (bytes.length < 4) throw new Error("Truncated FLAC metadata block header.");
  const type = bytes[0] & 0x7f;
  const last = (bytes[0] & 0x80) !== 0;
  const size = (bytes[1] << 16) | (bytes[2] << 8) | bytes[3];
  if (bytes.length !== size + 4) throw new Error("Ogg FLAC metadata packet length is inconsistent.");
  return { type, last, size };
}

function parseNativeFlacMetadata(bytes) {
  if (bytes.length < 8 || !bytesEqual(bytes, FLAC_SIGNATURE)) {
    throw new Error("Expected a native FLAC stream beginning with fLaC.");
  }
  let cursor = 4;
  let last = false;
  let streamInfo = null;
  let comments = { vendor: "", tags: {} };
  const pictures = [];
  while (!last) {
    if (cursor + 4 > bytes.length) throw new Error("FLAC metadata exceeds the 32 MiB metadata scan window or is truncated.");
    const header = bytes[cursor++];
    last = (header & 0x80) !== 0;
    const type = header & 0x7f;
    const size = readU24BE(new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength), cursor);
    cursor += 3;
    if (size > bytes.length - cursor) throw new Error("FLAC metadata block extends beyond the metadata scan window.");
    const block = bytes.subarray(cursor, cursor + size);
    cursor += size;
    if (type === 0) {
      if (size !== 34 || streamInfo) throw new Error("Invalid or duplicate FLAC STREAMINFO block.");
      const view = new DataView(block.buffer, block.byteOffset, block.byteLength);
      const packed = (BigInt(view.getUint32(10, false)) << 32n) | BigInt(view.getUint32(14, false));
      streamInfo = {
        sample_rate: Number((packed >> 44n) & 0xfffffn),
        channels: Number((packed >> 41n) & 7n) + 1,
        bit_depth: Number((packed >> 36n) & 31n) + 1,
        total_samples: Number(packed & 0xfffffffffn),
      };
    } else if (type === 4) {
      const parsed = parseVorbisComments(block);
      if (!comments.vendor) comments.vendor = parsed.vendor;
      mergeTags(comments.tags, parsed.tags);
    } else if (type === 6) {
      pictures.push(parsePicture(block));
    }
  }
  if (!streamInfo || streamInfo.sample_rate < 1 || streamInfo.channels < 1 || streamInfo.channels > 8
      || streamInfo.bit_depth < 4 || streamInfo.bit_depth > 32) {
    throw new Error("FLAC STREAMINFO is missing or invalid.");
  }
  const tags = comments.tags;
  const first = (...keys) => {
    for (const key of keys) {
      const value = tags[key];
      if (typeof value === "string" && value.length) return value;
      if (Array.isArray(value) && value.length) return value[0];
    }
    return undefined;
  };
  const metadata = {
    title: first("TITLE"),
    artist: first("ARTIST"),
    album: first("ALBUM"),
    album_artist: first("ALBUMARTIST", "ALBUM ARTIST"),
    track_number: first("TRACKNUMBER", "TRACK"),
    disc_number: first("DISCNUMBER", "DISC"),
    date: first("DATE", "YEAR"),
    genre: tags.GENRE,
    composer: tags.COMPOSER,
    comment: tags.COMMENT,
    flac_vendor: comments.vendor,
    flac_tags: tags,
    flac_streaminfo: streamInfo,
  };
  const artwork = pictures.find(p => !p.omitted && (p.type === 3 || pictures.length === 1))
    || pictures.find(p => !p.omitted);
  if (artwork) metadata.album_art = artwork;
  const omittedArtwork = pictures.filter(p => p.omitted).length;
  if (omittedArtwork) metadata.album_art_note = omittedArtwork + " artwork block(s) omitted because the 16 MiB BDS1 metadata budget would be exceeded.";
  let encodedSize = new TextEncoder().encode(JSON.stringify(metadata)).byteLength;
  if (encodedSize > MAX_BDS_METADATA_BYTES) {
    delete metadata.album_art;
    metadata.album_art_note = "Artwork omitted because the total BDS1 metadata would exceed 16 MiB.";
    encodedSize = new TextEncoder().encode(JSON.stringify(metadata)).byteLength;
  }
  if (encodedSize > MAX_BDS_METADATA_BYTES) {
    throw new Error("FLAC tags exceed the BDS1 16 MiB metadata limit.");
  }
  return { streamInfo, metadata, audioOffset: cursor, sourceContainer: "FLAC" };
}

/** Extract the metadata packets from the standardized Ogg FLAC mapping. */
function parseOggFlacMetadata(bytes) {
  let cursor = 0;
  let serial = null;
  let packetParts = [];
  let packetLength = 0;
  let firstPacketSeen = false;
  let expectedAdditionalPackets = 0;
  let additionalPackets = 0;
  const metadataParts = [];
  let metadataComplete = false;

  while (cursor + 27 <= bytes.length && !metadataComplete) {
    if (!bytesEqual(bytes, OGG_SIGNATURE, cursor)) {
      throw new Error("Malformed Ogg FLAC page capture pattern.");
    }
    const pageSerial = new DataView(bytes.buffer, bytes.byteOffset + cursor + 14, 4).getUint32(0, true);
    const segmentCount = bytes[cursor + 26];
    const tableStart = cursor + 27;
    const payloadStart = tableStart + segmentCount;
    if (payloadStart > bytes.length) throw new Error("Truncated Ogg FLAC segment table.");
    let payloadCursor = payloadStart;
    const pageEnd = payloadStart + bytes.subarray(tableStart, payloadStart).reduce((sum, v) => sum + v, 0);
    if (pageEnd > bytes.length) throw new Error("Ogg FLAC metadata page exceeds the metadata scan window.");
    if (serial === null) serial = pageSerial;
    if (pageSerial === serial) {
      for (let i = 0; i < segmentCount; i += 1) {
        const size = bytes[tableStart + i];
        const part = bytes.subarray(payloadCursor, payloadCursor + size);
        packetParts.push(part);
        packetLength += size;
        payloadCursor += size;
        if (packetLength > MAX_METADATA_PREFIX_BYTES) {
          throw new Error("Ogg FLAC metadata packets exceed the 32 MiB metadata scan window.");
        }
        if (size < 255) {
          const packet = concatBytes(packetParts, packetLength);
          packetParts = [];
          packetLength = 0;
          if (!firstPacketSeen) {
            if (packet.length < 51 || packet[0] !== 0x7f
                || !bytesEqual(packet, new Uint8Array([0x46, 0x4c, 0x41, 0x43]), 1)
                || packet[5] !== 1 || packet[6] !== 0
                || !bytesEqual(packet, FLAC_SIGNATURE, 9)) {
              throw new Error("Unsupported or malformed Ogg FLAC mapping header.");
            }
            expectedAdditionalPackets = (packet[7] << 8) | packet[8];
            metadataParts.push(packet.subarray(13));
            firstPacketSeen = true;
          } else {
            if (packet.length < 4) throw new Error("Truncated Ogg FLAC metadata packet.");
            metadataParts.push(packet);
            additionalPackets += 1;
          }
          const latest = metadataParts[metadataParts.length - 1];
          const blockHeader = readMetadataBlockHeader(latest);
          if (blockHeader.last) {
            if (expectedAdditionalPackets !== 0 && additionalPackets !== expectedAdditionalPackets) {
              throw new Error("Ogg FLAC header packet count conflicts with the final metadata block.");
            }
            metadataComplete = true;
            break;
          }
          if (expectedAdditionalPackets !== 0 && additionalPackets > expectedAdditionalPackets) {
            throw new Error("Ogg FLAC contains more metadata packets than declared.");
          }
        }
      }
    }
    cursor = pageEnd;
  }
  if (!metadataComplete) {
    throw new Error("Ogg FLAC metadata is incomplete or exceeds the 32 MiB metadata scan window.");
  }
  const nativePrefix = concatBytes([FLAC_SIGNATURE, ...metadataParts]);
  const parsed = parseNativeFlacMetadata(nativePrefix);
  return { ...parsed, sourceContainer: "Ogg FLAC" };
}

/**
 * Parse native FLAC or Ogg FLAC metadata from a bounded prefix of the file.
 * A 32 MiB scan window covers the 16 MiB BDS metadata budget and Ogg page overhead.
 */
export function parseFlacMetadata(input) {
  const bytes = input instanceof Uint8Array ? input : new Uint8Array(input);
  if (bytes.length > MAX_METADATA_PREFIX_BYTES) {
    throw new Error("Pass only the first 32 MiB to the FLAC metadata parser.");
  }
  if (bytesEqual(bytes, FLAC_SIGNATURE)) return parseNativeFlacMetadata(bytes);
  if (bytesEqual(bytes, OGG_SIGNATURE)) return parseOggFlacMetadata(bytes);
  throw new Error("Unsupported audio container; expected native FLAC (fLaC) or Ogg FLAC (OggS).");
}

const SQRT_HALF = Math.SQRT1_2;

function clampNormalizedChannel(channel) {
  let needsClamp = false;
  for (let i = 0; i < channel.length; i += 1) {
    if (channel[i] < -1 || channel[i] > 1) { needsClamp = true; break; }
  }
  if (!needsClamp) return channel;
  const normalized = new Float32Array(channel.length);
  for (let i = 0; i < channel.length; i += 1) {
    const value = channel[i];
    normalized[i] = Number.isFinite(value) ? Math.max(-1, Math.min(1, value)) : value;
  }
  return normalized;
}

/**
 * Downmixes Vorbis speaker-order FLAC channels to stereo.
 * Center/surround terms use -3 dB coefficients, LFE is intentionally omitted,
 * and a fixed per-side headroom normalization prevents coherent-sum clipping.
 */
export function downmixFlacChannels(channelData) {
  if (!Array.isArray(channelData) || channelData.length < 1 || channelData.length > 8) {
    throw new Error("FLAC downmix requires between one and eight decoded channels.");
  }
  const frames = channelData[0]?.length;
  if (!Number.isInteger(frames) || frames < 1
      || channelData.some(channel => !(channel instanceof Float32Array) || channel.length !== frames)) {
    throw new Error("FLAC decoder returned inconsistent channel buffers.");
  }
  if (channelData.length === 1) {
    const mono = clampNormalizedChannel(channelData[0]);
    return { left: mono, right: mono, sourceChannels: 1, downmixed: true, lfeIncluded: false };
  }
  if (channelData.length === 2) {
    return {
      left: clampNormalizedChannel(channelData[0]),
      right: clampNormalizedChannel(channelData[1]),
      sourceChannels: 2,
      downmixed: false,
      lfeIncluded: false,
    };
  }

  let leftTerms;
  let rightTerms;
  switch (channelData.length) {
    case 3:
      leftTerms = [[0, 1], [1, SQRT_HALF]];
      rightTerms = [[2, 1], [1, SQRT_HALF]];
      break;
    case 4:
      leftTerms = [[0, 1], [2, SQRT_HALF]];
      rightTerms = [[1, 1], [3, SQRT_HALF]];
      break;
    case 5:
    case 6:
      leftTerms = [[0, 1], [1, SQRT_HALF], [3, SQRT_HALF]];
      rightTerms = [[2, 1], [1, SQRT_HALF], [4, SQRT_HALF]];
      break;
    case 7:
      leftTerms = [[0, 1], [1, SQRT_HALF], [3, SQRT_HALF], [5, 0.5]];
      rightTerms = [[2, 1], [1, SQRT_HALF], [4, SQRT_HALF], [5, 0.5]];
      break;
    case 8:
      leftTerms = [[0, 1], [1, SQRT_HALF], [3, SQRT_HALF], [5, SQRT_HALF]];
      rightTerms = [[2, 1], [1, SQRT_HALF], [4, SQRT_HALF], [6, SQRT_HALF]];
      break;
    default:
      throw new Error("Unsupported FLAC channel layout.");
  }
  const gain = 1 / Math.max(
    leftTerms.reduce((sum, term) => sum + term[1], 0),
    rightTerms.reduce((sum, term) => sum + term[1], 0),
  );
  const left = new Float32Array(frames);
  const right = new Float32Array(frames);
  for (let frame = 0; frame < frames; frame += 1) {
    let l = 0, r = 0;
    for (const [channel, coefficient] of leftTerms) l += channelData[channel][frame] * coefficient;
    for (const [channel, coefficient] of rightTerms) r += channelData[channel][frame] * coefficient;
    const leftValue = l * gain;
    const rightValue = r * gain;
    left[frame] = Number.isFinite(leftValue) ? Math.max(-1, Math.min(1, leftValue)) : leftValue;
    right[frame] = Number.isFinite(rightValue) ? Math.max(-1, Math.min(1, rightValue)) : rightValue;
  }
  return { left, right, sourceChannels: channelData.length, downmixed: true, lfeIncluded: false };
}
