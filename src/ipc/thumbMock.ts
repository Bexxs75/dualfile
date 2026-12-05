// Mock thumbnails for the browser design and the tests (#43): placeholder pictures instead of real
// previews, with the same statuses and limits as the native command.
import type { DualfileApi } from "./api";
import { CoreError } from "./api";
import type { Entry, ThumbResult } from "./types";
import { parseRemotePath } from "../state/paths";

type Api = Pick<DualfileApi, "thumbnailGet" | "thumbnailCancelBatch" | "thumbnailCacheInfo" | "thumbnailCacheClear">;
export interface ThumbMockHooks {
  resolve(path: string): string;
  entry(path: string): Entry;
  /** Artificial latency per picture; the default only yields once. */
  delayMs?: (path: string) => number;
}

/** What the native generator reads in version 1. */
export const THUMB_EXTENSIONS = new Set(["jpg", "jpeg", "png", "webp", "gif", "bmp"]);
const MB = 1024 * 1024;
/** Limits of remote batches (the native side enforces the same). */
export const REMOTE_MAX_BYTES = 5 * MB;
export const REMOTE_MAX_FILES = 200;

const hash = (text: string): number => { let h = 2166136261; for (const c of text) h = Math.imul(h ^ c.charCodeAt(0), 16777619); return h >>> 0; };

let crcTable: Uint32Array | null = null;
function crc32(bytes: Uint8Array): number {
  if (!crcTable) { crcTable = new Uint32Array(256); for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; crcTable[n] = c >>> 0; } }
  let c = 0xffffffff;
  for (const b of bytes) c = crcTable[(c ^ b) & 0xff]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(12 + data.length), view = new DataView(out.buffer);
  view.setUint32(0, data.length);
  for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
  out.set(data, 8);
  view.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
  return out;
}
/** An uncompressed (stored) PNG; small enough for placeholders. */
export function encodePng(width: number, height: number, rgb: Uint8Array): Uint8Array {
  const raw = new Uint8Array(height * (1 + width * 3));
  for (let y = 0; y < height; y++) raw.set(rgb.subarray(y * width * 3, (y + 1) * width * 3), y * (1 + width * 3) + 1);
  const blocks: number[] = [0x78, 0x01];
  let a = 1, b = 0;
  for (const v of raw) { a = (a + v) % 65521; b = (b + a) % 65521; }
  const parts: Uint8Array[] = [];
  for (let at = 0; at < raw.length; at += 65535) {
    const part = raw.subarray(at, Math.min(raw.length, at + 65535)), last = at + 65535 >= raw.length;
    parts.push(Uint8Array.from([last ? 1 : 0, part.length & 255, part.length >> 8, ~part.length & 255, (~part.length >> 8) & 255]), part);
  }
  const tail = new Uint8Array(4);
  new DataView(tail.buffer).setUint32(0, ((b << 16) | a) >>> 0);
  const z = new Uint8Array(blocks.length + parts.reduce((n, p) => n + p.length, 0) + 4);
  z.set(blocks);
  let at = blocks.length;
  for (const p of parts) { z.set(p, at); at += p.length; }
  z.set(tail, at);
  const head = new Uint8Array(13), view = new DataView(head.buffer);
  view.setUint32(0, width); view.setUint32(4, height); head[8] = 8; head[9] = 2;
  const pieces = [Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", head), chunk("IDAT", z), chunk("IEND", new Uint8Array())];
  const out = new Uint8Array(pieces.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of pieces) { out.set(p, o); o += p.length; }
  return out;
}

const PALETTES = [[[29, 59, 111], [245, 185, 113]], [[43, 16, 85], [238, 108, 140]], [[74, 144, 194], [214, 236, 247]], [[15, 76, 92], [127, 209, 185]], [[192, 57, 43], [249, 210, 157]], [[52, 73, 94], [170, 183, 196]]] as const;
/** A small landscape-like picture whose colours and shape depend on the path. */
export function placeholderPicture(path: string): { bytes: number[]; width: number; height: number } {
  const seed = hash(path), shape = seed % 3;
  const width = shape === 1 ? 120 : shape === 2 ? 240 : 160, height = shape === 1 ? 160 : shape === 2 ? 100 : 108;
  const [top, bottom] = PALETTES[seed % PALETTES.length]!;
  const rgb = new Uint8Array(width * height * 3);
  const sunX = width * (0.25 + ((seed >> 4) % 50) / 100), sunY = height * 0.3, sunR = height * 0.1;
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const t = y / height, ridge = height * (0.62 + 0.1 * Math.sin(x / 17 + (seed % 7))) ;
    let px = [0, 1, 2].map(i => top[i]! + (bottom[i]! - top[i]!) * t);
    if (Math.hypot(x - sunX, y - sunY) < sunR) px = [255, 244, 200];
    if (y > ridge) px = px.map((v, i) => (i === 1 ? 0.45 : 0.35) * v + 14);
    rgb.set(px.map(v => Math.max(0, Math.min(255, Math.round(v)))), (y * width + x) * 3);
  }
  return { bytes: Array.from(encodePng(width, height, rgb)), width, height };
}

export function createThumbMock(hooks: ThumbMockHooks): Api {
  const cancelled = new Set<number>();
  const made = new Map<string, number>();
  let remoteSeen = new Map<number, number>();
  return {
    async thumbnailGet(batch, path, allowRemote): Promise<ThumbResult> {
      if (!Number.isSafeInteger(batch) || batch < 0) throw new CoreError("Ungültiger Stapel", "invalidInput");
      const remote = parseRemotePath(path) !== null;
      if (remote && !allowRemote) return { status: "remote_off" };
      const delay = hooks.delayMs?.(path) ?? 0;
      if (delay > 0) await new Promise(resolve => setTimeout(resolve, delay)); else await Promise.resolve();
      if (cancelled.has(batch)) return { status: "cancelled" };
      const entry = hooks.entry(hooks.resolve(path));
      if (remote) {
        const count = (remoteSeen.get(batch) ?? 0) + 1;
        remoteSeen.set(batch, count);
        if (count > REMOTE_MAX_FILES) return { status: "remote_off" };
        if (entry.size > REMOTE_MAX_BYTES) return { status: "too_large" };
      }
      const dot = entry.name.lastIndexOf(".");
      if (entry.kind !== "file" || dot < 0 || !THUMB_EXTENSIONS.has(entry.name.slice(dot + 1).toLowerCase())) return { status: "unsupported" };
      if (entry.size > 256 * MB) return { status: "too_large" };
      if (/kaputt|broken/i.test(entry.name)) return { status: "unreadable" };
      const picture = placeholderPicture(path);
      made.set(path, picture.bytes.length);
      return { status: "ok", mime: "image/png", ...picture };
    },
    async thumbnailCancelBatch(batch) { cancelled.add(batch); remoteSeen.delete(batch); },
    async thumbnailCacheInfo() { return { bytes: [...made.values()].reduce((n, v) => n + v, 0), files: made.size }; },
    async thumbnailCacheClear() { made.clear(); remoteSeen = new Map(); },
  };
}
