// Aktives Fenster in voller Breite (GH #28): ein Knopf, das andere Fenster bleibt erhalten und nie unsichtbares Ziel.
import { act, createEvent, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import { createCommands } from "./app/commands";
import { activeTabOf } from "./app/state";
import css from "./styles/app.css?raw";
import type { ToolContext } from "./ipc/types";
import { REBINDABLE } from "./state/keymap";
import { TRASH_PATH } from "./state/paths";
import { DOCS, DOWNLOADS, HOME, setupApp, type SetupOptions } from "./test-utils";

type App = Awaited<ReturnType<typeof setupApp>>;
const state = (app: App) => app.runtime.store.getState();
const path = (app: App, w: 0 | 1) => activeTabOf(state(app), w).path;
const button = () => screen.getByRole("button", { name: "Aktives Fenster in voller Breite" });
/** Sichtbare Fenster von links nach rechts. */
const shown = () => screen.getAllByRole("region").filter(e => e.dataset.pane).map(e => Number(e.dataset.pane));
async function wide(options: SetupOptions = {}) {
  const app = await setupApp({ left: DOCS, right: DOWNLOADS, ...options });
  await app.user.click(app.row(0, app.names(0).find(n => /\.txt$/.test(n)) ?? app.names(0)[1]!));
  await app.user.click(button());
  expect(shown()).toEqual([0]);
  return app;
}
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); localStorage.clear(); });

test("the button widens the active pane and back, and the other pane keeps tabs, filter and selection", async () => {
  const app = await setupApp({ left: DOCS, right: DOWNLOADS });
  act(() => { app.runtime.controller.newTab(1); app.runtime.controller.setFilter(1, "a"); });
  await app.user.click(app.row(1, app.names(1).at(-1)!));
  const before = state(app).windows[1], node = app.pane(1);
  await app.user.click(app.row(0, app.names(0)[1]!));
  expect(button()).toHaveAttribute("aria-pressed", "false");
  await app.user.click(button());
  expect(shown()).toEqual([0]);
  expect(button()).toHaveAttribute("aria-pressed", "true");
  await app.user.click(button());
  expect(shown()).toEqual([0, 1]);
  expect(state(app).windows[1]).toEqual(before);
  expect(app.pane(1)).toBe(node); // nicht neu aufgebaut: auch die Rollposition bleibt
});

test("the hidden attribute wins over the flex layout of a pane", () => {
  expect(css).toMatch(/\.pane\[hidden\] \{ display: none; \}/);
});

test("Tab shows the other pane in full width, so the active pane is never invisible", async () => {
  const app = await wide();
  await app.user.keyboard("{Tab}");
  expect(state(app).active).toBe(1);
  expect(shown()).toEqual([1]);
  expect(app.pane(1)).toContainElement(document.activeElement as HTMLElement);
  await app.user.click(button());
  expect(shown()).toEqual([0, 1]);
});

test("palette, own key and own button reach it, but no default key is taken", async () => {
  expect(REBINDABLE.widePane).toBe("");
  // jsdom kennt keine Breiten; ohne Platz stünde der eigene Knopf im Menü „+n“.
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) { return this.classList.contains("header-toolbar") ? 3000 : 0; });
  const app = await setupApp({ left: DOCS, right: DOWNLOADS, settings: { keybindings: { widePane: "F11" }, toolbarButtons: [{ command: "widePane", text: "Breit", icon: "wide" }] } });
  expect(button()).toHaveAttribute("title", expect.stringContaining("F11"));
  fireEvent.keyDown(document.body, { key: "F11" });
  expect(shown()).toEqual([0]);
  await app.user.click(screen.getByRole("button", { name: "Breit" }));
  expect(shown()).toEqual([0, 1]);
  await app.user.keyboard("{Control>}k{/Control}");
  await app.user.type(screen.getByRole("combobox", { name: "Befehlspalette" }), "volle Breite{Enter}");
  expect(shown()).toEqual([0]);
});

test("a search tab can be widened", async () => {
  const app = await setupApp({ left: HOME, right: DOWNLOADS });
  act(() => app.runtime.controller.openSearch(0));
  const dialog = await screen.findByRole("dialog", { name: "Dateien suchen" });
  fireEvent.change(within(dialog).getByLabelText("Dateiname"), { target: { value: "notizen*" } });
  await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await waitFor(() => expect(path(app, 0)).toMatch(/^search:/));
  const command = createCommands(state(app), app.runtime.controller, app.runtime.controller.tr, () => {}).find(c => c.id === "widePane")!;
  expect(command.enabled(state(app))).toBe(true);
  await app.user.click(button());
  expect(shown()).toEqual([0]);
  expect(screen.getByRole("grid", { name: "Suchergebnisse" })).toBeVisible();
});

