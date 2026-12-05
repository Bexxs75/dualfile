import { beforeEach, describe, expect, test, vi } from "vitest";
import { forgetView, rememberView, rememberedView, stepSize, viewKey, VIEW_STORAGE_KEY, VIEW_STORAGE_MAX } from "./viewModes";
import type { RemoteConnection } from "./paths";
import { viewKeyCommand, viewShortcut } from "./keymap";

beforeEach(() => localStorage.clear());

describe("view per folder (#43)", () => {
  test("stored folders are found again; forgetting removes them", () => {
    expect(rememberedView("/a")).toBeNull();
    rememberView("/a", "thumbs", "l");
    rememberView("/b", "thumbs", "s");
    expect(rememberedView("/a")).toEqual({ mode: "thumbs", size: "l" });
    expect(rememberedView("/b")).toEqual({ mode: "thumbs", size: "s" });
    forgetView("/a");
    expect(rememberedView("/a")).toBeNull();
    expect(rememberedView("/b")).toEqual({ mode: "thumbs", size: "s" });
  });
  test("mode and size are stored independently, also details with an explicit size", () => {
    rememberView("/a", "details", "l");
    rememberView("/b", "details", null);
    rememberView("/c", "thumbs", "s");
    expect(rememberedView("/a")).toEqual({ mode: "details", size: "l" });
    expect(rememberedView("/b")).toEqual({ mode: "details", size: null });
    expect(rememberedView("/c")).toEqual({ mode: "thumbs", size: "s" });
  });
  test("entries of the former form [key, size] still read as thumbnails", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify([["/old", "l"]]));
    expect(rememberedView("/old")).toEqual({ mode: "thumbs", size: "l" });
    rememberView("/new", "details", "s");
    expect(rememberedView("/old")).toEqual({ mode: "thumbs", size: "l" });
  });
  test("a changed entry replaces the old one and the newest entry goes last", () => {
    rememberView("/a", "thumbs", "s"); rememberView("/b", "thumbs", "m"); rememberView("/a", "details", "l");
    expect(JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY)!)).toEqual([["/b", "thumbs", "m"], ["/a", "details", "l"]]);
  });
  test("keeps at most 500 entries, the oldest fall out", () => {
    for (let i = 0; i < VIEW_STORAGE_MAX + 20; i++) rememberView(`/dir${i}`, "thumbs", "m");
    const stored = JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY)!) as unknown[];
    expect(stored).toHaveLength(VIEW_STORAGE_MAX);
    expect(rememberedView("/dir0")).toBeNull();
    expect(rememberedView(`/dir${VIEW_STORAGE_MAX + 19}`)).toEqual({ mode: "thumbs", size: "m" });
  });
  test("broken or foreign storage content is ignored", () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "{not json");
    expect(rememberedView("/a")).toBeNull();
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify({ a: 1 }));
    expect(rememberedView("/a")).toBeNull();
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify([["/a", "xl"], [3, "m"], ["/d", "grid", "m"], ["/e", "thumbs", "xl"], ["/b", "l"]]));
    expect(rememberedView("/a")).toBeNull();
    expect(rememberedView("/d")).toBeNull();
    expect(rememberedView("/e")).toBeNull();
    expect(rememberedView("/b")).toEqual({ mode: "thumbs", size: "l" });
    rememberView("/c", "thumbs", "s");
    expect(rememberedView("/c")).toEqual({ mode: "thumbs", size: "s" });
  });
  test("a blocked or full storage never throws", () => {
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => { throw new Error("blocked"); });
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("full"); });
    expect(rememberedView("/a")).toBeNull();
    expect(() => rememberView("/a", "thumbs", "m")).not.toThrow();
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

describe("stable folder key (#43)", () => {
  const profile = (id: string) => ({ profile: { id, name: "NAS", protocol: "sftp", host: "nas" } as RemoteConnection["profile"], connected: true, endpoint: "" });
  test("remote folders use the profile, not the volatile connection id, and a normalized inner path", () => {
    const first = viewKey("sftp:c1!/photos/", { c1: profile("p1") });
    const again = viewKey("sftp:c7!//photos", { c7: profile("p1") });
    expect(again).toBe(first);
    expect(viewKey("sftp:c7!/photos", { c7: profile("p2") })).not.toBe(first);
    expect(viewKey("sftp:c1!/", { c1: profile("p1") })).toBe(viewKey("sftp:c9!/", { c9: profile("p1") }));
  });
  test("local folders are normalized", () => {
    expect(viewKey("/home/a//b/")).toBe("/home/a/b");
    expect(viewKey("/")).toBe("/");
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
