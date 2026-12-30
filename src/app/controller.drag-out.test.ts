import { expect, test, vi } from "vitest";
import { createRuntime } from "./runtime";
import { visibleEntries } from "./state";
import { createMockApi } from "../ipc/mock";

test("native drop opens the dialog even when metadata never arrives", async () => {
  const api = createMockApi();
  const { controller, store } = createRuntime(api);
  try {
    await controller.start();
    vi.spyOn(api, "refreshSearchHits").mockReturnValue(new Promise<never>(() => {}));
    await controller.dropPaths(["/mnt/hung/file.txt"], "/home/demo/Downloads");
    expect(store.getState().dialog).toMatchObject({ kind: "transfer", plan: { sources: ["/mnt/hung/file.txt"] } });
  } finally { controller.dispose(); }
});

test.each([false, true])("native drop outside a handler clears the frame without dragend (HTML first: %s)", async htmlFirst => {
  const { controller, store } = createRuntime(createMockApi());
  try {
    await controller.start();
    await controller.navigateTo(0, "/home/demo/Downloads");
    controller.dragStart(0, 1);
    controller.dragOver(1, false, 10, 10);
    expect(store.getState().drag?.over).toBe(1);
    const target = document.body;
    const original = Object.getOwnPropertyDescriptor(document, "elementFromPoint");
    Object.defineProperty(document, "elementFromPoint", { configurable: true, value: () => target });
    try {
      if (htmlFirst) target.dispatchEvent(new MouseEvent("drop", { bubbles: true }));
      controller.nativeDropEvent({ type: "drop", paths: [], x: 10, y: 10 });
      expect(store.getState().drag).toBeNull();
    } finally {
      if (original) Object.defineProperty(document, "elementFromPoint", original);
      else Reflect.deleteProperty(document, "elementFromPoint");
    }
  } finally { controller.dispose(); }
});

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

test("tells the backend when the pointer enters or leaves a draggable entry", async () => {
  const api = createMockApi();
  const hover = vi.spyOn(api, "dragEntryHover");
  const { controller } = createRuntime(api);
  const row = document.createElement("div");
  row.dataset.entryIndex = "1";
  row.setAttribute("draggable", "true");
  const name = row.appendChild(document.createElement("span"));
  const parent = row.cloneNode() as HTMLElement;
  parent.setAttribute("draggable", "false");
  document.body.append(row, parent);
  try {
    await controller.start();
    for (const target of [name, row, parent, name]) target.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    expect(hover.mock.calls).toEqual([[true], [false], [true]]);
  } finally {
    controller.dispose();
    row.remove();
    parent.remove();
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

test.each([
  { order: "replay only", shiftKey: true },
  { order: "replay only", shiftKey: false },
  { order: "replay first", shiftKey: true },
  { order: "HTML first", shiftKey: true },
  { order: "dragend first", shiftKey: true },
])("handles one internal drop ($order, shiftKey=$shiftKey)", async ({ order, shiftKey }) => {
  const api = createMockApi();
  vi.spyOn(api, "dragShift").mockReturnValue(shiftKey);
  const { controller, store } = createRuntime(api);
  const target = document.createElement("div");
  target.dataset.pane = "1";
  const onDrop = vi.fn(() => controller.drop(1));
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
    // WebKit can report the opposite of the pointer mask through the entire drag.
    const htmlDrop = () => target.dispatchEvent(new MouseEvent("drop", { bubbles: true, shiftKey: !shiftKey }));
    if (order === "HTML first") htmlDrop();
    if (order === "dragend first") controller.dragEnd();
    controller.nativeDropEvent({ type: "drop", x: 23, y: 41, paths: order === "HTML first" ? [`${dir}/Datei1.txt`] : [] });
    if (order === "replay first") htmlDrop();

    if (order === "HTML first") expect(elementFromPoint).not.toHaveBeenCalled();
    else expect(elementFromPoint).toHaveBeenCalledExactlyOnceWith(23, 41);
    expect(store.getState().dialog?.kind).toBe("transfer");
    expect(onDrop).toHaveBeenCalledTimes(1);
    expect(store.getState().dialog).toMatchObject({ plan: { kind: shiftKey ? "move" : "copy" } });

    const previous = store.getState().dialog;
    controller.nativeDropEvent({ type: "drop", x: 23, y: 41, paths: ["/tmp/external.txt"] });
    await vi.waitFor(() => expect(store.getState().dialog).not.toBe(previous));
    expect(store.getState().dialog).toMatchObject({ kind: "transfer", plan: { sources: ["/tmp/external.txt"] } });
  } finally {
    controller.dispose();
    target.remove();
    if (original) Object.defineProperty(document, "elementFromPoint", original);
    else Reflect.deleteProperty(document, "elementFromPoint");
  }
});
