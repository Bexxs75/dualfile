import { useState } from "react";
import { useAppState, useController, useLanguage, useT } from "../../app/context";
import { formatBytes } from "../../i18n";
import type { TransferPreview } from "../../ipc/types";
import type { OperationPlan } from "../../state/operations";
import { joinPath } from "../../state/paths";
import { transferSpace, type PlanRow } from "../../state/planReview";
import { PlanReviewDialog } from "../plan/PlanReviewDialog";
import { jobResults } from "../plan/PlanReport";

export function TransferReviewDialog({ plan, initial }: { plan: OperationPlan; initial?: TransferPreview }) {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const always = useAppState(s => s.settings.transferReview === "always");
  const [preview, setPreview] = useState<TransferPreview>(initial ?? { token: "", rows: [] });
  const [off, setOff] = useState(new Set<string>());
  const [replaced, setReplaced] = useState(new Set<string>());
  const [editing, setEditing] = useState(false);
  const [error, setError] = useState<string>();
  const rows = preview.rows.map((row, i): PlanRow => {
    const id = String(i);
    const source = plan.sources[i]!;
    const target = joinPath(plan.destination, row.name);
    const replace = !!row.replaceable && replaced.has(id);
    const conflict = replace ? null : row.conflict;
    return {
      id, action: replace ? "replace" : plan.kind, replaceable: row.replaceable, label: source, source, sourcePath: source, target, targetPath: target,
      editName: row.name, previewAllowed: false, editable: !editing, changed: row.name !== plan.sourceNames[i],
      size: row.size ?? undefined, kind: row.kind, danger: replace, required: false,
      blocked: conflict ? { code: conflict } : null,
      note: conflict ? undefined : off.has(id) ? tr("plan.filter.deselected") : tr(`plan.transfer.${replace ? "replace" : plan.kind}`),
    };
  });

  const { size, fits } = transferSpace(preview, off, replaced);
  const space = preview.available == null ? ""
    : tr("sort.space", { size: formatBytes(size, language), free: formatBytes(preview.available, language) });

  async function edit(id: string, value: string) {
    if (editing || error) return;
    setEditing(true);
    try {
      await controller.flushExclusions();
      setPreview(await controller.api.editTransfer(preview.token, Number(id), value));
      // A new name is a new target: the choice to replace does not carry over.
      setReplaced(before => new Set([...before].filter(other => other !== id)));
    } catch (failure) {
      setError(controller.describeError(failure));
    } finally {
      setEditing(false);
    }
  }

  function toggleReplace(id: string) {
    const toggle = (before: Set<string>) => {
      const next = new Set(before);
      if (!next.delete(id)) next.add(id);
      return next;
    };
    setReplaced(toggle);
    // A row chosen for replacing is also chosen for running.
    setOff(before => new Set([...before].filter(other => other !== id)));
  }

  return <PlanReviewDialog kind={plan.kind} rows={rows} deselected={off} onSelection={setOff}
    loading={!initial || editing ? tr("plan.conflict.pending") : undefined} error={error ?? (fits ? undefined : tr("error.noSpace"))}
    notice={initial ? [tr("plan.transfer.notice"), space].filter(Boolean).join(" · ") : undefined} limit={!!initial && rows.length < plan.sources.length}
    onClose={() => controller.closeDialog()} onEdit={edit} onOverwrite={toggleReplace} onReset={id => void edit(id, plan.sourceNames[Number(id)]!)}
    onRun={async (selected, attempt) => {
      if (!attempt.beginJob()) return null;
      const id = await controller.runReviewedTransfer(plan, preview.token, selected.map(row => Number(row.id)),
        selected.filter(row => row.action === "replace").map(row => Number(row.id)));
      if (id === null) return null;
      attempt.started(id);
      const status = await controller.waitForJob(id);
      if (!status || attempt.signal.aborted) return null;
      const reasons = new Map<string, string>();
      for (const { path, message } of status.warnings) {
        switch (message) {
          case "sourceChanged": case "sourceRetained": case "partlyMoved": case "targetChanged": case "excluded": case "noSpace":
          case "targetUnverified": case "nameInvalid": case "insideSource": case "samePath":
            reasons.set(path, tr(`plan.conflict.${message}`));
        }
      }
      // To the job a replaced row is a copy or move like any other.
      const ran = selected.map(row => ({ ...row, action: plan.kind }));
      const results = new Map(jobResults(ran, status, tr, reasons).map(result => [result.id, result]));
      return rows.map(row => results.get(row.id) ?? {
        id: row.id, label: row.label, outcome: "notStarted",
        reason: row.blocked ? tr(`plan.conflict.${row.blocked.code}`) : tr("plan.filter.deselected"),
      });
    }}>
    <label><input type="checkbox" checked={always} onChange={event => {
      const transferReview = event.target.checked ? "always" : "conflicts";
      controller.updateSettings(s => ({ ...s, transferReview }));
    }} />{tr("plan.transfer.always")}</label>
  </PlanReviewDialog>;
}
