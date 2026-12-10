import { useEffect, useId, useState } from "react";
import { useAppState, useController, useLanguage, useT } from "../../app/context";
import type { ExclusionStatus, ExclusionSummary } from "../../ipc/types";
import { builtinText } from "../../settings/exclusions";
import { baseName } from "../../state/paths";

export function ExclusionLine({ roots, summary, usage, include }: {
  roots: string[];
  summary?: ExclusionSummary | null;
  usage?: boolean;
  include?: (paths: string[]) => void;
}) {
  const tr = useT(), controller = useController(), language = useLanguage(), id = useId();
  const settings = useAppState(state => state.settings.exclusions);
  const key = !summary && JSON.stringify(roots.filter(Boolean));
  const [status, setStatus] = useState<ExclusionStatus>();
  useEffect(() => {
    if (!key) return;
    let active = true;
    const timer = setTimeout(() => {
      void controller.flushExclusions().then(() => controller.api.exclusionStatus(JSON.parse(key) as string[]))
        .then(answer => { if (active) setStatus(answer); }, () => { if (active) setStatus(undefined); });
    }, 150);
    return () => { active = false; clearTimeout(timer); };
  }, [controller, key, settings]);
  const fmt = new Intl.NumberFormat(language);
  const active = summary?.rulesActive ?? status?.rulesActive;
  const invalid = summary?.rulesInvalid ?? status?.rulesInvalid ?? 0;
  const name = (ruleId: string, reason = false) => {
    if (ruleId.startsWith("builtin.")) return tr(builtinText(ruleId, reason ? "reason" : "label"));
    if (ruleId === "gitignore") return ".gitignore";
    const rule = settings.rules.find(rule => rule.id === ruleId);
    if (!rule) return ruleId;
    return "marker" in rule.kind
      ? (reason && rule.note || rule.kind.marker.label || rule.kind.marker.names.join(", "))
      : rule.kind.glob.pattern;
  };
  const open = () => void controller.openSettings("ausschluss");
  return <div>
    <p className="muted">
      {summary ? tr("exclude.summary", {
        rules: tr("exclude.rules", { count: summary.rulesActive, n: fmt.format(summary.rulesActive) }),
        items: tr("exclude.items", { count: summary.skipped, n: fmt.format(summary.skipped) }),
      }) : tr("exclude.active", { n: active === undefined ? "…" : fmt.format(active) })}{" "}
      {usage && tr("exclude.usage")}{" "}
      <button type="button" className="link" onClick={open}>{tr("exclude.view")}</button>
    </p>
    {invalid > 0 && <p className="field-error" role="status">{tr("exclude.invalid", { count: invalid, n: fmt.format(invalid) })}</p>}
    {summary?.gitignoreLocalOnly && <p className="muted">{tr("exclude.gitignoreLocalOnly")}</p>}
    {summary?.gitignoreTruncated && <p className="field-error" role="status">{tr("exclude.gitignoreTruncated")}</p>}
    {summary && summary.byRule.length > 0 && <details>
      <summary>{tr("exclude.details")}</summary><p className="muted">{tr("exclude.countHelp")}</p>
      <ul>{summary.byRule.map(rule => <li key={rule.id}>{name(rule.id)} · {fmt.format(rule.count)}</li>)}</ul>
    </details>}
    {summary && summary.projects.length > 0 && <>
      <ul>{summary.projects.map((project, index) => <li key={`${project.relative ?? project.path}-${index}`} title={project.path} aria-describedby={`${id}-${index}`}>
        <span id={`${id}-${index}`} className="sr-only">{project.path}</span>
        {tr("exclude.project", { name: baseName(project.path), reason: name(project.ruleId, true) })}{" "}
        <span className="muted">{tr(`exclude.${project.strength}`)}</span>{" "}
        {include && <button type="button" className="tb" onClick={() => include([project.relative ?? project.path])}>{tr("exclude.include")}</button>}{" "}
        <button type="button" className="link" onClick={open}>{tr("exclude.viewRule")}</button>
      </li>)}</ul>
      {summary.projectsMore > 0 && <p className="muted">{tr("exclude.more", { n: fmt.format(summary.projectsMore) })}</p>}
      {include && <button type="button" className="tb" onClick={() => include(summary.projects.map(project => project.relative ?? project.path))}>{tr("exclude.includeAll")}</button>}
    </>}
  </div>;
}
