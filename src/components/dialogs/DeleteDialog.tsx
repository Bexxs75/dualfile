import { useRef, type KeyboardEvent } from "react";
import { useAppState, useController, useLanguage, useT } from "../../app/context";
import { formatBytes } from "../../i18n";
import type { DeleteDialogModel } from "../../state/operations";
import { baseName, displayPath } from "../../state/paths";
import { Modal } from "../Modal";
import { selectText } from "./selectText";

/**
 * Endgültiges Löschen: Umfang, Warntext, Standardknopf „Abbrechen“. Bestätigt wird nur mit dem
 * Token genau dieses Plans (`controller.confirmDelete` prüft es noch einmal).
 */
export function DeleteDialog({ model, reason }: { model: DeleteDialogModel; reason: "permanent" | "trashFailed" }) {
  const textRegion = useRef<HTMLDivElement>(null);
  const confirmedToken = useRef<string | null>(null);
  const controller = useController();
  const connections = useAppState(state => state.remoteConnections);
  const tr = useT();
  const language = useLanguage();
  const counts = [
    model.files > 0 ? tr("dialog.delete.files", { count: model.files }) : null,
    model.dirs > 0 ? tr("dialog.delete.dirs", { count: model.dirs }) : null,
    model.links > 0 ? tr("dialog.delete.links", { count: model.links }) : null,
  ].filter((part): part is string => part !== null);

  async function confirm(): Promise<void> {
    const { token } = model;
    if (confirmedToken.current === token) return;
    confirmedToken.current = token;
    try {
      if (await controller.confirmDelete(token)) return;
    } catch {
      // Auch nach einem Fehler darf der offene Dialog erneut bestätigen.
    }
    if (confirmedToken.current === token) confirmedToken.current = null;
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    selectText(event, textRegion.current);
    if (event.key !== "Enter") return;
    // Einfaches Enter aktiviert weiterhin den fokussierten Knopf.
    const blocked = event.ctrlKey || event.altKey || event.metaKey || event.repeat;
    if (!event.shiftKey && !blocked) return;
    event.preventDefault();
    event.stopPropagation();
    if (!blocked) void confirm();
  }

  return (
    <Modal
      onKeyDown={onKeyDown}
      role="alertdialog"
      title={tr("dialog.delete.title")}
      onClose={() => controller.closeDialog()}
      footer={
        <>
          <button type="button" className="tb primary" data-autofocus onClick={() => controller.closeDialog()}>
            {tr("action.cancel")}
          </button>
          <button type="button" className="tb warn" onClick={confirm}>
            {tr("dialog.delete.confirm")}
          </button>
        </>
      }
    ><div ref={textRegion} className="dlg-text">
      {reason === "trashFailed" ? <p className="field-error">{tr("ui.dialog.delete.trashFailed")}</p> : null}
      <p>
        <strong>{counts.join(", ")}</strong>
        {model.incomplete ? ` – ${tr("dialog.delete.incomplete")}` : null}
      </p>
      <p className="muted">{tr("dialog.delete.total", { size: formatBytes(model.bytes, language) })}</p>
      <ul className="names">
        {model.sources ? model.sources.map(path => (
          <li key={path}><bdi>{displayPath(path, connections).slice(0, -baseName(path).length)}<strong>{baseName(path)}</strong></bdi></li>
        )) : model.firstNames.map(name => <li key={name}>{name}</li>)}
        {model.moreCount > 0 ? <li>{tr("dialog.delete.more", { count: model.moreCount })}</li> : null}
      </ul>
      <p className="field-error">{tr(model.warningKey)}</p>
      <p className="muted">{tr("dialog.delete.partialWarning")}</p>
      <p className="muted">{tr("dialog.delete.shortcut")}</p>
    </div></Modal>
  );
}
