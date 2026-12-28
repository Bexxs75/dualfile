import { useEffect, useRef, useState } from "react";
import type { JobStatus } from "../ipc/types";
import type { AppState } from "../app/state";
import { formatJobPresentation } from "../state/jobPresentation";
import { useAppState, useController, useLanguage, useT } from "../app/context";
import { formatBytes } from "../i18n";
import { failureReason, isFinished, jobDisplayName, summarizeJob } from "../state/operations";

// The first job event can precede the command response that registers its kind.
function isTrash(job: JobStatus, kinds: AppState["jobKinds"]) {
  return job.title?.kind === "trash" || kinds[job.id] === "trash";
}

function useVisibleTrash(jobs: readonly JobStatus[], kinds: AppState["jobKinds"]) {
  const timers = useRef(new Map<number, number>());
  const [visible, setVisible] = useState<number[]>([]);
  useEffect(() => {
    const pending = timers.current;
    return () => {
      pending.forEach(timer => window.clearTimeout(timer));
      pending.clear();
    };
  }, []);
  useEffect(() => {
    // Progress events must not restart the delay. Keep revealed rows until dismissal.
    for (const [id, timer] of timers.current) {
      if (!jobs.some(job => job.id === id && !isFinished(job.state))) {
        window.clearTimeout(timer);
        timers.current.delete(id);
      }
    }
    for (const job of jobs) {
      const { id } = job;
      if (!isTrash(job, kinds) || isFinished(job.state) || visible.includes(id) || timers.current.has(id)) continue;
      timers.current.set(id, window.setTimeout(() => {
        timers.current.delete(id);
        setVisible(ids => [...ids, id]);
      }, 500));
    }
    const retained = visible.filter(id => jobs.some(job => job.id === id));
    if (retained.length !== visible.length) setVisible(retained);
  }, [jobs, kinds, visible]);
  return visible;
}

