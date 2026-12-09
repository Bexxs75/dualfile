import { useEffect, useState } from "react";
import { useController } from "../app/context";
import type { NameCheck } from "../ipc/types";

export function useNameCheck(parent: string, names: string[]) {
  const { api } = useController();
  const key = names.length > 0 ? JSON.stringify([parent, names]) : null;
  const [answer, setAnswer] = useState<{ key: string; check: NameCheck | null } | null>(null);
  useEffect(() => {
    if (key === null) return;
    let active = true;
    const [path, requested] = JSON.parse(key) as [string, string[]];
    const timer = setTimeout(() => {
      void api.checkNames(path, requested).then(
        (check) => { if (active) setAnswer({ key, check }); },
        () => { if (active) setAnswer({ key, check: null }); },
      );
    }, 150);
    return () => { active = false; clearTimeout(timer); };
  }, [api, key]);
  const check = answer?.key === key ? answer.check : null;
  return { profile: check?.profile, issues: check?.issues, pending: key !== null && answer?.key !== key };
}
