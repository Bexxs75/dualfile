import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useAppState, useController, useT } from "../app/context";
import type { PaletteCommand } from "../app/commands";
import { COMMAND_GROUPS, matchCommand } from "../app/commands";
import { applyEdit, assignable, cleanText, fitCount, MAX_BUTTONS, MAX_TEXT, move } from "../state/toolbarButtons";
import type { ToolbarButton } from "../ipc/types";
import { HeaderMenu } from "./HeaderMenu";
import { Icon, isIconName, type IconName } from "./Icon";
import { Modal } from "./Modal";

const PICK: IconName[] = ["dir", "file", "copy", "swap", "wide", "edit", "rename", "search", "compare", "archive", "text", "code", "image", "images", "music", "film", "terminal", "app", "keyboard", "computer", "server", "network", "cloud", "connect", "disk", "usb", "home", "downloads", "trash", "pin", "history", "reload", "preview", "list", "grid", "columns", "hidden", "tools", "settings", "plus", "check"];
const iconOf = (name: string): IconName => isIconName(name) ? name : "tools";
/** Holding Enter must not trigger a button over and over (external tools would start many processes). */
const noRepeat = (e: KeyboardEvent) => { if (e.repeat && e.key === "Enter") e.preventDefault(); };
type Menu = { x: number; y: number; index: number | null; back: HTMLElement | null };
type Edit = { original: ToolbarButton | null };

