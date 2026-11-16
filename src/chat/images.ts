/** A picture ready to send: resized, base64 without the data: prefix. */
export interface Attached {
  id: number;
  media_type: string;
  base64: string;
  /** For the thumbnail. */
  url: string;
}

/** Longest side sent to the model (bigger only costs tokens). */
const MAX_SIDE = 1568;
let nextId = 1;

/** Read an image file/blob, shrink it to MAX_SIDE, encode as JPEG (PNG keeps transparency). */
export async function loadImage(file: Blob): Promise<Attached> {
  const bitmap = await createImageBitmap(file);
  const k = Math.min(1, MAX_SIDE / Math.max(bitmap.width, bitmap.height));
  const w = Math.max(1, Math.round(bitmap.width * k));
  const h = Math.max(1, Math.round(bitmap.height * k));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("canvas unavailable");
  const png = file.type === "image/png";
  if (!png) {
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, w, h);
  }
  ctx.drawImage(bitmap, 0, 0, w, h);
  bitmap.close();
  const media_type = png ? "image/png" : "image/jpeg";
  const url = canvas.toDataURL(media_type, 0.85);
  return { id: nextId++, media_type, base64: url.slice(url.indexOf(",") + 1), url };
}
