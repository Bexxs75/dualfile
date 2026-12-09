import { compileExclusions, compileGlob, defaultExclusions, emptyExclusionSummary } from "../settings/exclusions";
import { CoreError } from "./api";
import type { Entry, ExclusionSettings } from "./types";

export function includePaths(paths: string[] = [], parse: (path: string) => string) {
  const invalid = () => new CoreError("Ungültige Scan-Auswahl", "invalidInput");
  if (paths.length > 200) throw invalid();
  return paths.map(path => {
    try { return parse(path); } catch { throw invalid(); }
  });
}

export function prepareLocalExclusions(
  settings: ExclusionSettings | undefined, roots: string[], included: string[],
  list: (path: string) => Entry[], ignoreText?: (path: string) => string | undefined,
) {
  const set = compileExclusions(settings ?? defaultExclusions, roots);
  const budget = { used: 0 };
  return {
    skip(root: string, path: string, dir: boolean, ignores: IgnoreFile[]) {
      if (root === path) return false;
      const rel = path.slice(root.replace(/\/$/, "").length + 1);
      const glob = set.entry(path, rel, dir);
      if (glob) { set.record(glob.id, path); return true; }
      if (ignoreHit(ignores, path, dir)) { set.record("gitignore", path); return true; }
      if (!dir || included.some(place => place !== root && place.startsWith(root.replace(/\/$/, "") + "/")
        && (path === place || path.startsWith(place + "/")))) return false;
      let entries: Entry[];
      try { entries = list(path); } catch { return false; }
      const marker = set.marker(path, entries.map(entry => entry.name), entries.length <= 50_000);
      if (!marker || !("marker" in marker.kind)) return false;
      set.record(marker.id, path, marker.kind.marker.strength);
      return true;
    },
    enter(path: string, ignores: IgnoreFile[]) {
      const file = set.tally.gitignore && ignoreText && readIgnore(path, ignoreText(path), set.tally, budget);
      return file ? [...ignores, file] : ignores;
    },
    summary: set.summary,
  };
}

export interface IgnoreFile {
  path: string;
  lines: { pattern: string; regex: RegExp; included: boolean; dir: boolean }[];
}

export function readIgnore(
  path: string, text: string | undefined, tally: ReturnType<typeof emptyExclusionSummary>, budget: { used: number },
): IgnoreFile | null {
  if (text === undefined) return null;
  if (budget.used >= 2048) { tally.gitignoreTruncated = true; return null; }
  const bytes = new TextEncoder().encode(text);
  if (bytes.length > 256 * 1024) {
    tally.gitignoreTruncated = true;
    text = new TextDecoder().decode(bytes.subarray(0, 256 * 1024));
    text = text.slice(0, text.lastIndexOf("\n") + 1);
  }
  const lines = text.split("\n");
  if (lines.at(-1) === "") lines.pop();
  if (lines.length > 2000) tally.gitignoreTruncated = true;
  const compiled: IgnoreFile["lines"] = [];
  let attempts = 0;
  for (const raw of lines.slice(0, 2000)) {
    const line = raw.replace(/\r? *$/, "");
    if (!line || line.startsWith("#")) continue;
    if (attempts >= 256 || budget.used >= 2048) {
      tally.gitignoreTruncated = true;
      break;
    }
    attempts++;
    budget.used++;
    const included = line.startsWith("!"), dir = line.endsWith("/");
    const pattern = line.slice(included ? 1 : 0, dir ? -1 : undefined);
    const regex = compileGlob(pattern);
    if (regex === "tooComplex") tally.gitignoreTruncated = true;
    if (typeof regex !== "string") compiled.push({ pattern, regex, included, dir });
  }
  return { path, lines: compiled };
}

export function ignoreHit(ignores: IgnoreFile[], path: string, dir: boolean): boolean {
  for (let i = ignores.length - 1; i >= 0; i--) {
    const file = ignores[i]!;
    const rel = path.slice(file.path.replace(/\/$/, "").length + 1);
    const name = rel.split("/").at(-1)!;
    for (let j = file.lines.length - 1; j >= 0; j--) {
      const line = file.lines[j]!;
      if ((!line.dir || dir) && line.regex.test(line.pattern.includes("/") ? rel : name)) return !line.included;
    }
  }
  return false;
}
