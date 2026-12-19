import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useAppState, useController, useLanguage, useT } from "../../app/context";
import type { Dialog } from "../../app/state";
import { formatBytes, type TranslationKey } from "../../i18n";
import { CoreError } from "../../ipc/api";
import { emptySortWhen, invalidSortFields, sampleTarget, sortKinds, validSortSettings, type SortField } from "../../ipc/sortMock";
import type { SortPlan, SortReason, SortRow, SortRule, SortSettings, SortWhen } from "../../ipc/types";
import { baseName, joinPath } from "../../state/paths";
import { PLAN_ROW_LIMIT, type PlanConflictCode, type PlanRow } from "../../state/planReview";
import { Modal } from "../Modal";
import { jobResults } from "../plan/PlanReport";
import { PlanReviewDialog } from "../plan/PlanReviewDialog";

const filters = ["all", "selected", "conflicts", "deselected", "unassigned"] as const;
const placeholders = ["{YYYY}", "{MM}", "{DD}", "{ext}"];
const empty: SortSettings = { rules: [] };

type RuleProps = {
  rule: SortRule; change: (rule: SortRule) => void; position: number; count: number;
  reorder: (offset: number) => void; remove: () => void;
  patternIssue: (id: string, value: boolean) => void;
};

function RuleEditor({ rule, change, position, count, reorder, remove, patternIssue }: RuleProps) {
  const tr = useT();
  const { api } = useController();
  const prefix = useId();
  const [patternError, setPatternError] = useState(false);
  const targetInput = useRef<HTMLInputElement>(null);
  const issues = invalidSortFields(rule);
  if (patternError && !issues.includes("namePattern")) issues.push("namePattern");
  const pattern = rule.when.namePattern;
  useEffect(() => {
    const id = rule.id;
    setPatternError(false);
    if (pattern === null) { patternIssue(id, false); return; }
    patternIssue(id, true);
    let active = true;
    const clock = setTimeout(() => {
      void api.checkExclusionPattern(pattern, "marker").then(issue => {
        if (active) { setPatternError(!!issue); patternIssue(id, !!issue); }
      }, () => {
        if (active) { setPatternError(true); patternIssue(id, true); }
      });
    }, 180);
    return () => { active = false; clearTimeout(clock); };
  }, [api, pattern, patternIssue, rule.id]);

  const when = (patch: Partial<SortWhen>) => change({ ...rule, when: { ...rule.when, ...patch } });
  const a11y = (field: SortField) => ({
    "aria-invalid": issues.includes(field) || undefined,
    "aria-describedby": issues.includes(field) ? `${prefix}-${field}` : undefined,
  });
  const label = rule.name || tr("sort.newRule");
  const enabled = <label><input type="checkbox" checked={rule.enabled} onChange={event => change({ ...rule, enabled: event.target.checked })} /> {tr("sort.enabled")}</label>;
  return <section role="group" aria-label={label} aria-describedby={a11y("conditions")["aria-describedby"]} data-rule={rule.id}>
    <div>{enabled} <label>{tr("sort.name")} <input {...a11y("name")} value={rule.name} onChange={event => change({ ...rule, name: event.target.value })} /></label></div>
    <div>
      <label>{tr("sort.extensions")} <input {...a11y("extensions")} value={rule.when.extensions.join(",")} onChange={event =>
        when({ extensions: event.target.value ? event.target.value.split(",").map(value => value.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "")) : [] })} /></label>
      <label>{tr("sort.namePattern")} <input {...a11y("namePattern")} value={pattern ?? ""} onChange={event =>
        when({ namePattern: event.target.value || null })} /></label>
      <label><input type="checkbox" checked={rule.when.ignoreCase} onChange={event => when({ ignoreCase: event.target.checked })} /> {tr("sort.ignoreCase")}</label>
    </div>
    <fieldset {...a11y("kinds")}>
      <legend>{tr("filters.groups")}</legend>
      {sortKinds.map(kind => <label key={kind}><input type="checkbox" checked={rule.when.kinds.includes(kind)} onChange={event =>
        when({ kinds: event.target.checked ? [...rule.when.kinds, kind] : rule.when.kinds.filter(value => value !== kind) })} /> {tr(`filters.group.${kind}`)} </label>)}
    </fieldset>
    <div>
      {(["sizeMin", "sizeMax"] as const).map(field => <label key={field}>{tr(`sort.${field}`)} <input type="number" step={1} min={0} {...a11y("size")}
        value={rule.when[field] ?? ""} onChange={event => when({ [field]: event.target.value === "" ? null : event.target.valueAsNumber })} /></label>)}
      {(["dateFrom", "dateTo"] as const).map(field => <label key={field}>{tr(`sort.${field}`)} <input type="date" {...a11y("dates")}
        value={rule.when[field] ?? ""} onChange={event => when({ [field]: event.target.value || null })} /></label>)}
    </div>
    <div>
      <label>{tr("sort.target")} <input ref={targetInput} {...a11y("target")} value={rule.target} onChange={event => change({ ...rule, target: event.target.value })} /></label>
      {placeholders.map(part => <button key={part} type="button" className="tb small" onClick={() => {
        const input = targetInput.current;
        const start = input?.selectionStart ?? rule.target.length;
        const end = input?.selectionEnd ?? start;
        change({ ...rule, target: rule.target.slice(0, start) + part + rule.target.slice(end) });
        requestAnimationFrame(() => { input?.focus(); input?.setSelectionRange(start + part.length, start + part.length); });
      }}>{part}</button>)}
      <label>{tr("sort.dateSource")} <select value={rule.date} onChange={event => change({ ...rule, date: event.target.value === "exif" ? "exif" : "modified" })}>
        <option value="exif">{tr("sort.exif")}</option><option value="modified">{tr("sort.modified")}</option>
      </select></label>
    </div>
    <p className="muted">{tr("sort.example", { path: sampleTarget(rule.target) })}</p>
    {issues.map(field => <p role="alert" key={field} id={`${prefix}-${field}`} className="field-error"><span aria-hidden="true">⚠ </span>{tr(`sort.invalid.${field}`)}</p>)}
    <div>
      <button type="button" className="tb small" data-order="up" aria-disabled={position === 0} aria-label={tr("sort.up", { name: label })} onClick={() => position > 0 && reorder(-1)}>↑</button>
      <button type="button" className="tb small" data-order="down" aria-disabled={position === count - 1} aria-label={tr("sort.down", { name: label })} onClick={() => position < count - 1 && reorder(1)}>↓</button>
      <button type="button" className="tb small" data-order="remove" aria-label={tr("sort.removeNamed", { name: label })} onClick={remove}>{tr("sort.remove")}</button>
    </div>
  </section>;
}

