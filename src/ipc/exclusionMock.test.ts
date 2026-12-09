import { expect, test } from "vitest";
import cases from "../../tests/fixtures/exclusion-globs.json";
import { compileExclusions, validPlace } from "../settings/exclusions";
import type { ExclusionKind } from "./types";
import { createMockApi } from "./mock";

test.each(cases)("shared exclusion glob fixture: $pattern, $path", async c => {
  const api = createMockApi();
  expect(await api.checkExclusionPattern(c.pattern, "glob")).toBe(c.issue);
  const root = ("root" in c ? c.root : undefined) ?? "/scan";
  const place = "place" in c ? c.place : undefined;
  if (place) expect(validPlace(place)).toBe(true);
  const compiled = compileExclusions({
    rules: [{
      id: "fixture", scope: place ? { place } : "everywhere", enabled: true, note: "",
      kind: { glob: { pattern: c.pattern, target: c.target as Extract<ExclusionKind, { glob: unknown }>["glob"]["target"], ignoreCase: c.ignoreCase } },
    }], builtin: [], useGitignore: false,
  }, [root]);
  expect(compiled.entry(`${root}/${c.path}`, c.path, c.isDir)?.id === "fixture").toBe(c.expected);
  expect(compiled.tally.rulesInvalid).toBe(c.issue === null ? 0 : 1);
});
