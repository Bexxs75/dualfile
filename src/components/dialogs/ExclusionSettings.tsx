import { useEffect, useId, useMemo, useState } from "react";
import { useAppState, useController, useT } from "../../app/context";
import type { ExclusionRule, ExclusionScope, ExclusionSettings as Settings } from "../../ipc/types";
import { builtinRules, builtinText, byteLength, checkExclusionPattern, effectiveRules, validPlace } from "../../settings/exclusions";
import { useRuleCheck } from "../../state/useRuleCheck";

function RuleRow({ rule, readonly, place, places, draft, activate, update, remove, reset }: {
  rule: ExclusionRule;
  readonly: boolean;
  place: string;
  places: string[];
  draft: boolean;
  activate: () => void;
  update: (rule: ExclusionRule) => void;
  remove: () => void;
  reset: () => void;
}) {
  const tr = useT(), errorId = useId();
  const [editing, setEditing] = useState(() => !readonly && draft);
  const [newPlace, setNewPlace] = useState(place);
  const preset = rule.id.startsWith("builtin.");
  const glob = "glob" in rule.kind ? rule.kind.glob : undefined;
  const marker = "marker" in rule.kind ? rule.kind.marker : undefined;
  const patterns = marker?.names ?? [glob?.pattern ?? ""];
  const kind = marker ? "marker" : "glob";
  const patternText = patterns.join("\n");
  const checked = useRuleCheck(patterns, kind, !preset && (editing || draft));
  const storedIssue = useMemo(() => preset ? null : checkExclusionPattern(patternText, kind), [preset, patternText, kind]);
  const issue = preset || draft && !patternText ? null : checked === undefined ? storedIssue : checked;
  useEffect(() => {
    if (draft && !readonly && checked === null && patternText) activate();
  }, [activate, checked, draft, patternText, readonly]);
  const name = preset ? tr(builtinText(rule.id, "label")) : marker?.label || glob?.pattern || tr("exclude.pattern");
  const field = {
    "aria-invalid": !!issue,
    "aria-describedby": issue ? errorId : undefined,
    spellCheck: false,
  };
  const error = issue && <p id={errorId} className="field-error" role="alert">{tr("exclude.invalidPattern")} {tr(`exclude.error.${issue}`)}</p>;
  return <li className="settings-group">
    <div>
      <input type="checkbox" aria-describedby={issue ? errorId : undefined} aria-invalid={!!issue} aria-label={tr("exclude.enabled", { name })} checked={rule.enabled && !issue}
        disabled={readonly || draft || !!issue} onChange={event => update({ ...rule, enabled: event.target.checked })} />
      <strong>{name}</strong>{" "}
      <span className="muted">{tr(rule.scope === "everywhere" ? "exclude.everywhere" : "exclude.place")}</span>{" "}
      {preset && <span className="muted">{tr("exclude.builtin")}</span>}{" "}
      {!readonly && <>
        <button type="button" className="link" aria-expanded={editing} onClick={() => setEditing(!editing)}>{tr("exclude.edit")}</button>{" "}
        {preset ? <button type="button" className="link" onClick={reset}>{tr("settings.reset")}</button>
          : <button type="button" className="link" onClick={remove}>{tr("exclude.delete")}</button>}
      </>}
    </div>
    <div>{tr(marker ? "exclude.kind.marker" : "exclude.kind.glob")}{" "}
      <code>{patterns.join(", ")}</code>{" "}
      {glob && tr(`exclude.${glob.target}`)}{marker && tr(`exclude.${marker.strength}`)}
    </div>
    {(preset || rule.note || marker?.label) && <p className="muted">{preset ? tr(builtinText(rule.id, "reason")) : rule.note || marker?.label}</p>}
    {editing && !readonly && <div>
      <label>{tr("exclude.scope")}{" "}
        <select value={rule.scope === "everywhere" ? "" : rule.scope.place} onChange={event => {
          const value = event.target.value;
          update({ ...rule, scope: value ? { place: value } : "everywhere" });
        }}>
          <option value="">{tr("exclude.everywhere")}</option>
          {[...new Set([...places, rule.scope === "everywhere" ? "" : rule.scope.place, validPlace(place) ? place : ""])].filter(Boolean)
            .map(path => <option key={path} value={path}>{path}</option>)}
        </select>
      </label>
      <label>{tr("exclude.place")} <input value={newPlace} onChange={event => setNewPlace(event.target.value)} /></label>{" "}
      <button type="button" className="tb" disabled={!validPlace(newPlace)}
        onClick={() => update({ ...rule, scope: { place: newPlace } })}>{tr("exclude.applyPlace")}</button>
      {!preset && glob && <>
        <label className="fld">{tr("exclude.pattern")}
          <input {...field} value={glob.pattern} onChange={event => {
            const pattern = event.target.value;
            if (byteLength(pattern) <= 256) update({ ...rule, kind: { glob: { ...glob, pattern } } });
          }} />
        </label>
        {error}
        <label>{tr("exclude.target")}{" "}
          <select value={glob.target} onChange={event => update({ ...rule, kind: { glob: { ...glob, target: event.target.value as typeof glob.target } } })}>
            {(["files", "folders", "both"] as const).map(target => <option key={target} value={target}>{tr(`exclude.${target}`)}</option>)}
          </select>
        </label>
        <label><input type="checkbox" checked={glob.ignoreCase}
          onChange={event => update({ ...rule, kind: { glob: { ...glob, ignoreCase: event.target.checked } } })} />{tr("exclude.ignoreCase")}</label>
      </>}
      {!preset && marker && <>
        <label className="fld">{tr("exclude.names")}
          <textarea {...field} value={marker.names.join("\n")} onChange={event => {
            const names = event.target.value.split("\n");
            if (names.length <= 8 && names.every(name => byteLength(name) <= 128)) {
              update({ ...rule, kind: { marker: { ...marker, names } } });
            }
          }} />
        </label>
        {error}
        <label>{tr("exclude.strength")}{" "}
          <select value={marker.strength} onChange={event => update({ ...rule, kind: { marker: { ...marker, strength: event.target.value as typeof marker.strength } } })}>
            {(["strong", "weak"] as const).map(strength => <option key={strength} value={strength}>{tr(`exclude.${strength}`)}</option>)}
          </select>
        </label>
        <label>{tr("exclude.label")} <input value={marker.label} maxLength={60}
          onChange={event => update({ ...rule, kind: { marker: { ...marker, label: event.target.value } } })} /></label>
      </>}
      {!preset && <label className="fld">{tr("exclude.reason")}
        <input value={rule.note} maxLength={120} onChange={event => update({ ...rule, note: event.target.value })} />
      </label>}
    </div>}
    {(!editing || readonly) && error}
  </li>;
}

