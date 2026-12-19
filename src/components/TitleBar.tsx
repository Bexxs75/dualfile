import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import config from "../../src-tauri/tauri.conf.json";
import icon from "../../src-tauri/icons/32x32.png";
import { useAppState, useT } from "../app/context";

const edges = ["North", "East", "South", "West", "NorthEast", "SouthEast", "SouthWest", "NorthWest"] as const;
type WindowControls = Pick<ReturnType<typeof getCurrentWindow>,
  "isMaximized" | "onResized" | "startDragging" | "startResizeDragging" | "toggleMaximize" | "minimize" | "close">;

export function MainTitleBar() {
  const [win, setWin] = useState<WindowControls>();
  const tray = useAppState(state => state.settings.trayEnabled);
  const tr = useT();
  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const current = getCurrentWindow();
    // Read the native decision once. Editing the preference only affects the next start.
    void current.isDecorated().then(decorated => { if (!decorated) setWin(current); }).catch(console.error);
  }, []);
  return win ? <TitleBar win={win} tr={tr} tray={!!tray} /> : null;
}

export function TitleBar({ win, tr, tray }: { win: WindowControls; tr: ReturnType<typeof useT>; tray: boolean }) {
  const [maximized, setMaximized] = useState(false);
  const origin = useRef<{ x: number; y: number } | null>(null);
  useEffect(() => {
    let active = true;
    const refresh = () => void win.isMaximized().then(value => { if (active) setMaximized(value); }).catch(console.error);
    let stop: (() => void) | undefined;
    void win.onResized(refresh).then(unlisten => {
      if (active) stop = unlisten;
      else unlisten();
    }).catch(console.error);
    refresh();
    return () => { active = false; stop?.(); };
  }, [win]);

  const minimize = async () => {
    if (tray && await invoke<boolean>("tray_hide").catch(() => false)) return;
    await win.minimize();
  };
  const toggle = () => void win.toggleMaximize().catch(console.error);
  const zoomLabel = tr(maximized ? "window.restore" : "window.maximize");
  return <>
    <div className="title-bar" onKeyDown={e => { if (e.key === "Tab" && !e.ctrlKey) e.stopPropagation(); }}>
      <div className="title-drag" onDoubleClick={toggle}
        onMouseDown={e => { if (e.button === 0) origin.current = { x: e.clientX, y: e.clientY }; }}
        onMouseUp={() => { origin.current = null; }}
        onMouseLeave={() => { origin.current = null; }}
        onMouseMove={e => {
          // A native grab on the first press would swallow the second click.
          const start = origin.current;
          if (!start || e.buttons !== 1 || Math.hypot(e.clientX - start.x, e.clientY - start.y) < 3) return;
          origin.current = null;
          void win.startDragging().catch(console.error);
        }}>
        <img src={icon} width="18" height="18" alt="" draggable={false} />
        Dualfile {config.version}
      </div>
      <button type="button" aria-label={tr("window.minimize")} title={tr(tray ? "window.tray" : "window.minimize")} onClick={() => void minimize().catch(console.error)}>–</button>
      <button type="button" aria-label={zoomLabel} title={zoomLabel} onClick={toggle}>{maximized ? "❐" : "▢"}</button>
      <button type="button" aria-label={tr("action.close")} title={tr("action.close")} onClick={() => void win.close().catch(console.error)}>✕</button>
    </div>
    {!maximized && edges.map(edge => <div key={edge} aria-hidden="true" className="window-edge" data-edge={edge}
      onMouseDown={e => {
        if (e.button !== 0) return;
        e.preventDefault();
        void win.startResizeDragging(edge).catch(console.error);
      }} />)}
  </>;
}
