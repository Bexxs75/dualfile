import fixture from "../tests/fixtures/file-kinds.json";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { DOCS, HOME, setupApp } from "./test-utils";
import { activeTabOf, visibleEntries } from "./app/state";
import { toSession } from "./state/tabs";
import { createCommands } from "./app/commands";
import { createTranslator } from "./i18n";

test("chips support keyboard, removal, clear button, Escape, navigation and no session persistence", async () => {
  const app = await setupApp();
  const pane = within(app.pane(0));
  const tab = () => activeTabOf(app.runtime.store.getState(), 0);
  const trigger = pane.getByRole("button", { name: "Nach Art filtern" });
  await app.user.click(trigger);
  expect(screen.getByRole("checkbox", { name: "Ordner" })).toHaveFocus();
  await app.user.keyboard("{ArrowDown}{Enter}{Tab}");
  expect(tab().chips?.groups).toEqual(["image"]);
  expect(screen.getByRole("checkbox", { name: "Audio" })).toHaveFocus();
  await app.user.keyboard("{Escape}");
  expect(trigger).toHaveFocus();
  expect(tab().chips?.groups).toEqual(["image"]);
  expect(toSession(app.runtime.store.getState().windows[0]).tabs[0]).not.toHaveProperty("chips");
  await app.user.click(pane.getByRole("button", { name: /^Art: Bilder entfernen/ }));
  expect(tab().chips?.groups).toBeUndefined();
  await app.user.type(pane.getByRole("searchbox"), "file");
  act(() => app.runtime.controller.setChips(0, { size: "small" }));
  await app.user.click(pane.getByRole("button", { name: "Alle löschen" }));
  expect(tab().filter).toBe(""); expect(tab().chips).toBeUndefined();
  act(() => { app.runtime.controller.setChips(0, { groups: ["folder"] }); app.runtime.controller.setFilter(0, "x"); });
  await app.user.click(pane.getByRole("searchbox")); await app.user.keyboard("{Escape}");
  expect(tab().filter).toBe(""); expect(tab().chips).toBeUndefined();
  act(() => app.runtime.controller.setChips(0, { size: "large" }));
  await app.user.click(pane.getByRole("button", { name: "Filter löschen" }));
  expect(tab().chips).toBeUndefined();
  act(() => app.runtime.controller.setChips(0, { modified: "today" }));
  await act(() => app.runtime.controller.navigateTo(0, DOCS));
  expect(tab().chips).toBeUndefined();
});

test("save, rename, delete and undo; sidebar and palette apply to the active pane without navigation", async () => {
  const app = await setupApp();
  const pane = within(app.pane(0));
  expect(screen.queryByRole("treeitem", { name: "Gespeicherte Filter" })).toBeNull();
  expect(pane.getByRole("button", { name: "Filter speichern …" })).toBeDisabled();
  act(() => { app.runtime.controller.setFilter(0, "photo"); app.runtime.controller.setChips(0, { groups: ["image"] }); });
  await app.user.click(pane.getByRole("button", { name: "Filter speichern …" }));
  const dialog = within(screen.getByRole("dialog", { name: "Filter speichern …" }));
  expect(dialog.getByRole("button", { name: "Speichern" })).toBeDisabled();
  await app.user.type(dialog.getByRole("textbox"), "  Photos  {Enter}");
  expect(screen.getByRole("treeitem", { name: "Gespeicherte Filter" })).toBeInTheDocument();
  const before = activeTabOf(app.runtime.store.getState(), 1).path;
  act(() => app.runtime.controller.setActive(1));
  await app.user.click(screen.getByRole("treeitem", { name: /^Photos/ }));
  expect(activeTabOf(app.runtime.store.getState(), 1)).toMatchObject({ path: before, filter: "photo", chips: { groups: ["image"] } });
  const command = createCommands(app.runtime.store.getState(), app.runtime.controller, createTranslator("de"), () => {}).find(c => c.group === "filters")!;
  expect(command.id).toMatch(/^filter:/);
  act(() => { app.runtime.controller.clearFilter(1); command.execute(); });
  expect(activeTabOf(app.runtime.store.getState(), 1).filter).toBe("photo");
  fireEvent.contextMenu(screen.getByRole("treeitem", { name: /^Photos/ }));
  expect(screen.queryByRole("menuitem", { name: "Eintrag ausblenden" })).toBeNull();
  await app.user.click(screen.getByRole("menuitem", { name: "Filter umbenennen" }));
  const name = within(screen.getByRole("dialog")).getByRole("textbox");
  await app.user.clear(name); await app.user.type(name, "Pictures{Enter}");
  fireEvent.contextMenu(screen.getByRole("treeitem", { name: /^Pictures/ }));
  await app.user.click(screen.getByRole("menuitem", { name: "Filter löschen" }));
  expect(screen.queryByRole("treeitem", { name: "Gespeicherte Filter" })).toBeNull();
  await app.user.click(screen.getByRole("button", { name: "Rückgängig" }));
  expect(screen.getByRole("treeitem", { name: /^Pictures/ })).toBeInTheDocument();
  await act(() => app.runtime.controller.saveNow());
  expect((await app.api.loadSettings()).settings.savedFilters).toHaveLength(1);
});

