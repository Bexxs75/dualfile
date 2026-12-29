// Such-Tab: Kopfzeile und Trefferliste. Markieren, Tasten und Menü laufen über dieselbe Logik wie in der
// Dateiliste; was dort nicht erlaubt ist, entscheidet `SEARCH_COMMANDS`.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useAppState, useController, useLanguage, useT } from "../app/context";
import { activeTabOf, visibleEntries, type AppState, type WinIdx } from "../app/state";
import { formatBytes, formatDate } from "../i18n";
import type { Entry } from "../ipc/types";
import { displayPath, oneLine } from "../state/paths";
import { menuShortcut } from "../state/keymap";
import { useRightButton } from "./useRightButton";
import { summary } from "../state/selection";
import { visibleSort, type SortKey } from "../state/sort";
import { rowHeights } from "../themes/tokens";
import { rowId, rowWindow } from "./FileList";
import { FilterControls } from "./FilterChips";
import { useEntryInteraction } from "./entryInteraction";
import { EntryIcon, Icon } from "./Icon";
import { ListBody } from "./ListBody";

const HEAD_HEIGHT = 26;
const sessionOf = (state: AppState, w: WinIdx) => state.searches[activeTabOf(state, w).path];
const focusList = (w: WinIdx) => document.querySelector<HTMLElement>(`[data-pane="${w}"] [role="grid"]`)?.focus();

export function SearchPathBar({ w }: { w: WinIdx }) {
  const controller = useController();
  const tr = useT();
  const path = useAppState(state => activeTabOf(state, w).path);
  const session = useAppState(state => sessionOf(state, w));
  const connections = useAppState(state => state.remoteConnections);
  const language = useLanguage();
  const bindings = useAppState(state => state.settings.keybindings);
  const filter = useAppState(state => activeTabOf(state, w).filter);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const focusFilter = (event: Event) => { if ((event as CustomEvent<WinIdx>).detail === w) input.current?.focus(); };
    document.addEventListener("dualfile:focus-filter", focusFilter);
    return () => document.removeEventListener("dualfile:focus-filter", focusFilter);
  }, [w]);
  if (!session) return null;
  const { name, text } = session.options;
  const what = [name, text ? `${tr("search.content")}: ${text}` : ""].filter(Boolean).join(" · ");
  const where = displayPath(session.root, connections);
  return <>
    <div className="search-bar">
      <Icon name="search" />
      <span className="search-what" title={`${what} – ${where}`}><b>{what}</b> <span>– {where}</span></span>
      {session.phase === "running"
        ? <button type="button" className="tb small" onClick={() => controller.cancelSearch(path)}>{tr("search.cancel")}</button>
        : <><button type="button" className="tb small" onClick={() => controller.openSearch(w)}>{tr("search.change")}</button>
          <button type="button" className="header-icon" aria-label={tr("search.again")} title={`${tr("search.again")} (${menuShortcut("refresh", bindings, language)})`} onClick={() => controller.searchAgain(path)}><Icon name="reload" /></button></>}
    </div>
    <FilterControls w={w}><div className="panel-filter">
      <input ref={input} className="filter" type="search" value={filter} placeholder={tr("pane.filterPlaceholder")} aria-label={tr("tip.filter")}
        onFocus={() => controller.setActive(w)} onChange={event => controller.setFilter(w, event.target.value)}
        onKeyDown={event => {
          if (!["Escape", "Enter", "ArrowDown"].includes(event.key)) return;
          event.preventDefault();
          event.stopPropagation();
          if (event.key === "Escape") controller.clearFilter(w);
          focusList(w);
        }} />
      <kbd>/</kbd>
    </div></FilterControls>
  </>;
}

/** Ordner eines Treffers relativ zum Startordner: „./unterordner“. */
function relativeDir(root: string, dir: string): string {
  const prefix = root.endsWith("/") ? root : `${root}/`;
  return dir === root ? "./" : dir.startsWith(prefix) ? `./${dir.slice(prefix.length)}` : dir;
}

