import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useAppState, useController, useT } from "../../app/context";
import type { TranslationKey } from "../../i18n";
import { Highlight } from "../../settings/Highlight";
import { dropKey, effectiveBindings, eventToSpec, REBINDABLE_COMMANDS, RESERVED_SPECS } from "../../state/keymap";
import type { ExternalTool } from "../../ipc/types";
import { exampleContext, expand, GRID, joinArgs, MAX_TOOLS, scriptWarning, splitArgs, validate, type FieldErrors } from "../../state/tools";
import { Icon } from "../Icon";
import { Modal } from "../Modal";
import { Shortcut } from "../Shortcut";

const k = (key: string) => key as TranslationKey;
/** In einem niedrigen Fenster liegt der Hinweis sonst unter dem Rand. */
const reveal = (el: HTMLElement | null) => el?.scrollIntoView?.({ block: "nearest" });
type Owner = { name: string; tool?: string; command?: string };

function Editor({ tool, isNew, onClose }: { tool: ExternalTool; isNew: boolean; onClose: () => void }) {
  const tr = useT(), controller = useController(), settings = useAppState(s => s.settings);
  const [name, setName] = useState(tool.name), [program, setProgram] = useState(tool.program), [args, setArgs] = useState(joinArgs(tool.args));
  const [shortcut, setShortcut] = useState(tool.shortcut), [capture, setCapture] = useState(false), [reserved, setReserved] = useState(false);
  const [conflict, setConflict] = useState<{ spec: string; owner: Owner } | null>(null), [take, setTake] = useState<Owner | null>(null);
  const [errors, setErrors] = useState<FieldErrors>({});
  const argRef = useRef<HTMLInputElement>(null);
  const ownerOf = (spec: string): Owner | null => {
    const other = (settings.externalTools ?? []).find(t => t.id !== tool.id && t.shortcut === spec);
    if (other) return { name: other.name, tool: other.id };
    const b = effectiveBindings(settings.keybindings), c = REBINDABLE_COMMANDS.find(c => b[c] === spec);
    return c ? { name: tr(k(`keys.cmd.${c}`)), command: c } : null;
  };
  useEffect(() => {
    if (!capture) return;
    const onKey = (e: KeyboardEvent) => {
      if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
      e.preventDefault(); e.stopPropagation();
      if (e.key === "Escape") { setCapture(false); setReserved(false); return; }
      const spec = eventToSpec(e);
      if (!spec || RESERVED_SPECS.has(spec)) { setReserved(true); return; }
      setCapture(false); setReserved(false);
      const owner = ownerOf(spec);
      if (owner) setConflict({ spec, owner }); else { setShortcut(spec); setConflict(null); setTake(null); }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });
  const insert = (p: string) => {
    const el = argRef.current!, a = el.selectionStart ?? args.length, b = el.selectionEnd ?? a;
    const before = args.slice(0, a), text = (before && !/[\s=:"']$/.test(before) ? " " : "") + p;
    setArgs(before + text + args.slice(b));
    requestAnimationFrame(() => { el.focus(); el.setSelectionRange(a + text.length, a + text.length); });
  };
  const live = validate(name, program, args, (settings.externalTools ?? []).filter(t => t.id !== tool.id));
  const splitProgram = () => { const [first = "", ...rest] = splitArgs(program).args; setProgram(first); setArgs(v => [joinArgs(rest), v].filter(Boolean).join(" ")); setErrors(e => ({ ...e, program: undefined })); };
  const save = () => {
    setErrors(live);
    const bad = (["name", "program", "args"] as const).find(f => live[f]);
    if (bad) { document.getElementById(`tool-${bad}`)?.focus(); return; }
    const next: ExternalTool = { id: tool.id, name: name.trim(), program: program.trim(), args: splitArgs(args).args, shortcut };
    controller.updateSettings(s => {
      let list = (s.externalTools ?? []).map(t => take?.tool === t.id ? { ...t, shortcut: "" } : t);
      list = isNew ? [...list, next] : list.map(t => t.id === next.id ? next : t);
      return { ...s, externalTools: list, ...(take?.command ? { keybindings: dropKey(s.keybindings, shortcut) } : {}) };
    });
    onClose();
  };
  const err = (f: keyof FieldErrors) => errors[f] && live[f] ? <p className="field-error" role="alert" id={`tool-${f}-err`}>{tr(k(live[f]!))}{live[f] === "tools.err.programArgs" && <button type="button" className="tb small" onClick={splitProgram}>{tr("tools.split")}</button>}</p> : null;
  const preview = live.args ? null : expand({ program: program.trim() || "…", args: splitArgs(args).args }, exampleContext(tr("tools.exLeft"), tr("tools.exRight")));
  return createPortal(<Modal className="tool-editor" title={tr(isNew ? "tools.new" : "tools.editTitle")} onClose={onClose} footer={<>
    <button type="button" className="tb" onClick={onClose}>{tr("action.cancel")}</button>
    <button type="button" className="tb primary" onClick={save}>{tr("tools.save")}</button></>}>
    <div className="tool-form" onKeyDown={e => { if (e.key === "Enter" && e.target instanceof HTMLInputElement) { e.preventDefault(); save(); } }}>
      <label htmlFor="tool-name">{tr("tools.name")}</label>
      <div><input id="tool-name" data-autofocus maxLength={60} value={name} aria-invalid={!!(errors.name && live.name)} onChange={e => setName(e.target.value)} />{err("name")}</div>
      <label htmlFor="tool-program">{tr("tools.program")}</label>
      <div><input id="tool-program" className="mono" spellCheck={false} value={program} aria-invalid={!!(errors.program && live.program)} aria-describedby="tool-program-help" onChange={e => setProgram(e.target.value)} />{err("program") ?? <p className="field-help" id="tool-program-help">{tr("tools.programHelp")}</p>}</div>
      <label htmlFor="tool-args">{tr("tools.args")}</label>
      <div><input id="tool-args" ref={argRef} className="mono" spellCheck={false} value={args} aria-invalid={!!live.args} onChange={e => setArgs(e.target.value)} />
        {live.args ? <p className="field-error" role="alert">{tr(k(live.args))}</p> : null}
        {scriptWarning(program, args) && <p className="tool-warn" role="status">{tr("tools.warn.script")} <code>{"-c '… \"$@\"' sh %fc"}</code></p>}
        <table className="tool-grid"><caption>{tr("tools.gridHelp")}</caption><thead><tr><td />{["l", "c", "r"].map(s => <th scope="col" key={s}>{tr(k(`tools.side.${s}`))}</th>)}</tr></thead>
          <tbody>{GRID.map(([row, cells]) => <tr key={row}><th scope="row">{tr(k(`tools.row.${row}`))}</th>{cells.map((p, i) => <td key={p}><button type="button" className="tb small mono" aria-label={`${p}: ${tr(k(`tools.row.${row}`))}, ${tr(k(`tools.side.${["l", "c", "r"][i]}`))}`} onClick={() => insert(p)}>{p}</button></td>)}</tr>)}</tbody></table></div>
      <span className="tool-label">{tr("tools.example")}</span>
      <div className="tool-preview" aria-live="polite">{preview && "argv" in preview ? preview.argv.map((a, i) => <code key={i}>{a || "''"}</code>) : "–"}<p className="field-help">{tr("tools.exampleHelp")}</p></div>
      <span className="tool-label" id="tool-key-label">{tr("tools.shortcut")}</span>
      <div role="group" aria-labelledby="tool-key-label"><div className="tool-key">
        {capture ? <kbd className="keys-key capturing">{tr("settings.keys.capture")}</kbd> : shortcut ? <span className="keys-caps"><Shortcut spec={shortcut} /></span> : <span className="muted">{tr("tools.noKey")}</span>}
        <button type="button" className="tb small" onClick={() => { setCapture(!capture); setConflict(null); setReserved(false); }}>{tr("settings.keys.change")}</button>
        {shortcut && !capture && <button type="button" className="tb small" onClick={() => { setShortcut(""); setTake(null); }}>{tr("tools.clearKey")}</button>}
      </div>
        {reserved && <p className="field-error" role="alert" ref={reveal}>{tr("settings.keys.reserved")}</p>}
        {conflict && <div className="keys-msg" role="alert" ref={reveal}><span>{tr("settings.keys.conflict", { key: conflict.spec, command: conflict.owner.name })} {tr("settings.keys.replaceHint", { command: conflict.owner.name })}</span>
          <button type="button" className="tb small" onClick={() => { setShortcut(conflict.spec); setTake(conflict.owner); setConflict(null); }}>{tr("settings.keys.replace")}</button>
          <button type="button" className="tb small" onClick={() => setConflict(null)}>{tr("action.cancel")}</button></div>}
        {take && <p className="field-help" role="status">{tr("tools.taken", { command: take.name })}</p>}</div>
    </div>
  </Modal>, document.body);
}

/** Seite „Werkzeuge“ der Einstellungen: Liste und Formular für eigene Programme. */
export function ToolsSettings({ query, flatpak }: { query: string; flatpak: boolean }) {
  const tr = useT(), controller = useController(), tools = useAppState(s => s.settings.externalTools) ?? [];
  const [edit, setEdit] = useState<{ tool: ExternalTool; isNew: boolean } | null>(null), [removing, setRemoving] = useState("");
  const set = (next: ExternalTool[]) => controller.updateSettings(s => ({ ...s, externalTools: next }));
  const move = (i: number, d: number) => { const next = [...tools]; [next[i], next[i + d]] = [next[i + d]!, next[i]!]; set(next); };
  return <div className="tools-settings">
    {flatpak && <p className="tool-warn" role="status">{tr("tools.flatpak")}</p>}
    {!tools.length && <div className="tools-empty"><p>{tr("tools.empty")}</p><p className="muted">{tr("tools.emptyHint")}</p></div>}
    {!!tools.length && <ul className="tools-list">{tools.map((t, i) => <li key={t.id}>
      <span className="tools-text"><strong><Highlight text={t.name} query={query} /></strong><code title={joinArgs([t.program, ...t.args])}>{joinArgs([t.program, ...t.args])}</code></span>
      <span className="keys-caps"><Shortcut spec={t.shortcut} /></span>
      {removing === t.id ? <span className="tools-actions" role="alertdialog" aria-label={tr("tools.delete")}><span>{tr("tools.deleteAsk", { name: t.name })}</span><button type="button" className="tb small" autoFocus onClick={() => setRemoving("")}>{tr("action.cancel")}</button><button type="button" className="tb small warn" onClick={() => { set(tools.filter(x => x.id !== t.id)); setRemoving(""); }}>{tr("tools.delete")}</button></span>
        : <span className="tools-actions">
          <button type="button" className="tb small" disabled={i === 0} aria-label={tr("tools.up", { name: t.name })} title={tr("tools.upTip")} onClick={() => move(i, -1)}><Icon name="sortUp" size={14} /></button>
          <button type="button" className="tb small" disabled={i === tools.length - 1} aria-label={tr("tools.down", { name: t.name })} title={tr("tools.downTip")} onClick={() => move(i, 1)}><Icon name="down" size={14} /></button>
          <button type="button" className="tb small" aria-label={`${t.name}: ${tr("tools.edit")}`} onClick={() => setEdit({ tool: t, isNew: false })}>{tr("tools.edit")}</button>
          <button type="button" className="tb small" aria-label={`${t.name}: ${tr("tools.delete")}`} onClick={() => setRemoving(t.id)}>{tr("tools.delete")}</button></span>}
    </li>)}</ul>}
    <button type="button" className="tb tools-add" disabled={tools.length >= MAX_TOOLS} title={tools.length >= MAX_TOOLS ? tr("tools.max", { count: MAX_TOOLS }) : undefined} onClick={() => setEdit({ isNew: true, tool: { id: crypto.randomUUID(), name: "", program: "", args: [], shortcut: "" } })}><Icon name="plus" size={14} />{tr("tools.add")}</button>
    {edit && <Editor key={edit.tool.id} {...edit} onClose={() => setEdit(null)} />}
  </div>;
}
