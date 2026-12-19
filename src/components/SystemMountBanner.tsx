import { useMemo, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { useAppState, useController, useT } from "../app/context";
import { activeTabOf, type WinIdx } from "../app/state";
import { CoreError } from "../ipc/api";
import { parseSystemMountPath, type SystemMount } from "../ipc/systemMountPath";
import { errorKey } from "../i18n";
import { Modal } from "./Modal";

const changed = "dualfile-mount-preference";
function subscribe(notify: () => void) {
  window.addEventListener(changed, notify);
  window.addEventListener("storage", notify);
  return () => {
    window.removeEventListener(changed, notify);
    window.removeEventListener("storage", notify);
  };
}

export function SystemMountBanner({ w }: { w: WinIdx }) {
  const path = useAppState(state => activeTabOf(state, w).path);
  const mount = useMemo(() => parseSystemMountPath(path), [path]);
  return mount && <Banner key={path} mount={mount} path={path} w={w} />;
}

function Banner({ mount, path, w }: { mount: SystemMount; path: string; w: WinIdx }) {
  const tr = useT();
  const controller = useController();
  const [open, setOpen] = useState(false);
  const key = "dualfile.hideMount." + mount.placeKey;
  const hidden = useSyncExternalStore(subscribe, () => {
    try { return localStorage.getItem(key) === "1"; } catch { return false; }
  });
  function dismiss() {
    try {
      localStorage.setItem(key, "1");
      window.dispatchEvent(new Event(changed));
    } catch { controller.toast(tr("mount.preferenceError"), "error"); }
  }
  if (hidden) return null;
  return <>
    <div className="mount-banner" role="status">
      <div><strong>{tr("mount.intro", { source: mount.source })}</strong> {tr("mount.offer")}</div>
      <div>
        <button className="tb primary" onClick={() => setOpen(true)}>{tr("mount.convert")}</button>
        <button className="tb" onClick={dismiss}>{tr("settings.sizePrompt.dontAsk")}</button>
      </div>
    </div>
    {open && createPortal(<ConversionDialog mount={mount} path={path} w={w} close={() => setOpen(false)} />, document.body)}
  </>;
}

function ConversionDialog({ mount, path, w, close }: { mount: SystemMount; path: string; w: WinIdx; close: () => void }) {
  const tr = useT();
  const controller = useController();
  const p = mount.profile;
  const [name, setName] = useState(p.name);
  const [user, setUser] = useState(p.user);
  const [guest, setGuest] = useState(p.guest ?? false);
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const plaintext = p.protocol === "ftp" || (p.protocol === "webdav" && p.tls === "none");
  const needsUser = p.protocol === "smb" && !p.user;
  const protocol = p.protocol === "sftp" ? "SFTP (SSH)" : p.protocol === "webdav" ? (plaintext ? "WebDAV (HTTP)" : "WebDAV (HTTPS)") : p.protocol.toUpperCase();
  const base = p.protocol === "smb" ? "/" + p.share : p.protocol === "webdav" && p.share !== "/" ? p.share : "";
  async function save() {
    setBusy(true);
    try {
      await controller.convertMount(w, path, { ...p, name: name.trim(), user: needsUser && guest ? "" : user, guest, allowPlaintext: consent });
      close();
    } catch (e) {
      setError(tr(errorKey(e instanceof CoreError ? e.kind : "unknown")));
      setBusy(false);
    }
  }
  return <Modal title={tr("mount.title")} onClose={close} closeDisabled={busy} footer={<>
    <button className="tb" disabled={busy} onClick={close}>{tr("action.cancel")}</button>
    <button className="tb primary" disabled={busy || !name.trim() || (needsUser && !guest && !user.trim()) || (plaintext && !consent)} onClick={save}>{tr("mount.create")}</button>
  </>}>
    <dl className="mount-details">
      <dt>{tr("ssh.name")}</dt><dd><input data-autofocus aria-label={tr("ssh.name")} disabled={busy} value={name} onChange={e => setName(e.target.value)} /></dd>
      <dt>{tr("ssh.protocol")}</dt><dd>{protocol}</dd>
      <dt>{tr("mount.server")}</dt><dd>{mount.server}</dd>
      <dt>{tr("ssh.user")}</dt><dd>{p.domain && p.domain + "\\"}{needsUser
        ? <>
          <input aria-label={tr("ssh.user")} disabled={busy || guest} value={user} onChange={e => setUser(e.target.value)} />
          <label className="ssh-check"><input type="checkbox" disabled={busy} checked={guest} onChange={e => setGuest(e.target.checked)} />{tr("smb.guest")}</label>
        </>
        : user || (p.protocol === "sftp" ? tr("ssh.inherit") : tr("mount.anonymous"))}</dd>
      <dt>{tr("type.folder")}</dt><dd>{base}{p.startFolder}</dd>
      <dt>{tr("mount.login")}</dt><dd>{tr("mount.loginHint")}</dd>
    </dl>
    <p className="muted">{tr("mount.copyHint")}</p>
    {plaintext && <label className="ssh-check ssh-note ssh-warning"><input type="checkbox" disabled={busy} checked={consent} onChange={e => setConsent(e.target.checked)} />{tr("ssh.plaintext")}</label>}
    {error && <p role="alert">{error}</p>}
  </Modal>;
}
