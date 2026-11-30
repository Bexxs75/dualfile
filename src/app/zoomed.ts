/**
 * Hält `data-zoomed` am <html>-Element aktuell: gesetzt, wenn das Fenster maximiert oder im Vollbild ist.
 * Das Design Spaceship zeichnet nur im normalen Fenster abgerundete, transparente Ecken (#95); maximiert
 * sind alle Ecken eckig. Bei jedem Fehler bleibt das Attribut gesetzt (eckig), nie "im Zweifel transparent".
 */
export interface ZoomWindow {
  isMaximized(): Promise<boolean>;
  isFullscreen(): Promise<boolean>;
  onResized(handler: () => void): Promise<() => void>;
}

export function watchZoomed(root: HTMLElement, win: ZoomWindow): () => void {
  let active = true;
  let stop: (() => void) | undefined;
  const set = (zoomed: boolean) => { if (zoomed) root.dataset.zoomed = "1"; else delete root.dataset.zoomed; };
  const refresh = () => {
    Promise.all([win.isMaximized(), win.isFullscreen()])
      .then(([max, full]) => { if (active) set(max || full); })
      .catch(() => { if (active) set(true); });
  };
  set(true); // bis zur ersten Antwort eckig
  refresh();
  win.onResized(refresh).then(unlisten => { if (active) stop = unlisten; else unlisten(); }).catch(() => set(true));
  return () => { active = false; stop?.(); };
}

/** Im Tauri-Hauptfenster aufrufen; im Browser-Entwurf ohne Tauri bleibt alles eckig (kein transparentes Fenster dort). */
export async function startZoomWatch(root: HTMLElement = document.documentElement): Promise<() => void> {
  if (!("__TAURI_INTERNALS__" in window)) { root.dataset.zoomed = "1"; return () => {}; }
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const w = getCurrentWindow();
  return watchZoomed(root, { isMaximized: () => w.isMaximized(), isFullscreen: () => w.isFullscreen(), onResized: h => w.onResized(h) });
}
