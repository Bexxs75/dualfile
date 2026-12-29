import type { DragEvent } from "react";
import type { AppState, WinIdx } from "../app/state";
import { baseName } from "../state/paths";

/**
 * Ergebnis eines dragenter/dragover auf einem Ziel anwenden: `true` nimmt das Ablegen an; "hover" behält das
 * Ereignis (das Fenster darunter wird kein Ablegeziel), nimmt aber nichts an – so entsteht dort kein Drop;
 * `false` lässt das Ereignis unberührt zum Fenster durch.
 */
export function handleDragHover(event: DragEvent, shift: boolean, hover: (shift: boolean) => boolean | "hover"): void {
  const result = hover(shift);
  if (!result) return;
  event.stopPropagation();
  if (result === true) event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = result === true ? (shift ? "move" : "copy") : "none";
}

/**
 * Hat der Zeiger das Ziel bei diesem dragleave verlassen? WebKit (Tauri unter Linux) liefert oft kein
 * relatedTarget, auch beim Wechsel zwischen Kindelementen desselben Ziels. Darum: mit relatedTarget eindeutig
 * ("now"/"no"); ohne zählt die Zeigerposition – innerhalb des Rechtecks ist es kein Verlassen, außerhalb nur
 * vorläufig ("deferred": gilt erst, wenn kein dragenter/dragover auf demselben Ziel folgt).
 */
export function dragLeaveKind(event: DragEvent): "no" | "now" | "deferred" {
  const element = event.currentTarget as Element;
  if (event.relatedTarget instanceof Node) return element.contains(event.relatedTarget) ? "no" : "now";
  const rect = element.getBoundingClientRect();
  const inside = event.clientX >= rect.left && event.clientX < rect.right && event.clientY >= rect.top && event.clientY < rect.bottom;
  return inside ? "no" : "deferred";
}

/** Name der Ordnerzeile/-kachel in Fenster `w`, die gerade Ablegeziel ist (nicht für Pfadabschnitte). */
export function dropFolderName(state: AppState, w: WinIdx): string | null {
  const drag = state.drag;
  if (!drag?.folder || drag.folder.w !== w) return null;
  if (drag.hover && !drag.hover.key.startsWith("folder:")) return null;
  return drag.folder.name;
}

/** Name der Ordnerzeile/-kachel in Fenster `w`, deren Spring-Loading-Wartezeit läuft. */
export function springFolderName(state: AppState, w: WinIdx): string | null {
  const key = state.drag?.spring;
  const prefix = `folder:${w}:`;
  return key?.startsWith(prefix) ? baseName(key.slice(prefix.length)) : null;
}
