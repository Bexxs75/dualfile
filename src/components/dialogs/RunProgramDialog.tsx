import { useRef } from "react";
import { useController, useT } from "../../app/context";
import type { Program } from "../../ipc/types";
import { baseName, unmasked } from "../../state/paths";
import { Modal } from "../Modal";
import { selectText } from "./selectText";

/** Rückfrage, bevor ein Programm startet oder erst ausführbar gemacht wird; der Fokus liegt auf „Abbrechen“. */
export function RunProgramDialog({ path, program }: { path: string; program: Program }) {
  const textRegion = useRef<HTMLDivElement>(null);
  const controller = useController();
  const tr = useT();
  const close = () => controller.closeDialog();
  return (
    <Modal onKeyDown={event => selectText(event, textRegion.current)}
      role="alertdialog"
      title={tr(program.executable ? "dialog.run.title" : "dialog.run.titleEnable", { name: unmasked(baseName(path)) })}
      onClose={close}
      footer={
        <>
          <button type="button" className="tb" data-autofocus onClick={close}>{tr("action.cancel")}</button>
          {program.kind === "script" ? <button type="button" className="tb" onClick={() => { close(); void controller.openExternalPath(path); }}>{tr("dialog.run.open")}</button> : null}
          {/* `detail` > 1: noch ein Klick des Doppelklicks, der hierher geführt hat. */}
          <button type="button" className="tb warn" onClick={event => { if (event.detail > 1) return; close(); void controller.runProgram(path, program); }}>{tr(program.executable ? "dialog.run.start" : "dialog.run.startEnable")}</button>
        </>
      }
    ><div ref={textRegion} className="dlg-text">
      <p>{tr(`dialog.run.${program.kind}`)}</p>
      {program.executable ? null : <p>{tr("dialog.run.enable")}</p>}
      <p><bdi dir="ltr" className="run-path">{unmasked(path)}</bdi></p>
      <p className="muted">{tr("dialog.run.hint")}</p>
    </div></Modal>
  );
}
