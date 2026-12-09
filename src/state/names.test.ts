import { describe, expect, test } from "vitest";
import { nameError, nameIssueKey } from "./names";

describe("nameError", () => {
  test("erlaubt gewöhnliche Namen", () => {
    expect(nameError("bericht.txt", ["a", "b"])).toBeNull();
    expect(nameError("Ünïcode ✓", [])).toBeNull();
  });
  test("vorhandener Name wird gemeldet, der eigene bisherige nicht", () => {
    expect(nameError("b", ["a", "b"])).toBe("error.name.exists");
    expect(nameError("b", ["a", "b"], "b")).toBeNull();
  });
});

test("a null character has its own field error", () => {
  expect(nameIssueKey("nul")).toBe("error.name.nul");
});
