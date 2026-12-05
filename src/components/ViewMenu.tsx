import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { useAppState, useController, useLanguage, useT } from "../app/context";
import type { WinIdx } from "../app/state";
import type { TranslationKey } from "../i18n";
import type { ThumbSize } from "../ipc/types";
import { viewShortcut, type ViewKey } from "../state/keymap";
import { Icon } from "./Icon";

/** Schaltfläche in der Pfadzeile (#43): Details/Miniaturen, Größe, Merken je Ordner, Neu laden. */
export function ViewMenu({ w }: { w: WinIdx }) {
  const controller = useController(), tr = useT(), language = useLanguage();
  const view = useAppState(state => state.view[w]);
  const remember = useAppState(state => state.settings.thumbRememberView !== false);
  const defaultSize = useAppState(state => state.settings.thumbSize ?? "m");
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ top: 0, left: 0 });
  const id = useId();
  const size: ThumbSize = view.size ?? defaultSize;
  const thumbs = view.mode === "thumbs";
  const close = (refocus = true) => { setOpen(false); if (refocus) trigger.current?.focus(); };
  useLayoutEffect(() => {
    if (!open) return;
    const rect = trigger.current?.getBoundingClientRect();
    const width = menu.current?.offsetWidth ?? 260, height = menu.current?.offsetHeight ?? 0;
    if (rect) setPosition({ top: Math.max(4, Math.min(rect.bottom + 4, window.innerHeight - height - 4)), left: Math.max(4, Math.min(rect.right - width, window.innerWidth - width - 4)) });
  }, [open]);
  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLElement>('[aria-checked="true"], button:not(:disabled)')?.focus();
    const outside = (event: PointerEvent) => { if (!menu.current?.contains(event.target as Node) && !trigger.current?.contains(event.target as Node)) setOpen(false); };
    const away = () => setOpen(false);
    document.addEventListener("pointerdown", outside);
    window.addEventListener("resize", away);
    return () => { document.removeEventListener("pointerdown", outside); window.removeEventListener("resize", away); };
  }, [open]);
  const run = (action: () => void) => () => { close(); action(); };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const buttons = [...(menu.current?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? [])];
    const index = buttons.indexOf(document.activeElement as HTMLElement);
    if (event.key === "ArrowDown") buttons[(index + 1) % buttons.length]?.focus();
    else if (event.key === "ArrowUp") buttons[(index - 1 + buttons.length) % buttons.length]?.focus();
    else if (event.key === "Home") buttons[0]?.focus();
    else if (event.key === "End") buttons[buttons.length - 1]?.focus();
    else if (event.key === "Escape") close();
    else if (event.key === "Tab") setOpen(false);
    else return;
    if (event.key !== "Tab") event.preventDefault();
    event.stopPropagation();
  };
  const item = (text: TranslationKey, checked: boolean | undefined, action: () => void, key?: ViewKey, disabled?: boolean, radio = true) => (
    <button key={text} type="button" role={checked === undefined ? "menuitem" : radio ? "menuitemradio" : "menuitemcheckbox"} aria-checked={checked} disabled={disabled} onClick={run(action)}>
      <span className="ctx-label"><span className="ck" aria-hidden="true">{checked ? <Icon name="check" size={14} /> : null}</span>{tr(text)}</span>
      {key && <kbd>{viewShortcut(key, language)}</kbd>}
    </button>
  );
  return <>
    <button ref={trigger} type="button" className={`header-icon view-btn${thumbs ? " on" : ""}`} aria-haspopup="menu" aria-expanded={open} aria-controls={open ? id : undefined}
      aria-label={`${tr("view.mode")}: ${tr(thumbs ? "view.thumbs" : "view.details")}`} title={`${tr("view.tip")} (${viewShortcut(thumbs ? "details" : "thumbs", language)})`}
      onClick={() => setOpen(!open)} onKeyDown={event => { if (event.key === "ArrowDown") { event.preventDefault(); setOpen(true); } }}>
      <Icon name={thumbs ? "grid" : "list"} />
    </button>
    {open && createPortal(<div ref={menu} id={id} className="ctx view-ctx" role="menu" aria-label={tr("view.mode")} style={{ top: position.top, left: position.left, zIndex: 35 }} onKeyDown={onKeyDown}>
      <div className="ctx-group" role="none">
        {item("view.details", !thumbs, () => controller.setViewMode(w, "details"), "details")}
        {item("view.thumbs", thumbs, () => controller.setViewMode(w, "thumbs"), "thumbs")}
      </div>
      <div className="ctx-group" role="group" aria-labelledby={`${id}-size`}>
        <div role="separator" className="header-menu-separator" />
        <div className="ctx-title" id={`${id}-size`}>{tr("view.size")}</div>
        {item("view.size.s", thumbs && size === "s", () => controller.setThumbSize(w, "s"), "smaller")}
        {item("view.size.m", thumbs && size === "m", () => controller.setThumbSize(w, "m"))}
        {item("view.size.l", thumbs && size === "l", () => controller.setThumbSize(w, "l"), "larger")}
      </div>
      <div className="ctx-group" role="none">
        <div role="separator" className="header-menu-separator" />
        {item("view.remember", remember && !view.forget, () => controller.setViewRemember(w, view.forget), undefined, !remember, false)}
        {item("view.reload", undefined, () => controller.reloadThumbnails(w), undefined, !thumbs)}
      </div>
    </div>, document.body)}
  </>;
}