export function ToolbarButtons({ commands, bar }: { commands: PaletteCommand[]; bar: RefObject<HTMLDivElement | null> }) {
  const tr = useT(), controller = useController();
  const state = useAppState(s => s);
  const buttons: ToolbarButton[] = state.settings.toolbarButtons ?? [];
  const save = (update: (list: ToolbarButton[]) => ToolbarButton[]) => controller.updateSettings(s => ({ ...s, toolbarButtons: update(s.toolbarButtons ?? []) }));
  const [menu, setMenu] = useState<Menu | null>(null);
  const [edit, setEdit] = useState<Edit | null>(null);
  const [manage, setManage] = useState(false);
  const [removed, setRemoved] = useState<{ button: ToolbarButton; index: number } | null>(null);
  const [hold, setHold] = useState(false);
  const undoRef = useRef<HTMLButtonElement>(null);
  const [fit, setFit] = useState(buttons.length);
  const measure = useRef<HTMLDivElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const byId = new Map(commands.map(c => [c.id, c]));
  const view = buttons.map((button, index) => {
    const command = byId.get(button.command);
    const text = button.text || command?.title || tr("toolbar.missing");
    const off = command ? !command.enabled(state) : false;
    const tip = !command ? `${text}: ${tr("toolbar.missingTip")}` : `${text === command.title ? "" : `${text}: `}${command.title}${command.shortcut ? ` (${command.shortcut})` : ""}${off ? ` – ${tr("toolbar.unavailable")}` : ""}`;
    return { button, index, command, text, off, tip };
  });
  const signature = view.map(v => `${v.text}|${v.button.icon}`).join("\n") + state.settings.theme + state.settings.fontSize;
  useLayoutEffect(() => {
    // Not `bar`: on the first mount the parent's ref is still empty here, so nothing would be measured.
    const el = host.current?.parentElement;
    if (!el || !buttons.length) return;
    const update = () => {
      const style = getComputedStyle(el), gap = parseFloat(style.columnGap) || 0;
      let fixed = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
      for (const child of el.children) {
        if (child === host.current || child.classList.contains("sp")) { fixed += gap; continue; }
        if (child === measure.current) continue;
        fixed += (child.classList.contains("command-placeholder") ? 120 : child.getBoundingClientRect().width) + parseFloat(getComputedStyle(child).marginRight || "0") + gap;
      }
      const parts = [...measure.current!.children].map(c => c.getBoundingClientRect().width);
      const more = parts.pop() ?? 0;
      setFit(fitCount(parts, el.clientWidth - fixed, gap, more));
    };
    update();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(update);
    observer.observe(el); observer.observe(measure.current!);
    for (const child of el.children) if (!child.classList.contains("command-placeholder")) observer.observe(child);
    void document.fonts?.ready.then(update);
    return () => observer.disconnect();
  }, [signature, commands.length]);

  // Right click anywhere on the bar; Shift+F10 / menu key while the focus is on the bar.
  useEffect(() => {
    const el = bar.current;
    if (!el) return;
    const indexOf = (target: EventTarget | null) => { const v = (target as HTMLElement).closest<HTMLElement>("[data-own]")?.dataset.own; return v === undefined ? null : Number(v); };
    const open = (event: MouseEvent) => {
      if ((event.target as HTMLElement).closest('[role="menu"]')) return;
      event.preventDefault();
      setMenu({ x: event.clientX, y: event.clientY, index: indexOf(event.target), back: document.activeElement as HTMLElement });
    };
    const key = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
      event.preventDefault(); event.stopPropagation();
      const r = (event.target as HTMLElement).getBoundingClientRect();
      setMenu({ x: r.left, y: r.bottom + 2, index: indexOf(event.target), back: event.target as HTMLElement });
    };
    const customize = () => setManage(true);
    el.addEventListener("contextmenu", open); el.addEventListener("keydown", key);
    document.addEventListener("dualfile:toolbar", customize);
    return () => { el.removeEventListener("contextmenu", open); el.removeEventListener("keydown", key); document.removeEventListener("dualfile:toolbar", customize); };
  }, []);
  const remove = (index: number) => { setHold(false); setRemoved({ button: buttons[index]!, index }); save(list => list.filter((_, i) => i !== index)); };
  const full = buttons.length >= MAX_BUTTONS;
  const canUndo = !!removed && !full;
  // The notice only counts down while it can be used: not behind a dialog, not while focused or hovered.
  const counting = !!removed && !manage && !edit && !hold;
  useEffect(() => { if (!counting) return; const t = setTimeout(() => setRemoved(null), 8000); return () => clearTimeout(t); }, [counting, removed]);
  /** After the next render: the button itself, else the overflow menu, else the command field. */
  const focusOwn = (index: number) => requestAnimationFrame(() => {
    const el = host.current?.querySelector<HTMLElement>(`[data-own="${index}"]`) ?? host.current?.querySelector<HTMLElement>(".header-menu > button") ?? bar.current?.querySelector<HTMLElement>(".command-placeholder");
    el?.focus();
  });
  const focusUndo = () => requestAnimationFrame(() => undoRef.current?.focus());
  const run = (v: typeof view[number]) => { if (!v.command) setEdit({ original: v.button }); else if (!v.off) v.command.execute(); };
  const face = (v: typeof view[number]) => <><Icon name={v.command ? iconOf(v.button.icon) : "broken"} /><span className="own-text">{v.text}</span></>;
  const cls = (v: typeof view[number]) => `header-chip own-button${v.command ? "" : " missing"}`;
  const customizeItem = { label: tr("toolbar.customize"), icon: "settings" as const, action: () => setManage(true) };
  return <>
    <div className="own-buttons" ref={host} onKeyDownCapture={noRepeat}>
      {view.slice(0, fit).map(v => <button key={v.index} type="button" className={cls(v)} data-own={v.index} title={v.tip} aria-label={v.text} aria-disabled={v.off || undefined} aria-description={v.tip}
        onMouseDown={e => e.preventDefault()} onClick={() => run(v)}>{face(v)}</button>)}
      {fit < view.length && <HeaderMenu portal label={tr("toolbar.more", { count: view.length - fit })} title={tr("toolbar.more", { count: view.length - fit })}
        items={[...view.slice(fit).map(v => ({ label: v.text, icon: v.command ? iconOf(v.button.icon) : "broken" as const, hint: v.command ? v.command.shortcut : tr("toolbar.missing"), action: () => run(v), disabled: v.off, reason: tr("toolbar.unavailable") })), { kind: "separator" as const }, customizeItem]}>
        <span aria-hidden="true">+{view.length - fit}</span></HeaderMenu>}
    </div>
    <div className="own-measure" ref={measure} aria-hidden="true">
      {view.map(v => <span key={v.index} className={cls(v)}>{face(v)}</span>)}
      <span className="header-chip">+{view.length}<Icon name="down" /></span>
    </div>
    {menu && <BarMenu menu={menu} count={buttons.length} full={full} name={menu.index === null ? "" : view[menu.index]?.text ?? ""} onClose={focus => { setMenu(null); if (focus) menu.back?.focus?.(); }}
      onAction={kind => {
        const i = menu.index;
        const keyboard = !!menu.back && !!bar.current?.contains(menu.back);
        if (kind === "new") setEdit({ original: null });
        else if (kind === "manage") setManage(true);
        else if (i === null) return;
        else if (kind === "edit") setEdit({ original: buttons[i]! });
        else if (kind === "remove") { remove(i); if (keyboard) focusUndo(); }
        else { const to = i + (kind === "left" ? -1 : 1); save(list => move(list, i, to)); if (keyboard) focusOwn(to); }
      }} />}
    {manage && createPortal(<Manage view={view} full={full} undoRef={undoRef} canUndo={canUndo} onClose={() => setManage(false)} onEdit={index => setEdit({ original: index === null ? null : buttons[index]! })} onMove={(a, b) => save(l => move(l, a, b))} onRemove={index => { remove(index); focusUndo(); }} onUndo={undo} iconOf={iconOf} />, document.body)}
    {edit && createPortal(<ButtonDialog commands={commands.filter(c => assignable(c.id))} initial={edit.original} onClose={() => setEdit(null)}
      onSave={button => { save(list => applyEdit(list, edit.original, button)); setEdit(null); }} />, document.body)}
    {canUndo && !manage && !edit && createPortal(<div className="toasts own-undo"><div className="toast" role="status" onMouseEnter={() => setHold(true)} onMouseLeave={() => setHold(false)} onFocus={() => setHold(true)} onBlur={() => setHold(false)}
      onKeyDown={e => { noRepeat(e); if (e.key !== "Escape") return; e.preventDefault(); e.stopPropagation(); const i = removed!.index; setHold(false); setRemoved(null); focusOwn(Math.min(i, buttons.length - 1)); }}>{tr("toolbar.removed")} <button ref={undoRef} type="button" className="tb small" onClick={() => { const i = removed!.index, focused = document.activeElement === undoRef.current; undo(); setHold(false); if (focused) focusOwn(i); }}>{tr("sidebar.undo")}</button></div></div>, document.body)}
  </>;
  function undo(): number { if (!removed) return 0; const r = removed; save(list => { if (list.length >= MAX_BUTTONS) return list; const n = [...list]; n.splice(r.index, 0, r.button); return n; }); setRemoved(null); return r.index; }
}

