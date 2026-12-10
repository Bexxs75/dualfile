// Miniaturen (#43): welche Einträge eine Vorschau bekommen, wie viele Dateien ein Fernziel-Stapel
// umfassen darf und welche Kachel (Symbol oder Bild) ein Eintrag zeigt. Reine Funktionen.
import type { Entry } from "../ipc/types";
import { fileType } from "./sort";

export const MB = 1024 * 1024;
/** Rasterbilder, begrenzte SVG- und TIFF-Vorschauen sowie RAW-Dateien mit eingebetteter JPEG-Vorschau. */
export const THUMB_EXTENSIONS: ReadonlySet<string> = new Set(["jpg", "jpeg", "png", "webp", "gif", "bmp", "svg", "tif", "tiff", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "pef"]);
/** Bilder, die vorerst nur ein Symbol bekommen (SVGZ, HEIC, weitere RAW-Formate …). */
const OTHER_IMAGES: ReadonlySet<string> = new Set(["svgz", "heic", "heif", "avif", "jxl", "ico", "raw", "crw", "nrw", "psd", "xcf"]);
export const VIDEO_PREVIEWS: ReadonlySet<string> = new Set(["mp4", "mkv", "mov", "avi", "webm", "m4v"]);
const VIDEOS: ReadonlySet<string> = new Set(["mp4", "mkv", "webm", "avi", "mov", "m4v", "wmv", "flv", "mpg", "mpeg", "ogv"]);
/** Grenzen eines Stapels auf einem Fernziel; der Kern erzwingt dieselben. */
export const REMOTE_MAX_BYTES = 5 * MB;
export const REMOTE_MAX_FILES = 200;
/** Gleichzeitige Anfragen an den Kern (er begrenzt zusätzlich selbst). */
export const THUMB_CONCURRENCY = 4;
/** Höchstens so viele Vorschaubilder im Speicher; ältere werden freigegeben und bei Bedarf neu geholt. */
export const THUMB_URL_LIMIT = 600;
/** Solange weniger Bilder geladen sind, wird auch außerhalb des sichtbaren Bereichs vorgeladen. */
export const THUMB_PREFETCH_LIMIT = 400;

export type TileKind = "up" | "dir" | "image" | "imageOther" | "video" | "file";

export function tileKind(entry: Entry): TileKind {
  if (entry.name === "..") return "up";
  if (entry.kind === "dir") return "dir";
  const extension = fileType(entry.name);
  if (entry.kind === "file" && THUMB_EXTENSIONS.has(extension)) return "image";
  if (OTHER_IMAGES.has(extension)) return "imageOther";
  if (VIDEOS.has(extension)) return "video";
  return "file";
}

/** Name ohne Endung und die Endung in Großbuchstaben, wie die Kachel sie zeigt. */
export function tileLabel(entry: Entry): { name: string; ext: string } {
  if (entry.kind === "dir" || entry.name === "..") return { name: entry.name, ext: "" };
  const extension = fileType(entry.name);
  return extension === "" ? { name: entry.name, ext: "" } : { name: entry.name.slice(0, entry.name.lastIndexOf(".")), ext: extension.toUpperCase() };
}

export type ThumbState =
  | { kind: "ok"; url: string; width: number; height: number }
  | { kind: "unreadable" }
  | { kind: "too_large"; mb: number }
  | { kind: "unsupported" }
  | { kind: "remote_off" }
  | { kind: "unavailable" };

/** Passende Vorschau-Zahl für die Fußzeile: nur Bilder, die der Kern lesen kann. */
export const isThumbEntry = (entry: Entry): boolean => tileKind(entry) === "image" || (entry.kind === "file" && VIDEO_PREVIEWS.has(fileType(entry.name)));

export interface PreviewContext { archive: boolean; remote: boolean; allowRemote: boolean; maxMb: number }

/** Was die Kachel eines Bildes zeigt: bekannte Gründe ohne Anfrage zuerst, sonst das Ergebnis des Laders. */
export function previewFor(entry: Entry, context: PreviewContext, loaded: ThumbState | undefined): ThumbState | "loading" {
  if (VIDEO_PREVIEWS.has(fileType(entry.name)) && (context.remote || context.archive)) return { kind: "unsupported" };
  if (context.remote && !context.allowRemote) return { kind: "remote_off" };
  if (context.remote && entry.size > REMOTE_MAX_BYTES) return { kind: "too_large", mb: 5 };
  if (!VIDEO_PREVIEWS.has(fileType(entry.name)) && entry.size > context.maxMb * MB) return { kind: "too_large", mb: context.maxMb };
  return loaded ?? "loading";
}

/** Spalten des Rasters bei gegebener Breite des Bereichs (Rand und Abstand siehe `app.css`, `.thumbs`). */
export const THUMB_PAD = 10;
export const THUMB_GAP = 6;
export const thumbColumns = (width: number, tile: number): number => Math.max(1, Math.floor((width - 2 * THUMB_PAD + THUMB_GAP) / (tile + THUMB_GAP)));
