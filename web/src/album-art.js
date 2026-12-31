const MAX_ARTWORK_BASE64_LENGTH = 16 * 1024 * 1024;
const SUPPORTED_IMAGE_MIME = new Set([
  "image/jpeg", "image/jpg", "image/png", "image/webp", "image/gif", "image/avif",
]);

/** Return a safe browser image source for the FLAC picture object in BDS1 metadata. */
export function getAlbumArtDataUrl(metadata) {
  const artwork = metadata && typeof metadata === "object" ? metadata.album_art : null;
  if (!artwork || typeof artwork !== "object") return null;

  let mime = typeof artwork.mime_type === "string" ? artwork.mime_type.trim().toLowerCase() : "";
  if (mime === "image/jpg") mime = "image/jpeg";
  const encoded = typeof artwork.data_base64 === "string" ? artwork.data_base64 : "";
  if (!SUPPORTED_IMAGE_MIME.has(mime)
      || encoded.length === 0
      || encoded.length > MAX_ARTWORK_BASE64_LENGTH
      || encoded.length % 4 !== 0
      || !/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(encoded)) {
    return null;
  }
  return `data:${mime};base64,${encoded}`;
}