/** Laufende und fertige Aufträge mit Fortschritt, Abbrechen und der Fehlerliste („3 von 120 nicht kopiert“). */
export function JobsPanel() {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const jobs = useAppState((state) => state.jobs.jobs);
  const expanded = useAppState(state => state.jobsExpanded);
  const conflicts = useAppState(s => s.conflicts);
  const itemErrors = useAppState(s => s.itemErrors);
  const kinds = useAppState((state) => state.jobKinds);
  const searches = useAppState(state => state.searches);
  const visibleTrash = useVisibleTrash(jobs, kinds);
  // Vergleiche zeigt ihr Dialog mit eigenem Fortschritt.
  const shown = jobs.filter(job => job.panicChanges || (kinds[job.id] !== "compare" && (!isTrash(job, kinds) || visibleTrash.includes(job.id))));
  const active = shown.filter(job => !isFinished(job.state));
  const allPaused = active.length > 0 && active.every(job => job.state === "paused");
  if (shown.length === 0) return null;
  return (
    <section className="jobs" aria-label={tr("jobs.title")}>
      <div className="job-head jobs-header">
        <button className="tb" type="button" aria-expanded={expanded} aria-controls="jobs-list" title={tr("jobs.expand")} onClick={() => controller.setJobsExpanded(true)}>{tr("jobs.title")} · {tr("jobs.active", { count: active.length })} {expanded ? "▾" : "▸"}</button>
        {active.length > 0 ? <button className="tb small" type="button" title={tr(allPaused ? "jobs.resumeAll" : "jobs.pauseAll")} onClick={() => void controller.pauseAllJobs(!allPaused)}>{tr(allPaused ? "jobs.resumeAll" : "jobs.pauseAll")}</button> : null}
        {expanded ? <button type="button" className="tb small" onClick={() => controller.setJobsExpanded(false)}>{tr("jobs.collapse")}</button> : null}
      </div>
      <div id="jobs-list" hidden={!expanded}>
      {shown.map((job) => {
        const info = summarizeJob(job);
        const finished = isFinished(job.state);
        const kind = kinds[job.id];
        const presentation = formatJobPresentation({ job, kind, waiting: [...conflicts, ...itemErrors].some(q => q.jobId === job.id), hits: Object.values(searches).find(s => s.jobId === job.id)?.entries.length }, tr);
        const name = kind === "undo" ? tr("action.undo") : jobDisplayName(job, tr);
        const failedText =
          job.panicChanges || kind === "undo" || info.failedCount === 0
            ? null
            : kind === "delete"
              ? tr("jobs.summary.delete", { deleted: job.filesDone, failed: info.failedCount })
              : tr(
                  kind === "rename"
                    ? "jobs.summary.rename"
                    : kind === "move"
                      ? "jobs.summary.move"
                      : kind === "extract"
                        ? "jobs.summary.extract"
                        : kind === "pack"
                          ? "jobs.summary.pack"
                          : kind === "sync"
                            ? "jobs.summary.sync"
                            : isTrash(job, kinds)
                              ? "jobs.summary.trash"
                              : "jobs.summary.copy",
                  {
                  failed: info.failedCount,
                  total: info.totalCount,
                });
        return (
          <div className="job" key={job.id} role="group" aria-label={name} data-state={job.state}>
            <div className="job-head">
              <span className="job-name">{name}</span>
              <span className="job-state" aria-live="polite">{presentation.state}</span>
              {!finished ? <button type="button" className="tb small" title={tr(job.state === "paused" ? "jobs.resume" : "jobs.pause")} onClick={() => void controller.pauseJob(job.id, job.state !== "paused")}>{tr(job.state === "paused" ? "jobs.resume" : "jobs.pause")}</button> : null}
              {finished ? (
                <button type="button" className="tb small" title={tr("jobs.dismiss")} onClick={() => controller.closeJob(job.id)}>
                  {tr("jobs.dismiss")}
                </button>
              ) : (
                <button type="button" className="tb small" title={tr("jobs.cancel")} onClick={() => void controller.cancelJob(job.id)}>
                  {tr("jobs.cancel")}
                </button>
              )}
            </div>
            <progress role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(info.progress * 100)} max={1} value={info.progress} aria-label={`${name}: ${Math.round(info.progress * 100)} %`} />
            <div className="job-meta">
              {job.state === "running" && job.nameScanEntries && !job.filesDone && !job.bytesDone
                ? <span>{tr("jobs.nameScanEntries", { count: job.nameScanEntries })}</span>
                : <span>{presentation.counter}</span>}
              {presentation.eta !== null ? <span>{presentation.eta}</span> : null}
              {job.queuePosition !== null ? <span>{tr("jobs.queue", { position: job.queuePosition })}</span> : null}
              {job.bytesTotal > 0 ? (
                <span>{tr("jobs.progress", { done: formatBytes(job.bytesDone, language), total: formatBytes(job.bytesTotal, language) })}</span>
              ) : null}
              {job.state === "running" && job.bytesPerSecond > 0 ? <span>{tr("jobs.speed", { speed: formatBytes(job.bytesPerSecond, language) })}</span> : null}
            </div>
            {finished && job.warnings.some(warning => warning.message === "partlyMoved") ? <p className="job-note">{tr("jobs.bothPlaces")}</p> : null}
            {job.panicChanges ? (
              <details className="job-errors" open>
                <summary>{tr("jobs.interrupted")}</summary>
                {job.donePaths?.length ? <><p>{tr("jobs.completedPaths")}</p>
                  <ul>{job.donePaths.map((path, i) => <li key={i}><code>{path}</code></li>)}</ul></> : null}
                {job.panicChanges.length ? <><p>{tr("jobs.checkPaths")}</p>
                  <ul>{job.panicChanges.map(path => <li key={path}><code>{path}</code></li>)}</ul></> : null}
              </details>
            ) : null}
            {failedText ? (
              <details className="job-errors" open={finished}>
                <summary>{job.nameProblemCount
                  ? tr(job.nameCountIsLowerBound ? "jobs.nameProblemsAtLeast" : "jobs.nameProblems", { count: job.nameProblemCount })
                  : failedText}</summary>
                <ul>
                  {info.failures.map((failure, index) => (
                    <li key={`${failure.path}-${index}`}>
                      {failure.path ? <><code>{failure.path}</code> – </> : null}{tr("jobs.reason", { reason: failureReason(job.failed[index] ?? failure, tr) })}
                    </li>
                  ))}
                </ul>
              </details>
            ) : null}
          </div>
        );
      })}
      </div>
    </section>
  );
}
