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
  const gesture = useRef<{ stop: () => void; last: number }>(null);
  useLayoutEffect(() => () => gesture.current?.stop(), [enabled]);
  // Die Liste wird auch ohne Änderung neu berechnet; nur andere oder umsortierte Einträge machen die Geste ungültig.
  const shown = useRef(entries);
  useLayoutEffect(() => {
    const old = shown.current;
    shown.current = entries;
    const active = gesture.current;
    if (!active) return;
    // Neue Treffer können sich vor die gedrückte Zeile einsortieren.
    if (old[0]?.hit && entries.length > old.length) {
      const last = active.last;
      let next = 0;
      for (let i = 0; i < entries.length; i++) {
        if (entries[i]!.name !== old[next]?.name) continue;
        if (next === last) active.last = i;
        if (++next === old.length) return;
      }
      active.stop();
    } else if (old.length !== entries.length || old.some((entry, i) => entry.name !== entries[i]!.name)) active.stop();
  }, [entries]);

  function onMouseDown(event: ReactMouseEvent<HTMLElement>) {
    if (event.button !== 2) return;
    const { currentTarget: grid, clientX: x, clientY: y } = event;
    const first = entryIndex(grid, event.target);
    if (first === null) return;
    event.preventDefault();
    grid.focus({ preventScroll: true });
    gesture.current?.stop();
    const name = entries[first]!.name;
    const mark = !selected.has(name);
    const active = { last: first, stop };
    let dragging = false;
    const timer = window.setTimeout(() => {
      stop();
      controller.openContextMenu(w, active.last, x, y);
    }, 500);

    function paint(to: number) {
      if (dragging && active.last === to) return;
      window.clearTimeout(timer);
      dragging = true;
      if (name !== "..") controller.markRange(w, active.last, to, mark);
      active.last = to;
    }
    function move(e: MouseEvent) {
      if (!(e.buttons & 2)) return stop();
      const to = entryIndex(grid, e.target);
      if (!dragging && Math.hypot(e.clientX - x, e.clientY - y) < 4) return;
      paint(to ?? active.last);
    }
    function up(e: MouseEvent) {
      if (e.button !== 2) return;
      stop();
      paint(dragging ? entryIndex(grid, e.target) ?? active.last : active.last);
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
      gesture.current = null;
    }
    gesture.current = active;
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