/** Fundstelle im Auszug. Eine weit hinten liegende Stelle beginnt kurz davor, damit sie sichtbar bleibt. */
function Match({ hit }: { hit: NonNullable<Entry["hit"]> }) {
  const tr = useT();
  if (!hit.excerpt || hit.line === null) return null;
  const chars = Array.from(hit.excerpt);
  const lead = Math.max(0, chars.findIndex(c => c.trim() !== ""));
  const from = hit.matchStart > lead + 14 ? hit.matchStart - 10 : Math.min(lead, hit.matchStart);
  const end = hit.matchStart + hit.matchLen;
  return <><span className="sr-only">{tr("search.line", { line: hit.line })}: </span>{from > lead ? "…" : ""}{chars.slice(from, hit.matchStart).join("")}<mark>{chars.slice(hit.matchStart, end).join("")}</mark>{chars.slice(end).join("")}</>;
}

function Row({ w, index, entry, root, content, selected, current }: { w: WinIdx; index: number; entry: Entry; root: string; content: boolean; selected: boolean; current: boolean }) {
  const language = useLanguage();
  const connections = useAppState(state => state.remoteConnections);
  const interaction = useEntryInteraction(w, index, entry);
  const tr = useT();
  const hit = entry.hit!;
  const dir = displayPath(hit.dir, connections);
  const date = formatDate(entry.modified, language);
  return <div id={rowId(w, index)} role="row" aria-rowindex={index + 2} aria-selected={selected}
    className={`row tv${entry.kind === "dir" ? " d" : ""}${selected ? " sel" : ""}${current ? " cur" : ""}`} {...interaction}>
    <span role="gridcell" className="fo" title={dir}><bdi>{oneLine(relativeDir(displayPath(root, connections), dir))}</bdi></span>
    <span role="gridcell" className="n"><EntryIcon entry={{ ...entry, name: hit.label }} /><span className="nm" title={hit.label}><span className="nm-start">{hit.changed && <mark>{tr("search.changed")} </mark>}{oneLine(hit.label)}</span></span></span>
    <span role="gridcell" className="num c-size">{entry.kind === "dir" ? "" : formatBytes(entry.size, language)}</span>
    <span role="gridcell" className="dt c-date" title={date}><span className="long">{date}</span><span className="short">{date.split(/[ ,]/)[0]}</span></span>
    {content ? <span role="gridcell" className="mt" title={hit.excerpt?.trim()}><Match hit={hit} /></span> : null}
  </div>;
}

