import { jobResults, PlanReport } from "../plan/PlanReport";
import { PlanReviewBody } from "../plan/PlanReviewBody";
import { PLAN_ROW_LIMIT, type PlanRow } from "../../state/planReview";
import { ExclusionLine } from "./ExclusionLine";
import { useMemo, useRef, useState } from "react";
import { useController, useLanguage, useT } from "../../app/context";
import { formatBytes } from "../../i18n";
import type { JobStatus, SyncMode } from "../../ipc/types";
import {
  allowedSyncModes,
  syncReviewRows,
  syncNoteConflictCode,
  SYNC_LOAD_LIMIT,
  type CompareSession,
  type SyncSession,
} from "../../state/compare";
import { Modal } from "../Modal";
import { useDialogFocus } from "./useDialogFocus";

const MODES: readonly SyncMode[] = ["leftToRight", "rightToLeft", "mirror"];
function Report({ status, rows }: { status: JobStatus; rows: readonly PlanRow[] }) {
  const tr = useT();
  const reasonOf = (path: string): string | null => status.warnings.find((warning) => warning.path === path)?.message ?? null;
  const skipped = status.skipped.map((path) => ({ path, reason: reasonOf(path) }));
  const extra = status.warnings.filter((warning) => !status.skipped.includes(warning.path));
  return (
    <section className="sync-report" aria-label={tr("sync.report.title")}>
      <p>
        <strong>
          {tr("sync.report.summary", { done: status.filesDone, skipped: status.skipped.length, failed: status.failed.length })}
        </strong>
      </p>
      {status.state === "cancelled" ? <p role="status">{tr("sync.report.cancelled")}</p> : null}
      {skipped.length + extra.length > 0 ? (
        <>
          <h3>{tr("sync.report.skipped")}</h3>
          <ul className="names">
            {skipped.map((item) => (
              <li key={`s-${item.path}`}>
                <code>{item.path}</code> – {tr("jobs.reason", { reason: item.reason ?? tr("sync.report.skippedNoReason") })}
              </li>
            ))}
            {extra.map((item, index) => (
              <li key={`w-${item.path}-${index}`}>
                <code>{item.path}</code> – {tr("jobs.reason", { reason: item.message })}
              </li>
            ))}
          </ul>
          <p className="muted">{tr("sync.report.staleHint")}</p>
        </>
      ) : null}
      {status.failed.length > 0 ? (
        <>
          <h3>{tr("sync.report.failed")}</h3>
          <ul className="names">
            {status.failed.map((item, index) => (
              <li key={`f-${item.path}-${index}`}>
                <code>{item.path}</code> – {tr("jobs.reason", { reason: item.message })}
              </li>
            ))}
          </ul>
        </>
      ) : null}
      <PlanReport results={jobResults(rows, status, tr)} undo={false} details />
    </section>
  );
}

function Preview({ session, sync }: { session: CompareSession; sync: SyncSession }) {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const plan = sync.effective;
  const [current, setCurrent] = useState<string | null>(null);
  const rows = useMemo(() => {
    if (!sync.base) return [];
    const base = sync.base;
    const actions = syncReviewRows(base, sync.actions, sync.unchecked);
    const notes: PlanRow[] = base.notes.map((note, i) => ({
      id: `\0note-${i}`, label: note.rel || tr("sync.notes.root"), action: "keep", kind: "file",
      informational: true, required: false, editable: false, danger: false,
      blocked: {
        code: syncNoteConflictCode(note),
        detail: note.code === "excludedFolderKept" ? tr("exclude.mirror") : note.reason,
      },
    }));
    if (base.notesTotal > notes.length) notes.push({
      id: "\0more-notes", label: tr("sync.notes.more", { count: base.notesTotal - notes.length }),
      action: "keep", kind: "file", informational: true, required: false, editable: false, danger: false,
      blocked: { code: "notReplaced" },
    });
    return actions.concat(notes.slice(0, PLAN_ROW_LIMIT - actions.length));
  }, [sync.actions, sync.base, sync.unchecked, tr]);
  const destructive = (plan?.replaces ?? 0) + (plan?.trashes ?? 0) > 0;
  const notes = sync.base?.notes ?? [];
  const incomplete = sync.base?.incomplete ?? session.page?.summary.incomplete ?? false;
  return (
    <>
      {sync.base ? <p className="sync-counts">{plan
        ? tr("sync.counts", { copies: plan.copies, replaces: plan.replaces, trashes: plan.trashes, dirs: plan.makeDirs, size: formatBytes(plan.bytes, language) })
        : tr("sync.nothingSelected")}
      </p> : null}
      {sync.mode === "mirror" && incomplete ? (
        <p className="field-error" role="alert">
          {tr("sync.incomplete")}
        </p>
      ) : null}
      {notes.length > 0 ? (
        <details className="sync-notes">
          <summary>{tr("sync.notes", { count: sync.base?.notesTotal ?? notes.length })}</summary>
          <ul>
            {notes.map((note, index) => (
              <li key={`${note.rel}-${index}`}>
                <code>{note.rel === "" ? tr("sync.notes.root") : note.rel}</code> – {note.code === "excludedFolderKept" ? tr("exclude.mirror") : note.reason}
              </li>
            ))}
            {(sync.base?.notesTotal ?? 0) > notes.length ? <li>{tr("sync.notes.more", { count: (sync.base?.notesTotal ?? 0) - notes.length })}</li> : null}
          </ul>
        </details>
      ) : null}
      {destructive ? (
        <p className="sync-danger" role="alert">
          <span aria-hidden="true">⚠ </span>
          {tr("sync.warn.destructive")}
        </p>
      ) : null}
      {sync.actionsPartial ? <p className="muted">{tr("plan.limit", { count: SYNC_LOAD_LIMIT })}</p> : null}
      {rows.length === 0 ? <p className="pane-msg">{tr("sync.nothingToDo")}</p> : null}
      <PlanReviewBody rows={rows} deselected={sync.unchecked} current={current} onCurrent={setCurrent}
        onSelection={controller.setSyncSelection} gridLabel={tr("sync.table")} />
    </>
  );
}

