export const PLAN_ROW_LIMIT = 20_000;

export type PlanConflictCode = "samePath" | "insideSource" | "excluded" | "noSpace" | "nameInvalid" | "nameDuplicate" | "targetExists" | "sourceGone" | "sourceChanged" | "sourceRetained" | "partlyMoved" | "targetChanged" | "typeMismatch" | "notReplaced" | "protectedLink" | "keeperChanged" | "childrenKept" | "dependsOnBlocked" | "pending" | "duplicateTarget" | "targetSymlink" | "targetNotFolder" | "targetNameInvalid" | "targetUnverified" | "differentDrive" | "unsupportedPlace";
/** Selected bytes and whether the additional space needed fits. Unknown sizes count as zero. */
export function transferSpace(preview: import("../ipc/types").TransferPreview, deselected?: PlanSelection, replaced?: PlanSelection) {
  let size = 0, required = 0;
  for (const [i, row] of preview.rows.entries()) {
    // A choice to replace counts only while the row can still be replaced.
    const replace = !!row.replaceable && !!replaced?.has(String(i));
    if ((row.conflict && !replace) || deselected?.has(String(i))) continue;
    size += row.size ?? 0;
    if (row.needsSpace || replace) required += row.size ?? 0;
  }
  return { size, fits: preview.available == null || required <= preview.available };
}
export interface PlanConflict { code: PlanConflictCode; detail?: string }
export interface PlanRow {
  id: string;
  action: "makeDir" | "copy" | "replace" | "trash" | "rename" | "keep" | "move";
  label: string;
  source?: string;
  target?: string;
  editName?: string;
  sourcePath?: string;
  targetPath?: string;
  size?: number;
  modified?: number | null;
  targetSize?: number;
  targetModified?: number | null;
  kind: "file" | "dir" | "symlink";
  danger: boolean;
  required: boolean;
  editable: boolean;
  group?: string;
  blocked: PlanConflict | null;
  informational?: boolean;
  unassigned?: boolean;
  note?: string;
  previewAllowed?: boolean;
  changed?: boolean;
  keeperEligible?: boolean;
  /** Blocked by an existing file that may be replaced on request. */
  replaceable?: boolean;
}
export type PlanSelection = ReadonlySet<string>;
export type PlanFilter = "all" | "selected" | "conflicts" | "deselected" | "unassigned";

export const selectable = (row: PlanRow): boolean => !row.informational && !row.unassigned && row.action !== "keep";
const selected = (row: PlanRow, deselected: PlanSelection): boolean =>
  selectable(row) && !row.blocked && (row.required || !deselected.has(row.id));

export const executableRows = (rows: readonly PlanRow[], deselected: PlanSelection): PlanRow[] =>
  rows.filter(row => selected(row, deselected));

export function summarize(rows: readonly PlanRow[], deselected: PlanSelection) {
  const executable = executableRows(rows, deselected);
  return {
    total: rows.length, selected: executable.length,
    blocked: rows.filter(row => row.blocked).length,
    deselected: rows.filter(row => selectable(row) && !row.blocked && !row.required && deselected.has(row.id)).length,
    danger: executable.filter(row => row.danger).length,
  };
}

export function filterRows(rows: readonly PlanRow[], deselected: PlanSelection, filter: PlanFilter): readonly PlanRow[] {
  switch (filter) {
    case "all": return rows;
    case "unassigned": return rows.filter(row => row.unassigned);
    case "selected": return executableRows(rows, deselected);
    case "conflicts": return rows.filter(row => row.blocked);
    case "deselected": return rows.filter(row => selectable(row) && !row.blocked && !row.required && deselected.has(row.id));
  }
}

export function moveCurrent(rows: readonly PlanRow[], current: number, delta: number): number {
  return Math.min(rows.length - 1, Math.max(0, current + delta));
}

export function setAll(visible: readonly PlanRow[], deselected: PlanSelection, on: boolean): Set<string> {
  const next = new Set(deselected);
  for (const row of visible) {
    if (!selectable(row) || row.blocked) continue;
    if (on) next.delete(row.id);
    else next.add(row.id);
  }
  return next;
}

export const toggle = (row: PlanRow, deselected: PlanSelection): Set<string> =>
  row.required ? new Set(deselected) : setAll([row], deselected, deselected.has(row.id));
