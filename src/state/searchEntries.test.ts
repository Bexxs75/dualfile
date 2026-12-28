import { expect, test } from "vitest";
import type { Entry } from "../ipc/types";
import { extension, fileGroup } from "./fileGroup";
import { filterEntries } from "./filter";
import { isSearchPath, joinPath, normalizePath } from "./paths";
import { createSelection, selectByPattern } from "./selection";
import { parseSort, sortEntries } from "./sort";
import { createWindow, navigate, openFolderTab, setSort, toSession } from "./tabs";
import { createTypeahead, typeahead } from "./typeahead";

const hit = (dir: string, label: string, excerpt = ""): Entry => ({
  name: `${dir}/${label}`, kind: "file", size: 1, modified: 0, mode: null, hidden: false, linkTarget: null, brokenLink: false, error: null,
  hit: { identity: dir + label, label, dir, line: 1, excerpt, matchStart: 0, matchLen: 1 },
});
const a = hit("/z", "a.txt", "2"), b = hit("/a", "b.zip", "1");

test("Such-Pfad: bleibt unverändert, Treffer tragen ihren vollen Pfad selbst", () => {
  expect(isSearchPath("search:3")).toBe(true);
  expect(isSearchPath("/search:3")).toBe(false);
  expect(normalizePath("search:3")).toBe("search:3");
  expect(joinPath("search:3", "/x/a.zip!/b")).toBe("/x/a.zip!/b");
});

test("Sortieren, Filtern, Muster und Tippen nehmen Namen bzw. Ordner des Treffers", () => {
  expect(sortEntries([b, a], "name")).toEqual([a, b]);
  expect(sortEntries([a, b], "folder")).toEqual([b, a]);
  expect(sortEntries([a, b], "match")).toEqual([b, a]);
  expect(parseSort("folder:desc")).toEqual({ key: "folder", direction: "desc" });
  expect(filterEntries([a, b], "z", false)).toEqual([b]);
  expect([...selectByPattern(createSelection(), [a, b], "a.*").selected]).toEqual(["/z/a.txt"]);
  expect(typeahead(createTypeahead(), "b", 0, [a, b], 0)).toMatchObject({ focus: 1, matched: true });
  expect([fileGroup(a), fileGroup(b)]).toEqual(["document", "archive"]);
  expect(extension("b.zip")).toBe("zip");
});

test("Tabs: nie gespeichert; ein Ordner-Tab daneben erbt keine Sortierung", () => {
  const w = setSort(navigate(createWindow("/x"), "search:1"), "match");
  expect(toSession(w).tabs).toEqual([{ path: "", sort: "name", filter: "" }]);
  expect(openFolderTab(w, "/y").tabs[1]).toMatchObject({ path: "/y", sort: "name" });
});
