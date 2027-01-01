import { expect, test } from "vitest";
import type { SyncPlan } from "../ipc/types";
import { transferSpace, executableRows, filterRows, setAll, type PlanRow } from "./planReview";

const row = (id: string, extra?: Partial<PlanRow>): PlanRow => ({
  id, label: id, action: "copy", kind: "file", required: false, editable: false, danger: false, blocked: null, ...extra,
});

test("executable_rows_are_exactly_the_shown_selection", () => {
  const blocked = row("blocked", { blocked: { code: "targetExists" } });
  const retained = row("keep", { action: "keep" });
  const picked = row("picked");
  const omitted = row("omitted");
  const rows = [picked, blocked, retained, omitted];
  const deselected = new Set([omitted.id]);
  expect(executableRows(rows, deselected)).toEqual([picked]);
  expect(executableRows(rows, deselected)).toEqual(executableRows(rows, deselected));
  expect(setAll(filterRows(rows, deselected, "conflicts"), deselected, true)).toEqual(deselected);
  expect(setAll(filterRows(rows, deselected, "deselected"), deselected, true)).toEqual(new Set());
});

test("dir_trash_is_blocked_when_a_child_is_deselected", async () => {
  const { syncReviewRows } = await import("./compare");
  const actions = [
    { index: 0, rel: "dir/child", kind: "trash", entryKind: "file", size: 15 },
    { index: 1, rel: "dir", kind: "trash", entryKind: "dir", size: 0 },
  ] as const;
  const plan: SyncPlan = {
    token: "base", mode: "mirror", source: "/left", target: "/right", actions: [...actions], totalActions: 2,
    makeDirs: 0, copies: 0, replaces: 0, trashes: 2, bytes: 0, incomplete: false, actionsTruncated: false, notes: [], notesTotal: 0,
  };
  const unchecked = new Set(["dir/child"]);
  const rows = syncReviewRows(plan, actions, unchecked);
  expect(rows[1]?.blocked?.code).toBe("childrenKept");
  expect(executableRows(rows, unchecked)).toEqual([]);
});

test("sync_note_conflicts_are_independent_of_kernel_wording", async () => {
  const { syncNoteConflictCode } = await import("./compare");
  for (const code of ["typeMismatch", "targetChanged", "protectedLink", "notReplaced", "excludedFolderKept"] as const) {
    const expected = code === "excludedFolderKept" ? "notReplaced" : code;
    for (const reason of ["Unrelated English text", "Datei, Ordner", "Verknüpfungen werden nicht ersetzt"]) {
      expect(syncNoteConflictCode({ code, reason, rel: "entry" })).toBe(expected);
    }
  }
});

test("blocked_sync_copy_does_not_reenable_a_deselected_parent", async () => {
  const { syncReviewRows } = await import("./compare");
  const actions = [
    { index: 0, rel: "outer", kind: "makeDir", entryKind: "dir", size: 0 },
    { index: 1, rel: "outer/missing", kind: "makeDir", entryKind: "dir", size: 0 },
    { index: 2, rel: "outer/missing/file", kind: "copy", entryKind: "file", size: 12 },
  ] satisfies SyncPlan["actions"];
  const plan: SyncPlan = {
    token: "base", mode: "mirror", source: "/left", target: "/right", actions, totalActions: 3,
    makeDirs: 2, copies: 1, replaces: 0, trashes: 0, bytes: 12, incomplete: false,
    actionsTruncated: false, notes: [], notesTotal: 0,
  };
  const unchecked = new Set(["outer"]);
  const rows = syncReviewRows(plan, [actions[0]!, actions[2]!], unchecked);
  expect(rows[1]?.blocked?.code).toBe("dependsOnBlocked");
  expect(rows[0]?.required).toBe(false);
  expect(executableRows(rows, unchecked)).toEqual([]);
});

test("unassigned_rows_are_never_executable", () => {
  const row: PlanRow = { id: "unclear", label: "unclear", action: "move", kind: "file", required: false, danger: false, editable: false, blocked: null, informational: true, unassigned: true };
  expect(executableRows([row], new Set())).toEqual([]);
});

test("filter_unassigned_lists_only_informational_rows", () => {
  const row: PlanRow = { id: "unclear", label: "unclear", action: "move", kind: "file", required: false, danger: false, editable: false, blocked: null, informational: true, unassigned: true };
  expect(filterRows([row, { ...row, id: "move", unassigned: false, informational: false }], new Set(), "unassigned")).toEqual([row]);
});

test("same-drive moves count towards selected bytes without requiring free space", () => {
  const file = { name: "a", kind: "file" as const, size: 3, needsSpace: false, conflict: null };
  const preview = { token: "t", available: 0, rows: [file, { ...file, needsSpace: true }] };
  expect(transferSpace(preview, new Set(["1"]))).toEqual({ size: 3, fits: true });
  expect(transferSpace(preview)).toEqual({ size: 6, fits: false });
});

test("a choice to replace counts only while the row can still be replaced", () => {
  const blocked = { name: "a", kind: "file" as const, size: 3, needsSpace: true, conflict: "targetExists" as const };
  const preview = { token: "t", available: 4, rows: [{ ...blocked, replaceable: true }, { ...blocked, replaceable: false }] };
  expect(transferSpace(preview, undefined, new Set(["0"]))).toEqual({ size: 3, fits: true });
  // Another row took the name of row 1 after it was chosen: its bytes must not block the rest.
  expect(transferSpace(preview, undefined, new Set(["0", "1"]))).toEqual({ size: 3, fits: true });
});
