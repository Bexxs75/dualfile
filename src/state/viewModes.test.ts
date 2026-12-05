import { beforeEach, describe, expect, test, vi } from "vitest";
import { forgetView, rememberView, rememberedView, stepSize, VIEW_STORAGE_KEY, VIEW_STORAGE_MAX } from "./viewModes";
import { viewKeyCommand, viewShortcut } from "./keymap";

beforeEach(() => localStorage.clear());

describe("view per folder (#43)", () => {
  test("only thumbnail folders are stored; forgetting removes them", () => {
    expect(rememberedView("/a")).toBeNull();
    rememberView("/a", "l");
    rememberView("/b", "s");
    expect(rememberedView("/a")).toBe("l");
    expect(rememberedView("/b")).toBe("s");
    forgetView("/a");
    expect(rememberedView("/a")).toBeNull();
    expect(rememberedView("/b")).toBe("s");
  });
  test("a changed size replaces the entry and the newest entry goes last", () => {
    rememberView("/a", "s"); rememberView("/b", "m"); rememberView("/a", "l");
    expect(JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY)!)).toEqual([["/b", "m"], ["/a", "l"]]);
  });
  test("keeps at most 500 entries, the oldest fall out", () => {
    for (let i = 0; i < VIEW_STORAGE_MAX + 20; i++) rememberView(`/dir${i}`, "m");
    const stored = JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY)!) as unknown[];
    expect(stored).toHaveLength(VIEW_STORAGE_MAX);
    expect(rememberedView("/dir0")).toBeNull();
    expect(rememberedView(`/dir${VIEW_STORAGE_MAX + 19}`)).toBe("m");
  });
  test("broken or foreign storage content is ignored", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "{not json");
    expect(rememberedView("/a")).toBeNull();
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify({ a: 1 }));
    expect(rememberedView("/a")).toBeNull();
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify([["/a", "xl"], [3, "m"], ["/b", "l"]]));
    expect(rememberedView("/a")).toBeNull();
    expect(rememberedView("/b")).toBe("l");
    rememberView("/c", "s");
    expect(rememberedView("/c")).toBe("s");
  });
  test("a blocked or full storage never throws", () => {
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => { throw new Error("blocked"); });
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("full"); });
    expect(rememberedView("/a")).toBeNull();
    expect(() => rememberView("/a", "m")).not.toThrow();
    expect(() => forgetView("/a")).not.toThrow();
    get.mockRestore(); set.mockRestore();
  });
  test("stepSize stays within s..l", () => {
    expect(stepSize("m", 1)).toBe("l");
    expect(stepSize("l", 1)).toBe("l");
    expect(stepSize("m", -1)).toBe("s");
    expect(stepSize("s", -1)).toBe("s");
  });
});

describe("view shortcuts (#43)", () => {
  const ev = (over: { key: string; code?: string; altKey?: boolean }) => ({ ctrlKey: true, shiftKey: true, ...over });
  test("digits are matched by key position, whatever character Shift produces", () => {
    expect(viewKeyCommand(ev({ key: "!", code: "Digit1" }))).toBe("details");
    expect(viewKeyCommand(ev({ key: "\"", code: "Digit2" }))).toBe("thumbs");
  });
  test("smaller and larger on US and German layouts", () => {
    expect(viewKeyCommand(ev({ key: "_", code: "Minus" }))).toBe("smaller");
    expect(viewKeyCommand(ev({ key: "_", code: "Slash" }))).toBe("smaller");
    expect(viewKeyCommand(ev({ key: "+", code: "Equal" }))).toBe("larger");
    expect(viewKeyCommand(ev({ key: "*", code: "BracketRight" }))).toBe("larger");
  });
  test("needs Ctrl and Shift and nothing else", () => {
    expect(viewKeyCommand({ key: "1", code: "Digit1", ctrlKey: true })).toBeNull();
    expect(viewKeyCommand({ key: "1", code: "Digit1", shiftKey: true })).toBeNull();
    expect(viewKeyCommand(ev({ key: "1", code: "Digit1", altKey: true }))).toBeNull();
    expect(viewKeyCommand(ev({ key: "P", code: "KeyP" }))).toBeNull();
  });
  test("legends follow the language", () => {
    expect(viewShortcut("thumbs", "en")).toBe("Ctrl+Shift+2");
    expect(viewShortcut("thumbs", "de")).toBe("Strg+Umsch+2");
  });
});
