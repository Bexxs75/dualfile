import { useEffect, useMemo, useRef, useState } from "react";
import { useAppState, useController, useT } from "../../app/context";
import { isFinished } from "../../state/operations";
import { executableRows, type PlanFilter, type PlanRow, type PlanSelection } from "../../state/planReview";
import { Modal } from "../Modal";
import { useDialogFocus } from "../dialogs/useDialogFocus";
import { PlanReport, type RowResult } from "./PlanReport";
import { PlanReviewBody } from "./PlanReviewBody";

interface PlanAttempt {
  signal: AbortSignal;
  beginJob: () => boolean;
  started: (jobId: number) => void;
}

interface Props {
  kind: "rename" | "trash" | "sort" | "copy" | "move";
  children?: React.ReactNode;
  rows: readonly PlanRow[];
  deselected: PlanSelection;
  onSelection: (selection: Set<string>) => void;
  onBack?: () => void;
  onClose: (completed: boolean) => void;
  onRun: (rows: readonly PlanRow[], attempt: PlanAttempt) => Promise<RowResult[] | null>;
  onEdit?: (id: string, value: string) => void;
  onReset?: (id: string) => void;
  onExclude?: (id: string) => void;
  onOverwrite?: (id: string) => void;
  onKeeper?: (id: string) => void;
  limit?: boolean;
  limitTime?: boolean;
  notice?: string;
  filters?: readonly PlanFilter[];
  undo?: boolean;
  loading?: string;
  error?: string | null;
}

export function PlanReviewDialog({ kind, rows, deselected, onSelection, onClose, onBack, onRun, limit, limitTime, notice, undo = true, loading, error, children, ...actions }: Props) {
  const tr = useT();
  const controller = useController();
  const [current, setCurrent] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [jobId, setJobId] = useState<number>();
  const [results, setResults] = useState<RowResult[] | null>(null);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [writing, setWriting] = useState(false);
  const attempt = useRef<AbortController | null>(null);
  const writingRef = useRef(false);
  useEffect(() => () => attempt.current?.abort(), []);
  function close() {
    if (writingRef.current) return;
    attempt.current?.abort();
    onClose(!!results);
  }
  const anchor = useRef<HTMLDivElement>(null);
  const status = useAppState(state => state.jobs.jobs.find(job => job.id === jobId));
  useDialogFocus(anchor, results ? "results" : busy ? "running" : "preview");

  const executable = useMemo(() => executableRows(rows, deselected), [rows, deselected]);
  async function submit() {
    if (busy || editing || loading || error || !executable.length || attempt.current) return;
    const controllerForAttempt = new AbortController();
    attempt.current = controllerForAttempt;
    const { signal } = controllerForAttempt;
    setBusy(true);
    setJobId(undefined);
    setSubmitError(null);
    try {
      const completed = await onRun(executable, {
        signal,
        beginJob: () => {
          if (signal.aborted) return false;
          writingRef.current = true;
          setWriting(true);
          return true;
        },
        started: id => { if (!signal.aborted) setJobId(id); },
      });
      if (!signal.aborted && completed) setResults(completed);
    } catch (failure) {
      if (!signal.aborted) setSubmitError(controller.describeError(failure));
    } finally {
      if (!signal.aborted) {
        setBusy(false);
        setWriting(false);
        writingRef.current = false;
        attempt.current = null;
      }
    }
  }

  return <Modal title={tr(`plan.title.${kind}`)} role="alertdialog" full closeTabIndex={-1} onClose={close} closeDisabled={writing}
    footer={<>
      <button type="button" className="tb primary" data-autofocus disabled={writing && (jobId === undefined || (status && isFinished(status.state)))}
        onClick={() => writing && jobId !== undefined ? void controller.api.cancelJob(jobId).catch(error => setSubmitError(controller.describeError(error))) : close()}>
        {results ? tr("action.close") : tr("action.cancel")}
      </button>
      {kind !== "trash" && kind !== "copy" && kind !== "move" && !results && !busy ? <button type="button" className="tb" onClick={onBack ?? close}>{tr("action.back")}</button> : null}
      {!results && !busy ? <button type="button" className={kind === "trash" ? "tb warn" : "tb"}
        disabled={editing || !!loading || !!error || executable.length === 0} onClick={() => void submit()}>
        {tr(`plan.confirm.${kind}`, { count: executable.length })}
      </button> : null}
    </>}>
    <div ref={anchor} className="plan-content">
      {notice ? <p>{notice}</p> : null}
      {limitTime ? <p className="muted">{tr("plan.limit.time", { count: rows.length })}</p> : null}
      {limit ? <p className="muted">{tr("plan.limit", { count: rows.length })}</p> : null}
      {loading ? <p role="status">{loading}</p> : null}
      {error || submitError ? <p className="field-error" role="alert">{error ?? submitError}</p> : null}
      {results ? <PlanReport results={results} undo={undo} /> : busy ? <progress aria-label={tr("sync.running")}
        max={status?.bytesTotal || undefined} value={status?.bytesTotal ? status.bytesDone : undefined} /> : <>
        {kind === "trash" && executable.length > 0 ? <p className="sync-danger"><span aria-hidden="true">⚠ </span>{tr("sync.warn.destructive")}</p> : null}
        {children}
        <PlanReviewBody onEditing={kind === "copy" || kind === "move" ? setEditing : undefined} rows={rows} deselected={deselected} current={current} onCurrent={setCurrent} onSelection={onSelection} {...actions} />
      </>}
    </div>
  </Modal>;
}
