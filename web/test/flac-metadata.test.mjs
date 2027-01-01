import test from "node:test";
import assert from "node:assert/strict";
import { parseFlacMetadata, downmixFlacChannels, MAX_BDS_METADATA_BYTES } from "../src/flac.js";

function u24(value) { return [(value >>> 16) & 255, (value >>> 8) & 255, value & 255]; }
function metadataBlock(type, data, last = false) {
  return new Uint8Array([(last ? 0x80 : 0) | type, ...u24(data.length), ...data]);
}
function makeStreamInfo({ rate=48_000, channels=2, depth=24, samples=100 }={}) {
  const info = new Uint8Array(34);
  const view = new DataView(info.buffer);
  const packed = (BigInt(rate) << 44n) | (BigInt(channels-1) << 41n) |
    (BigInt(depth-1) << 36n) | BigInt(samples);
  view.setUint32(10, Number((packed >> 32n) & 0xffffffffn), false);
  view.setUint32(14, Number(packed & 0xffffffffn), false);
  return info;
}
function makeComments(comments=[]) {
  const enc = new TextEncoder();
  const vendor = enc.encode("test");
  const commentBytes = comments.map(x => enc.encode(x));
  const size = 4 + vendor.length + 4 + commentBytes.reduce((n,x)=>n+4+x.length,0);
  const block = new Uint8Array(size);
  const dv = new DataView(block.buffer);
  let p=0;
  dv.setUint32(p,vendor.length,true); p+=4; block.set(vendor,p); p+=vendor.length;
  dv.setUint32(p,commentBytes.length,true); p+=4;
  for (const item of commentBytes) { dv.setUint32(p,item.length,true); p+=4; block.set(item,p); p+=item.length; }
  return block;
}
function makeNativeFlac({ rate=48_000, channels=2, depth=24, samples=100, comments=[], extraBlocks=[] }={}) {
  const parts = [
    new Uint8Array([0x66,0x4c,0x61,0x43]),
    metadataBlock(0, makeStreamInfo({rate,channels,depth,samples}), false),
  ];
  if (comments.length) parts.push(metadataBlock(4, makeComments(comments), false));
  for (let i=0;i<extraBlocks.length;i++) parts.push(metadataBlock(extraBlocks[i].type, extraBlocks[i].data, false));
  parts[parts.length-1][0] |= 0x80;
  const length = parts.reduce((n,p)=>n+p.length,0);
  const out = new Uint8Array(length);
  let cursor=0;
  for(const part of parts){out.set(part,cursor);cursor+=part.length;}
  return out;
}
function oggPage(packet, serial=1, sequence=0, flags=0) {
  const lacing=[];
  let offset=0;
  while(packet.length-offset>=255){lacing.push(255);offset+=255;}
  lacing.push(packet.length-offset);
  const page=new Uint8Array(27+lacing.length+packet.length);
  page.set([0x4f,0x67,0x67,0x53],0);
  page[5]=flags;
  new DataView(page.buffer).setUint32(14,serial,true);
  new DataView(page.buffer).setUint32(18,sequence,true);
  page[26]=lacing.length;
  page.set(lacing,27);
  page.set(packet,27+lacing.length);
  return page;
}
function join(parts) {
  const total=parts.reduce((n,p)=>n+p.length,0), out=new Uint8Array(total);
  let cursor=0; for(const p of parts){out.set(p,cursor);cursor+=p.length;} return out;
}
function makeOggFlac({comments=["TITLE=Ogg Demo"]}={}) {
  const stream=metadataBlock(0,makeStreamInfo(),false);
  const identification=join([
    new Uint8Array([0x7f,0x46,0x4c,0x41,0x43,1,0,0,1]),
    new Uint8Array([0x66,0x4c,0x61,0x43]),
    stream,
  ]);
  const comment=metadataBlock(4,makeComments(comments),true);
  return join([oggPage(identification,42,0,2),oggPage(comment,42,1)]);
}