export function ExclusionSettings({ activePlace }: { activePlace: string }) {
  const tr = useT(), controller = useController(), scopeId = useId(), placeErrorId = useId(), gitignoreId = useId();
  const settings = useAppState(state => state.settings.exclusions);
  const [local, setLocal] = useState(false), [place, setPlace] = useState("");
  const [drafts, setDrafts] = useState<string[]>([]);
  const [kind, setKind] = useState<"glob" | "marker">("glob");
  const selectedScope: ExclusionScope = local ? { place } : "everywhere";
  const set = (edit: (settings: Settings) => Settings) =>
    controller.updateSettings(state => ({ ...state, exclusions: edit(state.exclusions) }));
  const rules = effectiveRules(settings);
  const places = [...new Set(rules.flatMap(rule => rule.scope === "everywhere" ? [] : [rule.scope.place]))];
  const same = (scope: ExclusionScope) => scope === "everywhere" ? !local : local && scope.place === place;
  const row = (rule: ExclusionRule, readonly = false) => <RuleRow key={rule.id} rule={rule} readonly={readonly} place={place} places={places}
    draft={drafts.includes(rule.id)} activate={() => {
      setDrafts(ids => ids.filter(id => id !== rule.id));
      set(old => ({ ...old, rules: old.rules.map(item => item.id === rule.id ? { ...item, enabled: true } : item) }));
    }}
    update={next => set(old => {
      const preset = builtinRules.find(item => item.id === rule.id);
      if (!preset) return { ...old, rules: old.rules.map(item => item.id === rule.id ? next : item) };
      const builtin = old.builtin.filter(item => item.id !== rule.id);
      if (next.enabled !== preset.enabled || next.scope !== preset.scope) {
        builtin.push({ id: rule.id, enabled: next.enabled, scope: next.scope });
      }
      return { ...old, builtin };
    })}
    remove={() => set(old => ({ ...old, rules: old.rules.filter(item => item.id !== rule.id) }))}
    reset={() => set(old => ({ ...old, builtin: old.builtin.filter(item => item.id !== rule.id) }))} />;
  const isValidPlace = validPlace(place), limit = settings.rules.length >= 150;
  return <>
    <p className="muted">{tr("exclude.globHelp")}</p>
    <span id={scopeId}>{tr("exclude.scope")}</span>
    <div className="seg" role="radiogroup" aria-labelledby={scopeId} onKeyDown={event => {
      if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      const next = event.key === "Home" ? false : event.key === "End" ? true : !local;
      setLocal(next);
      event.currentTarget.querySelectorAll("button")[Number(next)]?.focus();
    }}>
      <button type="button" role="radio" tabIndex={local ? -1 : 0} aria-checked={!local} className={!local ? "on" : undefined} onClick={() => setLocal(false)}>{tr("exclude.everywhere")}</button>
      <button type="button" role="radio" tabIndex={local ? 0 : -1} aria-checked={local} className={local ? "on" : undefined} onClick={() => setLocal(true)}>{tr("exclude.placeOnly")}</button>
    </div>
    {local && <>
      <label className="fld">{tr("exclude.place")}
        <input value={place} aria-invalid={!!place && !isValidPlace} aria-describedby={place && !isValidPlace ? placeErrorId : undefined}
          onChange={event => setPlace(event.target.value)} />
      </label>
      <button type="button" className="tb" disabled={!validPlace(activePlace)} onClick={() => setPlace(activePlace)}>{tr("exclude.activePlace")}</button>
      {places.length > 0 && <select aria-label={tr("exclude.savedPlaces")} value={places.includes(place) ? place : ""} onChange={e => setPlace(e.target.value)}>
        <option value="">{tr("exclude.savedPlaces")}</option>{places.map(path => <option key={path}>{path}</option>)}
      </select>}
      {place && !isValidPlace && <p id={placeErrorId} className="field-error" role="alert">{tr("exclude.invalidPlace")}</p>}
    </>}
    <ul>
      {rules.filter(rule => same(rule.scope)).map(rule => row(rule))}
      {local && isValidPlace && <li><h3>{tr("exclude.inherited")}</h3></li>}
      {local && isValidPlace && rules.filter(rule => rule.scope === "everywhere").map(rule => row(rule, true))}
    </ul>
    <label>{tr("exclude.ruleType")}{" "}
      <select aria-label={tr("exclude.ruleType")} value={kind} onChange={event => setKind(event.target.value as typeof kind)}>
        <option value="glob">{tr("exclude.kind.glob")}</option><option value="marker">{tr("exclude.kind.marker")}</option>
      </select>
    </label>{" "}
    <button type="button" className="tb" disabled={limit || local && !isValidPlace} onClick={() => {
      const id = crypto.randomUUID();
      setDrafts(ids => [...ids, id]);
      set(old => ({
      ...old, rules: [...old.rules, {
        id, enabled: false, scope: selectedScope, note: "",
        kind: kind === "glob" ? { glob: { pattern: "", target: "both", ignoreCase: false } }
          : { marker: { names: [""], strength: "strong", label: "" } },
      }],
      }));
    }}>{tr("exclude.add")}</button>
    {limit && <p className="field-error" role="alert">{tr("exclude.limit")}</p>}
    <button type="button" className="link" disabled={!settings.builtin.length} onClick={() => set(old => ({ ...old, builtin: [] }))}>{tr("exclude.resetPresets")}</button>
    <label className="fld"><input type="checkbox" checked={settings.useGitignore} aria-describedby={gitignoreId}
      onChange={event => set(old => ({ ...old, useGitignore: event.target.checked }))} />{tr("exclude.gitignore")}</label>
    <p id={gitignoreId} className="muted">{tr("exclude.gitignoreHelp")}</p>
  </>;
}

export const exclusionSearchKeys = ["settings.section.ausschluss", "settings.sub.ausschluss", "exclude.globHelp", "exclude.gitignoreHelp",
  ...builtinRules.flatMap(rule => [builtinText(rule.id, "label"), builtinText(rule.id, "reason")])] as const;
