import { Modal } from "./Modal";
import { baseName } from "../state/paths";
import { useEffect, useState } from "react";
import { useController, useLanguage, useRuntime, useT } from "../app/context";
import type { Distribution, SystemCheck } from "../ipc/system";

const distributions = { arch: "Arch / CachyOS", deb: "Debian / Ubuntu", fed: "Fedora" };
const prefixes = { arch: "sudo pacman -S", deb: "sudo apt install", fed: "sudo dnf install" };
const programs = {
  rar: "7-Zip (7zz)", ffmpeg: "ffmpeg", gio: "GVfs (gio)", avahi: "Avahi", xdg: "xdg-utils (xdg-open)",
};
type Program = keyof typeof programs;
const packages: Record<Program, Record<Distribution, string>> = {
  rar: { arch: "7zip", deb: "7zip", fed: "7zip" },
  ffmpeg: { arch: "ffmpeg", deb: "ffmpeg", fed: "ffmpeg-free" },
  gio: { arch: "gvfs", deb: "gvfs", fed: "gvfs" },
  avahi: { arch: "avahi", deb: "avahi-daemon", fed: "avahi" },
  xdg: { arch: "xdg-utils", deb: "xdg-utils", fed: "xdg-utils" },
};

const storageKey = "dualfile.systemCheck.distro";
function preference() {
  try {
    const value = localStorage.getItem(storageKey);
    if (value === "arch" || value === "deb" || value === "fed") return value;
  } catch { /* Storage may be disabled. */ }
  return null;
}

function useCheck() {
  const { api } = useRuntime();
  const [report, setReport] = useState<SystemCheck>();
  const [failed, setFailed] = useState(false);
  const [checked, setChecked] = useState<Date>();
  const [busy, setBusy] = useState(true);
  const [revision, setRevision] = useState(0);
  const [choice, setChoice] = useState<Distribution | null>(preference);
  useEffect(() => {
    const changed = (event: Event) => {
      if (!(event instanceof StorageEvent) || event.key === storageKey || event.key === null) setChoice(preference());
    };
    window.addEventListener("storage", changed);
    window.addEventListener(storageKey, changed);
    return () => {
      window.removeEventListener("storage", changed);
      window.removeEventListener(storageKey, changed);
    };
  }, []);
  useEffect(() => {
    let current = true;
    setFailed(false);
    setBusy(true);
    void api.systemCheck().then(result => {
      if (!current) return;
      setBusy(false);
      setReport(result);
      setChecked(new Date());
    }, () => { if (current) { setBusy(false); setFailed(true); setReport(undefined); } });
    return () => { current = false; };
  }, [api, revision]);
  function choose(value: Distribution) {
    setChoice(value);
    try {
      localStorage.setItem(storageKey, value);
      window.dispatchEvent(new Event(storageKey));
    } catch { /* Keep the current selection in memory. */ }
  }
  return { report, failed, checked, busy, recheck: () => setRevision(n => n + 1), distro: choice ?? report?.distro, choose };
}

function DistroSelect({ distro, choose }: Pick<ReturnType<typeof useCheck>, "distro" | "choose">) {
  const tr = useT();
  return <label>{tr("check.distro")} <select value={distro ?? ""} onChange={e => choose(e.target.value as Distribution)}>
    {!distro && <option value="" disabled>{tr("check.choose")}</option>}
    {Object.entries(distributions).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
  </select></label>;
}

function Command({ program, distro, hint }: { program: Program; distro: Distribution; hint?: boolean }) {
  const tr = useT();
  const command = prefixes[distro] + " " + packages[program][distro];
  const [feedback, setFeedback] = useState<"check.copied" | "check.manual">();
  useEffect(() => {
    if (!feedback) return;
    const timer = setTimeout(() => setFeedback(undefined), 1400);
    return () => clearTimeout(timer);
  }, [feedback]);
  async function copy() {
    try { await navigator.clipboard.writeText(command); setFeedback("check.copied"); }
    catch { setFeedback("check.manual"); }
  }
  return <span className="check-command"><code>{command}</code>{" "}
    <button className="tb" type="button" onClick={copy} aria-live="polite">{tr(feedback ?? (hint ? "check.copyCommand" : "check.copy"))}</button>
  </span>;
}

export function SystemCheckSettings() {
  const tr = useT(), language = useLanguage();
  const check = useCheck();
  const { report, distro, checked, failed } = check;
  return <section className="system-group system-check">
    <h3>{tr("check.title")}</h3>
    <p className="muted">{tr("check.intro")}</p>
    {report?.packaging === "flatpak" && <p>{tr("check.flatpak")}</p>}
    <div className="check-controls"><DistroSelect {...check} />
      <button className="tb" type="button" disabled={check.busy} onClick={check.recheck}>{tr("check.recheck")}</button>
      <span className="muted" role="status">{failed ? tr("check.error") : checked && tr("check.checked", { time: checked.toLocaleTimeString(language, { hour: "2-digit", minute: "2-digit" }) })}</span>
    </div>
    {report && <div className="check-scroll"><table aria-busy={check.busy} aria-label={tr("check.table")}>
      <thead><tr>{(["status", "program", "purpose", "install"] as const).map(key => <th key={key} scope="col">{tr(`check.${key}`)}</th>)}</tr></thead>
      <tbody>{(Object.keys(programs) as Program[]).map(id => {
        const status = report[id] ? "found" : id === "avahi" ? "optional" : id === "gio" && report.gio === null ? "unknown" : "missing";
        const name = id === "rar" && report.rar ? report.rar === "unrar" ? "unrar" : `7-Zip (${report.rar})` : programs[id];
        return <tr key={id}>
          <td className={status}>{tr(`check.${status}`)}</td>
          <th scope="row">{name}{id === "rar" && report.bundled && <small className="muted">{tr(report.packaging === "flatpak" ? "check.bundleFlatpak" : "check.bundleAppImage")}</small>}</th>
          <td>{tr(`check.${id}`)}</td>
          <td>{status === "found" || status === "unknown" ? "–" : distro ? <Command key={distro} program={id} distro={distro} /> : tr("check.choose")}</td>
        </tr>;
      })}</tbody>
    </table></div>}
  </section>;
}

export function MissingHelper({ program, open, verify = false }: { program: "rar" | "ffmpeg" | "xdg"; open?: () => void; verify?: boolean }) {
  const tr = useT(), controller = useController();
  const check = useCheck();
  const { distro, report } = check;
  if (verify && (!report || report[program])) return null;
  return <div className="check-hint">
    <p className="field-error" role="status">{tr(program === "ffmpeg" ? "thumb.ffmpegMissing" : program === "rar" ? "check.rarMissing" : "check.xdgMissing")}</p>
    {report?.packaging === "flatpak" && <p>{tr("check.flatpak")}</p>}
    <div className="check-controls">
      {distro ? <Command key={distro} program={program} distro={distro} hint /> : <DistroSelect {...check} />}
      <button className="tb" type="button" onClick={open ?? (() => void controller.openSettings("info"))}>{tr("check.open")}</button>
    </div>
  </div>;
}

export function MissingOpenerDialog({ path }: { path: string }) {
  const controller = useController(), tr = useT();
  const close = () => controller.closeDialog();
  return <Modal title={tr("error.openFailed", { name: baseName(path) })} role="alertdialog" onClose={close}
    footer={<button className="tb primary" type="button" data-autofocus onClick={close}>{tr("dialog.archiveError.leave")}</button>}>
    <MissingHelper program="xdg" open={() => { close(); void controller.openSettings("info"); }} />
  </Modal>;
}
