import { waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { createMockApi } from "../ipc/mock";
import type { Entry, FileKindsAnswer } from "../ipc/types";
import { setChips, createWindow } from "../state/tabs";
import { KindSniffer } from "./kindSniffer";
import { initialState, reducer, visibleEntries } from "./state";
import { createStore } from "./store";

const file = (name: string, kind: Entry["kind"] = "file"): Entry => ({
  name, kind, size: 12, modified: 3, mode: null, hidden: false, linkTarget: null, brokenLink: false, error: null,
});
function view(path: string, entries: Entry[], detectFileKinds: ReturnType<typeof mockDetect>) {
  const state = initialState();
  state.windows = [setChips(createWindow(path), { groups: ["video"] }), createWindow("/")];
  state.listings = [{ path, entries, loading: false, error: null }, state.listings[1]];
  const store = createStore(reducer, state);
  const sniffer = new KindSniffer({ ...createMockApi(), detectFileKinds }, store);
  return { store, sniffer };
}
const mockDetect = (handler: (dir: string, names: string[]) => Promise<FileKindsAnswer>) => vi.fn(handler);
const video = (_dir: string, names: string[]): Promise<FileKindsAnswer> => Promise.resolve({
  mode: "content", budgetExceeded: false, kinds: names.map(() => ({ kind: "video", source: "content" })),
});

test.each([
  ["sftp:id!/dir", "remote"], ["archive:/tmp/a.zip!/dir", "archive"], ["trash:", "trash"],
])("nonlocal %s uses extensions without IPC", (path, reason) => {
  const detect = mockDetect(video);
  const { store, sniffer } = view(path, [file("a.mp4"), file("b.txt")], detect);
  try {
    expect(store.getState().contentKinds[0]).toMatchObject({ mode: "extensionOnly", reason });
    expect(visibleEntries(store.getState(), 0).map(e => e.name)).toEqual(["..", "a.mp4"]);
    expect(detect).not.toHaveBeenCalled();
  } finally { sniffer.dispose(); }
});

test("sniff_limit_prioritizes_ambiguous_names_and_leaves_the_rest_by_extension", async () => {
  const detect = mockDetect(video);
  const entries = Array.from({ length: 2000 }, (_, i) => file(`a-${i}.txt`));
  entries.push(file("z.ts"), file("unknown"), file("dir", "dir"), file("link", "symlink"));
  const { store, sniffer } = view("/tmp", entries, detect);
  try {
    await waitFor(() => expect(store.getState().contentKinds[0]).toMatchObject({
      mode: "content", checked: 2000, total: 2002, partial: true,
    }));
    expect(detect).toHaveBeenCalledTimes(20);
    expect(detect.mock.calls[0]?.[1].slice(0, 2)).toEqual(["z.ts", "unknown"]);
    expect(detect.mock.calls.every(([, names]) => names.length === 100)).toBe(true);
    const names = visibleEntries(store.getState(), 0).map(e => e.name);
    expect(names).toContain("unknown");
    expect(names).not.toContain("a-1999.txt");
  } finally { sniffer.dispose(); }
});

test("network_rejection_and_budget_stop_before_the_second_batch", async () => {
  for (const response of [
    { mode: "extensionOnly", reason: "network", kinds: [], budgetExceeded: false },
    { mode: "content", kinds: [{ kind: "video", source: "content" }, null], budgetExceeded: true },
  ] satisfies FileKindsAnswer[]) {
    const detect = mockDetect(async () => response);
    const { store, sniffer } = view("/tmp", Array.from({ length: 101 }, (_, i) => file(`a-${i}.txt`)), detect);
    try {
      await waitFor(() => expect(store.getState().contentKinds[0].mode).toBe(response.mode));
      expect(detect).toHaveBeenCalledTimes(1);
      expect(store.getState().contentKinds[0].checked).toBe(response.budgetExceeded ? 1 : 0);
      expect(store.getState().contentKinds[0].partial).toBe(response.budgetExceeded);
    } finally { sniffer.dispose(); }
  }
});
