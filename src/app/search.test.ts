import { expect, test } from "vitest";
import type { SearchSummary } from "../ipc/types";
import { searchBlock, searchNote } from "./search";

const summary = (part: Partial<SearchSummary>): SearchSummary => ({ root: "/", total: 0, dirsVisited: 0, filesVisited: 0, filesSearched: 0, archivesSearched: 0, skippedBinary: 0, skippedSpecial: 0, bytesRead: 0, incomplete: false, cancelled: false, stopped: null, issues: [], ...part });

test("Hinweis nur bei unvollständigem Ergebnis, mit bekanntem Grund", () => {
  expect(searchNote(summary({}))).toBeNull();
  expect(searchNote(summary({ incomplete: true, issues: ["/x: weg"] }))).toBe("search.stop.some");
  expect(searchNote(summary({ incomplete: true, stopped: "time" }))).toBe("search.stop.time");
  expect(searchNote(null)).toBe("search.stop.cancelled");
});

test("Suche nur in lokalen Ordnern und Archiven", () => {
  expect(searchBlock("/home/demo")).toBeNull();
  expect(searchBlock("/home/demo/a.zip!/x")).toBeNull();
  expect(searchBlock("trash:")).toBe("search.noTrash");
  expect(searchBlock("sftp:abc!/x")).toBe("search.noServer");
});

test("Suchen lässt sich aus einem Such-Tab starten", () => expect(searchBlock("search:1")).toBeNull());