export function SearchList({ w }: { w: WinIdx }) {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const session = useAppState(state => sessionOf(state, w));
  const entries = useAppState(state => visibleEntries(state, w));
  const tab = useAppState(state => activeTabOf(state, w));
  const settings = useAppState(state => state.settings);
  const active = useAppState(state => state.active === w);
  const ref = useRef<HTMLDivElement>(null);
  const rightButton = useRightButton(w, settings.rightButton === "mark", entries, tab.selection.selected);
  const rowHeight = rowHeights[settings.density] ?? rowHeights.normal;
  const [view, setView] = useState({ top: 0, height: 0 });
  const measure = () => {
    const list = ref.current;
    if (!list) return;
    setView({ top: Math.max(0, Math.floor((list.scrollTop - HEAD_HEIGHT) / rowHeight)), height: list.clientHeight });
    if (list.clientHeight) controller.setPageSize(w, Math.floor((list.clientHeight - HEAD_HEIGHT) / rowHeight) - 1);
  };
  useLayoutEffect(measure, [entries, rowHeight]);
  useEffect(() => {
    if (typeof ResizeObserver === "undefined" || !ref.current) return;
    const observer = new ResizeObserver(measure);
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, [rowHeight]);
  const focus = Math.min(tab.selection.focus, Math.max(0, entries.length - 1));
  // Die Fokuszeile kann außerhalb des gezeichneten Ausschnitts liegen: aus dem Index rechnen, nicht aus dem Element.
  useLayoutEffect(() => {
    const list = ref.current;
    if (!list?.clientHeight) return;
    const top = focus * rowHeight;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + rowHeight + HEAD_HEIGHT > list.scrollTop + list.clientHeight) list.scrollTop = top + rowHeight + HEAD_HEIGHT - list.clientHeight;
  }, [focus, entries, rowHeight]);
  useEffect(() => {
    if (active && !document.activeElement?.closest('[role="dialog"], input, .terminal-panel')) ref.current?.focus({ preventScroll: true });
  }, [active, tab.identity]);
  if (!session) return null;

  const content = !!session.options.text;
  const running = session.phase === "running";
  const sort = visibleSort(tab.sort, settings);
  const columns: { key: SortKey; label: string; className: string }[] = [
    { key: "folder", label: tr("search.colFolder"), className: "" },
    { key: "name", label: tr("search.colFile"), className: "" },
    { key: "size", label: tr("column.size"), className: "numeric c-size" },
    { key: "modified", label: tr("column.modified"), className: "numeric c-date" },
    ...(content ? [{ key: "match" as const, label: tr("search.colMatch"), className: "" }] : []),
  ];
  const { first, last } = rowWindow(entries.length, view.top, view.height, rowHeight);
  const info = summary(tab.selection, entries);
  const focused = entries[focus]?.hit;
  const found = session.entries.length;
  return <>
    {session.note ? <div className="search-note" role="status"><span><strong>{tr("search.incomplete")}.</strong> {tr(session.note)}</span></div> : null}
    <div ref={ref} {...rightButton} className={`list hits${content ? " content" : ""}`} role="grid" tabIndex={0} aria-label={tr("search.results")} aria-multiselectable="true" aria-rowcount={entries.length + 1}
      aria-activedescendant={entries.length ? rowId(w, focus) : undefined} onFocus={() => controller.setActive(w)} onScroll={measure}
      onContextMenu={event => { event.preventDefault(); controller.openContextMenu(w, null, event.clientX, event.clientY); }}>
      <div role="row" className="head tv">{columns.map(column => {
        const on = sort.key === column.key;
        return <span key={column.key} role="columnheader" className={`${on ? "s " : ""}${column.className}`} aria-sort={on ? (sort.direction === "asc" ? "ascending" : "descending") : "none"}>
          <button type="button" title={tr("tip.sortBy", { column: column.label })} onMouseDown={event => event.preventDefault()} onClick={() => controller.sortBy(w, column.key)}>
            {column.label}{on ? <Icon name={sort.direction === "asc" ? "sortUp" : "down"} size={12} className="arrow" /> : null}
          </button>
        </span>;
      })}</div>
      <ListBody w={w}>
        <div className="row-spacer" style={{ height: first * rowHeight }} />
        {entries.slice(first, last).map((entry, i) => <Row key={entry.name} w={w} index={first + i} entry={entry} root={session.root} content={content}
          selected={tab.selection.selected.has(entry.name)} current={first + i === focus} />)}
        <div className="row-spacer" style={{ height: (entries.length - last) * rowHeight }} />
        {running ? <div className="pane-msg">{tr("search.running")}</div>
          : session.phase === "failed" ? <div className="pane-msg error" role="alert">{session.error}</div>
          : found === 0 ? <div className="pane-msg"><b>{tr("search.none")}</b><br />{tr("search.noneHint")}</div>
          : entries.length === 0 ? <div className="pane-msg">{tr("pane.noMatches")}</div> : null}
      </ListBody>
    </div>
    <div className="foot" role="status">
      <span className="tabular-nums">{info.selectedCount
        ? `${tr("status.selected", { selected: info.selectedCount, total: info.totalCount })} · ${tr("status.selectedSize", { size: formatBytes(info.selectedBytes, language) })}`
        : running ? tr("search.running") : session.phase === "failed" ? "" : tr("search.found", { count: found })}</span>
      <span className="status-context search-what">{focused?.line ? `${focused.label}, ${tr("search.line", { line: focused.line })}` : ""}</span>
    </div>
  </>;
}