test("extensions validate bounds, chips remain per tab, and palette searches the filters group", async () => {
  const app = await setupApp({ settings: { savedFilters: [{ id: "images", name: "Pictures", text: "", chips: { groups: ["image"] } }] } });
  const pane = within(app.pane(0));
  await app.user.click(pane.getByRole("button", { name: "Nach Endung filtern" }));
  const dialog = within(screen.getByRole("dialog", { name: "Endung" }));
  await app.user.type(dialog.getByRole("textbox"), "JPG, png jpg");
  await app.user.click(dialog.getByRole("button", { name: "Anwenden" }));
  expect(activeTabOf(app.runtime.store.getState(), 0).chips?.extensions).toEqual(["jpg", "png"]);
  await app.user.clear(dialog.getByRole("textbox"));
  await app.user.type(dialog.getByRole("textbox"), "abcdefghijklmnopq");
  expect(dialog.getByRole("button", { name: "Anwenden" })).toBeDisabled();
  await app.user.keyboard("{Escape}");
  act(() => { app.runtime.controller.command("newTab"); app.runtime.controller.clearFilter(0); });
  expect(activeTabOf(app.runtime.store.getState(), 0).chips).toBeUndefined();
  act(() => app.runtime.controller.selectTab(0, 0));
  expect(activeTabOf(app.runtime.store.getState(), 0).chips?.extensions).toEqual(["jpg", "png"]);
  act(() => app.runtime.controller.setActive(1));
  fireEvent.keyDown(document.activeElement!, { key: "k", ctrlKey: true });
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "pict" } });
  expect(screen.getByRole("group", { name: "Gespeicherte Filter" })).toBeInTheDocument();
  await app.user.keyboard("{Enter}");
  expect(activeTabOf(app.runtime.store.getState(), 1).chips?.groups).toEqual(["image"]);
});

function deferredKinds() {
  let complete!: (answer: import("./ipc/types").FileKindsAnswer) => void;
  const answer = new Promise<import("./ipc/types").FileKindsAnswer>(resolve => { complete = resolve; });
  return { complete, answer };
}

async function makeKindFiles(app: Awaited<ReturnType<typeof setupApp>>, names: string[]) {
  for (const name of names) await app.base.makeFile(HOME, name);
  await act(() => app.runtime.controller.reload(0));
}

test("content_kinds_refine_the_art_filter", async () => {
  const folder = `${HOME}/kind-test`;
  const transport = fixture.cases.find(row => row.name === "a.ts" && row.kind === "video")!.head!;
  const request = deferredKinds();
  const detect = vi.fn((_dir: string, _names: string[]) => request.answer);
  const app = await setupApp({
    heads: { [`${folder}/foto.dat`]: "89504e470d0a1a0a", [`${folder}/clip.ts`]: transport },
    wrap: api => ({ ...api, detectFileKinds: detect }),
  });
  await app.base.makeDir(HOME, "kind-test");
  await app.base.makeDir(folder, "directory");
  for (const name of ["foto.dat", "clip.ts"]) await app.base.makeFile(folder, name);
  await act(() => app.runtime.controller.navigateTo(0, folder));
  expect(detect).not.toHaveBeenCalled();
  const pane = within(app.pane(0));
  await app.user.click(pane.getByRole("button", { name: "Nach Art filtern" }));
  for (const name of ["Schriften", "3D-Modelle", "Daten", "Programme"]) {
    expect(screen.getByRole("checkbox", { name })).toBeVisible();
  }
  await app.user.click(screen.getByRole("checkbox", { name: "Bilder" }));
  expect(screen.getByText(/^Wird geprüft/)).toBeVisible();
  expect(app.names(0)).not.toContain("foto.dat");
  const [dir, names] = detect.mock.calls[0]!;
  expect(dir).toBe(folder);
  expect(names).toEqual(["clip.ts", "foto.dat"]);
  const answer = await app.base.detectFileKinds(dir, names);
  await act(async () => request.complete(answer));
  await waitFor(() => expect(app.names(0)).toContain("foto.dat"));
  expect(screen.getByText(/^Erkannt an Endung und Inhalt/)).toBeVisible();
  act(() => app.runtime.controller.setChips(0, { groups: ["video"] }));
  expect(app.names(0)).toContain("clip.ts");
  act(() => app.runtime.controller.setChips(0, { groups: ["code"] }));
  expect(app.names(0)).not.toContain("clip.ts");
  expect(detect).toHaveBeenCalledTimes(1);
});

