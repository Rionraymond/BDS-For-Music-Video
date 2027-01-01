import test from "node:test";
import assert from "node:assert/strict";
import { getAlbumArtDataUrl } from "../src/album-art.js";

const PNG_1X1 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

test("builds an image source from FLAC picture metadata carried by BDS1", () => {
  assert.equal(
    getAlbumArtDataUrl({ album_art: { mime_type: "image/png", data_base64: PNG_1X1 } }),
    `data:image/png;base64,${PNG_1X1}`,
  );
});

test("normalizes the common image/jpg alias", () => {
  assert.equal(
    getAlbumArtDataUrl({ album_art: { mime_type: "IMAGE/JPG", data_base64: "aGVsbG8=" } }),
    "data:image/jpeg;base64,aGVsbG8=",
  );
});

test("returns no image for missing, unsupported, malformed, or oversized artwork", () => {
  assert.equal(getAlbumArtDataUrl(null), null);
  assert.equal(getAlbumArtDataUrl({}), null);
  assert.equal(getAlbumArtDataUrl({ album_art: { mime_type: "image/svg+xml", data_base64: "PHN2Zz4=" } }), null);
  assert.equal(getAlbumArtDataUrl({ album_art: { mime_type: "image/png", data_base64: "not base64!" } }), null);
  assert.equal(getAlbumArtDataUrl({ album_art: { mime_type: "image/png", data_base64: "abc" } }), null);
  assert.equal(getAlbumArtDataUrl({ album_art: { mime_type: "image/png", data_base64: "A".repeat(16 * 1024 * 1024 + 4) } }), null);
});
