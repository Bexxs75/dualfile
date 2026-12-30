import { act, fireEvent, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { activeTabOf, visibleEntries } from "./app/state";
import { DOCS, setupApp } from "./test-utils";

function pendingSize() {
  let resolve!: (value: [number, boolean]) => void;
  const promise = new Promise<[number, boolean]>(done => { resolve = done; });
  return { promise, resolve };
}

test("Space measures a clicked folder and still toggles its mark", async () => {
  const app = await setupApp();
  const measure = vi.spyOn(app.api, "folderSize").mockResolvedValue([3, false]);
  await app.user.click(app.row(0, "Bilder"));
  await app.user.keyboard(" ");
  expect(measure).toHaveBeenCalledTimes(1);
  expect(app.row(0, "Bilder").querySelector(".num")).toHaveTextContent("3 B");
  expect(app.selected(0)).toEqual([]);
});

test("Space queues folders, advances and sums lower bounds without reordering until the next sort", async () => {
  const app = await setupApp({ settings: { showParentEntry: false } });
  const first = pendingSize();
  const measure = vi.spyOn(app.api, "folderSize").mockReturnValueOnce(first.promise).mockResolvedValue([42, false]);
  const grid = within(app.pane(0)).getByRole("grid");
  act(() => app.runtime.controller.sortBy(0, "size"));
  const names = app.names(0);
  const [a, b] = names as [string, string];
  fireEvent.keyDown(grid, { key: " " });
  expect(app.focused(0)).toBe(b);
  fireEvent.keyDown(grid, { key: " " });
  expect(app.selected(0)).toEqual([a, b]);
  expect(measure).toHaveBeenCalledTimes(1);
  expect(app.row(0, b).querySelector(".num")).toHaveTextContent("…");
  await act(async () => first.resolve([10, true]));
  expect(measure).toHaveBeenCalledTimes(2);
  expect(app.row(0, a).querySelector(".num")).toHaveTextContent("≥ 10 B");
  expect(within(app.pane(0)).getByRole("status")).toHaveTextContent("≥ 52 B");
  expect(app.names(0)).toEqual(names);
  act(() => app.runtime.controller.sortBy(0, "size"));
  expect(app.names(0).slice(0, 2)).toEqual([b, a]);
  const { store } = app.runtime;
  const listing = store.getState().listings[0];
  act(() => store.dispatch({ type: "listing", w: 0, path: listing.path!, entries: listing.entries.map(e => e.name === a ? { ...e, modified: 1 } : e) }));
  expect(app.row(0, a).querySelector(".num")).toHaveTextContent(/^$/);
  expect(app.row(0, b).querySelector(".num")).toHaveTextContent("42 B");
  await act(() => app.runtime.controller.reload(0));
  expect(app.row(0, b).querySelector(".num")).toHaveTextContent(/^$/);
});

test("Insert only marks, leaving cancels the walker and discards queued and late results", async () => {
  const app = await setupApp({ settings: { showParentEntry: false } });
  const deferred = pendingSize();
  const measure = vi.spyOn(app.api, "folderSize").mockReturnValue(deferred.promise);
  const cancel = vi.spyOn(app.api, "cancelFolderSize");
  const grid = within(app.pane(0)).getByRole("grid");
  fireEvent.keyDown(grid, { key: "Insert" });
  expect(measure).not.toHaveBeenCalled();
  fireEvent.keyDown(grid, { key: " " });
  fireEvent.keyDown(grid, { key: " " });
  const { controller, store } = app.runtime;
  await act(async () => { await controller.navigateTo(0, DOCS); });
  expect(cancel).toHaveBeenCalledWith(1);
  await act(async () => deferred.resolve([123, false]));
  expect(measure).toHaveBeenCalledTimes(1);
  expect(activeTabOf(store.getState(), 0).folderSizes).toBeUndefined();
  expect(visibleEntries(store.getState(), 0).length).toBeGreaterThan(0);
});

test("network mounts are skipped and closing a background tab cancels its bounded queue", async () => {
  const app = await setupApp({ settings: { showParentEntry: false } });
  const { controller, store } = app.runtime;
  const pending = pendingSize();
  const measure = vi.spyOn(app.api, "folderSize").mockReturnValue(pending.promise);
  const cancel = vi.spyOn(app.api, "cancelFolderSize");
  const dir = visibleEntries(store.getState(), 0)[0]!;
  const path = activeTabOf(store.getState(), 0).path;
  const entries = Array.from({ length: 36 }, (_, i) => ({ ...dir, name: "folder" + i }));
  act(() => {
    store.dispatch({ type: "listing", w: 0, path, entries });
    store.dispatch({ type: "places", snapshot: { ...store.getState().places!, drives: [
      { name: "network", kind: "network", path: path + "/folder0" },
    ] }, announcement: "" });
    controller.command("toggleSelection", " ");
  });
  expect(measure).not.toHaveBeenCalled();
  act(() => {
    for (let i = 1; i < entries.length; i++) controller.command("toggleSelection", " ");
  });
  const tab = activeTabOf(store.getState(), 0);
  expect(tab.selection.selected.size).toBe(36);
  expect(tab.folderSizes?.size).toBe(33);
  expect(measure).toHaveBeenCalledTimes(1);
  act(() => controller.newTab(0));
  expect(activeTabOf(store.getState(), 0).folderSizes).toBeUndefined();
  expect(cancel).not.toHaveBeenCalled();
  await act(async () => controller.closeTab(0, 0));
  expect(cancel).toHaveBeenCalledWith(1);
  await act(async () => pending.resolve([42, false]));
  expect(measure).toHaveBeenCalledTimes(1);
});

test("deep changes invalidate completed and pending sizes in background tabs only under the changed path", async () => {
  const app = await setupApp({ settings: { showParentEntry: false } });
  const { controller, store } = app.runtime;
  const late = pendingSize();
  const measure = vi.spyOn(app.api, "folderSize").mockResolvedValueOnce([42, false]).mockReturnValue(late.promise);
  const cancel = vi.spyOn(app.api, "cancelFolderSize");
  await act(async () => { controller.command("toggleSelection", " "); });
  act(() => controller.command("toggleSelection", " "));
  const [first, second] = measure.mock.calls.map(([path]) => path);
  act(() => controller.newTab(0));
  const sizes = () => store.getState().windows[0].tabs[0]!.folderSizes;
  act(() => controller.reloadMatching(first + "-other/sub"));
  expect(sizes()?.size).toBe(2);
  act(() => controller.reloadMatching(first + "/sub/deep"));
  expect(sizes()?.size).toBe(1);
  expect(cancel).not.toHaveBeenCalled();
  act(() => controller.reloadMatching(second + "/sub/deep"));
  expect(cancel).toHaveBeenCalledWith(2);
  await act(async () => late.resolve([123, false]));
  expect(sizes()?.size).toBe(0);
});
