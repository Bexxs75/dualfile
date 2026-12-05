import { describe, expect, test } from "vitest";
import type { Entry } from "../ipc/types";
import { MB, previewFor, REMOTE_MAX_BYTES, thumbColumns, tileKind, tileLabel } from "./thumbs";

const entry = (name: string, kind: Entry["kind"] = "file", size = 1000): Entry => ({ name, kind, size, modified: 1, mode: 0o644, hidden: false, linkTarget: null, brokenLink: false, error: null });
const ctx = { archive: false, remote: false, allowRemote: false, maxMb: 256 };

describe("tile kinds (#43)", () => {
  test.each([["a.jpg", "image"], ["a.JPEG", "image"], ["a.png", "image"], ["a.webp", "image"], ["a.gif", "image"], ["a.bmp", "image"],
    ["a.svg", "image"], ["a.SVG", "image"], ["a.svgz", "imageOther"], ["a.heic", "imageOther"], ["a.CR3", "image"], ["a.heif", "imageOther"], ["a.tiff", "image"], ["a.TIF", "image"],
    ["a.mp4", "video"], ["a.mkv", "video"], ["a.txt", "file"], ["Makefile", "file"], [".bashrc", "file"]] as const)("%s is %s", (name, kind) => expect(tileKind(entry(name))).toBe(kind));
  test("folders and the parent entry are not pictures", () => {
    expect(tileKind(entry("photos.jpg", "dir"))).toBe("dir");
    expect(tileKind(entry("..", "dir"))).toBe("up");
  });
  test("a link is not read as a picture", () => expect(tileKind(entry("a.jpg", "symlink"))).toBe("file"));
  test("label splits name and upper-case extension", () => {
    expect(tileLabel(entry("4H4A0020.jpg"))).toEqual({ name: "4H4A0020", ext: "JPG" });
    expect(tileLabel(entry("archive.tar.gz"))).toEqual({ name: "archive.tar", ext: "GZ" });
    expect(tileLabel(entry(".bashrc"))).toEqual({ name: ".bashrc", ext: "" });
    expect(tileLabel(entry("Docs", "dir"))).toEqual({ name: "Docs", ext: "" });
  });
});

describe("preview decision (#43)", () => {
  test("too large is decided without a request, with the limit in MB", () => {
    expect(previewFor(entry("a.jpg", "file", 257 * MB), ctx, undefined)).toEqual({ kind: "too_large", mb: 256 });
    expect(previewFor(entry("a.jpg", "file", 257 * MB), { ...ctx, maxMb: 1024 }, undefined)).toBe("loading");
  });
  test("remote: off without permission, 5 MB limit with it", () => {
    const remote = { ...ctx, remote: true };
    expect(previewFor(entry("a.jpg"), remote, undefined)).toEqual({ kind: "remote_off" });
    expect(previewFor(entry("a.jpg", "file", REMOTE_MAX_BYTES + 1), { ...remote, allowRemote: true }, undefined)).toEqual({ kind: "too_large", mb: 5 });
    expect(previewFor(entry("a.jpg"), { ...remote, allowRemote: true }, undefined)).toBe("loading");
  });
  test("archives load supported images too", () => {
    expect(previewFor(entry("a.jpg"), { ...ctx, archive: true }, undefined)).toEqual("loading");
    expect(previewFor(entry("a.jpg"), ctx, { kind: "unreadable" })).toEqual({ kind: "unreadable" });
  });
});

test("columns follow the width and never drop below one", () => {
  expect(thumbColumns(900, 152)).toBe(5);
  expect(thumbColumns(900, 104)).toBe(8);
  expect(thumbColumns(900, 226)).toBe(3);
  expect(thumbColumns(50, 226)).toBe(1);
});

test.each(["cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "pef"])("RAW %s loads or shows unreadable fallback", ext => {
  const e = entry(`photo.${ext.toUpperCase()}`);
  expect(tileKind(e)).toBe("image");
  expect(previewFor(e, ctx, undefined)).toBe("loading");
  expect(previewFor(e, ctx, { kind: "unreadable" })).toEqual({ kind: "unreadable" });
});

test("large local videos load; unsupported archive results keep their symbols", () => {
  expect(previewFor(entry("large.mp4", "file", 2048 * MB), ctx, undefined)).toBe("loading");
  expect(previewFor(entry("image.png"), { ...ctx, archive: true }, { kind: "unsupported" })).toEqual({ kind: "unsupported" });
});
