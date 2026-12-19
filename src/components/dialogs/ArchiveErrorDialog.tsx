import { MissingHelper } from "../SystemCheck";
import { useRef } from "react";
import { useController, useT } from "../../app/context";
import { baseName } from "../../state/paths";
import { Modal } from "../Modal";
import { selectText } from "./selectText";

/** Ein Archiv ließ sich nicht öffnen: Das Fenster ist unverändert im Ordner geblieben; wahlweise extern öffnen. */
export function ArchiveErrorDialog({ path, message, external, missingRar }: { missingRar?: boolean; path: string; message: string; external: boolean }) {
  const textRegion = useRef<HTMLDivElement>(null);
  const controller = useController();
  const tr = useT();
  return (
    <Modal onKeyDown={event => selectText(event, textRegion.current)}
      title={tr("dialog.archiveError.title", { name: baseName(path) })}
      role="alertdialog"
      onClose={() => controller.closeDialog()}
      footer={
        <>
          {external ? (
            <button
              type="button"
              className="tb"
              onClick={() => {
                controller.closeDialog();
                void controller.openExternalPath(path);
              }}
            >
              {tr("dialog.archiveError.external")}
            </button>
          ) : null}
          <button type="button" className="tb primary" data-autofocus onClick={() => controller.closeDialog()}>
            {tr("dialog.archiveError.leave")}
          </button>
        </>
      }
    ><div ref={textRegion} className="dlg-text">
      {missingRar
        ? <MissingHelper program="rar" open={() => { controller.closeDialog(); void controller.openSettings("info"); }} />
        : <p role="alert">{message}</p>}
    </div></Modal>
  );
}
