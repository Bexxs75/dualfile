import type { ExclusionRule, ExclusionScope, ExclusionSettings, ExclusionStrength, ExclusionSummary, GlobIssue } from "../ipc/types";
import type { TranslationKey } from "../i18n";

export const defaultExclusions: ExclusionSettings = { rules: [], builtin: [], useGitignore: false };

const glob = (id: string, pattern: string, target: "files" | "folders", ignoreCase = false): ExclusionRule =>
  ({ id: `builtin.${id}`, enabled: true, scope: "everywhere", kind: { glob: { pattern, target, ignoreCase } }, note: "" });
const marker = (id: string, name: string, strength: ExclusionStrength = "strong"): ExclusionRule =>
  ({ id: `builtin.${id}`, enabled: strength === "strong", scope: "everywhere", kind: { marker: { names: [name], strength, label: "" } }, note: "" });

export const builtinRules = [
  glob("trash", ".Trash", "folders"),
  glob("trash-user", ".Trash-*", "folders"),
  glob("trashes", ".Trashes", "folders"),
  glob("recycle-bin", "$RECYCLE.BIN", "folders", true),
  glob("system-volume", "System Volume Information", "folders", true),
  glob("lost-found", "lost+found", "folders"),
  glob("spotlight", ".Spotlight-V100", "folders"),
  glob("fsevents", ".fseventsd", "folders"),
  glob("temporary-items", ".TemporaryItems", "folders"),
  glob("thumbs", "Thumbs.db", "files", true),
  glob("desktop", "desktop.ini", "files", true),
  glob("ds-store", ".DS_Store", "files"),
  glob("node-modules", "node_modules", "folders"),
  glob("pycache", "__pycache__", "folders"),
  glob("venv", ".venv", "folders"),
  marker("git", ".git"),
  marker("hg", ".hg"),
  marker("svn", ".svn"),
  marker("unity", "ProjectSettings"),
  marker("godot", "project.godot"),
  marker("unreal", "*.uproject"),
  marker("blender", "*.blend", "weak"),
  marker("xcode", "*.xcodeproj", "weak"),
  marker("visual-studio", "*.sln", "weak"),
];

export function effectiveRules(settings: ExclusionSettings) {
  const overrides = new Map(settings.builtin.map(rule => [rule.id, rule]));
  return [...settings.rules, ...builtinRules.map(rule => ({ ...rule, ...overrides.get(rule.id) }))];
}

export function builtinText(id: string, field: "label" | "reason"): TranslationKey {
  return `exclude.${id}.${field}` as TranslationKey;
}

const escapeRegex = (c: string) => c.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&");
export const byteLength = (text: string) => new TextEncoder().encode(text).length;

export function compileGlob(pattern: string, ignoreCase = false, markerName = false): RegExp | GlobIssue {
  if (markerName && byteLength(pattern) > 128) return "tooLong";
  if (markerName && pattern.includes("/")) return "slash";
  if (!pattern) return "empty";
  if (byteLength(pattern) > 256) return "tooLong";
  if (pattern.includes("\0")) return "nul";
  const chars = [...(pattern.startsWith("/") ? pattern.slice(1) : pattern)];
  let body = "^", atStart = true, globstars = 0;
  for (let i = 0; i < chars.length; i++) {
    const char = chars[i]!;
    if (char === "*" && atStart && chars[i + 1] === "*") {
      i++;
      if (chars[i + 1] === "/") {
        i++;
        body += "(?:[^/]+/)*";
        globstars++;
        continue;
      }
      body += i === chars.length - 1 ? ".*" : "[^/]*";
    } else if (char === "*") body += "[^/]*";
    else if (char === "?") body += "[^/]";
    else if (char === "[") {
      const negated = chars[i + 1] === "!";
      if (negated) i++;
      let cls = "";
      while (++i < chars.length && chars[i] !== "]") {
        const part = chars[i]!;
        if (part === "\\" && ++i === chars.length) return "badEscape";
        cls += part === "-" ? "-" : `\\u{${chars[i]!.codePointAt(0)!.toString(16)}}`;
      }
      if (!cls || i === chars.length) return "badClass";
      body += `(?!/)[${negated ? "^" : ""}${cls}]`;
    } else if (char === "\\") {
      if (++i === chars.length) return "badEscape";
      body += escapeRegex(chars[i]!);
    } else body += escapeRegex(char);
    atStart = char === "/";
  }
  if (globstars > 32) return "tooComplex";
  try { return new RegExp(body + "$(?![\\s\\S])", ignoreCase ? "isu" : "su"); }
  catch { return "badClass"; }
}

export function checkExclusionPattern(pattern: string, kind: "glob" | "marker"): GlobIssue | null {
  const patterns = kind === "marker" ? pattern.split("\n") : [pattern];
  if (kind === "marker" && byteLength(pattern) > 4096) return "tooLong";
  if (patterns.length > 8) return "tooMany";
  for (const name of patterns) {
    if (kind === "marker" && (name === "." || name === "..")) return "badClass";
    const compiled = compileGlob(name, false, kind === "marker");
    if (typeof compiled === "string") return compiled;
  }
  return null;
}

