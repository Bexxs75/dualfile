import { expect, test } from "vitest";
import { applyEdit, assignable, cleanText, fitCount, MAX_BUTTONS, move, validCommandId } from "./toolbarButtons";

const b = (command: string) => ({ command, text: "", icon: "dir" });

test("fitCount: all fit, overflow reserves room for the menu, nothing fits", () => {
  expect(fitCount([50, 50], 108, 4, 40)).toBe(2);
  expect(fitCount([50, 50], 107, 4, 40)).toBe(1);
  expect(fitCount([50, 50], 60, 4, 40)).toBe(0);
  expect(fitCount([50], -20, 4, 40)).toBe(0);
  expect(fitCount([], 0, 4, 40)).toBe(0);
});

test("move stays inside the list", () => {
  expect(move(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
  expect(move(["a", "b"], 0, -1)).toEqual(["a", "b"]);
  expect(move(["a", "b"], 1, 2)).toEqual(["a", "b"]);
});

test("ids that change with the session or cannot be saved are not assignable", () => {
  for (const id of ["tab:0:1:/a", "connection:x:true", "customizeToolbar", "", "a\0b", `filter:${"x".repeat(4200)}`, `bookmark:/${"ä".repeat(2100)}`]) expect(assignable(id), id.slice(0, 30)).toBe(false);
  for (const id of ["copy", "tool:6f1c2a34-90de-4b7a-8c55-1d2e3f4a5b6c", "bookmark:/tmp/a\nb", "view:size:s"]) expect(assignable(id), id).toBe(true);
  expect(validCommandId("x".repeat(4200))).toBe(true);
});

test("text is stored without control characters and within the limit", () => {
  expect(cleanText("  a\nb\t ")).toBe("a b");
  expect(cleanText("x".repeat(50))).toHaveLength(40);
  expect([...cleanText("😀".repeat(41))]).toHaveLength(40);
  expect(cleanText("a\ud83d")).toBe("a");
});

test("an edit replaces the same button even if positions or objects changed", () => {
  const [one, two] = [b("copy"), b("move")];
  expect(applyEdit([b("goUp"), one, two], one, b("view"))).toEqual([b("goUp"), b("view"), two]);
  expect(applyEdit([two, { ...one }], one, b("view"))).toEqual([two, b("view")]);
  expect(applyEdit([two], one, b("view"))).toEqual([two, b("view")]);
  expect(applyEdit(Array.from({ length: MAX_BUTTONS }, () => two), null, one)).toHaveLength(MAX_BUTTONS);
});
