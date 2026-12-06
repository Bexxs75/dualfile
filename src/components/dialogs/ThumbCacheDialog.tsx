import { useRef } from "react";
import { useController, useT } from "../../app/context";
import { Modal } from "../Modal";
import { selectText } from "./selectText";

/** Rückfrage zum Leeren des Miniatur-Caches (#43); der Knopf „Abbrechen“ hat den Anfangsfokus. */
export function ThumbCacheDialog({ busy }: { busy: boolean }) {
  const textRegion = useRef<HTMLDivElement>(null);
  const controller = useController(), tr = useT();
  return <Modal onKeyDown={event => selectText(event, textRegion.current)} role="alertdialog" title={tr("view.clearCache")} onClose={() => controller.closeDialog()} closeDisabled={busy} footer={<>
    <button disabled={busy} className="tb primary" data-autofocus onClick={() => controller.closeDialog()}>{tr("action.cancel")}</button>
    <button disabled={busy} className="tb warn" onClick={() => void controller.clearThumbnailCache()}>{tr("settings.thumbCache.confirmYes")}</button>
  </>}><div ref={textRegion} className="dlg-text"><p>{tr("settings.thumbCache.confirm")}</p></div></Modal>;
}