type Kind = "new" | "manage" | "edit" | "left" | "right" | "remove";
function BarMenu({ menu, count, full, name, onClose, onAction }: { menu: Menu; count: number; full: boolean; name: string; onClose: (focus: boolean) => void; onAction: (kind: Kind) => void }) {
  const tr = useT(), ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = ref.current!;
    el.style.left = `${Math.max(4, Math.min(menu.x, innerWidth - el.offsetWidth - 4))}px`;
    el.style.top = `${Math.max(4, Math.min(menu.y, innerHeight - el.offsetHeight - 4))}px`;
    el.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
    const close = () => onClose(false);
    addEventListener("resize", close); return () => removeEventListener("resize", close);
  }, []);
  const item = (kind: Kind, text: string, disabled = false, danger = false, reason = "") => <button type="button" role="menuitem" disabled={disabled} className={danger ? "danger" : undefined} onClick={() => { onClose(true); onAction(kind); }}><span className="ctx-label">{text}</span>{disabled && reason && <small className="menu-reason">{reason}</small>}</button>;
  const i = menu.index;
  return createPortal(<div className="menu-backdrop" onMouseDown={() => onClose(true)} onContextMenu={e => { e.preventDefault(); onClose(true); }}>
    <div ref={ref} className="ctx" role="menu" aria-label={tr("ui.toolbar")} onMouseDown={e => e.stopPropagation()} onKeyDownCapture={noRepeat} onKeyDown={e => {
      const list = [...ref.current!.querySelectorAll<HTMLElement>("button:not(:disabled)")], at = list.indexOf(document.activeElement as HTMLElement);
      if (e.key === "ArrowDown") list[(at + 1) % list.length]?.focus();
      else if (e.key === "ArrowUp") list[(at - 1 + list.length) % list.length]?.focus();
      else if (e.key === "Home") list[0]?.focus();
      else if (e.key === "End") list.at(-1)?.focus();
      else if (e.key === "Escape" || e.key === "Tab") onClose(true);
      else return;
      e.preventDefault(); e.stopPropagation();
    }}>
      {i !== null && <><div className="ctx-heading"><strong>{name}</strong></div><div className="ctx-group">
        {item("edit", tr("toolbar.edit"))}{item("left", tr("toolbar.left"), i === 0)}{item("right", tr("toolbar.right"), i === count - 1)}{item("remove", tr("toolbar.remove"))}
        <div role="separator" className="header-menu-separator" /></div></>}
      <div className="ctx-group">{item("new", tr("toolbar.new"), full, false, tr("toolbar.full", { count: MAX_BUTTONS }))}{item("manage", tr("toolbar.customize"))}</div>
    </div>
  </div>, document.body);
}

