import { baseName, displayPath } from "../../state/paths";
import { useAppState, useT } from "../../app/context";
import type { JobStatus } from "../../ipc/types";
import { failureReason } from "../../state/operations";
import type { PlanRow } from "../../state/planReview";
import type { TranslationKey } from "../../i18n";

export type Outcome = "done" | "skipped" | "failed" | "notStarted";
export interface RowResult { id: string; label: string; outcome: Outcome; reason?: string; moved?: boolean }

export function jobResults(
  rows: readonly PlanRow[],
  status: JobStatus,
  tr: ReturnType<typeof useT>,
  skippedReasons = new Map<string, string>(),
): RowResult[] {
  const done = new Set(status.donePaths);
  const failed = new Map(status.failed.map(failure => [failure.path, failure]));
  const skipped = new Set(status.skipped);
  const warnings = new Map(status.warnings.map(warning => [warning.path, warning.message]));
  return rows.map(row => {
    const source = row.sourcePath ?? row.targetPath ?? "";
    const target = row.targetPath ?? source;
    const failure = failed.get(source) ?? (row.action === "rename" ? failed.get(baseName(source)) : failed.get(target));
    const reason = skippedReasons.get(source) ?? warnings.get(source) ??
      (row.action === "rename" ? undefined : warnings.get(target));
    if (failure) return { id: row.id, label: row.label, outcome: "failed", reason: row.action === "move" && reason ? reason : failureReason(failure, tr) };
    if (skippedReasons.has(source) || skipped.has(source) || (row.action !== "rename" && skipped.has(target))) {
      return { id: row.id, label: row.label, outcome: "skipped", reason: reason ?? tr("sync.report.skippedNoReason") };
    }
    if (done.has(target) || ((row.action === "copy" || row.action === "move") && done.has(source))) return { id: row.id, label: row.label, outcome: "done", moved: row.action === "move" };
    if (status.state === "cancelled") return { id: row.id, label: row.label, outcome: "notStarted" };
    const planFailure = status.failed[0];
    return { id: row.id, label: row.label, outcome: "failed", reason: planFailure ? failureReason(planFailure, tr) : tr("plan.report.unknown") };
  });
}

export function PlanReport({ results, undo, details = false }: { results: readonly RowResult[]; undo: boolean; details?: boolean }) {
  const tr = useT();
  const connections = useAppState(state => state.remoteConnections);
  const totals = { done: 0, skipped: 0, failed: 0, notStarted: 0 };
  for (const result of results) totals[result.outcome]++;
  const list = <ul className="names">{results.map(row => (
    <li key={row.id}><code>{displayPath(row.label, connections)}</code> – {row.moved ? tr("sort.moved") : tr(`plan.report.${row.outcome}` as TranslationKey)}{row.reason ? ` (${row.reason})` : ""}</li>
  ))}</ul>;
  return <div>
    {details ? <details open><summary>{tr("plan.report.details")}</summary><p role="status">{tr("plan.report.summary", totals)}</p>{list}</details> : <><p role="status">{tr("plan.report.summary", totals)}</p>{list}</>}
    {undo && totals.done > 0 ? <p className="muted">{tr("space.undoHint")}</p> : null}
  </div>;
}
