import type { Entry } from "../ipc/types";
import { expect, test } from "vitest";
import fixture from "../../tests/fixtures/file-kinds.json";
import { fileGroup, GROUP_EXTENSIONS, groupsByExtension, extension } from "./fileGroup";

test("extension_table_matches_fixture", () => {
  const actual = Object.fromEntries(Object.entries(GROUP_EXTENSIONS).map(([kind, exts]) => [kind, exts.split(" ")]));
  expect(actual).toEqual(fixture.extensions);
  expect(groupsByExtension.size).toBe(Object.values(actual).flat().length);
  for (const { name, kind } of fixture.extensionOnly) {
    expect(groupsByExtension.get(extension(name)) ?? "other", name).toBe(kind);
  }
});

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
