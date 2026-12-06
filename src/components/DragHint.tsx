import { useAppState, useT } from "../app/context";

/**
 * Hinweis am Mauszeiger beim Ziehen: was gezogen wird (bis zu drei Namen, Anzahl) und was beim Loslassen passiert –
 * über dem anderen Fenster, einer Ordnerzeile, einem Pfadabschnitt oder einem Ort der Seitenleiste.
 */
export function DragHint() {
  const drag = useAppState((state) => state.drag);
  // Ziel ohne eigenes Hover-Ziel: Ordner unter dem Zeiger (Drag von außen) oder der Ordner des anderen Fensters.
  const paneTarget = useAppState((state) => {
    const drag = state.drag;
    if (!drag) return null;
    if (drag.folder) return drag.folder.path;
    return drag.over === null ? null : state.windows[drag.over].tabs[state.windows[drag.over].activeTab]?.path ?? null;
  });
  const tr = useT();
  if (!drag) return null;
  const hover = drag.external ? null : drag.hover ?? null;
  const target = hover ? (hover.drop === "yes" ? hover.label : null) : paneTarget;
  if (!hover && target === null) return null;
  const names = drag.external ? [] : drag.names ?? [];
  return (
    <div className="drag-hint" role="status" style={{ left: drag.x + 14, top: drag.y + 14 }}>
      {names.length > 0 ? (
        <span className="drag-items">
          <span className="drag-count">{tr(names.length === 1 ? "ui.drag.countOne" : "ui.drag.count", { count: names.length })}</span>
          {names.slice(0, 3).map((name) => <span key={name} className="drag-name">{name}</span>)}
          {names.length > 3 ? <span className="drag-more">{tr("ui.drag.more", { count: names.length - 3 })}</span> : null}
        </span>
      ) : null}
      {target !== null ? (
        <>
          <strong>{tr(drag.mode === "move" ? "ui.drag.move" : "ui.drag.copy", { target })}</strong>
          <span>{tr(drag.mode === "move" ? "ui.drag.releaseHint" : "ui.drag.shiftHint")}</span>
        </>
      ) : (
        <strong>{tr(hover?.note ?? "ui.drag.unavailable")}</strong>
      )}
    </div>
  );
}
