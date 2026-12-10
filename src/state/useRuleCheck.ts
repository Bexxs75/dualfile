import { useEffect, useState } from "react";
import { useRuntime } from "../app/context";
import type { GlobIssue } from "../ipc/types";

export function useRuleCheck(patterns: string[], kind: "glob" | "marker", enabled = true) {
  const { api } = useRuntime();
  const key = enabled ? JSON.stringify(patterns) : null;
  const [answer, setAnswer] = useState<{ key: string; kind: typeof kind; issue: GlobIssue | null }>();
  useEffect(() => {
    if (key === null) return;
    let active = true;
    const patterns = JSON.parse(key) as string[];
    const timer = setTimeout(() => {
      const check = api.checkExclusionPattern(patterns.join("\n"), kind);
      void check.then(issue => { if (active) setAnswer({ key, kind, issue }); }, () => {});
    }, 150);
    return () => { active = false; clearTimeout(timer); };
  }, [api, key, kind]);
  return answer?.key === key && answer.kind === kind ? answer.issue : undefined;
}
