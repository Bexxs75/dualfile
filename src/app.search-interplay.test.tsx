// Wechselwirkungen der Dateisuche (GH #28) mit Ordnersperre (#20), eigenen Werkzeugen (#26) und eigenen Knöpfen (#27).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createCommands } from "./app/commands";
import { activeTabOf } from "./app/state";
import type { ExternalTool, ToolbarButton, ToolContext } from "./ipc/types";
import { expand } from "./state/tools";
import { CoreError } from "./ipc/api";
import { DOCS, HOME, setupApp, type SetupOptions } from "./test-utils";

const REASON = "Im Suchergebnis nicht möglich";
const tool: ExternalTool = { id: "t1", name: "Bauen", program: "make", args: ["%fc"], shortcut: "F10" };
const button = (command: string, text: string): ToolbarButton => ({ command, text, icon: "app" });

// jsdom rechnet kein Layout: ohne Breite lägen alle Knöpfe im Menü „+n“.
beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) { return this.classList.contains("header-toolbar") ? 3000 : 0; });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) { return this.closest(".header-toolbar") ? new DOMRect(0, 0, 50, 20) : new DOMRect(); });
});
afterEach(() => vi.restoreAllMocks());

async function setup(options: SetupOptions = {}) {
  const run = vi.fn<(id: string, context: ToolContext) => Promise<void>>(async (_, context) => {
    const result = expand(tool, context);
    if ("kind" in result) throw new CoreError("make", result.kind, result.side);
  });
  const launched = vi.fn(async () => {});
  const app = await setupApp({
    left: HOME, right: DOCS, ...options, settings: { externalTools: [tool], ...options.settings },
    wrap: api => ({ ...api, externalToolRun: run, openExternal: launched }),
  });
  const state = () => app.runtime.store.getState();
  const tab = (w: 0 | 1 = 0) => activeTabOf(state(), w);
  const bar = () => within(screen.getByRole("toolbar", { name: "Werkzeugleiste" }));
  const lastToast = () => state().toasts.at(-1)?.text;
  const enabled = (id: string) => createCommands(state(), app.runtime.controller, app.runtime.controller.tr, () => {}).find(c => c.id === id)!.enabled(state());
  const press = (key: string, more = {}) => fireEvent.keyDown(document.activeElement ?? document.body, { key, ...more });
  const searchKey = () => press("S", { ctrlKey: true, shiftKey: true });
  async function search(name: string) {
    act(() => app.runtime.controller.command("search"));
    fireEvent.change(await screen.findByLabelText("Dateiname"), { target: { value: name } });
    await app.user.click(screen.getByRole("button", { name: "Suche starten" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await app.runJobs();
    await waitFor(() => expect(Object.values(state().searches)[0]?.phase).toBe("done"));
  }
  return { ...app, run, launched, state, tab, bar, lastToast, enabled, press, searchKey, search };
}

test("Ordnersperre: Suche und Treffer öffnen eigene, freie Tabs; der gesperrte Tab bleibt, wo er ist", async () => {
  const app = await setup();
  act(() => app.runtime.controller.toggleTabLock(0, 0));
  await act(async () => { await app.runtime.controller.navigateTo(0, DOCS); });
  await app.search("notizen*");
  expect(app.state().windows[0].tabs.map(t => t.lockRoot)).toEqual([HOME, undefined]);
  expect(app.pane(0).querySelector(".crumb.locked")).toBeNull();
  act(() => app.runtime.controller.toggleTabLock(0, 1)); // ein Suchergebnis ist kein Ordner, den man sperren kann
  expect(app.tab().lockRoot).toBeUndefined();
  expect(app.lastToast()).toBe(REASON);

  // Der Weg aus der Trefferliste ist nicht auf den gesperrten Ordner beschränkt.
  await act(async () => { await app.runtime.controller.navigateTo(0, "/"); });
  expect(app.tab()).toMatchObject({ path: "/" });
  expect(app.tab().lockRoot).toBeUndefined();

  act(() => app.runtime.controller.selectTab(0, 0));
  await waitFor(() => expect(app.state().listings[0].path).toBe(DOCS));
  expect(app.tab()).toMatchObject({ path: DOCS, lockRoot: HOME });
  await app.user.click(app.pane(0).querySelector<HTMLElement>(".crumb.locked button")!);
  await waitFor(() => expect(app.tab()).toMatchObject({ path: HOME, lockRoot: HOME }));
  expect(app.state().windows[0].tabs.some(t => t.path.startsWith("search:"))).toBe(true);
});

test("eigene Werkzeuge sind im Such-Tab gesperrt: Knopf, Menü, Palette und Taste; danach wieder frei", async () => {
  const app = await setup({ settings: { toolbarButtons: [button("tool:t1", "Knopf")] } });
  await app.search("notizen*");
  await app.user.click(app.row(0, "notizen.txt"));
  const own = app.bar().getByRole("button", { name: "Knopf" });
  expect(own).toHaveAttribute("aria-disabled", "true");
  await app.user.click(own);
  expect(app.enabled("tool:t1")).toBe(false);
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  const item = screen.getByRole("menuitem", { name: /Bauen/ });
  expect(item).toHaveAttribute("aria-disabled", "true");
  expect(item.outerHTML).toContain(REASON);
  await app.user.keyboard("{Escape}");
  act(() => { for (const t of app.state().toasts) app.runtime.controller.removeToast(t.id); });
  await act(async () => { app.press("F10"); });
  expect(app.lastToast()).toBe(REASON);
  await act(() => app.runtime.controller.runExternalTool("t1"));
  expect(app.run).not.toHaveBeenCalled();

  act(() => app.runtime.controller.selectTab(0, 0));
  await waitFor(() => expect(app.names(0)).toContain("Dokumente"));
  expect(own).not.toHaveAttribute("aria-disabled");
  await act(async () => { app.press("F10"); });
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
});

test("ein Suchergebnis im anderen Fenster liefert einem Werkzeug keine Dateien", async () => {
  const app = await setup({ settings: { externalTools: [{ ...tool, args: ["%fl"] }] } });
  await app.search("notizen*");
  await app.user.click(app.row(0, "notizen.txt"));
  const { context } = await (async () => {
    act(() => app.runtime.controller.setActive(1));
    await act(() => app.runtime.controller.runExternalTool("t1"));
    return { context: app.run.mock.calls[0]![1] };
  })();
  expect(expand({ program: "make", args: ["%fl"] }, context)).toEqual({ kind: "toolNotLocal", side: "l" });
});

test("Knöpfe für lokale Treffer sind frei, Packen und Mehrfach-Umbenennen bleiben gesperrt", async () => {
  const blocked = ["pack", "makeDir", "multiRename"], free = ["deletePermanent", "trash", "move", "rename", "copy", "view", "edit", "open", "goUp", "selectAll", "search"];
  const app = await setup({ settings: { toolbarButtons: [...blocked, ...free].map(id => button(id, `K ${id}`)) } });
  await app.search("notizen*");
  await app.user.click(app.row(0, "notizen.txt"));
  for (const id of blocked) {
    const el = app.bar().getByRole("button", { name: `K ${id}` });
    expect(el, id).toHaveAttribute("aria-disabled", "true");
    await app.user.click(el);
    expect(app.state().dialog, id).toBeNull();
  }
  for (const id of free) expect(app.bar().getByRole("button", { name: `K ${id}` }), id).not.toHaveAttribute("aria-disabled");
  await app.user.click(app.bar().getByRole("button", { name: "K edit" }));
  await waitFor(() => expect(app.launched).toHaveBeenCalledTimes(1));
  expect(app.launched).toHaveBeenCalledWith(`${DOCS}/notizen.txt`);
  await app.user.click(app.bar().getByRole("button", { name: "K view" }));
  expect(app.state().lister).toEqual({ w: 0 });
});

test("die Suche lässt sich als Knopf zuweisen und ist im Papierkorb grau", async () => {
  const app = await setup({ settings: { toolbarButtons: [] } });
  act(() => { document.dispatchEvent(new Event("dualfile:toolbar")); });
  await app.user.click(screen.getByRole("button", { name: "Neuer Knopf …" }));
  await app.user.type(screen.getByRole("combobox"), "Dateien suchen");
  await app.user.click(screen.getByRole("option", { name: /Dateien suchen/ }));
  await app.user.click(screen.getByRole("button", { name: "Hinzufügen" }));
  expect(app.state().settings.toolbarButtons).toEqual([expect.objectContaining({ command: "search" })]);
  await app.user.click(screen.getAllByRole("button", { name: "Schließen" }).at(-1)!);
  const own = () => app.bar().getByRole("button", { name: /Dateien suchen/ });
  await app.user.click(own());
  expect(app.state().dialog).toEqual({ kind: "search", w: 0 });
  await app.user.keyboard("{Escape}");
  act(() => app.runtime.controller.openTrash(0));
  await waitFor(() => expect(own()).toHaveAttribute("aria-disabled", "true"));
  await app.user.click(own());
  expect(app.state().dialog).toBeNull();
});

test("ein Werkzeug übernimmt Strg+Umschalt+S erst nach Rückfrage; der Such-Befehl bleibt über den Knopf erreichbar", async () => {
  const app = await setup({ settings: { externalTools: [{ ...tool, args: [], shortcut: "" }], toolbarButtons: [button("search", "Suchknopf")] } });
  await act(async () => { await app.runtime.controller.openSettings("werkzeuge"); });
  await app.user.click(await screen.findByRole("button", { name: "Bauen: Bearbeiten" }));
  await app.user.click(screen.getByRole("button", { name: "Ändern" }));
  fireEvent.keyDown(window, { key: "S", ctrlKey: true, shiftKey: true });
  expect(screen.getByRole("alert")).toHaveTextContent(/Dateien suchen.* hat danach keine Taste mehr/);
  await app.user.click(screen.getByRole("button", { name: "Ersetzen" }));
  await app.user.click(screen.getByRole("button", { name: "Speichern" }));
  expect(app.state().settings).toMatchObject({ keybindings: { search: "" }, externalTools: [{ shortcut: "Ctrl+Shift+S" }] });
  act(() => app.runtime.store.dispatch({ type: "dialog", dialog: null }));
  await act(async () => { app.searchKey(); });
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
  expect(app.state().dialog).toBeNull();
  await app.user.click(app.bar().getByRole("button", { name: "Suchknopf" }));
  expect(app.state().dialog).toEqual({ kind: "search", w: 0 });
});

test("steht dieselbe Taste an beiden, gewinnt die Suche und das Werkzeug startet nicht", async () => {
  const app = await setup({ settings: { externalTools: [{ ...tool, shortcut: "Ctrl+Shift+S" }] } });
  await act(async () => { app.searchKey(); });
  expect(app.state().dialog).toEqual({ kind: "search", w: 0 });
  expect(app.run).not.toHaveBeenCalled();
});

test("gehaltenes Enter im Suchformular öffnet nicht den ersten Treffer; ein neuer Druck schon", async () => {
  const app = await setup();
  act(() => app.runtime.controller.command("search"));
  const input = await screen.findByLabelText("Dateiname");
  fireEvent.change(input, { target: { value: "notizen*" } });
  act(() => input.focus());
  // Gedrückt halten. jsdom schickt das Formular dabei nicht selbst ab: der Startknopf steht außerhalb.
  await app.user.keyboard("{Enter>}");
  fireEvent.submit(input.closest("form")!);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await app.runJobs();
  await waitFor(() => expect(app.names(0)).toEqual(["notizen.txt"]));
  const list = within(app.pane(0)).getByRole("grid");
  expect(list).toHaveFocus();
  await act(async () => { expect(fireEvent.keyDown(list, { key: "Enter", repeat: true })).toBe(false); });
  expect(app.launched).not.toHaveBeenCalled();
  await app.user.keyboard("{/Enter}{Enter}");
  await waitFor(() => expect(app.launched).toHaveBeenCalledTimes(1));
});

test("F6 und Umschalt+F6 prüfen auch bei gleichem Ordner über den Plan", async () => {
  const app = await setup({ settings: { transferReview: "never" } });
  const planned = vi.spyOn(app.api, "planTransfer");
  const duplicate = vi.spyOn(app.api, "duplicate");
  await app.search("notizen*");
  await app.user.click(app.row(0, "notizen.txt"));
  for (const key of ["{F6}{Enter}", "{Shift>}{F6}{/Shift}"]) {
    await app.user.keyboard(key);
    await waitFor(() => expect(app.state().dialog).toMatchObject({ kind: "transfer", review: { rows: [{ conflict: "samePath" }] } }));
    await app.user.keyboard("{Escape}");
  }
  expect(planned).toHaveBeenCalledTimes(2);
  expect(planned).toHaveBeenCalledWith([DOCS + "/notizen.txt"], DOCS, true, expect.objectContaining({ root: HOME }));
  expect(duplicate).not.toHaveBeenCalled();
});
