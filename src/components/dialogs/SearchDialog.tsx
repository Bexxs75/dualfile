import { useEffect, useRef, useState } from "react";
import { useAppState, useController, useLanguage, useT } from "../../app/context";
import { searchNote, type SearchResult, type SearchRun } from "../../app/search";
import { activeTabOf, type WinIdx } from "../../app/state";
import { formatBytes, formatDate } from "../../i18n";
import type { SearchHit } from "../../ipc/types";
import { baseName, displayPath, parentPath } from "../../state/paths";
import { Modal } from "../Modal";
import { SearchMatch, relativeDir } from "../SearchMatch";

const SHOWN = 500;

/** Dateien unterhalb des aktuellen Ordners nach Name und Inhalt suchen; ein Treffer öffnet seinen Ordner. */
export function SearchDialog({ w }: { w: WinIdx }) {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const connections = useAppState(state => state.remoteConnections);
  const root = useAppState(state => activeTabOf(state, w).path);
  const [name, setName] = useState("");
  const [nameCase, setNameCase] = useState(false);
  const [recursive, setRecursive] = useState(true);
  const [inArchives, setInArchives] = useState(false);
  const [text, setText] = useState("");
  const [textCase, setTextCase] = useState(false);
  const [regex, setRegex] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [found, setFound] = useState<(SearchResult & { content: boolean }) | null>(null);
  const [shown, setShown] = useState(SHOWN);
  const run = useRef<SearchRun | null>(null);
  useEffect(() => () => run.current?.cancel(), []);

  const empty = !name.trim() && !text;
  const start = async () => {
    if (empty || running) return;
    setError(null); setFound(null); setShown(SHOWN); setRunning(true);
    const mine = run.current = controller.runSearch(root, {
      name: name.trim() || null, nameCaseSensitive: nameCase, recursive, inArchives,
      text: text || null, textCaseSensitive: textCase, textRegex: regex,
    });
    try { setFound({ ...await mine.result, content: !!text }); }
    catch (e) { setError(controller.describeError(e, { path: root })); }
    setRunning(false);
  };
  const show = (hit: SearchHit) => { controller.closeDialog(); void controller.navigateTo(w, parentPath(hit.path), baseName(hit.path)); };
  const box = (value: boolean, set: (v: boolean) => void, label: string) =>
    <label><input type="checkbox" checked={value} onChange={e => set(e.target.checked)} /> {label}</label>;
  const note = found && searchNote(found.summary);

  return <Modal title={tr("search.title")} wide onClose={() => controller.closeDialog()} footer={<>
    <button type="button" className="tb" onClick={() => controller.closeDialog()}>{tr("action.close")}</button>
    {running
      ? <button type="button" className="tb" onClick={() => run.current?.cancel()}>{tr("search.cancel")}</button>
      : <button type="submit" form="search-start" className="tb primary" disabled={empty}>{tr("search.start")}</button>}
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
    {found && found.hits.length ? <div className="hit-wrap"><table className="hit-table" aria-label={tr("search.results")}>
      <colgroup><col style={{ width: "20%" }} /><col style={{ width: "22%" }} /><col style={{ width: 80 }} /><col style={{ width: 140 }} />{found.content ? <col /> : null}</colgroup>
      <thead><tr><th>{tr("search.colFolder")}</th><th>{tr("search.colFile")}</th><th className="r">{tr("column.size")}</th><th className="r">{tr("column.modified")}</th>{found.content ? <th>{tr("search.colMatch")}</th> : null}</tr></thead>
      <tbody>{found.hits.slice(0, shown).map(hit => <tr key={hit.path}>
        <td className="fo" title={displayPath(parentPath(hit.path), connections)}>{relativeDir(displayPath(root, connections), displayPath(parentPath(hit.path), connections))}</td>
        <td><button type="button" title={tr("search.showInFolder")} onClick={() => show(hit)}>{baseName(hit.path)}</button></td>
        <td className="r">{hit.kind === "dir" ? "" : formatBytes(hit.size, language)}</td>
        <td className="r">{formatDate(hit.modified, language)}</td>
        {found.content ? <td className="mt"><SearchMatch hit={hit} /></td> : null}
      </tr>)}</tbody>
    </table></div> : null}
    <p className="muted search-status" role="status">
      {running ? tr("search.running") : found ? found.hits.length ? tr("search.found", { count: found.hits.length }) : `${tr("search.none")}. ${tr("search.noneHint")}` : ""}
      {note ? <> · <b>{tr("search.incomplete")}.</b> {tr(note)}</> : null}
      {found && found.hits.length > shown ? <> <button type="button" className="tb small" onClick={() => setShown(shown + SHOWN)}>{tr("search.more")}</button></> : null}
    </p>
  </Modal>;
}
