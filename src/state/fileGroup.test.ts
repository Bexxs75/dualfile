import { expect, test } from "vitest";
import type { Entry } from "../ipc/types";
import { fileGroup, GROUP_EXTENSIONS } from "./fileGroup";
const entry = (name: string, extra: Partial<Entry> = {}): Entry => ({ name, kind: "file", size: 0, modified: null, mode: null, hidden: false, linkTarget: null, brokenLink: false, error: null, ...extra });
test("extension table is case insensitive, directories and known link targets win", () => {
  for (const [group, extensions] of Object.entries(GROUP_EXTENSIONS)) {
    for (const ext of extensions.split(" ")) expect(fileGroup(entry(`File.${ext.toUpperCase()}`))).toBe(group);
  }
  expect(fileGroup(entry("folder.jpg", { kind: "dir" }))).toBe("folder");
  expect(fileGroup(entry("link.jpg", { kind: "symlink", targetKind: "dir" }))).toBe("folder");
  expect(fileGroup(entry("link.jpg", { kind: "symlink", targetKind: "file" }))).toBe("image");
  expect(fileGroup(entry("link.jpg", { kind: "symlink" }))).toBe("image");
  for (const name of ["README", ".config", "name.", "file.unknown"]) expect(fileGroup(entry(name))).toBe("other");
});