function Manage({ view, full, undoRef, canUndo, onClose, onEdit, onMove, onRemove, onUndo, iconOf }: { view: { button: ToolbarButton; index: number; command?: PaletteCommand; text: string }[]; full: boolean; undoRef: RefObject<HTMLButtonElement | null>; canUndo: boolean; onClose: () => void; onEdit: (i: number | null) => void; onMove: (a: number, b: number) => void; onRemove: (i: number) => void; onUndo: () => number; iconOf: (n: string) => IconName }) {
  const tr = useT(), list = useRef<HTMLUListElement>(null);
  const [follow, setFollow] = useState<{ row: number; act: string } | null>(null);
  useLayoutEffect(() => {
    if (!follow) return;
    const row = list.current?.children[Math.min(follow.row, view.length - 1)];
    (row?.querySelector<HTMLElement>(`[data-act="${follow.act}"]:not(:disabled)`) ?? row?.querySelector<HTMLElement>("button:not(:disabled)"))?.focus();
    setFollow(null);
  }, [follow]);
  const shift = (i: number, d: number, act: string) => { onMove(i, i + d); setFollow({ row: i + d, act }); };
  return <Modal onKeyDown={noRepeat} title={tr("toolbar.customizeTitle")} className="toolbar-dialog" onClose={onClose} footer={<>
    <button type="button" className="tb own-new" data-autofocus disabled={full} onClick={() => onEdit(null)}><Icon name="plus" />{tr("toolbar.new")}</button>
    {canUndo ? <span role="status" className="own-removed">{tr("toolbar.removed")} <button ref={undoRef} type="button" className="tb small" onClick={() => setFollow({ row: onUndo(), act: "remove" })}>{tr("sidebar.undo")}</button></span> : null}
    <button type="button" className="tb primary" onClick={onClose}>{tr("action.close")}</button></>}>
    {view.length === 0 ? <p className="own-empty">{tr("toolbar.empty")}</p> : <ul className="own-list" ref={list}>{view.map((v, i) => <li key={i}>
      <Icon name={v.command ? iconOf(v.button.icon) : "broken"} />
      <span className="own-names"><strong>{v.text}</strong>{v.command?.title !== v.text && <small>{v.command ? v.command.title : tr("toolbar.missingTip")}</small>}</span>
      <button type="button" className="header-icon" data-act="up" disabled={i === 0} aria-label={`${v.text}: ${tr("toolbar.up")}`} title={tr("toolbar.up")} onClick={() => shift(i, -1, "up")}><Icon name="sortUp" /></button>
      <button type="button" className="header-icon" data-act="down" disabled={i === view.length - 1} aria-label={`${v.text}: ${tr("toolbar.down")}`} title={tr("toolbar.down")} onClick={() => shift(i, 1, "down")}><Icon name="down" /></button>
      <button type="button" className="header-icon" data-act="edit" aria-label={`${v.text}: ${tr("toolbar.edit")}`} title={tr("toolbar.edit")} onClick={() => onEdit(i)}><Icon name="edit" /></button>
      <button type="button" className="header-icon" data-act="remove" aria-label={`${v.text}: ${tr("toolbar.remove")}`} title={tr("toolbar.remove")} onClick={() => onRemove(i)}><Icon name="trash" /></button>
    </li>)}</ul>}
  </Modal>;
}