test("hidden_marked_entries_are_never_targets", async () => {
  const trash = vi.fn();
  const app = await setupApp({ wrap: api => ({ ...api, trash: async paths => {
    trash(paths);
    return api.trash(paths);
  } }) });
  await makeKindFiles(app, ["a.mp4", "b.txt", "c.jpg"]);
  const { controller, store } = app.runtime;
  const names = ["a.mp4", "b.txt", "c.jpg"];
  const marks = () => activeTabOf(store.getState(), 0).selection.selected;
  const setMarks = (names: string[]) => act(() => store.dispatch({
    type: "selection", w: 0, update: selection => ({ ...selection, selected: new Set(names) }),
  }));
  setMarks(names);
  act(() => controller.setChips(0, { groups: ["video"] }));
  expect(app.names(0).filter(name => name !== "..")).toEqual(["a.mp4"]);
  expect(screen.getByText("2 markierte Einträge ausgeblendet")).toBeVisible();
  await act(() => controller.trashSelection());
  expect(store.getState().dialog).toMatchObject({ kind: "trashConfirm", paths: [`${HOME}/a.mp4`] });
  act(() => controller.closeDialog());
  act(() => controller.clearFilter(0));
  expect([...marks()]).toEqual(names);
  setMarks(["b.txt"]);
  act(() => controller.setChips(0, { groups: ["video"] }));
  await act(() => controller.trashSelection());
  expect(store.getState().dialog).toBeNull();
  expect(trash).not.toHaveBeenCalled();
  expect((await app.api.list(HOME)).entries.some(e => e.name === "b.txt")).toBe(true);
  act(() => controller.command("selectAll"));
  expect([...marks()]).toEqual(["a.mp4"]);
});

test.each(["trashConfirm", "delete"] as const)("delayed content is held during %s and stale selections abort", async kind => {
  const request = deferredKinds();
  const detect = vi.fn((_dir: string, _names: string[]) => request.answer);
  const trash = vi.fn(), deletePermanent = vi.fn();
  const app = await setupApp({ wrap: api => ({
    ...api, detectFileKinds: detect,
    trash: async paths => { trash(paths); return api.trash(paths); },
    deletePermanent: async (plan, token) => { deletePermanent(plan, token); return api.deletePermanent(plan, token); },
  }) });
  await makeKindFiles(app, ["a.mp4", "b.txt"]);
  await app.user.click(app.row(0, "a.mp4"));
  const { controller, store } = app.runtime;
  act(() => controller.setChips(0, { groups: ["video"] }));
  await act(async () => {
    if (kind === "trashConfirm") await controller.trashSelection();
    else controller.command("deletePermanent");
  });
  await waitFor(() => expect(store.getState().dialog?.kind).toBe(kind));
  const names = detect.mock.calls[0]![1];
  await act(async () => {
    request.complete({ mode: "content", budgetExceeded: false,
      kinds: names.map(() => ({ source: "content", kind: "image" })) });
    await new Promise(resolve => setTimeout(resolve, 120));
  });
  expect(app.names(0)).toContain("a.mp4");
  act(() => controller.setFilter(0, "b"));
  const dialog = store.getState().dialog;
  await act(async () => {
    if (dialog?.kind === "delete") expect(await controller.confirmDelete(dialog.model.token)).toBe(false);
    else await controller.confirmTrash();
  });
  expect(screen.getByText("Die Auswahl hat sich geändert. Bitte erneut auswählen.")).toBeVisible();
  expect(trash).not.toHaveBeenCalled();
  expect(deletePermanent).not.toHaveBeenCalled();
  expect((await app.api.list(HOME)).entries.some(e => e.name === "a.mp4")).toBe(true);
});

