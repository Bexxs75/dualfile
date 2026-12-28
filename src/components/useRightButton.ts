import { useLayoutEffect, useRef, type MouseEvent as ReactMouseEvent } from "react";
import { useController } from "../app/context";
import type { WinIdx } from "../app/state";
import type { Entry } from "../ipc/types";

function entryIndex(grid: HTMLElement, target: EventTarget | null) {
  const row = target instanceof Element && target.closest<HTMLElement>("[data-entry-index]");
  return row && grid.contains(row) ? Number(row.dataset.entryIndex) : null;
}

/** Erst beim Loslassen oder Ziehen markieren, damit Halten die bisherige Auswahl behält. */
export function useRightButton(w: WinIdx, enabled: boolean, entries: readonly Entry[], selected: ReadonlySet<string>) {
  const controller = useController();
  const cancel = useRef<() => void>(null);
  useLayoutEffect(() => () => cancel.current?.(), [enabled]);
  // Die Liste wird auch ohne Änderung neu berechnet; nur andere oder umsortierte Einträge machen die Geste ungültig.
  const shown = useRef(entries);
  useLayoutEffect(() => {
    const old = shown.current;
    shown.current = entries;
    if (old.length !== entries.length || old.some((entry, i) => entry.name !== entries[i]!.name)) cancel.current?.();
  }, [entries]);

  function onMouseDown(event: ReactMouseEvent<HTMLElement>) {
    if (event.button !== 2) return;
    const { currentTarget: grid, clientX: x, clientY: y } = event;
    const first = entryIndex(grid, event.target);
    if (first === null) return;
    event.preventDefault();
    grid.focus({ preventScroll: true });
    cancel.current?.();
    const name = entries[first]!.name;
    const mark = !selected.has(name);
    let last = first;
    let dragging = false;
    const timer = window.setTimeout(() => {
      stop();
      controller.openContextMenu(w, first, x, y);
    }, 500);

    function paint(to: number) {
      if (dragging && last === to) return;
      window.clearTimeout(timer);
      dragging = true;
      if (name !== "..") controller.markRange(w, last, to, mark);
      last = to;
    }
    function move(e: MouseEvent) {
      if (!(e.buttons & 2)) return stop();
      const to = entryIndex(grid, e.target);
      if (!dragging && Math.hypot(e.clientX - x, e.clientY - y) < 4) return;
      paint(to ?? last);
    }
    function up(e: MouseEvent) {
      if (e.button !== 2) return;
      stop();
      paint(dragging ? entryIndex(grid, e.target) ?? last : first!);
    }
    function escape(e: KeyboardEvent) {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      stop();
    }
    function stop() {
      window.clearTimeout(timer);
      window.removeEventListener("mousemove", move, true);
      window.removeEventListener("mouseup", up, true);
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("blur", stop);
      cancel.current = null;
    }
    cancel.current = stop;
    window.addEventListener("mousemove", move, true);
    window.addEventListener("mouseup", up, true);
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", stop);
  }

  // WebKitGTK sendet contextmenu bereits beim Drücken. Tastaturbefehle laufen über useGlobalKeys.
  function onContextMenuCapture(event: ReactMouseEvent<HTMLElement>) {
    if (entryIndex(event.currentTarget, event.target) === null) return;
    event.preventDefault();
    event.stopPropagation();
  }
  return enabled ? { onMouseDown, onContextMenuCapture } : {};
}
