import type { SearchHit } from "../ipc/types";

/** Ordner eines Treffers relativ zum Startordner: „./unterordner“; außerhalb davon der volle Pfad. */
export function relativeDir(root: string, dir: string): string {
  const prefix = root.endsWith("/") ? root : `${root}/`;
  return dir === root ? "./" : dir.startsWith(prefix) ? `./${dir.slice(prefix.length)}` : dir;
}

/** Fundstelle im Auszug. Eine weit hinten liegende Stelle beginnt kurz davor, damit sie sichtbar bleibt. */
export function SearchMatch({ hit }: { hit: Pick<SearchHit, "excerpt" | "matchStart" | "matchLen"> }) {
  if (!hit.excerpt) return null;
  const chars = Array.from(hit.excerpt);
  const lead = Math.max(0, chars.findIndex(c => c.trim() !== ""));
  const from = hit.matchStart > lead + 14 ? hit.matchStart - 10 : Math.min(lead, hit.matchStart);
  const end = hit.matchStart + hit.matchLen;
  return <>{from > lead ? "…" : ""}{chars.slice(from, hit.matchStart).join("")}<mark>{chars.slice(hit.matchStart, end).join("")}</mark>{chars.slice(end).join("")}</>;
}
