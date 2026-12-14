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

test.each([
  { path: "archive:/home/demo/Downloads/rezept-paket.tar.gz!/", name: "README.md" },
  { path: "sftp:demo!/", name: "Datei1.txt" },
  { path: "/home/demo/Downloads", name: ".." },
])("does not report $name from $path", async ({ path, name }) => {
  const api = createMockApi();
  if (path === "sftp:demo!/") {
    const list = api.list.bind(api);
    vi.spyOn(api, "list").mockImplementation(async (requestedPath) => {
      if (requestedPath !== path) return list(requestedPath);
      const { entries } = await list("/home/demo/Downloads");
      return { path, entries };
    });
  }
  const dragOutSet = vi.spyOn(api, "dragOutSet");
  const { controller, store } = createRuntime(api);
  try {
    await controller.start();
    expect(await controller.navigateTo(0, path)).toBe(true);
    const index = visibleEntries(store.getState(), 0).findIndex((entry) => entry.name === name);
    expect(index).toBeGreaterThanOrEqual(0);

    expect(controller.dragStart(0, index)).toEqual([]);
    expect(dragOutSet).not.toHaveBeenCalled();
  } finally {
    controller.dispose();
  }
});

test.each([true, false])("replays the native drop with the last dragover shiftKey (%s)", async (shiftKey) => {
  const { controller, store } = createRuntime(createMockApi());
  const target = document.createElement("div");
  const onDrop = vi.fn<(event: MouseEvent) => void>();
  const elementFromPoint = vi.fn(() => target);
  const original = Object.getOwnPropertyDescriptor(document, "elementFromPoint");
  Object.defineProperty(document, "elementFromPoint", { configurable: true, value: elementFromPoint });
  document.body.append(target);
  target.addEventListener("drop", onDrop);
  try {
    await controller.start();
    const dir = "/home/demo/Downloads";
    await controller.navigateTo(0, dir);
    const index = visibleEntries(store.getState(), 0).findIndex((entry) => entry.name === "Datei1.txt");
    expect(controller.dragStart(0, index)).toEqual([`${dir}/Datei1.txt`]);

    target.dispatchEvent(new MouseEvent("dragover", { bubbles: true, shiftKey: !shiftKey }));
    target.dispatchEvent(new MouseEvent("dragover", { bubbles: true, shiftKey }));
    controller.nativeDropEvent({ type: "drop", x: 23, y: 41, paths: [] });

    expect(elementFromPoint).toHaveBeenCalledExactlyOnceWith(23, 41);
    expect(onDrop).toHaveBeenCalledTimes(1);
    expect(onDrop.mock.calls[0]?.[0].shiftKey).toBe(shiftKey);
  } finally {
    controller.dispose();
    target.remove();
    if (original) Object.defineProperty(document, "elementFromPoint", original);
    else Reflect.deleteProperty(document, "elementFromPoint");
  }
});
