import { entryLabel, extension, fileGroup, type KindOverrides } from "./fileGroup";
import type { FilterChips } from "../ipc/types";
import type { Entry } from "../ipc/types";

/**
 * Platzhalter-Vergleich über den ganzen Namen, `*` = beliebig viele, `?` = genau ein Zeichen,
 * ohne Groß-/Kleinschreibung. Bewusst ohne RegExp: kein Escaping nötig, keine Backtracking-Explosion
 * bei Mustern, die ein Nutzer ins Filterfeld tippt.
 */
function globMatch(name: string, pattern: string): boolean {
  const text = [...name.toLowerCase()];
  const pat = [...pattern.toLowerCase()];
  let t = 0;
  let p = 0;
  let star = -1;
  let resume = 0;
  while (t < text.length) {
    if (p < pat.length && (pat[p] === "?" || pat[p] === text[t])) {
      t++;
      p++;
    } else if (p < pat.length && pat[p] === "*") {
      star = p++;
      resume = t;
    } else if (star >= 0) {
      p = star + 1;
      t = ++resume;
    } else {
      return false;
    }
  }
  while (p < pat.length && pat[p] === "*") p++;
  return p === pat.length;
}

const hasWildcard = (s: string): boolean => s.includes("*") || s.includes("?");

function splitPatterns(pattern: string): string[] {
  return pattern
    .split(";")
    .map((part) => part.trim())
    .filter((part) => part !== "");
}

/**
 * Muster für `+`/`-`: mehrere durch `;` getrennt. Ohne Platzhalter muss der Name genau passen
 * (wie im Total Commander); ein leeres Muster trifft nichts.
 */
export function matchPattern(name: string, pattern: string): boolean {
  return splitPatterns(pattern).some((part) => globMatch(name, part));
}

/**
 * Filterfeld: Teilstring ohne Groß-/Kleinschreibung; enthält ein Teil `*` oder `?`, gilt er als Muster
 * für den ganzen Namen. ".." bleibt immer sichtbar (sonst käme man nicht mehr hoch), versteckte
 * Einträge nur bei `showHidden`.
 */
export function filterEntries<T extends Entry>(entries: readonly T[], text: string, showHidden: boolean, chips: FilterChips = {}, now = Date.now(), kinds?: KindOverrides): T[] {
  const parts = splitPatterns(text);
  return entries.filter((entry) => {
    if (entry.name === "..") return true;
    if (entry.hidden && !showHidden) return false;
    if (!matchesChips(entry, chips, now, kinds)) return false;
    if (parts.length === 0) return true;
    const lower = entryLabel(entry).toLowerCase();
    return parts.some((part) => (hasWildcard(part) ? globMatch(entryLabel(entry), part) : lower.includes(part.toLowerCase())));
  });
}

export const hasChips = (chips?: FilterChips): boolean => !!(chips?.groups?.length || chips?.size || chips?.modified || chips?.extensions?.length);
export function parseExtensions(text: string): string[] {
  return [...new Set(text.toLowerCase().split(/[\s,]+/).map(s => s.replace(/^\./, "")).filter(Boolean))];
}
export const validExtensions = (values: string[]): boolean => values.length <= 20 && values.every(v => [...v].length >= 1 && [...v].length <= 16 && !/[\s,./\\]/u.test(v));
function matchesChips(entry: Entry, chips: FilterChips, now: number, kinds?: KindOverrides): boolean {
  if (chips.groups?.length && !chips.groups.includes(fileGroup(entry, kinds))) return false;
  if (chips.extensions?.length && !chips.extensions.some(ext => ext.toLowerCase() === extension(entryLabel(entry)))) return false;
  if (chips.size) {
    if (fileGroup(entry) === "folder") return false;
    const mib = entry.size / 1048576;
    if (chips.size === "small" ? mib >= 1 : chips.size === "medium" ? mib < 1 || mib > 100 : mib <= 100) return false;
  }
  if (chips.modified) {
    if (entry.modified === null || entry.modified > now) return false;
    const start = new Date(now);
    if (chips.modified === "year") start.setMonth(0, 1);
    if (chips.modified === "year" || chips.modified === "today") start.setHours(0, 0, 0, 0);
    else start.setTime(now - (chips.modified === "week" ? 7 : 30) * 86400000);
    if (entry.modified < start.getTime()) return false;
  }
  return true;
}
