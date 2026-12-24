// Eigene externe Werkzeuge (GH #26): Zerlegen, Prüfen und Vorschau. Gestartet und geprüft wird in Rust (`external_tool.rs`).
import type { ExternalTool, ToolContext } from "../ipc/types";
import { effectiveBindings } from "./keymap";

export const PLACEHOLDER = /%(?:%|sd[lrc]|[fdm][lrc])/g;
export const GRID = [["marked", ["%ml", "%mc", "%mr"]], ["files", ["%fl", "%fc", "%fr"]], ["dirs", ["%sdl", "%sdc", "%sdr"]], ["folder", ["%dl", "%dc", "%dr"]]] as const;
const isList = (placeholder: string) => /^%(f|sd|m)/.test(placeholder);
export const MAX_TOOLS = 50;
const bytes = (text: string) => new TextEncoder().encode(text).length;
/** Nur Anführungszeichen und \ ; keine Variablen, kein ~, kein *. */
export function splitArgs(text: string): { args: string[]; error?: "quote" } {
  const args: string[] = []; let cur = "", open = false, quote = "";
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (quote === "'") { if (c === "'") quote = ""; else cur += c; continue; }
    if (c === "\\" && i + 1 < text.length && (!quote || text[i + 1] === '"' || text[i + 1] === "\\")) { cur += text[++i]; open = true; continue; }
    if (quote) { if (c === quote) quote = ""; else cur += c; continue; }
    if (c === '"' || c === "'") { quote = c; open = true; continue; }
    if (/\s/.test(c)) { if (open) { args.push(cur); cur = ""; open = false; } continue; }
    cur += c; open = true;
  }
  if (quote) return { args, error: "quote" };
  if (open) args.push(cur);
  return { args };
}
export const joinArgs = (args: readonly string[]) => args.map(a => a && !/[\s"'\\]/.test(a) ? a : `'${a.replaceAll("'", `'\\''`)}'`).join(" ");
export type ExpandError = { kind: "toolNoFiles" | "toolNoDirs" | "toolNothingSelected" | "toolNotLocal" | "toolNameUnreadable"; side: "l" | "r" | "c" };
const usedBy = (args: readonly string[]) => new Set(args.flatMap(a => a.match(PLACEHOLDER) ?? []));
export const usesSide = (args: readonly string[], side: "l" | "r") => [...usedBy(args)].some(p => p.endsWith(side));
const paneOf = (context: ToolContext, side: string) => side === "r" || side === "c" && context.active === "r" ? context.right : context.left;
/** Nur was das Werkzeug wirklich braucht: nicht benutzte Listen bleiben leer. */
export function trimContext(args: readonly string[], context: ToolContext): ToolContext {
  const used = usedBy(args);
  const pane = (side: "l" | "r", { dir, files, dirs }: ToolContext["left"]) => {
    const needs = (kind: string) => used.has(`%${kind}${side}`) || context.active === side && used.has(`%${kind}c`);
    return { dir, files: needs("f") || needs("m") ? files : [], dirs: needs("sd") || needs("m") ? dirs : [] };
  };
  return { active: context.active, left: pane("l", context.left), right: pane("r", context.right) };
}
/** Gleiche Regeln wie `expand` in Rust; hier für die Vorschau im Formular und den Mock. */
export function expand(tool: Pick<ExternalTool, "program" | "args">, context: ToolContext): { argv: string[] } | ExpandError {
  const used = usedBy(tool.args);
  for (const side of ["l", "c", "r"] as const) {
    const marked = used.has(`%m${side}`), files = marked || used.has(`%f${side}`), dirs = marked || used.has(`%sd${side}`), pane = paneOf(context, side);
    if (!files && !dirs && !used.has(`%d${side}`)) continue;
    if (!pane.dir.startsWith("/")) return { kind: "toolNotLocal", side };
    if (files && dirs ? !pane.files.length && !pane.dirs.length : files && !pane.files.length || dirs && !pane.dirs.length) return { kind: files && dirs ? "toolNothingSelected" : files ? "toolNoFiles" : "toolNoDirs", side };
    if ([pane.dir, ...(files ? pane.files : []), ...(dirs ? pane.dirs : [])].some(path => path.includes("\uFFFD"))) return { kind: "toolNameUnreadable", side };
  }
  const one = (arg: string, item: string) => arg.replace(PLACEHOLDER, m => m === "%%" ? "%" : m.startsWith("%d") ? paneOf(context, m[2]!).dir : item);
  const argv = tool.args.flatMap(arg => {
    const list = (arg.match(PLACEHOLDER) ?? []).find(isList);
    if (!list) return [one(arg, "")];
    const pane = paneOf(context, list.at(-1)!);
    // Ordner zuerst, wie in der Liste.
    return [...(list.startsWith("%f") ? [] : pane.dirs), ...(list.startsWith("%sd") ? [] : pane.files)].map(item => one(arg, item));
  });
  return { argv: [tool.program, ...argv] };
}
const examplePane = (n: string) => ({ dir: `/home/demo/${n}`, files: [`/home/demo/${n}/Bericht 1.odt`, `/home/demo/${n}/Foto.jpg`], dirs: [`/home/demo/${n}/Bilder`] });
export const exampleContext = (left: string, right: string): ToolContext => ({ active: "l", left: examplePane(left), right: examplePane(right) });
export type FieldErrors = Partial<Record<"name" | "program" | "args", string>>;
/** Gleiche Grenzen wie `ExternalTool::is_valid` und `valid_tools` in Rust; `others` sind die übrigen Werkzeuge. */
export function validate(name: string, program: string, argText: string, others: readonly ExternalTool[] = []): FieldErrors {
  const e: FieldErrors = {}, { args, error } = splitArgs(argText), prog = program.trim(), control = /\p{Cc}/u;
  if (!name.trim()) e.name = "tools.err.name";
  else if (control.test(name.trim())) e.name = "tools.err.control";
  else if ([...name.trim()].length > 60) e.name = "tools.err.tooLong";
  if (!prog) e.program = "tools.err.program";
  else if (control.test(prog)) e.program = "tools.err.control";
  else if (prog.startsWith("-")) e.program = "tools.err.programDash";
  else if (prog.match(PLACEHOLDER) || /\s--?\w/.test(prog)) e.program = splitArgs(prog).error ? "tools.err.quote" : "tools.err.programArgs";
  else if (prog.includes("/") && !/^(\/|~\/)/.test(prog)) e.program = "tools.err.programPath";
  else if (bytes(prog) > 4096) e.program = "tools.err.tooLong";
  if (error) e.args = "tools.err.quote";
  else if (args.some(a => control.test(a))) e.args = "tools.err.control";
  else if (args.some(a => new Set((a.match(PLACEHOLDER) ?? []).filter(isList)).size > 1)) e.args = "tools.err.twoLists";
  // 200 Byte Reserve für ID, Taste und Klammern dieses Eintrags.
  else if (args.length > 64 || bytes(JSON.stringify([...others, { name, program: prog, args }])) + 200 > 64 * 1024) e.args = "tools.err.tooLong";
  return e;
}
/** Eine Taste gehört nur einem: Werkzeuge geben Tasten ab, die ein Befehl trägt. */
export function releaseKeys(tools: readonly ExternalTool[] | undefined, bindings: Record<string, string>): ExternalTool[] {
  const taken = new Set<string>(Object.values(effectiveBindings(bindings)));
  return (tools ?? []).map(t => t.shortcut && taken.has(t.shortcut) ? { ...t, shortcut: "" } : t);
}
/** Platzhalter im Programmtext eines Interpreters: `sh -c "… %fc"`. Heuristik, deshalb nur Warnung. */
export function scriptWarning(program: string, argText: string): boolean {
  const { args } = splitArgs(argText), all = [program.trim(), ...args];
  const base = (s: string) => s.slice(s.lastIndexOf("/") + 1);
  return all.some((a, i) => {
    const shell = /^(?:ba|da|z|k|fi|a)?sh$/.test(base(a)), code = /^(?:python[\d.]*|perl|ruby|node)$/.test(base(a));
    if (!shell && !code) return false;
    const flag = all.findIndex((b, j) => j > i && (shell ? /^-[a-z]*c$/ : /^-[a-zA-Z]*[ce]$/).test(b));
    return flag > 0 && (all[flag + 1]?.match(PLACEHOLDER) ?? []).some(p => p !== "%%");
  });
}
const TOOL_ERRORS = ["toolNoFiles", "toolNoDirs", "toolNothingSelected", "toolNotLocal", "toolNameUnreadable", "toolMissing", "toolTooMany", "toolNotFound", "toolNotExecutable", "toolLauncher", "toolStart", "toolUnknown", "toolChanged", "toolUnsaved", "toolFlatpak"] as const;
export const isToolError = (kind: string): kind is typeof TOOL_ERRORS[number] => (TOOL_ERRORS as readonly string[]).includes(kind);