const windowsDrive = /^([a-z]):[\\/]/i;

export function isAbsoluteExclusionPath(path: string) {
  return path.startsWith("/") || windowsDrive.test(path);
}

function location(value: string) {
  const server = /^conn:([a-z0-9-]{1,32})!(\/.*)$/.exec(value);
  const drive = windowsDrive.exec(value)?.[1]?.toLowerCase();
  const local = isAbsoluteExclusionPath(value);
  if (!local && !server) return null;
  const path = drive ? value.slice(3).replaceAll("\\", "/") : local ? value : server![2]!;
  const parts: string[] = [];
  for (const component of path.split("/")) {
    if (!component || component === ".") continue;
    if (component === "..") parts.pop();
    else parts.push(component);
  }
  return { profile: server?.[1], drive, parts };
}

export function validPlace(value: string) {
  if (byteLength(value) > 512 || value.includes("\0") || !location(value)) return false;
  if (isAbsoluteExclusionPath(value)) return true;
  const parts = value.slice(value.indexOf("!") + 1).split("/").filter(part => part && part !== ".");
  return !/[\\\p{Cc}]/u.test(value) && parts.length <= 128
    && !parts.some(part => part === ".." || byteLength(part) > 255);
}

function under(path: string, base: string) {
  const p = location(path), b = location(base);
  return !!p && !!b && p.profile === b.profile && p.drive === b.drive && b.parts.every((part, i) => part === p.parts[i]);
}

function applies(scope: ExclusionScope, path: string) {
  return scope === "everywhere" || under(path, scope.place);
}

export const emptyExclusionSummary = (): ExclusionSummary => ({
  rulesActive: 0, rulesInvalid: 0, skipped: 0, gitignore: false, gitignoreTruncated: false,
  gitignoreLocalOnly: false, byRule: [], projects: [], projectsMore: 0,
});

export function compileExclusions(settings: ExclusionSettings, roots: string[]) {
  const tally = emptyExclusionSummary();
  tally.gitignore = settings.useGitignore && roots.every(isAbsoluteExclusionPath);
  tally.gitignoreLocalOnly = settings.useGitignore && !tally.gitignore;
  const rules = effectiveRules(settings).filter(r => r.enabled && (r.scope === "everywhere"
    || roots.some(root => r.scope !== "everywhere" && (under(root, r.scope.place) || under(r.scope.place, root)))))
    .flatMap(rule => {
      const kind = rule.kind;
      const patterns = "glob" in kind ? [kind.glob.pattern] : kind.marker.names;
      const compiled = patterns.map(pattern => {
        if ("marker" in kind && (pattern === "." || pattern === "..")) return "badClass";
        return compileGlob(pattern, "glob" in kind && kind.glob.ignoreCase, "marker" in kind);
      });
      if (!patterns.length || patterns.length > 8 || compiled.some(p => typeof p === "string")) {
        tally.rulesInvalid++;
        return [];
      }
      return [{ ...rule, patterns, compiled: compiled as RegExp[] }];
    });
  tally.rulesActive = rules.length + Number(tally.gitignore || settings.useGitignore && roots.some(isAbsoluteExclusionPath));
  const counts = new Map<string, number>();
  const recorded = new Set<string>();
  function record(id: string, path: string, strength?: ExclusionStrength, relative?: string) {
    const key = relative ?? path;
    if (recorded.has(key)) return;
    recorded.add(key);
    tally.skipped++;
    counts.set(id, (counts.get(id) ?? 0) + 1);
    if (strength) {
      if (tally.projects.length >= 200) tally.projectsMore++;
      else tally.projects.push({ path, ruleId: id, strength, ...(relative === undefined ? {} : { relative }) });
    }
  }
  return {
    tally,
    entry(path: string, rel: string, dir: boolean) {
      if (!rel) return undefined;
      if (windowsDrive.test(path)) rel = rel.replaceAll("\\", "/");
      const name = rel.split("/").at(-1)!;
      return rules.find(({ scope, kind, compiled, patterns }) => applies(scope, path) && "glob" in kind
        && (kind.glob.target === "both" || (kind.glob.target === "folders") === dir)
        && compiled[0]!.test(patterns[0]!.includes("/") ? rel : name));
    },
    marker(path: string, names: string[], allowPatterns = true) {
      for (const literal of allowPatterns ? [true, false] : [true]) {
        const hit = rules.find(({ scope, kind, patterns, compiled }) => applies(scope, path) && "marker" in kind
          && names.some(name => compiled.some((glob, index) => !/[*?\[\\]/.test(patterns[index]!) === literal && glob.test(name))));
        if (hit) return hit;
      }
      return undefined;
    },
    record,
    summary() {
      return { ...tally, byRule: [...counts].sort(([a, x], [b, y]) => y - x || (a < b ? -1 : a > b ? 1 : 0))
        .slice(0, 50).map(([id, count]) => ({ id, count })) };
    },
  };
}
