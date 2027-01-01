import { memo, useCallback, useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useAppState, useLanguage, useT } from "../../app/context";
import { formatBytes } from "../../i18n";
import { filterRows, moveCurrent, selectable, setAll, summarize, toggle, type PlanFilter, type PlanRow, type PlanSelection } from "../../state/planReview";
import { rowHeights } from "../../themes/tokens";
import { displayPath } from "../../state/paths";
import { rowWindow } from "../FileList";
import { PlanPreviewPane } from "./PlanPreviewPane";

const defaultFilters: PlanFilter[] = ["all", "selected", "conflicts", "deselected"];
const symbols = { makeDir: "+", copy: "+", replace: "⚠", trash: "✕", rename: "→", move: "→", keep: "✓" };
const columns = ["select", "action", "source", "target", "size", "status"] as const;
interface ReviewProps {
  rows: readonly PlanRow[];
  deselected: PlanSelection;
  current: string | null;
  onCurrent: (id: string | null) => void;
  onSelection: (selection: Set<string>) => void;
  onEditing?: (open: boolean) => void;
  onEdit?: (id: string, value: string) => void;
  onReset?: (id: string) => void;
  onKeeper?: (id: string) => void;
  onExclude?: (id: string) => void;
  onOverwrite?: (id: string) => void;
  gridLabel?: string;
  filters?: readonly PlanFilter[];
}

const ReviewRow = memo(function ReviewRow({
  row, active, checked, deselected, id, index, height, edit, choose, select, reset, keeper, exclude, overwrite,
}: {
  row: PlanRow; active: boolean; checked: boolean; id: string; index: number; height: number;
  deselected: boolean;
  edit: (row: PlanRow) => void;
  choose: (id: string) => void;
  select: (row: PlanRow) => void;
  reset?: (id: string) => void;
  keeper?: (id: string) => void;
  exclude?: (id: string) => void;
  overwrite?: (id: string) => void;
}) {
  const tr = useT();
  const language = useLanguage();
  // Server and archive paths are shown with the connection name, never in their stored form.
  const connections = useAppState(state => state.remoteConnections);
  const source = row.source === undefined ? undefined : displayPath(row.source, connections);
  const target = row.target === undefined ? undefined : displayPath(row.target, connections);
  const action = tr(row.action === "rename" || row.action === "keep" || row.action === "move" ? `plan.action.${row.action}` : `sync.kind.${row.action}`);
  const size = row.size === undefined ? (row.editName !== undefined ? "?" : "") : formatBytes(row.size, language);
  const conflict = row.blocked ? row.blocked.detail ?? tr(`plan.conflict.${row.blocked.code}`) : null;
  const stateText = conflict ? tr("plan.status.blocked", { reason: conflict })
    : row.required ? tr("sync.needed") : row.changed ? tr("plan.status.changed")
    : row.informational && row.action === "rename" ? tr("plan.status.unchanged") : "";
  const status = [stateText, row.note].filter(Boolean).join(" · ");
  return (
    <div role="row" id={id} aria-rowindex={index + 2} aria-selected={selectable(row) ? checked : undefined}
      aria-label={tr("plan.row.label", { action, source: source ?? row.label, target: target ?? "", size, status, selection: selectable(row) ? tr(checked ? "plan.filter.selected" : "plan.filter.deselected") : "" })}
      className={`plan-row ${row.danger ? "danger" : ""}`} data-active={active} data-kind={row.action}
      style={{ top: index * height, height }} onClick={() => choose(row.id)} onDoubleClick={() => edit(row)}>
      <div role="gridcell">
        {selectable(row) ? <input type="checkbox" tabIndex={-1} disabled={row.required || !!row.blocked} checked={checked}
          aria-label={tr("plan.row.select", { path: displayPath(row.label, connections) })} onChange={() => select(row)} /> : null}
      </div>
      <div role="gridcell"><span aria-hidden="true">{symbols[row.action]} </span>{row.informational ? "" : action}</div>
      <div role="gridcell" title={source ?? row.label}>{source ?? (row.target ? "" : row.label)}</div>
      <div role="gridcell" title={target}>{row.editName !== undefined && <button type="button" className="tb small" tabIndex={-1}
        aria-label={tr("plan.row.edit")} title={tr("plan.row.edit")} onClick={() => edit(row)}>✎</button>}{target}</div>
      <div role="gridcell">{size}</div>
      <div role="gridcell" title={status}>
        {/* First in the cell: behind a long status it would be cut off. */}
        {row.replaceable && overwrite ? <button type="button" tabIndex={-1} className="tb small" onClick={event => { event.stopPropagation(); overwrite(row.id); }}>
          {tr(row.action === "replace" ? "plan.row.keepTarget" : "plan.row.overwrite")}</button> : null}
        {conflict ? <span className="field-error"><span aria-hidden="true">⚠ </span>{status}</span> : row.unassigned ? <span><span aria-hidden="true">– </span>{status}</span> : status}
        {row.changed && reset ? <button type="button" tabIndex={-1} className="tb small" onClick={() => reset(row.id)}>{tr("plan.row.reset")}</button> : null}
        {row.keeperEligible && keeper ? <button type="button" tabIndex={-1} className="tb small" onClick={() => keeper(row.id)}>{tr("plan.keeper.make")}</button> : null}
        {row.blocked?.code === "nameDuplicate" && exclude && !deselected ? <button type="button" tabIndex={-1} className="tb small" onClick={() => exclude(row.id)}>{tr("plan.row.exclude")}</button> : null}
      </div>
    </div>
  );
});

