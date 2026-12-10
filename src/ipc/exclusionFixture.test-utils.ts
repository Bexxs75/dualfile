import cases from "../../tests/fixtures/exclusion-globs.json";
import { HOME, ManualScheduler } from "../test-utils";
import { createMockApi } from "./mock";
import { defaultSettings } from "../app/state";
import type { ExclusionKind } from "./types";

// The Windows-string cases exercise the lexical engine directly. The virtual
// file tree in these scanner tests represents the Linux desktop.
export const localExclusionCases = cases.filter(c => !("root" in c));

export async function makeExclusionFixture(c: typeof localExclusionCases[number]) {
  const scheduler = new ManualScheduler();
  const api = createMockApi({ scheduler, initialSettings: {
    ...defaultSettings,
    exclusions: {
      rules: [{
        id: "fixture", scope: "everywhere", enabled: true, note: "",
        kind: { glob: { pattern: c.pattern, ignoreCase: c.ignoreCase,
          target: c.target as Extract<ExclusionKind, { glob: unknown }>["glob"]["target"],
        } },
      }],
      builtin: [], useGitignore: false,
    },
  } });
  const root = await api.makeDir(HOME, "exclusion-fixture");
  const parts = c.path.split("/");
  const leaf = parts.pop()!;
  let parent = root;
  for (const name of parts) parent = await api.makeDir(parent, name);
  if (c.isDir) await api.makeDir(parent, leaf);
  else await api.makeFile(parent, leaf);
  const counters = {
    rulesActive: c.issue ? 21 : 22,
    rulesInvalid: Number(!!c.issue),
    skipped: Number(c.expected),
    byRule: c.expected ? [{ id: "fixture", count: 1 }] : [],
  };
  return { api, root, scheduler, counters };
}
