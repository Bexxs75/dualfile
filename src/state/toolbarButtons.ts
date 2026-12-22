import type { ToolbarButton } from "../ipc/types";

export const MAX_BUTTONS = 20;
export const MAX_TEXT = 40;
/** How many leading buttons fit; if not all do, `more` (overflow trigger) needs room as well. */
export function fitCount(widths: number[], available: number, gap: number, more: number): number {
  const total = widths.reduce((sum, w) => sum + w + gap, 0);
  if (total <= available) return widths.length;
  let used = more + gap, n = 0;
  while (n < widths.length && used + widths[n]! + gap <= available) used += widths[n++]! + gap;
  return n;
}
/** Tabs and connection toggles have ids that change with the session; they cannot be stored. */
export const assignable = (id: string): boolean => !/^(tab|connection):/.test(id) && id !== "customizeToolbar" && validCommandId(id);
/** Same rule as `valid_command_id` in Rust: otherwise one button would block saving all settings. */
export const MAX_COMMAND_BYTES = 4200;
export const validCommandId = (id: string): boolean => id !== "" && !id.includes("\0") && new TextEncoder().encode(id).length <= MAX_COMMAND_BYTES;
export const cleanText = (text: string): string => [...text.replace(/\p{Cs}/gu, "").replace(/\p{Cc}/gu, " ").trim()].slice(0, MAX_TEXT).join("").trim();
/** Replaces the edited entry by identity (or content after a reload), not by position; appends (within the limit) if it is gone. */
export function applyEdit(list: readonly ToolbarButton[], original: ToolbarButton | null, next: ToolbarButton): ToolbarButton[] {
  const same = (b: ToolbarButton) => b.command === original?.command && b.text === original.text && b.icon === original.icon;
  const at = !original ? -1 : list.includes(original) ? list.indexOf(original) : list.findIndex(same);
  if (at >= 0) return list.map((b, i) => i === at ? next : b);
  return list.length < MAX_BUTTONS ? [...list, next] : [...list];
}
export function move<T>(list: readonly T[], from: number, to: number): T[] {
  if (to < 0 || to >= list.length) return [...list];
  const next = [...list]; next.splice(to, 0, ...next.splice(from, 1)); return next;
}
