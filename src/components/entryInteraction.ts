import type { DragEvent, MouseEvent } from "react";
import { useController } from "../app/context";
import type { WinIdx } from "../app/state";
import type { Entry } from "../ipc/types";
import { dragLeaveKind, handleDragHover } from "./dragInteraction";

/** Must be a valid, non-file URL (DataTransfer drops invalid uri-lists); never loaded, replaced in drag_out.rs. */
const DRAG_OUT_PLACEHOLDER = "dualfile-drag:out";

/**
 * Maus- und Ziehverhalten eines Eintrags, gleich für Zeile (Details) und Kachel (Miniaturen):
 * Klick/Strg/Umschalt markieren, Doppelklick öffnet, Rechtsklick öffnet das Kontextmenü, Ordner sind Ablageziele.
 */
export function useEntryInteraction(w: WinIdx, index: number, entry: Entry) {
  const controller = useController();
  const isDir = entry.kind === "dir";
  // Nicht ablegbare Ordner (Ziel liegt im gezogenen Ordner) bleiben Ziel für Hinweis und Spring-Loading, nehmen aber nichts an.
  const overFolder = (event: DragEvent) => handleDragHover(event, controller.dragShift(), shift => controller.dragOverFolder(w, index, shift, event.clientX, event.clientY));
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
      const paths = controller.dragStart(w, index);
      if (event.dataTransfer) {
        if (entry.hit) {
          event.dataTransfer.effectAllowed = paths.length ? "copyMove" : "copy";
          event.dataTransfer.setData("application/x-dualfile-search", "internal");
          // Only GTK may supply real URIs, after validation.
          if (paths.length) event.dataTransfer.setData("text/uri-list", DRAG_OUT_PLACEHOLDER);
          return;
        }
        event.dataTransfer.effectAllowed = "copyMove";
        event.dataTransfer.setData("text/plain", entry.name);
        // Andere Programme (Dolphin, Telegram ...) nehmen Dateien über text/uri-list an. WebKitGTK reicht hier nur EINE
        // Adresse durch (mehrere Zeilen würden zu einer URL verklebt): die erste, prozent-kodiert; bei mehreren Dateien
        // setzt der Rust-Handler `drag_out` beim Abholen die vollständige Liste (siehe controller.dragStart).
        if (paths.length > 0) {
          const uri = "file://" + paths[0]!.split("/").map(encodeURIComponent).join("/");
          // WebKitGTK >= 2.54.4 drops file: URLs written by web content (WebKit commit ccc6284c), so the
          // drag would offer no text/uri-list and no portal targets. A non-file placeholder keeps the targets in the
          // GTK target list; the Rust drag-data-get handler (drag_out.rs) replaces the content with the real URIs.
          event.dataTransfer.setData("text/uri-list", DRAG_OUT_PLACEHOLDER);
          // Firefox & Co. lesen sonst text/plain (nur der Dateiname) und suchen/öffnen "http://test1.txt"; Dolphin liefert hier die URI.
          event.dataTransfer.setData("text/plain", uri);
        }
      }
    },
    onDragEnd: () => controller.dragEnd(),
    ...(isDir && entry.name !== ".."
      ? {
          // Ordner sind Ablageziele, auch im eigenen Fenster; sonst übernimmt das Fenster (aktueller Ordner).
          // WebKit (Tauri unter Linux) macht das Ziel nur, wenn auch dragenter abgebrochen wird.
          onDragEnter: overFolder,
          onDragOver: overFolder,
          onDragLeave: (event: DragEvent) => {
            const left = dragLeaveKind(event);
            if (left !== "no") controller.dragLeaveFolder(w, index, left === "deferred");
          },
          onDrop: (event: DragEvent) => {
            if (!controller.dropOnFolder(w, index)) return;
            event.preventDefault();
            event.stopPropagation();
          },
        }
      : {}),
  };
}
