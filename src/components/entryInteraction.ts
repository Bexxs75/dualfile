import type { DragEvent, MouseEvent } from "react";
import { useController } from "../app/context";
import type { WinIdx } from "../app/state";
import type { Entry } from "../ipc/types";

/**
 * Maus- und Ziehverhalten eines Eintrags, gleich für Zeile (Details) und Kachel (Miniaturen):
 * Klick/Strg/Umschalt markieren, Doppelklick öffnet, Rechtsklick öffnet das Kontextmenü, Ordner sind Ablageziele.
 */
export function useEntryInteraction(w: WinIdx, index: number, entry: Entry) {
  const controller = useController();
  const isDir = entry.kind === "dir";
  const overFolder = (event: DragEvent) => {
    if (!controller.dragOverFolder(w, index, event.shiftKey, event.clientX, event.clientY)) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.dataTransfer) event.dataTransfer.dropEffect = event.shiftKey ? "move" : "copy";
  };
  return {
    // Gemeinsame Kennung für Detailzeile und Kachel: native Drops von außen finden damit den Ordner unter dem Zeiger.
    "data-entry-pane": w,
    "data-entry-index": index,
    draggable: entry.name !== "..",
    onClick: (event: MouseEvent) => controller.clickRow(w, index, { ctrl: event.ctrlKey || event.metaKey, shift: event.shiftKey }),
    onDoubleClick: () => controller.activateRow(w, index),
    onContextMenu: (event: MouseEvent) => {
      event.preventDefault();
      event.stopPropagation();
      controller.openContextMenu(w, index, event.clientX, event.clientY);
    },
    onDragStart: (event: DragEvent) => {
      if (event.dataTransfer) {
        event.dataTransfer.effectAllowed = "copyMove";
        event.dataTransfer.setData("text/plain", entry.name);
      }
      controller.dragStart(w, index);
    },
    onDragEnd: () => controller.dragEnd(),
    ...(isDir && entry.name !== ".."
      ? {
          // Ordner sind Ablageziele, auch im eigenen Fenster; sonst übernimmt das Fenster (aktueller Ordner).
          // WebKit (Tauri unter Linux) macht das Ziel nur, wenn auch dragenter abgebrochen wird.
          onDragEnter: overFolder,
          onDragOver: overFolder,
          onDrop: (event: DragEvent) => {
            if (!controller.dropOnFolder(w, index, event.shiftKey)) return;
            event.preventDefault();
            event.stopPropagation();
          },
        }
      : {}),
  };
}
