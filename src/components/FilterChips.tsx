import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useAppState, useController, useT } from "../app/context";
import { activeTabOf, visibleEntries, type WinIdx } from "../app/state";
import type { FilterChips as Chips, SavedFilter } from "../ipc/types";
import { FILE_GROUPS } from "../state/fileGroup";
import { hasChips, parseExtensions, validExtensions } from "../state/filter";
import { Modal } from "./Modal";

function FilterPopover({ label, children }: { label: string; children: ReactNode }) {
  const tr = useT();
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null), body = useRef<HTMLDivElement>(null);
  const id = useId();
  const [position, setPosition] = useState({ top: 0, left: 0 });
  const close = () => { setOpen(false); trigger.current?.focus(); };
  useEffect(() => {
    if (!open) return;
    const rect = trigger.current!.getBoundingClientRect();
    setPosition({ top: rect.bottom + 4, left: Math.max(4, Math.min(rect.left, window.innerWidth - 280)) });
    body.current?.querySelector<HTMLElement>("input, button")?.focus();
    const outside = (e: PointerEvent) => { if (!body.current?.contains(e.target as Node) && !trigger.current?.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("pointerdown", outside);
    window.addEventListener("resize", close);
    return () => { document.removeEventListener("pointerdown", outside); window.removeEventListener("resize", close); };
  }, [open]);
  return <><button type="button" ref={trigger} aria-label={tr("filters.choose", { type: label })} aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen(!open)}>{label}</button>
    {open && createPortal(<div ref={body} id={id} role="dialog" aria-label={label} className="filter-popover" style={position} onKeyDown={e => {
      e.stopPropagation();
      if (e.key === "Escape") { e.preventDefault(); close(); return; }
      const items = [...body.current!.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
      const index = items.indexOf(document.activeElement as HTMLElement);
      if (["ArrowDown", "ArrowUp", "Tab"].includes(e.key)) {
        e.preventDefault();
        const step = e.key === "ArrowUp" || (e.key === "Tab" && e.shiftKey) ? -1 : 1;
        items[(index + step + items.length) % items.length]?.focus();
      } else if (e.key === "Enter" && document.activeElement instanceof HTMLInputElement && document.activeElement.type === "checkbox") {
        e.preventDefault(); document.activeElement.click();
      }
    }}>{children}</div>, document.body)}</>;
}

export function FilterNameDialog({ filter, onSave, onClose }: { filter?: SavedFilter; onSave: (name: string) => void; onClose: () => void }) {
  const tr = useT(), [name, setName] = useState(filter?.name ?? "");
  const valid = name.trim().length > 0 && [...name.trim()].length <= 60;
  return <Modal title={tr(filter ? "filters.rename" : "filters.save")} onClose={onClose}>
    <form onSubmit={e => { e.preventDefault(); if (valid) onSave(name.trim()); }}>
      <label>{tr("filters.name")}<input data-autofocus required value={name} onChange={e => setName(e.target.value)} /></label>
      <div className="filter-dialog-actions"><button type="button" onClick={onClose}>{tr("action.cancel")}</button><button type="submit" disabled={!valid}>{tr("filters.confirm")}</button></div>
    </form>
  </Modal>;
}

function Extensions({ value, onChange }: { value: string[]; onChange: (value: string[]) => void }) {
  const tr = useT(), [text, setText] = useState(value.join(", "));
  const parsed = parseExtensions(text), valid = validExtensions(parsed);
  return <form onSubmit={e => { e.preventDefault(); if (valid) onChange(parsed); }}>
    <label>{tr("filters.extensions")}<input value={text} aria-invalid={!valid} onChange={e => setText(e.target.value)} /></label>
    <p>{tr("filters.extensionHelp")}</p>
    <button type="submit" disabled={!valid}>{tr("filters.apply")}</button>
  </form>;
}

export function FilterControls({ w, children }: { w: WinIdx; children: ReactNode }) {
  const tr = useT(), controller = useController();
  const tab = useAppState(s => activeTabOf(s, w));
  const detected = useAppState(s => s.contentKinds[w]);
  const visible = useAppState(s => visibleEntries(s, w));
  const savedCount = useAppState(s => s.settings.savedFilters?.length ?? 0);
  const [saving, setSaving] = useState(false);
  const chips = tab.chips ?? {};
  const active = hasChips(chips) || !!tab.filter;
  const groupLabel = chips.groups?.map(g => tr(g === "other" ? "filters.group.otherFiles" : `filters.group.${g}`)).join(", ");
  const params = { checked: detected.checked, total: detected.total };
  const status = detected.mode === "extensionOnly"
    ? tr(detected.reason === "remote" || detected.reason === "network" ? "filters.kindStatus.networkOnly"
      : detected.reason === "archive" ? "filters.kindStatus.archiveOnly"
        : detected.reason === "trash" ? "filters.kindStatus.trashOnly" : "filters.kindStatus.unknownOnly")
    : !detected.total ? ""
      : detected.mode === "checking" ? tr("filters.kindStatus.checking", params)
      : detected.mode === "content" ? tr(detected.partial ? "filters.kindStatus.partial" : "filters.kindStatus.content", params) : "";
  const visibleMarks = visible.reduce((count, entry) => count + Number(tab.selection.selected.has(entry.name)), 0);
  const hiddenMarks = tab.selection.selected.size - visibleMarks;
  const change = (patch: Partial<Chips>) => controller.setChips(w, { ...chips, ...patch });
  const remove = (key: keyof Chips) => change({ [key]: undefined });
  const size = ["small", "medium", "large"] as const, modified = ["today", "week", "month", "year"] as const;
  return <div className="filter-controls" onFocus={() => controller.setActive(w)} onKeyDown={e => {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); controller.clearFilter(w); }
  }}>
    <div className="filter-tools">{children}
      <FilterPopover label={tr("filters.groups")}>
        {FILE_GROUPS.map(group => <label key={group}><input type="checkbox" checked={chips.groups?.includes(group) ?? false} onChange={e => change({ groups: e.target.checked ? [...(chips.groups ?? []), group] : chips.groups?.filter(g => g !== group) })} />{tr(group === "other" ? "filters.group.otherFiles" : `filters.group.${group}`)}</label>)}
        {status && <p role="status" aria-live="polite" className="muted">{status}</p>}
      </FilterPopover>
      <FilterPopover label={tr("filters.size")}>{size.map(value => <button key={value} aria-pressed={chips.size === value} onClick={() => change({ size: chips.size === value ? undefined : value })}>{tr(`filters.size.${value}`)}</button>)}</FilterPopover>
      <FilterPopover label={tr("filters.modified")}>{modified.map(value => <button key={value} aria-pressed={chips.modified === value} onClick={() => change({ modified: chips.modified === value ? undefined : value })}>{tr(`filters.modified.${value}`)}</button>)}</FilterPopover>
      <FilterPopover label={tr("filters.extensions")}><Extensions value={chips.extensions ?? []} onChange={extensions => change({ extensions })} /></FilterPopover>
      <button disabled={!active || savedCount >= 50} title={savedCount >= 50 ? tr("filters.limit") : undefined} onClick={() => setSaving(true)}>{tr("filters.save")}</button>
    </div>
    {active && <div className="filter-active" aria-label={tr("filters.active")}>
      {!!chips.groups?.length && <button onClick={() => remove("groups")}
        aria-label={[tr("filters.removeKind", { groups: groupLabel ?? "" }), status].filter(Boolean).join(" · ")}>
        {tr("filters.groups")}: {groupLabel} ×{detected.mode === "extensionOnly" && ` · ${tr("filters.kindStatus.short")}`}
      </button>}
      {hiddenMarks > 0 && <span role="status" className="muted">{tr("filters.hiddenMarked", { count: hiddenMarks })}</span>}
      {chips.size && <button onClick={() => remove("size")}>{tr("filters.size")}: {tr(`filters.size.${chips.size}`)} ×</button>}
      {chips.modified && <button onClick={() => remove("modified")}>{tr("filters.modified")}: {tr(`filters.modified.${chips.modified}`)} ×</button>}
      {!!chips.extensions?.length && <button onClick={() => remove("extensions")}>{tr("filters.extensions")}: {chips.extensions.join(", ")} ×</button>}
      <button onClick={() => controller.clearFilter(w)}>{tr("filters.clear")}</button>
    </div>}
    {saving && <FilterNameDialog onClose={() => setSaving(false)} onSave={name => {
      controller.updateSettings(s => (s.savedFilters?.length ?? 0) >= 50 ? s : ({ ...s, savedFilters: [...(s.savedFilters ?? []), { id: crypto.randomUUID(), name, text: tab.filter, chips: structuredClone(chips) }] }));
      setSaving(false);
    }} />}
  </div>;
}
