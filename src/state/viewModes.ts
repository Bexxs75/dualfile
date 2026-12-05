// Ansichtsmodus je Fenster und je Ordner (#43): Details oder Miniaturen samt Größe. Das Merken je
// Ordner liegt im localStorage (höchstens 500 Einträge, die ältesten fallen heraus); jeder Zugriff ist
// abgesichert, denn der Speicher kann gesperrt, voll oder kaputt sein.
import type { ThumbSize } from "../ipc/types";

export type ViewMode = "details" | "thumbs";

export interface PaneView {
  mode: ViewMode;
  /** null = Standardgröße aus den Einstellungen. */
  size: ThumbSize | null;
  /** Zähler für „Miniaturen neu laden“. */
  reload: number;
  /** Der Nutzer hat „Für diesen Ordner merken“ abgewählt (gilt bis zum nächsten Ordnerwechsel). */
  forget: boolean;
}

export const defaultPaneView: PaneView = { mode: "details", size: null, reload: 0, forget: false };

export const VIEW_STORAGE_KEY = "dualfile.viewmodes.v1";
export const VIEW_STORAGE_MAX = 500;
const SIZES: readonly ThumbSize[] = ["s", "m", "l"];

/** Kachelmaße je Größe: Breite der Kachel und Höhe der Vorschau in Pixeln (aus dem Mockup). */
export const THUMB_METRICS: Record<ThumbSize, { tile: number; preview: number }> = {
  s: { tile: 104, preview: 74 },
  m: { tile: 152, preview: 112 },
  l: { tile: 226, preview: 168 },
};

export const stepSize = (size: ThumbSize, direction: 1 | -1): ThumbSize => SIZES[Math.max(0, Math.min(2, SIZES.indexOf(size) + direction))]!;

type Stored = [key: string, size: ThumbSize];

function read(): Stored[] {
  try {
    const raw = typeof localStorage === "undefined" ? null : localStorage.getItem(VIEW_STORAGE_KEY);
    const data: unknown = raw ? JSON.parse(raw) : [];
    if (!Array.isArray(data)) return [];
    return data.filter((item): item is Stored => Array.isArray(item) && typeof item[0] === "string" && SIZES.includes(item[1] as ThumbSize));
  } catch {
    return [];
  }
}

function write(entries: Stored[]): void {
  try {
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify(entries.slice(-VIEW_STORAGE_MAX)));
  } catch {
    /* Speicher gesperrt oder voll: die Ansicht gilt dann nur für diese Sitzung. */
  }
}

/** Gemerkte Thumbnail-Größe des Ordners; null = Standard (Details). Nur Miniaturen werden gespeichert. */
export function rememberedView(path: string): ThumbSize | null {
  return read().find(([key]) => key === path)?.[1] ?? null;
}

/** Merkt den Ordner mit Miniaturansicht (jüngster Eintrag zuletzt). */
export function rememberView(path: string, size: ThumbSize): void {
  write([...read().filter(([key]) => key !== path), [path, size]]);
}

export function forgetView(path: string): void {
  const entries = read();
  const rest = entries.filter(([key]) => key !== path);
  if (rest.length !== entries.length) write(rest);
}