describe("what needs the other pane shows it again", () => {
  test.each(["{F5}", "{F6}", "{Shift>}{F5}{/Shift}"])("%s", async key => {
    const app = await wide();
    await app.user.keyboard(key);
    expect(state(app).dialog).toMatchObject({ kind: "transfer", plan: { destination: DOWNLOADS } });
    expect(state(app).wide).toBe(false);
  });

  test("copying into the same folder, which asks nothing", async () => {
    const app = await wide({ right: DOCS });
    await app.user.keyboard("{F5}");
    expect(shown()).toEqual([0, 1]);
  });

  test("a refused copy", async () => {
    const app = await wide();
    act(() => { app.runtime.controller.openTrash(1); app.runtime.controller.setActive(0); });
    expect(path(app, 1)).toBe(TRASH_PATH);
    await app.user.keyboard("{F5}");
    expect(shown()).toEqual([0, 1]);
  });

  test.each<[string, (app: App) => void]>([
    ["pack from the menu", app => app.runtime.controller.openPack(0)],
    ["compare folders", app => app.runtime.controller.command("compareDirs")],
    ["compare one file on each side", app => { app.runtime.controller.clickRow(1, app.runtime.store.getState().listings[1].entries.length, { ctrl: false, shift: false }); app.runtime.controller.setActive(0); app.runtime.controller.command("compareFiles"); }],
    ["swap panes", app => app.runtime.controller.command("swapPanes")],
    ["open a place in the other pane", app => void app.runtime.controller.openPlace("xdg:home", "other")],
    ["show the origin of a trashed item", app => app.runtime.controller.openTrashOriginal(0, { originalParent: HOME, name: "x" } as never)],
    ["move a tab over", app => { app.runtime.controller.newTab(0); app.runtime.controller.moveTab(0, 0); }],
    ["quick view", app => app.runtime.controller.command("quickView")],
  ])("%s", async (_, run) => {
    const app = await wide();
    await act(async () => { run(app); });
    expect(state(app).wide).toBe(false);
  });

  test("a tool that takes the hidden side, but not one that does not", async () => {
    const run = vi.fn<(id: string, context: ToolContext) => Promise<void>>(async () => {});
    const tool = (id: string, args: string[]) => ({ id, name: id, program: "x", args, shortcut: "" });
    const app = await wide({ settings: { externalTools: [tool("here", ["%ml", "%dc", "100%%"]), tool("both", ["%ml", "%mr"])] }, wrap: api => ({ ...api, externalToolRun: run }) });
    await act(() => app.runtime.controller.runExternalTool("here"));
    expect(shown()).toEqual([0]);
    await act(() => app.runtime.controller.runExternalTool("both"));
    expect(shown()).toEqual([0, 1]);
    expect(run).toHaveBeenCalledTimes(2);
  });
});

test("a tool that takes the side hidden behind the quick view shows that side first", async () => {
  const run = vi.fn<(id: string, context: ToolContext) => Promise<void>>(async () => {});
  const tool = (id: string, args: string[]) => ({ id, name: id, program: "x", args, shortcut: "" });
  const app = await setupApp({ left: DOCS, right: DOWNLOADS, settings: { externalTools: [tool("here", ["%ml", "%dc"]), tool("both", ["%ml", "%fr"])] }, wrap: api => ({ ...api, externalToolRun: run }) });
  await app.user.click(app.row(0, app.names(0).find(n => /\.txt$/.test(n)) ?? app.names(0)[1]!));
  act(() => app.runtime.controller.command("quickView"));
  expect(state(app).quickView).toBe(true);
  await act(() => app.runtime.controller.runExternalTool("here"));
  expect(state(app).quickView).toBe(true);
  await act(() => app.runtime.controller.runExternalTool("both"));
  expect(state(app).quickView).toBe(false);
  expect(run).toHaveBeenCalledTimes(2);
});

test("comparing two files marked in the visible pane stays wide", async () => {
  const app = await wide();
  const files = state(app).listings[0].entries.filter(e => e.kind === "file").slice(0, 2).map(e => e.name);
  await app.user.click(app.row(0, files[0]!));
  await app.user.keyboard("{Control>}");
  await app.user.click(app.row(0, files[1]!));
  await app.user.keyboard("{/Control}");
  act(() => app.runtime.controller.command("compareFiles"));
  expect(state(app).diff).not.toBeNull();
  expect(state(app).wide).toBe(true);
});

test("widening ends the quick view, and sorting offers no hidden folder", async () => {
  const app = await setupApp({ left: DOCS, right: DOWNLOADS });
  act(() => app.runtime.controller.command("quickView"));
  await app.user.click(button());
  expect(state(app).quickView).toBe(false);
  act(() => app.runtime.controller.openSort(0));
  expect(state(app).dialog).toMatchObject({ kind: "sort", other: null });
});

test("dragging: a place stays a target, but does not change the hidden pane", async () => {
  const app = await wide();
  vi.useFakeTimers();
  const dataTransfer = { setData: vi.fn(), effectAllowed: "", dropEffect: "" };
  fireEvent.dragStart(app.rows(0).find(r => /\.txt/.test(r.textContent!))!, { dataTransfer });
  const home = document.querySelector<HTMLElement>('[data-place-key="xdg:home"]')!;
  fireEvent(home, createEvent.dragOver(home, { dataTransfer }));
  expect(state(app).drag?.hover?.drop).toBe("yes");
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(path(app, 1)).toBe(DOWNLOADS);
  expect(shown()).toEqual([0]);
  fireEvent(home, createEvent.drop(home, { dataTransfer }));
  expect(within(app.dialog()).getByRole("textbox")).toHaveValue(HOME);
});
