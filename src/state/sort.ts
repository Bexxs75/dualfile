import type { FolderSizes } from "./tabs";
import type { Settings } from "../ipc/types";
import type { Entry } from "../ipc/types";
import { entryLabel } from "./fileGroup";

export type SortKey = "name" | "size" | "type" | "modified" | "permissions" | "uid" | "gid"
  /** Nur im Suchergebnis: Ordner und Fundstelle. */
  | "folder" | "match";
export type SortDirection = "asc" | "desc";
export interface SortSpec {
  key: SortKey;
  direction: SortDirection;
}

export const DEFAULT_SORT: SortSpec = { key: "name", direction: "asc" };

// numeric: Datei2 vor Datei10; sensitivity "base": Groß-/Kleinschreibung und Akzente zählen nicht,
// Umlaute werden nach deutscher Regel eingeordnet (ä bei a).
const collator = new Intl.Collator("de", { numeric: true, sensitivity: "base" });

/** Natürlicher Vergleich. Der Tiebreak über die Rohzeichen macht die Ordnung total (stabil und deterministisch). */
export function naturalCompare(a: string, b: string): number {
  const result = collator.compare(a, b);
  if (result !== 0) return result;
  return a < b ? -1 : a > b ? 1 : 0;
}

/** Dateiendung kleingeschrieben; ".bashrc" und "Makefile" haben keine. */
export function fileType(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot <= 0 || dot === name.length - 1 ? "" : name.slice(dot + 1).toLowerCase();
}

function compareNumbers(a: number | null, b: number | null): number {
  // Unbekannt (null) zählt als ältester Wert; ohne diese Vorsorge ergäbe -Infinity - -Infinity NaN.
  const x = a ?? Number.NEGATIVE_INFINITY;
  const y = b ?? Number.NEGATIVE_INFINITY;
  return x < y ? -1 : x > y ? 1 : 0;
}

function compareByKey(a: Entry, b: Entry, key: SortKey): number {
  switch (key) {
    case "name":
      return naturalCompare(entryLabel(a), entryLabel(b));
    case "folder":
      return naturalCompare(a.hit?.dir ?? "", b.hit?.dir ?? "") || naturalCompare(entryLabel(a), entryLabel(b));
    case "match":
      return naturalCompare(a.hit?.excerpt?.trim() ?? "", b.hit?.excerpt?.trim() ?? "");
    case "size":
      return compareNumbers(a.size, b.size);
    case "type":
      return naturalCompare(fileType(entryLabel(a)), fileType(entryLabel(b)));
    case "permissions":
      return compareNumbers(a.mode === null ? null : a.mode & 0o7777, b.mode === null ? null : b.mode & 0o7777);
    case "uid":
    case "gid":
      return compareNumbers(a[key] ?? null, b[key] ?? null);
    case "modified":
      return compareNumbers(a.modified, b.modified);
  }
}

/**
 * Sortiert ohne die Eingabe zu verändern. ".." bleibt ganz oben, danach alle Ordner, danach Dateien –
 * unabhängig von der Richtung (die Richtung gilt innerhalb der Gruppen). Bei Größe/Typ haben
 * Ordner ohne Messwert eine alphabetische Reihenfolge.
 */
export function sortEntries<T extends Entry>(
  entries: readonly T[],
  key: SortKey,
  direction: SortDirection = "asc",
  sizes?: FolderSizes,
): T[] {
  const sign = direction === "asc" ? 1 : -1;
  const group = (e: Entry): number => (e.name === ".." ? 0 : e.kind === "dir" ? 1 : 2);
  return entries
    .map((entry, index) => ({ entry, index }))
    .sort((a, b) => {
      const groups = group(a.entry) - group(b.entry);
      if (groups !== 0) return groups;
      if (group(a.entry) === 0) return a.index - b.index;
      if (group(a.entry) === 1 && key === "size" && sizes) {
        const x = sizes.get(a.entry.name)?.bytes, y = sizes.get(b.entry.name)?.bytes;
        if (x != null && y != null && x !== y) return sign * (x - y);
        if ((x == null) !== (y == null)) return x == null ? 1 : -1;
      }
      const dirWithoutMeaning = group(a.entry) === 1 && (key === "size" || key === "type");
      const result = dirWithoutMeaning
        ? naturalCompare(entryLabel(a.entry), entryLabel(b.entry))
        : sign * compareByKey(a.entry, b.entry, key);
      // Gleichstand: Eingabereihenfolge (stabil, unabhängig von der Engine).
      return result !== 0 ? result : a.index - b.index;
    })
    .map(({ entry }) => entry);
}

/** Sitzungsstring → Spezifikation; Ungültiges ergibt die Standardsortierung. */
export function parseSort(value: string): SortSpec {
  const match = /^(name|size|type|modified|permissions|uid|gid|folder|match)(?::(asc|desc))?$/.exec(value);
  if (!match) return { ...DEFAULT_SORT };
  return { key: match[1] as SortKey, direction: (match[2] as SortDirection | undefined) ?? "asc" };
}

/** "name" für die Standardsortierung, sonst "key:direction". */
export function formatSort(spec: SortSpec): string {
  return spec.key === "name" && spec.direction === "asc" ? "name" : `${spec.key}:${spec.direction}`;
}

/** Klick auf eine Kopfzeile: gleiche Spalte kehrt die Richtung um, neue Spalte startet aufsteigend. */
export function toggleSort(current: SortSpec, key: SortKey): SortSpec {
  if (current.key === key) return { key, direction: current.direction === "asc" ? "desc" : "asc" };
  return { key, direction: "asc" };
}

/** Hidden ownership metadata must not determine the visible order. */
export function visibleSort(value: string, settings: Pick<Settings, "showPermissionsColumn" | "showUidColumn" | "showGidColumn">): SortSpec {
  const spec = parseSort(value);
  return ((spec.key === "permissions" && !settings.showPermissionsColumn) || (spec.key === "uid" && !settings.showUidColumn) || (spec.key === "gid" && !settings.showGidColumn)) ? { ...DEFAULT_SORT } : spec;
}
