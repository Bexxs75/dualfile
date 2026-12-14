import { expect, test, vi } from "vitest";
import { createRuntime } from "./runtime";
import { visibleEntries } from "./state";
import { createMockApi } from "../ipc/mock";

test.each([
  ["Datei1.txt"],
  ["Datei1.txt", "Datei2.txt"],
].map((names) => ({ names })))("reports selected files on drag start and clears them on drag end ($names)", async ({ names }) => {
  const api = createMockApi();
  const dragOutSet = vi.spyOn(api, "dragOutSet");
  const { controller, store } = createRuntime(api);
  try {
    await controller.start();
    const dir = "/home/demo/Downloads";
    await controller.navigateTo(0, dir);
    const entries = visibleEntries(store.getState(), 0);
    const indices = names.map((name) => entries.findIndex((entry) => entry.name === name));
    indices.forEach((index, i) => {
      expect(index).toBeGreaterThanOrEqual(0);
      controller.clickRow(0, index, { ctrl: i > 0, shift: false });
    });

    expect(controller.dragStart(0, indices[0]!)).toEqual(names.map((name) => `${dir}/${name}`));
    controller.dragEnd();

    expect(dragOutSet.mock.calls).toEqual([[names.map((name) => `${dir}/${name}`)], [[]]]);
  } finally {
    controller.dispose();
  }
});
