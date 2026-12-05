// Ansichtsmodus je Fenster und je Ordner (#43): Details oder Miniaturen samt Größe. Das Merken je
// Ordner liegt im localStorage (höchstens 500 Einträge, die ältesten fallen heraus); jeder Zugriff ist
// abgesichert, denn der Speicher kann gesperrt, voll oder kaputt sein.
import type { ThumbSize } from "../ipc/types";
import { parseRemotePath, type RemoteConnections } from "./paths";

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

/** Eintrag im Speicher: Schlüssel, Modus, ausdrücklich gewählte Größe (null = Standard). */
type Stored = [key: string, mode: ViewMode, size: ThumbSize | null];
export interface RememberedView { mode: ViewMode; size: ThumbSize | null }

const isSize = (value: unknown): value is ThumbSize => SIZES.includes(value as ThumbSize);

function read(): Stored[] {
  try {
    const raw = typeof localStorage === "undefined" ? null : localStorage.getItem(VIEW_STORAGE_KEY);
    const data: unknown = raw ? JSON.parse(raw) : [];
    if (!Array.isArray(data)) return [];
    const out: Stored[] = [];
    for (const item of data as unknown[]) {
      if (!Array.isArray(item) || typeof item[0] !== "string") continue;
      // Alte Form: [Schlüssel, Größe] = Miniaturen in dieser Größe.
      if (isSize(item[1])) out.push([item[0], "thumbs", item[1]]);
      else if ((item[1] === "details" || item[1] === "thumbs") && (item[2] === null || isSize(item[2]))) out.push([item[0], item[1], item[2]]);
    }
    return out;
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

/** Normalisiert einen Pfad für den Schlüssel: doppelte und abschließende Schrägstriche entfallen. */
const normalizePath = (path: string): string => {
  const cleaned = path.replace(/\/{2,}/g, "/");
  return cleaned.length > 1 ? cleaned.replace(/\/+$/, "") || "/" : cleaned;
};

/**
 * Stabiler Schlüssel eines Ordners: lokal der normalisierte Pfad, auf einem Fernziel das Verbindungsprofil
 * samt normalisiertem Innenpfad (die Verbindungs-ID im Pfad ändert sich mit jeder neuen Verbindung).
 */
export function viewKey(path: string, connections: RemoteConnections = {}): string {
  const remote = parseRemotePath(path);
  if (!remote) return normalizePath(path);
  const profile = connections[remote.id]?.profile.id;
  return profile ? `${remote.protocol}:profile=${profile}!${normalizePath(remote.inner)}` : path;
}

/** Gemerkte Ansicht des Ordners; null = nichts gemerkt (Details, Standardgröße). */
export function rememberedView(key: string): RememberedView | null {
  const found = read().find(([k]) => k === key);
  return found ? { mode: found[1], size: found[2] } : null;
}

/** Merkt Modus und Größe des Ordners (jüngster Eintrag zuletzt). */
export function rememberView(key: string, mode: ViewMode, size: ThumbSize | null): void {
  write([...read().filter(([k]) => k !== key), [key, mode, size]]);
}

export function forgetView(key: string): void {
  const entries = read();
  const rest = entries.filter(([k]) => k !== key);
  if (rest.length !== entries.length) write(rest);
}