export function SortDialog({ dialog }: { dialog: Extract<Dialog, { kind: "sort" }> }) {
  const tr = useT();
  const controller = useController();
  const language = useLanguage();
  const saved = useAppState(state => state.settings.sort ?? empty);
  const [draft, setDraft] = useState(saved);
  const [target, setTarget] = useState(dialog.dir);
  const [pendingPatterns, setPendingPatterns] = useState<Record<string, boolean>>({});
  const patternIssue = useMemo(() => (id: string, value: boolean) => {
    setPendingPatterns(previous => previous[id] === value ? previous : { ...previous, [id]: value });
  }, []);
  const [plan, setPlan] = useState<SortPlan | null>(null);
  const [deselected, setDeselected] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [runNotice, setRunNotice] = useState<string>();
  const [undo, setUndo] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const focusRoot = useRef<HTMLDivElement>(null);
  const attempt = useRef<AbortController | null>(null);
  const announcementTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => {
    attempt.current?.abort();
    if (announcementTimer.current !== null) clearTimeout(announcementTimer.current);
  }, []);

  const valid = validSortSettings(draft) && draft.rules.every(rule => !pendingPatterns[rule.id]);
  useEffect(() => {
    if (valid && draft !== saved) controller.updateSettings(settings => ({ ...settings, sort: draft }));
  }, [controller, draft, saved, valid]);

  const translateReason = (reason: string): string => tr(`sort.reason.${reason}` as TranslationKey);
  function showError(failure: unknown) {
    if (failure instanceof CoreError) {
      switch (failure.kind) {
        case "projectFolder": {
          const label = failure.label ?? failure.message;
          return tr("sort.error.projectFolder", { label: /^exclude\.builtin\.[\w-]+\.label$/.test(label) ? tr(label as TranslationKey) : label });
        }
        case "targetExcluded": return tr("sort.error.targetExcluded");
        case "sortPlanFailed": return tr("sort.error.planFailed");
        case "unsupported": case "readOnly": return tr("sort.error.unsupportedPlace");
        case "invalidToken": return tr("sort.error.tokenExpired");
      }
    }
    return controller.describeError(failure);
  }

  function close() {
    attempt.current?.abort();
    controller.closeDialog();
  }

  function announce(message: string) {
    if (announcementTimer.current !== null) clearTimeout(announcementTimer.current);
    announcementTimer.current = setTimeout(() => setAnnouncement(message), 150);
  }

  function add(photo: boolean) {
    const rule: SortRule = {
      id: crypto.randomUUID(), enabled: true, name: tr(photo ? "sort.photosName" : "sort.newRule"),
      date: photo ? "exif" : "modified", target: photo ? "{YYYY}/{MM}" : "",
      when: { ...emptySortWhen(), kinds: photo ? ["image"] : [] },
    };
    setDraft({ rules: [...draft.rules, rule] });
  }

  async function review() {
    if (loading || !valid || !draft.rules.some(rule => rule.enabled)) return;
    const current = new AbortController();
    attempt.current?.abort();
    attempt.current = current;
    const { signal } = current;
    setError(null);
    setRunNotice(undefined);
    setUndo(false);
    setLoading(true);
    try {
      if (draft !== saved) return;
      const result = await controller.prepareSort(dialog, target, draft, signal);
      if (!result || signal.aborted) return;
      const limit = Math.min(result.total, PLAN_ROW_LIMIT);
      const rows = result.rows.slice(0, limit);
      setDeselected(new Set());
      setPlan({ ...result, rows: [...rows] });
      while (rows.length < limit) {
        const page = await controller.api.sortPlanPage(result.token, rows.length, Math.min(1_000, limit - rows.length));
        if (signal.aborted) return;
        if (!page.rows.length) throw new CoreError("invalidToken", "invalidToken");
        rows.push(...page.rows.slice(0, limit - rows.length));
        setPlan({ ...result, rows: [...rows] });
      }
    } catch (failure) {
      if (!signal.aborted) { setPlan(null); setError(showError(failure)); }
    } finally {
      if (!signal.aborted) setLoading(false);
    }
  }

  const rows = useMemo(() => plan?.rows.map((row: SortRow): PlanRow => {
    const destination = row.targetDir === null ? undefined : `${row.targetDir}/${baseName(row.name)}`;
    const rule = row.ruleName ? tr("sort.rule", { name: row.ruleName }) : "";
    const unassigned = row.outcome === "unassigned";
    const note = [
      rule,
      row.crossDrive && row.outcome === "move" ? tr("sort.copyHint") : "",
      unassigned && row.reason ? tr("sort.unassigned", { reason: translateReason(row.reason) }) : "",
      row.outcome === "move" && row.targetDirExists === false ? tr("sort.willCreate") : "",
      row.dateText,
    ].filter(Boolean).join(" · ");
    return {
      id: row.name, action: "move", label: row.name, source: row.name, target: destination,
      sourcePath: joinPath(plan.source, row.name), targetPath: destination ? joinPath(plan.targetRoot, destination) : undefined,
      size: row.size, modified: row.modified, kind: row.symlink ? "symlink" : "file", danger: false, required: false, editable: false,
      blocked: row.outcome === "blocked" && row.reason ? { code: row.reason as PlanConflictCode, detail: translateReason(row.reason) } : null,
      unassigned, informational: unassigned, note, previewAllowed: row.previewAllowed,
    };
  }) ?? [], [plan, tr]);

  if (plan) {
    const skipped = plan.skipped;
    const total = plan.rows.reduce((sum, row) => row.outcome === "move" && !deselected.has(row.name) ? sum + row.size : sum, 0);
    const notice = [
      tr("sort.space", { size: formatBytes(total, language), free: plan.freeBytes == null ? "—" : formatBytes(plan.freeBytes, language) }),
      plan.rows.some(row => row.crossDrive) && (plan.freeBytes == null || total + 16 * 1024 * 1024 > plan.freeBytes) ? tr("sort.reason.noSpace") : "",
      tr("sort.summary", { unassigned: plan.counts.unassigned, other: skipped.folders + skipped.links + skipped.special, hidden: skipped.hidden, excluded: skipped.excluded, unrepresentable: skipped.unrepresentable }),
      plan.ignoreUnverified ? translateReason("ignoreUnverified") : "",
      plan.notes.length ? tr("sort.inactiveRules", { names: plan.notes.map(note => note.ruleName).join(", ") }) : "",
      runNotice,
    ].filter(Boolean).join(" · ");
    return <PlanReviewDialog kind="sort" rows={rows} deselected={deselected} onSelection={setDeselected}
      limit={plan.truncated === "rows" || plan.total > PLAN_ROW_LIMIT} limitTime={plan.truncated === "time"} notice={notice}
      filters={filters} loading={loading ? tr("plan.loading", { count: rows.length, total: plan.total }) : undefined} undo={undo}
      onBack={() => {
        attempt.current?.abort();
        setLoading(false);
        setPlan(null);
      }}
      onClose={completed => {
        attempt.current?.abort();
        setLoading(false);
        setPlan(null);
        if (completed) {
          controller.reloadMatching(plan.source);
          controller.reloadMatching(plan.targetRoot);
        }
        close();
      }}
      onRun={async (selection, action) => {
        if (!controller.confirmSortTargets(dialog, plan.targetRoot) || action.signal.aborted || !action.beginJob()) return null;
        try {
          const id = await controller.api.sortRun(plan.token, selection.map(row => row.id));
          action.started(id);
          const status = await controller.waitForJob(id);
          if (!status || action.signal.aborted) return null;
          setUndo(status.warnings.some(warning => warning.message === "undoRecorded"));
          setRunNotice([
            status.warnings.some(warning => warning.message === "undoIncomplete") ? tr("sort.undoIncomplete") : "",
            status.warnings.some(warning => warning.message === "cleanupFailed") ? tr("sort.cleanupWarning") : "",
          ].filter(Boolean).join(" · "));
          const byPath = new Map(selection.map(row => [row.sourcePath, row]));
          const reasons = new Map<string, string>();
          for (const warning of status.warnings) {
            const row = byPath.get(warning.path);
            if (!row) continue;
            const code = warning.message as SortReason;
            reasons.set(warning.path, code === "rollbackFailed" ? tr("sort.rollbackPaths", {
              source: joinPath(plan.resolvedSource ?? plan.source, row.id),
              target: row.target ? joinPath(plan.resolvedTargetRoot ?? plan.targetRoot, row.target) : "",
            }) : translateReason(code));
          }
          return jobResults(selection, status, tr, reasons);
        } catch (failure) {
          if (failure instanceof CoreError && failure.kind === "invalidToken") {
            setPlan(null);
            setError(showError(failure));
            return null;
          }
          if (failure instanceof CoreError && failure.kind === "invalidInput" && failure.message === "sortSelection") {
            throw new Error(tr("sort.error.selection"));
          }
          throw failure;
        }
      }} />;
  }

  return <Modal title={tr("sort.title", { folder: baseName(dialog.dir) })} wide onClose={close}
    footer={<>
      <button type="button" className="tb primary" data-autofocus onClick={close}>{tr("action.cancel")}</button>
      <button type="button" className="tb" disabled={loading || !valid || saved !== draft || !draft.rules.some(rule => rule.enabled)} onClick={() => void review()}>{tr("sort.review")}</button>
    </>}>
    <div ref={focusRoot}>
      <p>{dialog.names ? tr("sort.marked", { count: dialog.names.length }) : tr("sort.all")}</p>
      <div className="seg" role="group" aria-label={tr("sort.root")}>
        <button type="button" aria-pressed={target === dialog.dir} disabled={loading} onClick={() => setTarget(dialog.dir)}>{tr("sort.here")}</button>
        {dialog.other && dialog.other !== dialog.dir ? <button type="button" aria-pressed={target === dialog.other} disabled={loading} onClick={() => setTarget(dialog.other!)}>{tr("sort.otherPane")}</button> : null}
      </div>
      <p className="muted">{tr(valid ? "sort.autosaved" : "sort.draftNotSaved")}</p>
      {loading ? <p role="status">{tr("sort.loading")}</p> : null}
      {error ? <p role="alert" className="field-error"><span aria-hidden="true">⚠ </span>{error}</p> : null}
      <fieldset disabled={loading} aria-busy={loading}>
        {draft.rules.map((rule, position) => <RuleEditor key={rule.id} rule={rule} position={position} count={draft.rules.length}
          patternIssue={patternIssue} change={next => {
            if (next.when.namePattern !== rule.when.namePattern && next.when.namePattern !== null) patternIssue(rule.id, true);
            setDraft({ rules: draft.rules.map(item => item.id === rule.id ? next : item) });
          }}
          reorder={offset => {
            const rules = [...draft.rules];
            rules.splice(position, 1);
            rules.splice(position + offset, 0, rule);
            setDraft({ rules });
            const button = offset < 0 ? "up" : "down";
            requestAnimationFrame(() => focusRoot.current?.querySelector<HTMLButtonElement>(`[data-rule="${CSS.escape(rule.id)}"] [data-order="${button}"]`)?.focus());
            announce(tr("sort.position", { name: rule.name, position: position + offset + 1 }));
          }}
          remove={() => {
            const rules = draft.rules.filter(item => item.id !== rule.id);
            setDraft({ rules });
            const next = rules[Math.min(position, rules.length - 1)];
            requestAnimationFrame(() => focusRoot.current?.querySelector<HTMLButtonElement>(next ? `[data-rule="${CSS.escape(next.id)}"] [data-order="remove"]` : "[data-add-rule]")?.focus());
            announce(tr("sort.removed", { name: rule.name }));
          }} />)}
      </fieldset>
      <p role="status" aria-live="polite">{announcement}</p>
      <button type="button" className="tb" data-add-rule disabled={loading || draft.rules.length >= 30} onClick={() => add(false)}>{tr("sort.add")}</button>
      <button type="button" className="tb" disabled={loading || draft.rules.length >= 30} onClick={() => add(true)}>{tr("sort.photos")}</button>
    </div>
  </Modal>;
}