function ButtonDialog({ commands, initial, onClose, onSave }: { commands: PaletteCommand[]; initial: ToolbarButton | null; onClose: () => void; onSave: (button: ToolbarButton) => void }) {
  const tr = useT(), id = useId(), list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [command, setCommand] = useState(initial?.command ?? "");
  const [text, setText] = useState(initial?.text ?? "");
  const [icon, setIcon] = useState(initial?.icon ?? "");
  const [error, setError] = useState(false);
  const chosen = commands.find(c => c.id === command);
  const matches = commands.filter(c => matchCommand(c.title, query));
  const groups = COMMAND_GROUPS.map(g => ({ g, items: matches.filter(c => c.group === g) })).filter(x => x.items.length);
  const flat = groups.flatMap(x => x.items);
  const at = flat.findIndex(c => c.id === command);
  const shown: IconName = icon ? iconOf(icon) : chosen?.icon ?? "tools";
  const icons = [...new Set([...[chosen?.icon, icon ? iconOf(icon) : undefined].filter((n): n is IconName => !!n && !PICK.includes(n)), ...PICK])];
  const textRef = useRef<HTMLInputElement>(null), refocus = useRef(false);
  const pick = (c: PaletteCommand) => { refocus.current = document.activeElement === textRef.current; setCommand(c.id); setError(false); };
  // The text field is mounted anew with the first command (see its key); it must not lose the focus then.
  useLayoutEffect(() => { if (refocus.current) textRef.current?.focus(); refocus.current = false; }, [command]);
  useEffect(() => { list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: "nearest" }); }, [command, query]);
  return <Modal onKeyDown={noRepeat} title={tr(initial ? "toolbar.editTitle" : "toolbar.newTitle")} className="toolbar-dialog" onClose={onClose} footer={<>
    <button type="button" className="tb" onClick={onClose}>{tr("action.cancel")}</button>
    <button type="submit" form={`${id}f`} className="tb primary">{tr(initial ? "toolbar.save" : "toolbar.add")}</button></>}>
    <form id={`${id}f`} className="own-form" onSubmit={e => { e.preventDefault(); if (!chosen) { setError(true); return; } onSave({ command, text: cleanText(text), icon: shown }); }}>
      <div className="own-step"><label htmlFor={`${id}q`}>{tr("toolbar.command")}</label>
        <div className="own-picker">
          <div className="palette-search"><Icon name="search" /><input id={`${id}q`} data-autofocus role="combobox" aria-expanded="true" aria-autocomplete="list" aria-controls={`${id}l`} aria-invalid={error || undefined} aria-describedby={error ? `${id}e` : undefined}
            aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined} value={query} placeholder={tr("toolbar.commandSearch")} onChange={e => setQuery(e.target.value)} onKeyDown={e => {
              if (e.key === "Enter" && query && at < 0) { e.preventDefault(); e.stopPropagation(); if (flat[0]) pick(flat[0]); return; }
              if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
              e.preventDefault(); e.stopPropagation(); if (flat.length) pick(flat[at < 0 ? 0 : (at + (e.key === "ArrowDown" ? 1 : -1) + flat.length) % flat.length]!);
            }} /></div>
          <div className="palette-list" role="listbox" id={`${id}l`} ref={list} aria-label={tr("toolbar.command")}>
            {groups.map(({ g, items }) => <div role="group" aria-label={tr(`palette.${g}`)} key={g}><div className="palette-heading" aria-hidden="true">{tr(`palette.${g}`)}</div>
              {items.map(c => <div key={c.id} id={`${id}-${flat.indexOf(c)}`} role="option" aria-selected={c.id === command} className="palette-option" onMouseDown={e => e.preventDefault()} onClick={() => pick(c)}><Icon name={c.icon} /><span>{c.title}</span>{c.id === command && <Icon name="check" />}</div>)}</div>)}
            {!flat.length && <p role="status" className="own-empty">{tr("palette.empty")}</p>}
          </div></div>
        {error && <p id={`${id}e`} role="alert" className="field-error">{tr("toolbar.commandRequired")}</p>}
        {initial && !chosen && !error && <p className="field-error">{tr("toolbar.missingTip")}</p>}</div>
      <div className="own-step"><label htmlFor={`${id}t`}>{tr("toolbar.text")}</label>{/* Remount once: WebKit draws a placeholder that was empty at first cut off at the top. */}<input ref={textRef} key={chosen ? "named" : "empty"} id={`${id}t`} className="own-input" maxLength={MAX_TEXT} value={text} placeholder={chosen?.title ?? ""} aria-describedby={`${id}h`} onChange={e => setText(e.target.value)} /><small id={`${id}h`}>{tr("toolbar.textHint")}</small></div>
      <div className="own-step"><span id={`${id}i`}>{tr("toolbar.icon")}</span><div className="own-icons" role="radiogroup" aria-labelledby={`${id}i`} onKeyDown={e => {
        const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]; if (!d) return;
        e.preventDefault(); e.stopPropagation(); const n = (icons.indexOf(shown) + d + icons.length) % icons.length; setIcon(icons[n]!); (e.currentTarget.children[n] as HTMLElement).focus();
      }}>{icons.map(n => <button key={n} type="button" role="radio" aria-checked={n === shown} tabIndex={n === shown ? 0 : -1} aria-label={tr(`toolbar.icon.${n}` as never)} title={tr(`toolbar.icon.${n}` as never)} onClick={() => setIcon(n)}><Icon name={n} /></button>)}</div></div>
      <div className="own-step own-preview"><span>{tr("toolbar.preview")}</span><span className="header-chip own-button"><Icon name={shown} /><span className="own-text">{text.trim() || chosen?.title || "…"}</span></span></div>
    </form>
  </Modal>;
}
