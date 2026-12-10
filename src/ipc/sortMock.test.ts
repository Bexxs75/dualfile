import { expect, test } from "vitest";
import fixture from "../../tests/fixtures/sort-rules.json";
import { sortMatcher, validSortSettings } from "./sortMock";
import type { SortRule } from "./types";

test("sort_mock_matches_fixture", () => {
  const rules: SortRule[] = fixture.rules.map(({ when, ...rule }) => ({
    ...rule, date: rule.date === "exif" ? "exif" : "modified",
    when: {
      extensions: when.extensions, namePattern: when.name_pattern, ignoreCase: when.ignore_case,
      kinds: when.kinds, sizeMin: when.size_min, sizeMax: when.size_max, dateFrom: when.date_from, dateTo: when.date_to,
    },
  }));
  expect(validSortSettings({ rules })).toBe(true);
  const match = sortMatcher(rules, new Date(fixture.now));
  for (const file of fixture.files) {
    const row = match(file);
    expect([row.ruleId, row.targetDir, row.reason], file.name).toEqual([file.rule, file.target, file.reason]);
  }
});

test("sort_settings_validation_matches_core_at_whitespace_and_wire_size_boundaries", () => {
  const seed = (): SortRule => ({
    id: "seed", enabled: true, name: "Boundary", date: "modified", target: "x",
    when: { extensions: ["jpg"], namePattern: null, ignoreCase: false, kinds: [],
      sizeMin: null, sizeMax: null, dateFrom: null, dateTo: null },
  });
  for (const { value, valid } of fixture.validation.extensionWhitespace) {
    const rule = seed();
    rule.when.extensions = [value];
    expect(validSortSettings({ rules: [rule] })).toBe(valid);
    rule.when.extensions = ["jpg"];
    rule.target = value;
    expect(validSortSettings({ rules: [rule] })).toBe(valid);
  }
  const { ruleCount, extensionCount, targetControls, padding } = fixture.validation.jsonBoundary;
  const rules = Array.from({ length: ruleCount }, (_, index) => {
    const rule = seed();
    rule.id = String(index);
    rule.when.extensions = Array.from({ length: extensionCount }, () => "\u0001".repeat(16));
    rule.target = "\u0002".repeat(targetControls) + "x";
    return rule;
  });
  for (let index = 0; index < padding; index++) rules[index % ruleCount]!.target += "x";
  expect(validSortSettings({ rules })).toBe(true);
  rules[0]!.target += "x";
  expect(validSortSettings({ rules })).toBe(false);
});