test("stale_kind_answers_are_dropped and same-stamp reloads are read again", async () => {
  const request = deferredKinds();
  const detect = vi.fn((_dir: string, names: string[]): Promise<import("./ipc/types").FileKindsAnswer> => Promise.resolve({
    mode: "content" as const, budgetExceeded: false,
    kinds: names.map(() => ({ source: "content" as const, kind: "video" as const })),
  })).mockImplementationOnce(() => request.answer);
  const app = await setupApp({ wrap: api => ({ ...api, detectFileKinds: detect }) });
  await makeKindFiles(app, ["a.dat"]);
  const { controller, store } = app.runtime;
  act(() => controller.setChips(0, { groups: ["video"] }));
  const generation = store.getState().contentKinds[0].generation;
  await act(() => controller.reload(0));
  expect(store.getState().contentKinds[0].generation).toBeGreaterThan(generation);
  await act(async () => request.complete({ mode: "content", budgetExceeded: false, kinds: [] }));
  await waitFor(() => expect(app.names(0)).toContain("a.dat"));
  expect(detect).toHaveBeenCalledTimes(2);
  await act(() => controller.navigateTo(0, DOCS));
  expect(store.getState().contentKinds[0].kinds.size).toBe(0);
});

test("network_and_remote_folders_use_extension_only", async () => {
  const detect = vi.fn(async (_dir: string, names: string[]) => ({
    mode: "extensionOnly" as const, reason: "network" as const, kinds: names.map(() => null), budgetExceeded: false,
  }));
  const app = await setupApp({ wrap: api => ({ ...api, detectFileKinds: detect }) });
  await makeKindFiles(app, ["a.mp4", "b.txt"]);
  act(() => app.runtime.controller.setChips(0, { groups: ["video"] }));
  await waitFor(() => expect(app.runtime.store.getState().contentKinds[0].mode).toBe("extensionOnly"));
  expect(detect).toHaveBeenCalledTimes(1);
  expect(app.names(0)).toContain("a.mp4");
  expect(app.names(0)).not.toContain("b.txt");
  await app.user.click(within(app.pane(0)).getByRole("button", { name: "Nach Art filtern" }));
  expect(screen.getByText("Nur nach Endung (Netzlaufwerk oder Server)")).toBeVisible();
});

test("content_kinds_are_not_persisted and asynchronous updates preserve focus by name", async () => {
  const request = deferredKinds();
  const detect = vi.fn((_dir: string, _names: string[]) => request.answer);
  const app = await setupApp({ wrap: api => ({ ...api, detectFileKinds: detect }) });
  await makeKindFiles(app, ["a.mp4", "b.mp4", "c.mp4"]);
  const { controller, store } = app.runtime;
  act(() => controller.setChips(0, { groups: ["video"] }));
  act(() => store.dispatch({ type: "selection", w: 0, update: (sel, entries) => {
    const index = entries.findIndex(entry => entry.name === "b.mp4");
    return { ...sel, focus: index, anchor: index, focusedName: "b.mp4", anchorName: "b.mp4" };
  } }));
  await act(async () => request.complete({
    mode: "content", budgetExceeded: false,
    kinds: detect.mock.calls[0]![1].map(name => ({ source: "content", kind: name === "a.mp4" ? "image" : "video" })),
  }));
  await waitFor(() => expect(app.names(0)).not.toContain("a.mp4"));
  const { selection } = activeTabOf(store.getState(), 0);
  expect(visibleEntries(store.getState(), 0)[selection.focus]?.name).toBe("b.mp4");
  expect(visibleEntries(store.getState(), 0)[selection.anchor]?.name).toBe("b.mp4");
  await act(() => controller.trashSelection());
  expect(store.getState().dialog).toMatchObject({ kind: "trashConfirm", paths: [`${HOME}/b.mp4`] });
  act(() => controller.closeDialog());
  await act(() => controller.saveNow());
  const { settings } = await app.base.loadSettings();
  expect(settings.session).not.toHaveProperty("contentKinds");
  expect(settings.session.windows[0]?.tabs[0]).not.toHaveProperty("chips");
});

