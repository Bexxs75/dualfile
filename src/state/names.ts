import type { TranslationKey } from "../i18n";
import type { NameIssue } from "../ipc/types";

export function nameIssueKey(issue: NameIssue): TranslationKey {
  if (issue === "separator") return "error.name.slash";
  return `error.name.${issue}`;
}

/** Der bisherige Name zählt beim Umbenennen nicht als Kollision. */
export function nameError(name: string, existing: Iterable<string>, current?: string): TranslationKey | null {
  if (name !== current) for (const other of existing) if (other === name) return "error.name.exists";
  return null;
}