test("parses FLAC STREAMINFO and common Vorbis comments", () => {
  const parsed = parseFlacMetadata(makeNativeFlac({comments:["TITLE=Demo","ARTIST=Artist","TRACKNUMBER=03","GENRE=Ambient"]}));
  assert.equal(parsed.streamInfo.sample_rate,48_000);
  assert.equal(parsed.streamInfo.channels,2);
  assert.equal(parsed.streamInfo.bit_depth,24);
  assert.equal(parsed.streamInfo.total_samples,100);
  assert.equal(parsed.metadata.title,"Demo");
  assert.equal(parsed.metadata.artist,"Artist");
  assert.equal(parsed.metadata.track_number,"03");
  assert.equal(parsed.metadata.genre,"Ambient");
});
test("supports unknown STREAMINFO sample count", () => {
  assert.equal(parseFlacMetadata(makeNativeFlac({samples:0})).streamInfo.total_samples,0);
});
test("rejects invalid container and malformed metadata", () => {
  assert.throws(()=>parseFlacMetadata(new Uint8Array([1,2,3,4])),/Unsupported audio container/);
  assert.throws(()=>parseFlacMetadata(new TextEncoder().encode("OggS")),/Malformed Ogg FLAC|Truncated Ogg FLAC|Unsupported or malformed|metadata is incomplete/);
});
test("preserves repeated Vorbis comments", () => {
  const parsed=parseFlacMetadata(makeNativeFlac({comments:["ARTIST=A","ARTIST=B"]}));
  assert.equal(parsed.metadata.artist,"A");
  assert.deepEqual(parsed.metadata.flac_tags.ARTIST,["A","B"]);
});
test("imports standardized Ogg FLAC metadata", () => {
  const parsed=parseFlacMetadata(makeOggFlac());
  assert.equal(parsed.sourceContainer,"Ogg FLAC");
  assert.equal(parsed.streamInfo.channels,2);
  assert.equal(parsed.metadata.title,"Ogg Demo");
});
test("accepts album artwork larger than the old 700 KiB cap", () => {
  const data=new Uint8Array(800*1024);
  const text=(s)=>new TextEncoder().encode(s);
  const mime=text("image/jpeg"), desc=text("cover");
  const bytes=new Uint8Array(4+4+mime.length+4+desc.length+16+4+data.length);
  const view=new DataView(bytes.buffer);
  let p=0;
  const put=(n)=>{view.setUint32(p,n,false);p+=4;};
  put(3);put(mime.length);bytes.set(mime,p);p+=mime.length;
  put(desc.length);bytes.set(desc,p);p+=desc.length;
  put(100);put(100);put(24);put(0);put(data.length);bytes.set(data,p);
  const parsed=parseFlacMetadata(makeNativeFlac({extraBlocks:[{type:6,data:bytes}]}));
  assert.ok(parsed.metadata.album_art.data_base64.length>1_000_000);
  assert.ok(new TextEncoder().encode(JSON.stringify(parsed.metadata)).length<=MAX_BDS_METADATA_BYTES);
});
test("downmixes one through eight channels to bounded stereo", () => {
  for(let count=1;count<=8;count++){
    const channels=Array.from({length:count},()=>new Float32Array([1,-1,0.5]));
    const mixed=downmixFlacChannels(channels);
    assert.equal(mixed.left.length,3);
    assert.equal(mixed.right.length,3);
    assert.ok([...mixed.left,...mixed.right].every(Number.isFinite));
    assert.ok([...mixed.left,...mixed.right].every(v=>Math.abs(v)<=1));
    assert.equal(mixed.sourceChannels,count);
  }
  const stereo=downmixFlacChannels([new Float32Array([0.5]),new Float32Array([-0.5])]);
  assert.equal(stereo.left[0],0.5);
  assert.equal(stereo.right[0],-0.5);
});


test("clamps only decoder rounding overshoot at signed PCM full scale", () => {
  const low = new Float32Array([-1.000030517578125, -0.5, 0]);
  const high = new Float32Array([1.000030517578125, 0.5, 0]);
  const stereo = downmixFlacChannels([low, high]);
  assert.deepEqual([...stereo.left], [-1, -0.5, 0]);
  assert.deepEqual([...stereo.right], [1, 0.5, 0]);

  const inRangeLeft = new Float32Array([-1, 0.25]);
  const inRangeRight = new Float32Array([1, -0.25]);
  const unchanged = downmixFlacChannels([inRangeLeft, inRangeRight]);
  assert.equal(unchanged.left, inRangeLeft);
  assert.equal(unchanged.right, inRangeRight);

  const mono = downmixFlacChannels([new Float32Array([-1.000030517578125, 0.75])]);
  assert.deepEqual([...mono.left], [-1, 0.75]);
  assert.equal(mono.left, mono.right);
});
