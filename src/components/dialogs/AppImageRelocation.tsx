import { useRef, useEffect, useState } from "react";
import { useRuntime, useT } from "../../app/context";
import type { AppImageRelocationStatus } from "../../ipc/system";
import { Modal } from "../Modal";
import { selectText } from "./selectText";

export function AppImageRelocation({ hidden, onActiveChange }: { hidden: boolean; onActiveChange: (active: boolean) => void }) {
  const textRegion = useRef<HTMLDivElement>(null);
  const { api, controller } = useRuntime();
  const tr = useT();
  const [status, setStatus] = useState<AppImageRelocationStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    void api.appimageRelocationStatus().then(result => {
      if (active) {
        setStatus(result); onActiveChange(result.needed);
        if (result.handoff_failed) controller.toast(tr("relocation.handoff_failed"), "error");
      }
    }).catch(e => {
      if (active) { console.warn("AppImage relocation status unavailable", e); onActiveChange(false); }
    });
    return () => { active = false; };
  }, [api, controller, tr, onActiveChange]);
  const later = () => { if (!busy) { setStatus(null); setError(""); onActiveChange(false); } };
  const move = async () => {
    if (busy) return;
    setBusy(true); setError("");
    try {
      try { await controller.saveNow(true); } catch (e) { console.warn("Session save before relocation failed", e); }
      await api.appimageRelocate();
    }
    catch (e) { setError(e instanceof Error ? e.message : String(e)); setBusy(false); }
  };
  const errorMessage = error === "busy" ? tr("relocation.error.busy")
    : error === "settings_open" ? tr("relocation.error.settings_open")
    : error === "target_exists" ? tr("relocation.error.target_exists")
    : error === "permission_denied" ? tr("relocation.error.permission_denied")
    : tr("relocation.error.failed");
  if (hidden || (!status?.needed && !error)) return null;
  return <Modal onKeyDown={event => selectText(event, textRegion.current)} title={tr("relocation.title")} onClose={later} closeDisabled={busy} footer={<>
    <button className="tb" disabled={busy} onClick={later}>{tr("relocation.later")}</button>
    <button className="tb primary" data-autofocus disabled={busy || !status?.needed} onClick={() => void move()}>{tr("relocation.move")}</button>
  </>}><div ref={textRegion} className="dlg-text">
    <p className="muted">{tr("relocation.help")}</p>
    {status && <dl className="props"><dt>{tr("relocation.source")}</dt><dd>{status.source}</dd><dt>{tr("relocation.target")}</dt><dd>{status.target}</dd></dl>}
    {busy && <p role="status">{tr("relocation.moving")}</p>}
    {error && <p role="alert" className="field-error">{tr("relocation.failed", { message: errorMessage })}</p>}
  </div></Modal>;
}
