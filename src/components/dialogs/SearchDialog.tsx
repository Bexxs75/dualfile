import { useState } from "react";
import { useAppState, useController, useT } from "../../app/context";
import { realFolder } from "../../app/search";
import { activeTabOf, type WinIdx } from "../../app/state";
import { displayPath } from "../../state/paths";
import { Modal } from "../Modal";

/** Startformular der Dateisuche; die Treffer stehen im Such-Tab. `from`: dessen Suche ändern. */
export function SearchDialog({ w, from }: { w: WinIdx; from?: string }) {
  const controller = useController();
  const tr = useT();
  const connections = useAppState(state => state.remoteConnections);
  const root = useAppState(state => realFolder(state, from ?? activeTabOf(state, w).path));
  const old = useAppState(state => (from ? state.searches[from]?.options : undefined));
  const [name, setName] = useState(old?.name ?? "");
  const [nameCase, setNameCase] = useState(old?.nameCaseSensitive ?? false);
  const [recursive, setRecursive] = useState(old?.recursive ?? true);
  const [inArchives, setInArchives] = useState(old?.inArchives ?? false);
  const [text, setText] = useState(old?.text ?? "");
  const [textCase, setTextCase] = useState(old?.textCaseSensitive ?? false);
  const [regex, setRegex] = useState(old?.textRegex ?? false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const empty = !name.trim() && !text;
  const start = async () => {
    if (empty || busy) return;
    setBusy(true);
    setError(await controller.startSearch(w, root, {
      name: name.trim() || null, nameCaseSensitive: nameCase, recursive, inArchives,
      text: text || null, textCaseSensitive: textCase, textRegex: regex,
    }, from));
    setBusy(false);
  };
  const box = (value: boolean, set: (v: boolean) => void, label: string) =>
    <label><input type="checkbox" checked={value} onChange={e => set(e.target.checked)} /> {label}</label>;

  return <Modal title={tr("search.title")} onClose={() => controller.closeDialog()} footer={<>
    <button type="button" className="tb" onClick={() => controller.closeDialog()}>{tr("action.cancel")}</button>
    <button type="submit" form="search-start" className="tb primary" disabled={empty || busy}>{tr("search.start")}</button>
  </>}>
    <form id="search-start" className="search-start" onSubmit={e => { e.preventDefault(); void start(); }}>
      <div className="where">{tr("search.inFolder")}: <b>{displayPath(root, connections)}</b></div>
      <div className="group">
        <label htmlFor="sf-name">{tr("search.nameLabel")}</label>
        <input id="sf-name" type="text" value={name} data-autofocus onChange={e => setName(e.target.value)} aria-describedby="sf-name-hint" spellCheck={false} />
        <small id="sf-name-hint" className="muted">{tr("search.nameHint")}</small>
        <div className="checks">{box(recursive, setRecursive, tr("search.recursive"))}{box(nameCase, setNameCase, tr("search.case"))}{box(inArchives, setInArchives, tr("search.archives"))}</div>
      </div>
      <div className="group">
        <label htmlFor="sf-text">{tr("search.textLabel")}</label>
        <input id="sf-text" type="text" value={text} onChange={e => setText(e.target.value)} aria-describedby="sf-text-hint" spellCheck={false} />
        <small id="sf-text-hint" className="muted">{tr("search.textHint")}</small>
        <div className="checks">{box(textCase, setTextCase, tr("search.case"))}{box(regex, setRegex, tr("search.regex"))}</div>
      </div>
      {error ? <p role="alert" className="field-error">{error}</p> : null}
    </form>
  </Modal>;
}
