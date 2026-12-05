import { useController, useT } from "../../app/context";
import { Modal } from "../Modal";

/** Rückfrage zum Leeren des Miniatur-Caches (#43); der Knopf „Abbrechen“ hat den Anfangsfokus. */
export function ThumbCacheDialog({ busy }: { busy: boolean }) {
  const controller = useController(), tr = useT();
  return <Modal role="alertdialog" title={tr("view.clearCache")} onClose={() => controller.closeDialog()} closeDisabled={busy} footer={<>
    <button disabled={busy} className="tb primary" data-autofocus onClick={() => controller.closeDialog()}>{tr("action.cancel")}</button>
    <button disabled={busy} className="tb warn" onClick={() => void controller.clearThumbnailCache()}>{tr("settings.thumbCache.confirmYes")}</button>
  </>}><p>{tr("settings.thumbCache.confirm")}</p></Modal>;
}