/**
 * Abgleich aus dem Vergleich: Richtung und Optionen, Vorschau JEDER Aktion (Überschreiben und Papierkorb
 * rot und mit Text), Abwahl einzelner Aktionen, Bestätigung nur über den ausdrücklichen Knopf mit Zähler.
 * Der Standardknopf ist „Abbrechen“: Enter führt nie aus. Danach Fortschritt und Bericht.
 */
export function SyncDialog({ session, sync }: { session: CompareSession; sync: SyncSession }) {
  const controller = useController();
  const tr = useT();
  const anchor = useRef<HTMLDivElement>(null);
  useDialogFocus(anchor, sync.phase);
  const modes = allowedSyncModes(session.left, session.right);
  const busy = sync.phase === "running" || sync.phase === "finished";
  const plan = sync.effective;
  const parts = plan
    ? [
        plan.copies > 0 ? tr("sync.part.copy", { count: plan.copies }) : null,
        plan.replaces > 0 ? tr("sync.part.replace", { count: plan.replaces }) : null,
        plan.trashes > 0 ? tr("sync.part.trash", { count: plan.trashes }) : null,
        plan.makeDirs > 0 && plan.copies + plan.replaces + plan.trashes === 0 ? tr("sync.part.dirs", { count: plan.makeDirs }) : null,
      ].filter((part): part is string => part !== null)
    : [];
  const canConfirm = sync.phase === "preview" && plan !== null && plan.totalActions > 0;
  const harmful = (plan?.replaces ?? 0) + (plan?.trashes ?? 0) > 0;
  const status = sync.status;
  const leftButton =
    sync.phase === "running"
      ? { text: tr("sync.cancelRun"), run: () => void controller.cancelSync() }
      : sync.phase === "finished"
        ? { text: tr("action.close"), run: () => controller.closeSync() }
        : { text: tr("action.cancel"), run: () => controller.closeSync() };

  return (
    <Modal
      role="alertdialog"
      title={tr("sync.title")}
      className="cmp"
      full
      closeDisabled={sync.phase === "running"}
      onClose={() => controller.closeSync()}
      footer={
        <>
          <button type="button" className="tb primary" data-autofocus onClick={leftButton.run}>
            {leftButton.text}
          </button>
          {sync.phase === "finished" ? (
            <button type="button" className="tb" onClick={() => void controller.recompare()}>
              {tr("compare.again")}
            </button>
          ) : null}
          {sync.phase === "error" ? (
            <button type="button" className="tb" onClick={() => controller.setSyncMode(sync.mode)}>
              {tr("sync.replan")}
            </button>
          ) : null}
          {sync.phase === "preview" || sync.phase === "planning" ? (
            <button
              type="button"
              className={harmful ? "tb warn" : "tb"}
              disabled={!canConfirm}
              onClick={() => void controller.confirmSync()}
            >
              {parts.length > 0 ? tr("sync.confirm", { parts: parts.join(", ") }) : tr("sync.confirm", { parts: "0" })}
            </button>
          ) : null}
        </>
      }
    >
      <div ref={anchor} className="sync-body">
        <ExclusionLine roots={[session.left, session.right]} summary={session.page?.exclusions} include={busy ? undefined : paths => void controller.startCompare(paths)} />
        {sync.phase !== "finished" ? (
          <>
            <fieldset className="sync-mode" disabled={busy}>
              <legend>{tr("sync.mode")}</legend>
              {MODES.map((mode) => (
                <label key={mode} className="check">
                  <input
                    type="radio"
                    name="sync-mode"
                    checked={sync.mode === mode}
                    disabled={!modes.includes(mode)}
                    onChange={() => controller.setSyncMode(mode)}
                  />
                  {tr(`sync.mode.${mode}`)}
                </label>
              ))}
            </fieldset>
              <label className="check">
                <input disabled={busy} type="checkbox" checked={sync.replaceNewer} onChange={(event) => controller.setSyncReplaceNewer(event.target.checked)} />
                {tr("sync.replaceNewer")}
              </label>
              <p className="muted">{tr(sync.mode === "mirror" ? (sync.replaceNewer ? "sync.mirrorReplace" : "sync.mirrorMissing") : sync.replaceNewer ? "sync.replaceHint" : "sync.onlyMissing")}</p>
          </>
        ) : null}
        {sync.phase === "planning" ? <p role="status">{tr("sync.planning")}</p> : null}
        {sync.error ? (
          <p className="field-error" role="alert">
            {sync.error}
          </p>
        ) : null}
        {sync.phase === "preview" ? <Preview session={session} sync={sync} /> : null}
        {sync.phase === "running" ? (
          <div className="cmp-run" role="status">
            <progress
              aria-label={tr("sync.running")}
              max={status && status.bytesTotal > 0 ? status.bytesTotal : undefined}
              value={status && status.bytesTotal > 0 ? status.bytesDone : undefined}
            />
            <span>{tr("sync.running")}</span>
          </div>
        ) : null}
        {sync.phase === "finished" && status ? <Report status={status} rows={sync.confirmedRows} /> : null}
      </div>
    </Modal>
  );
}
