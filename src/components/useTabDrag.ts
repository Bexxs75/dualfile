import { useEffect, useLayoutEffect, useRef, type MouseEvent, type PointerEvent } from "react";
import { useAppState, useRuntime } from "../app/context";
import type { WinIdx } from "../app/state";

/** Die Marke steht vor dem nächsten Tab bzw. vor dem Plus am Ende. */
function dropTarget(x: number, y: number, from: WinIdx, last: boolean) {
  const bar = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-tab-pane]");
  if (!bar) return null;
  const to = bar.dataset.tabPane === "0" ? 0 : 1;
  if (last && from !== to) return null;
  const items = [...bar.querySelectorAll<HTMLElement>(".tab")];
  const slot = items.findIndex(item => {
    const rect = item.getBoundingClientRect();
    return item.classList.contains("plus") || x < rect.left + rect.width / 2;
  });
  return slot < 0 ? null : { to, slot, marker: items[slot]! } as const;
}

/** Nur Zeigerereignisse: Der native Datei-Drag bleibt vollständig getrennt. */
export function useTabDrag(from: WinIdx) {
  const { controller, store } = useRuntime();
  const windows = useAppState(state => state.windows);
  const drag = useRef<{
    id: number; identity: symbol; x: number; y: number;
    point?: { clientX: number; clientY: number; pointerId: number };
    marker?: HTMLElement;
  } | null>(null);
  const suppressClick = useRef(false);

  function cancel() {
    if (!drag.current) return;
    drag.current.marker?.removeAttribute("data-insert");
    delete document.documentElement.dataset.tabDrag;
    drag.current = null;
  }

  useEffect(() => {
    function escape(event: KeyboardEvent) {
      if (!drag.current || event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      suppressClick.current = true;
      cancel();
    }
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("blur", cancel);
      cancel();
    };
  }, []);

  // Bei geänderter Tableiste können dieselben DOM-Knoten jetzt andere Tabs zeigen.
  useLayoutEffect(() => {
    if (drag.current?.point) update(drag.current.point, false);
  }, [windows]);

  function update(event: Pick<PointerEvent, "clientX" | "clientY" | "pointerId">, finish: boolean) {
    const start = drag.current;
    if (!start || start.id !== event.pointerId) return;
    const { clientX: x, clientY: y } = event;
    if (!suppressClick.current && Math.hypot(x - start.x, y - start.y) < 5) {
      if (finish) cancel();
      return;
    }
    suppressClick.current = true;
    const tabs = store.getState().windows[from].tabs;
    const index = tabs.findIndex(tab => tab.identity === start.identity);
    const target = index < 0 ? null : dropTarget(x, y, from, tabs.length === 1);
    if (finish) {
      cancel();
      if (target) controller.moveTab(from, index, target.to, target.slot);
      return;
    }
    start.point = { clientX: x, clientY: y, pointerId: start.id };
    start.marker?.removeAttribute("data-insert");
    start.marker = target?.marker;
    start.marker?.setAttribute("data-insert", "");
    document.documentElement.dataset.tabDrag = target ? "move" : "blocked";
  }

  return (identity: symbol, index: number) => ({
    onPointerDown(event: PointerEvent<HTMLButtonElement>) {
      if (event.button !== 0 || drag.current) return;
      suppressClick.current = false;
      drag.current = { id: event.pointerId, identity, x: event.clientX, y: event.clientY };
      event.currentTarget.setPointerCapture?.(event.pointerId);
    },
    onPointerMove: (event: PointerEvent<HTMLButtonElement>) => update(event, false),
    onPointerUp: (event: PointerEvent<HTMLButtonElement>) => update(event, true),
    onPointerCancel: cancel,
    onLostPointerCapture: cancel,
    onClick(event: MouseEvent<HTMLButtonElement>) {
      if (event.detail === 0 || !suppressClick.current) controller.selectTab(from, index);
      suppressClick.current = false;
    },
  });
}