export function PlanReviewBody(props: ReviewProps) {
  const { rows, deselected, onCurrent, onSelection, onKeeper, onEdit, filters = defaultFilters } = props;
  const tr = useT();
  const prefix = useId();
  const grid = useRef<HTMLDivElement>(null);
  const filterBar = useRef<HTMLDivElement>(null);
  const previous = useRef(0);
  const [filter, setFilter] = useState<PlanFilter>("all");
  const [editing, setEditing] = useState<{ id: string; text: string }>();
  useEffect(() => props.onEditing?.(!!editing), [props.onEditing, editing]);
  const [notice, setNotice] = useState("");
  const [edited, setEdited] = useState<string>();
  const [scroll, setScroll] = useState(0);
  const density = useAppState(state => state.settings.density);
  const height = rowHeights[density] ?? rowHeights.normal;
  const visible = useMemo(() => filterRows(rows, deselected, filter), [rows, deselected, filter]);
  const summary = useMemo(() => summarize(rows, deselected), [rows, deselected]);
  const [announced, setAnnounced] = useState(summary);
  useEffect(() => {
    const timer = setTimeout(() => setAnnounced(summary), 150);
    return () => clearTimeout(timer);
  }, [summary]);
  const byId = useMemo(() => new Map(visible.map((row, i) => [row.id, i])), [visible]);
  const index = byId.get(props.current ?? "") ?? moveCurrent(visible, previous.current, 0);
  const current = visible[index];
  const rowId = (id: string) => `${prefix}-${encodeURIComponent(id)}`;
  useEffect(() => {
    if (current) previous.current = index;
    if ((current?.id ?? null) !== props.current) onCurrent(current?.id ?? null);
    if (!current && document.activeElement === grid.current) filterBar.current?.querySelector<HTMLButtonElement>("[aria-pressed=true]")?.focus();
  }, [current, index, onCurrent, props.current]);

  const latest = useRef(props);
  latest.current = props;
  const edit = useCallback((row: PlanRow) => {
    if (row.editable && latest.current.onEdit) setEditing({ id: row.id, text: row.editName ?? row.target ?? "" });
  }, []);
  const select = useCallback((row: PlanRow) => {
    const { deselected, onSelection } = latest.current;
    onSelection(toggle(row, deselected));
  }, []);
  const reset = useCallback((id: string) => latest.current.onReset?.(id), []);
  const keeper = useCallback((id: string) => latest.current.onKeeper?.(id), []);
  const exclude = useCallback((id: string) => latest.current.onExclude?.(id), []);
  const overwrite = useCallback((id: string) => latest.current.onOverwrite?.(id), []);
  const choose = useCallback((id: string) => {
    grid.current?.focus({ preventScroll: true });
    latest.current.onCurrent(id);
  }, []);
  function onKey(event: KeyboardEvent<HTMLDivElement>) {
    if (event.target !== grid.current) return;
    const pageRows = Math.max(1, Math.floor((grid.current?.clientHeight || 11 * height) / height) - 1);
    const deltas: Record<string, number> = {
      ArrowUp: -1, ArrowDown: 1, Home: -visible.length, End: visible.length, PageUp: -pageRows, PageDown: pageRows,
    };
    if (Object.hasOwn(deltas, event.key)) {
      event.preventDefault();
      const next = moveCurrent(visible, index, deltas[event.key]!);
      const row = visible[next];
      const element = grid.current;
      if (!row || !element) return;
      onCurrent(row.id);
      if (next * height < element.scrollTop) element.scrollTop = next * height;
      else if ((next + 1) * height > element.scrollTop + element.clientHeight - height) {
        element.scrollTop = Math.max(0, (next + 2) * height - element.clientHeight);
      }
      setScroll(element.scrollTop);
    } else if (event.ctrlKey && event.key.toLowerCase() === "a") {
      event.preventDefault();
      onSelection(setAll(visible, deselected, !event.shiftKey));
    } else if (current && event.key === " ") {
      event.preventDefault();
      // A held key must not approve the rows that move up into its place.
      if (current.replaceable && props.onOverwrite) { if (!event.repeat) overwrite(current.id); }
      else if (current.blocked) setNotice(tr("plan.status.blocked", { reason: current.blocked.detail ?? tr(`plan.conflict.${current.blocked.code}`) }));
      else onSelection(toggle(current, deselected));
    } else if (current && (event.key === "Enter" || event.key === "F2")) {
      event.preventDefault();
      edit(current);
    } else if (current?.blocked?.code === "nameDuplicate" && event.key === "Delete") {
      event.preventDefault();
      exclude(current.id);
    } else if (current?.keeperEligible && event.key.toLowerCase() === "k") {
      event.preventDefault();
      onKeeper?.(current.id);
    }
  }

  const window = rowWindow(visible.length, Math.floor(scroll / height), Math.min(108 * height, grid.current?.clientHeight || 360), height, 20);
  const indices = Array.from({ length: window.last - window.first }, (_, offset) => window.first + offset);
  if (current && (index < window.first || index >= window.last)) indices.push(index);
  const editingRow = editing ? rows.find(row => row.id === editing.id) : undefined;
  const editError = edited && !editing ? rows.find(row => row.id === edited)?.blocked : null;
  return (
    <div className="plan-body">
      <p role="status" aria-live="polite">{tr("plan.summary", announced)}{notice ? ` · ${notice}` : ""}</p>
      <div className="plan-tools">
        <div ref={filterBar} className="seg" role="group" aria-label={tr("plan.filter.label")}>
          {filters.map((option, pos) => (
            <button type="button" key={option} tabIndex={filter === option ? 0 : -1} aria-pressed={filter === option}
              onClick={() => { setFilter(option); if (grid.current) grid.current.scrollTop = 0; setScroll(0); }}
              onKeyDown={event => {
                if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
                event.preventDefault();
                const buttons = filterBar.current?.querySelectorAll("button");
                const next = buttons?.[(pos + filters.length + (event.key === "ArrowRight" ? 1 : -1)) % filters.length];
                next?.click();
                next?.focus();
              }}>{tr(`plan.filter.${option}`)}</button>
          ))}
        </div>
        <button type="button" tabIndex={-1} className="tb small" onClick={() => onSelection(setAll(visible, deselected, true))}>{tr("sync.checkAll")}</button>
        <button type="button" tabIndex={-1} className="tb small" onClick={() => onSelection(setAll(visible, deselected, false))}>{tr("sync.uncheckAll")}</button>
      </div>
      <div className="plan-layout">
        <div>
          <div className="plan-grid" ref={grid} role="grid" tabIndex={0} aria-label={props.gridLabel ?? tr("plan.grid")}
            aria-multiselectable="true" aria-rowcount={visible.length + 1} aria-activedescendant={current ? rowId(current.id) : undefined}
            onScroll={event => setScroll(event.currentTarget.scrollTop)} onKeyDown={onKey}>
            <div role="row" aria-rowindex={1} className="plan-header" style={{ height }}>
              {columns.map(column => <strong key={column} role="columnheader">{tr(`plan.col.${column}`)}</strong>)}
            </div>
            <div className="plan-window" style={{ height: visible.length * height }}>
              {indices.map(i => {
                const row = visible[i]!;
                return <ReviewRow key={row.id} id={rowId(row.id)} row={row} index={i} height={height} edit={edit} choose={choose} select={select}
                  reset={props.onReset ? reset : undefined} keeper={onKeeper ? keeper : undefined}
                  exclude={props.onExclude ? exclude : undefined} overwrite={props.onOverwrite ? overwrite : undefined} deselected={deselected.has(row.id)}
                  active={i === index} checked={selectable(row) && !row.blocked && (row.required || !deselected.has(row.id))} />;
              })}
            </div>
          </div>
          {editing && editingRow ? <div>
            <input autoFocus aria-label={tr("plan.row.edit")} value={editing.text}
              aria-describedby={editingRow.blocked ? `${prefix}-error` : undefined}
              onChange={event => setEditing({ ...editing, text: event.target.value })}
              onKeyDown={event => {
                if (event.key !== "Escape" && event.key !== "Enter") return;
                event.preventDefault();
                if (event.key === "Enter") {
                  setEdited(editing.id);
                  onEdit?.(editing.id, editing.text);
                }
                setEditing(undefined);
                grid.current?.focus();
              }} />
            {editingRow.changed && props.onReset ? <button type="button" className="tb small" onClick={() => {
              reset(editingRow.id);
              setEditing(undefined);
              grid.current?.focus();
            }}>{tr("plan.row.reset")}</button> : null}
            {editingRow.blocked ? <p id={`${prefix}-error`} role="alert">{editingRow.blocked.detail ?? tr(`plan.conflict.${editingRow.blocked.code}`)}</p> : null}
          </div> : null}
          {editError && editError.code !== "pending" ? <p className="field-error" role="alert">{editError.detail ?? tr(`plan.conflict.${editError.code}`)}</p> : null}
        </div>
        <PlanPreviewPane row={current} />
      </div>
    </div>
  );
}
