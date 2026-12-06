import { describe, expect, it } from "vitest";
import type { Entry } from "../ipc/types";
import { filterEntries, matchPattern, parseExtensions, validExtensions } from "./filter";

const e = (name: string, hidden = false): Entry => ({
  name,
  kind: "file",
  size: 1,
  modified: 0,
  mode: null,
  hidden,
  linkTarget: null,
  brokenLink: false,
  error: null,
});
const list = [e(".."), e("Bericht.txt"), e("bild01.png"), e("bild02.jpg"), e("Notizen.md"), e(".config", true)];
const names = (xs: Entry[]) => xs.map((x) => x.name);

describe("filterEntries", () => {
  it("findet Teilstrings ohne Groß-/Kleinschreibung", () => {
    expect(names(filterEntries(list, "BILD", false))).toEqual(["..", "bild01.png", "bild02.jpg"]);
    expect(names(filterEntries(list, "zen", false))).toEqual(["..", "Notizen.md"]);
  });
  it("unterstützt * und ? über den ganzen Namen", () => {
    expect(names(filterEntries(list, "*.png", false))).toEqual(["..", "bild01.png"]);
    expect(names(filterEntries(list, "bild0?.*", false))).toEqual(["..", "bild01.png", "bild02.jpg"]);
    expect(names(filterEntries(list, "bild", false))).toContain("bild01.png");
    expect(names(filterEntries(list, "bild?", false))).not.toContain("bild01.png");
  });
  it("unterstützt mehrere Muster mit Semikolon", () => {
    expect(names(filterEntries(list, "*.png;*.md", false))).toEqual(["..", "bild01.png", "Notizen.md"]);
    expect(names(filterEntries(list, "bericht;notiz", false))).toEqual(["..", "Bericht.txt", "Notizen.md"]);
  });
  it("blendet versteckte Einträge nur bei showHidden ein", () => {
    expect(names(filterEntries(list, "", false))).not.toContain(".config");
    expect(names(filterEntries(list, "", true))).toContain(".config");
    expect(names(filterEntries(list, "conf", true))).toEqual(["..", ".config"]);
  });
  it("lässt bei leerem Filter alle sichtbaren Einträge durch", () => {
    expect(names(filterEntries(list, "", false))).toEqual(["..", "Bericht.txt", "bild01.png", "bild02.jpg", "Notizen.md"]);
    expect(names(filterEntries(list, "  ;  ", false))).toHaveLength(5);
  });
  it("lässt .. auch bei nicht passendem Filter stehen", () => {
    expect(names(filterEntries(list, "gibtesnicht", false))).toEqual([".."]);
  });
});

describe("matchPattern", () => {
  it("ohne Platzhalter muss der Name genau passen", () => {
    expect(matchPattern("a.txt", "A.TXT")).toBe(true);
    expect(matchPattern("a.txt", "a")).toBe(false);
  });
  it("behandelt Sonderzeichen in Mustern wörtlich", () => {
    expect(matchPattern("a+b(1).txt", "a+b(1).*")).toBe(true);
    expect(matchPattern("axb", "a.b")).toBe(false);
  });
  it("kennt mehrere Muster und leere Muster", () => {
    expect(matchPattern("x.md", "*.txt; *.md")).toBe(true);
    expect(matchPattern("x.md", "")).toBe(false);
    expect(matchPattern("x.md", ";;")).toBe(false);
  });
  it("hängt bei langen Mustern nicht", () => {
    expect(matchPattern("a".repeat(5000), "*a*a*a*a*a*a*a*b")).toBe(false);
  });
});

const now = new Date(2026, 11, 6, 12).getTime();
const mib = 1048576;
it("combines text and chips with AND, groups and extensions with OR; preserves parent", () => {
  const entries = [e(".."), e("a.JPG"), e("a.mp3"), e("a.pdf"), e("b.jpg")];
  expect(names(filterEntries(entries, "a", true, { groups: ["image", "audio"], extensions: ["JPG", "mp3"] }, now))).toEqual(["..", "a.JPG", "a.mp3"]);
  expect(names(filterEntries([e(".a.jpg", true)], "", false, { groups: ["image"] }, now))).toEqual([]);
});
it("size boundaries exclude folders (including known directory links)", () => {
  const entries = [0, mib - 1, mib, 100 * mib, 100 * mib + 1].map(size => ({ ...e(String(size)), size }));
  entries.push({ ...e("dir"), kind: "dir" }, { ...e("link"), kind: "symlink", targetKind: "dir" } as Entry);
  expect(names(filterEntries(entries, "", true, { size: "small" }, now))).toEqual(["0", String(mib - 1)]);
  expect(names(filterEntries(entries, "", true, { size: "medium" }, now))).toEqual([String(mib), String(100 * mib)]);
  expect(names(filterEntries(entries, "", true, { size: "large" }, now))).toEqual([String(100 * mib + 1)]);
});
it("date boundaries use a fixed clock; unknown and future dates do not match", () => {
  const starts = { today: new Date(2026, 11, 6).getTime(), week: now - 7 * 86400000, month: now - 30 * 86400000, year: new Date(2026, 0, 1).getTime() };
  for (const [modified, start] of Object.entries(starts)) {
    const entries = [start - 1, start, now, now + 1, null].map((time, i) => ({ ...e(String(i)), modified: time }));
    expect(names(filterEntries(entries, "", true, { modified: modified as keyof typeof starts }, now))).toEqual(["1", "2"]);
  }
});

it("extension input normalizes, deduplicates and validates count/length without restricting names to ASCII", () => {
  expect(parseExtensions(".JPG, png JPG c++ ä")).toEqual(["jpg", "png", "c++", "ä"]);
  expect(validExtensions(["c++", "ä"])).toBe(true);
  expect(validExtensions(["a".repeat(17)])).toBe(false);
  expect(validExtensions(Array(21).fill("jpg"))).toBe(false);
  expect(validExtensions(["a.b"])).toBe(false);
});
