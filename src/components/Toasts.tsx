import { useState } from "react";
import { useAppState, useController, useT } from "../app/context";

import { UndoToast } from "./UndoToast";

function DiscardMove({ id, toastId }: { id: string; toastId: number }) {
  const controller = useController();
  const tr = useT();
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <span onClick={(event) => event.stopPropagation()}>
      {confirm ? (
        <>
          {tr("sort.discardPrompt")}
          <button className="tb" disabled={busy} onClick={() => setConfirm(false)}>{tr("action.cancel")}</button>
          <button className="tb" disabled={busy} onClick={async () => {
            setBusy(true);
            await controller.discardInterruptedMove(id, toastId);
            setBusy(false);
          }}>{tr("sort.discardConfirm")}</button>
        </>
      ) : (
        <button className="tb" onClick={() => setConfirm(true)}>{tr("sort.discard")}</button>
      )}
    </span>
  );
}

export function Toasts() {
  const undoToast = useAppState((state) => state.undoToast);
  const toasts = useAppState((state) => state.toasts);
  const controller = useController();
  const tr = useT();
  return (
    <div className="toasts" role="region" aria-label={tr("ui.toasts")}>
      {undoToast ? <UndoToast key={undoToast.id} entry={undoToast} /> : null}
      {toasts.map((toast) => (
        <div
          key={toast.id}
          className={toast.kind === "error" ? "toast error" : "toast"}
          role={toast.kind === "error" ? "alert" : "status"}
          onClick={() => controller.removeToast(toast.id)}
        >
          {toast.text}{" "}
          {toast.interruptedMoveId ? <DiscardMove id={toast.interruptedMoveId} toastId={toast.id} /> : null}
          {toast.kind === "error" ? (
            <button
              className="tb"
              onClick={(event) => {
                event.stopPropagation();
                controller.removeToast(toast.id);
                controller.openDialog({ kind: "log" });
              }}
            >
              {tr("log.details")}
            </button>
          ) : null}
        </div>
      ))}
    </div>
  );
}