test.each(["copy", "move", "pack", "rename", "multiRename"] as const)(
  "%s holds delayed kinds and aborts when a captured target becomes hidden", async action => {
    const request = deferredKinds();
    const detect = vi.fn((_dir: string, _names: string[]) => request.answer);
    const copy = vi.fn(async () => 0), move = vi.fn(async () => 0);
    const packArchive = vi.fn(async () => 0), renameMany = vi.fn(async () => 0);
    const rename = vi.fn(async () => ({ oldPath: "", newPath: "" }));
    const app = await setupApp({ wrap: api => ({
      ...api, detectFileKinds: detect, copy, move, packArchive, rename, renameMany,
    }) });
    await makeKindFiles(app, ["a.mp4", "b.txt"]);
    await app.user.click(app.row(0, "a.mp4"));
    const { controller, store } = app.runtime;
    act(() => {
      controller.setChips(0, { groups: ["video"] });
      if (action === "copy" || action === "move") controller.openTransfer(action);
      else if (action === "pack") controller.openPack();
      else if (action === "rename") controller.openRename();
      else controller.openMultiRename();
    });
    const dialog = store.getState().dialog;
    expect(dialog?.kind).toBe(action === "copy" || action === "move" ? "transfer" : action);
    const names = detect.mock.calls[0]![1];
    await act(async () => {
      request.complete({ mode: "content", budgetExceeded: false,
        kinds: names.map(() => ({ source: "content", kind: "image" })) });
      await new Promise(resolve => setTimeout(resolve, 120));
    });
    expect(app.names(0)).toContain("a.mp4");
    const listing = await app.base.list(HOME);
    const original = listing.entries.find(entry => entry.name === "a.mp4");
    act(() => controller.setFilter(0, "b"));
    expect(app.names(0)).not.toContain("a.mp4");
    await act(async () => {
      if (dialog?.kind === "transfer") await controller.confirmTransfer(dialog.plan, dialog.plan.destination);
      else if (action === "pack") await controller.submitPack("zip", "new.zip");
      else if (action === "rename") await controller.submitRename("new.mp4");
      else await controller.submitMultiRename([{ oldName: "a.mp4", newName: "new.mp4" }]);
    });
    expect(screen.getByText("Die Auswahl hat sich geändert. Bitte erneut auswählen.")).toBeVisible();
    expect(store.getState().dialog).toBeNull();
    for (const write of [copy, move, packArchive, rename, renameMany]) expect(write).not.toHaveBeenCalled();
    expect((await app.base.list(HOME)).entries.find(entry => entry.name === "a.mp4")).toEqual(original);
    await waitFor(() => expect(store.getState().contentKinds[0].mode).toBe("content"));
  },
);

test.each([
  ["de", "Nach Art filtern", "Art: Video entfernen", "Nur nach Endung (Ort unbekannt)"],
  ["en", "Filter by Type", "Remove type filter: Video", "By extension only (unknown location)"],
] as const)("empty folders and unreadable batches show the correct type status (%s)", async (language, trigger, remove, unknown) => {
  const detect = vi.fn(async (_dir: string, names: string[]) => ({
    mode: "content" as const, kinds: names.map(() => null), budgetExceeded: false,
  }));
  const app = await setupApp({ language, wrap: api => ({ ...api, detectFileKinds: detect }) });
  const dir = await app.base.makeDir(HOME, "empty-kinds");
  const { controller, store } = app.runtime;
  await act(() => controller.navigateTo(0, dir));
  act(() => controller.setChips(0, { groups: ["video"] }));
  const pane = within(app.pane(0));
  await app.user.click(pane.getByRole("button", { name: trigger }));
  expect(within(screen.getByRole("dialog")).queryByRole("status")).toBeNull();
  expect(pane.getByRole("button", { name: remove })).not.toHaveAccessibleName(/×/);
  expect(detect).not.toHaveBeenCalled();
  await app.base.makeFile(dir, "a.mp4");
  await act(() => controller.reload(0));
  await waitFor(() => expect(store.getState().contentKinds[0].mode).toBe("extensionOnly"));
  expect(within(screen.getByRole("dialog")).getByRole("status")).toHaveTextContent(unknown);
  expect(pane.getByRole("button", { name: `${remove} · ${unknown}` })).not.toHaveAccessibleName(/×/);
  expect(app.names(0)).toContain("a.mp4");
});
