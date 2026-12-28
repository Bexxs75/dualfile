// Eigene Knöpfe in der Werkzeugleiste (GH #27).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createCommands } from "./app/commands";
import { project } from "./app/settingsWindow";
import { createTranslator } from "./i18n";
import de from "./i18n/de";
import en from "./i18n/en";
import type { ExternalTool, ToolbarButton } from "./ipc/types";
import { MAX_BUTTONS } from "./state/toolbarButtons";
import { DOCS, DOWNLOADS, HOME, setupApp, type SetupOptions } from "./test-utils";

const TOOL = "6f1c2a34-90de-4b7a-8c55-1d2e3f4a5b6c";
const make: ExternalTool = { id: TOOL, name: "make", program: "make", args: ["-C", "%dc"], shortcut: "" };
const b = (command: string, text = "", icon = "dir"): ToolbarButton => ({ command, text, icon });
const three = [b("makeDir"), b("search", "Suchen", "search"), b(`tool:${TOOL}`, "Bauen", "app")];

// jsdom lays nothing out: every element is 50 px wide, the bar as wide as the test needs.
let barWidth = 3000;
beforeEach(() => {
  barWidth = 3000;
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) { return this.classList.contains("header-toolbar") ? barWidth : 0; });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) { return (this.closest(".header-toolbar") ? new DOMRect(0, 0, 50, 20) : new DOMRect()); });
});
afterEach(() => vi.restoreAllMocks());

async function setup(buttons: ToolbarButton[] = three, options: SetupOptions = {}) {
  const run = vi.fn(async () => {});
  const app = await setupApp({
    left: DOCS, right: DOWNLOADS, ...options, settings: { externalTools: [make], toolbarButtons: buttons, ...options.settings },
    wrap: api => ({ ...api, externalToolRun: run }),
  });
  const store = app.runtime.store;
  const list = () => store.getState().settings.toolbarButtons!;
  const bar = () => screen.getByRole("toolbar", { name: /Werkzeugleiste|Toolbar/ });
  const shown = () => [...bar().querySelectorAll("[data-own]")].map(e => e.getAttribute("aria-label"));
  const own = (name: string) => within(bar()).getByRole("button", { name });
  const menu = async (target: HTMLElement, item: string) => { fireEvent.contextMenu(target); await app.user.click(screen.getByRole("menuitem", { name: item })); };
  /** Opens the menu with the keyboard and picks an entry there. */
  const keyMenu = async (target: HTMLElement, item: string) => {
    act(() => target.focus());
    fireEvent.keyDown(target, { key: "F10", shiftKey: true });
    const entry = screen.getByRole("menuitem", { name: item });
    for (let i = 0; i < 10 && document.activeElement !== entry; i++) await app.user.keyboard("{ArrowDown}");
    expect(entry).toHaveFocus();
    await app.user.keyboard("{Enter}");
  };
  const customize = () => act(() => { document.dispatchEvent(new Event("dualfile:toolbar")); });
  return { ...app, store, run, list, bar, shown, own, menu, keyMenu, customize };
}
type App = Awaited<ReturnType<typeof setup>>;
const free = (app: App) => app.bar().querySelector<HTMLElement>(".sp")!;

test("create by right click: search, own text, icon; saved and shown", async () => {
  const app = await setup([]);
  expect(app.shown()).toEqual([]);
  await app.menu(free(app), "Neuer Knopf …");
  const dialog = screen.getByRole("dialog", { name: "Neuer Knopf" });
  await app.user.click(within(dialog).getByRole("button", { name: "Hinzufügen" }));
  expect(within(dialog).getByRole("alert")).toHaveTextContent("Bitte einen Befehl auswählen.");
  await app.user.type(within(dialog).getByRole("combobox"), "make");
  await app.user.click(within(within(dialog).getByRole("group", { name: "Eigene Werkzeuge" })).getByRole("option", { name: "make" }));
  await app.user.type(within(dialog).getByLabelText("Text", { selector: "input" }), "Bauen");
  await app.user.click(within(dialog).getByRole("radio", { name: "Code" }));
  await app.user.click(within(dialog).getByRole("button", { name: "Hinzufügen" }));
  expect(app.list()).toEqual([b(`tool:${TOOL}`, "Bauen", "code")]);
  await waitFor(async () => expect((await app.base.loadSettings()).settings.toolbarButtons).toEqual(app.list()));
  await app.user.click(app.own("Bauen"));
  await waitFor(() => expect(app.run).toHaveBeenCalledWith(TOOL, expect.anything()));
});

test("choosing the first command by mouse keeps typed text and the focus in the text field", async () => {
  const app = await setup([]);
  await app.menu(free(app), "Neuer Knopf …");
  const input = () => screen.getByLabelText("Text", { selector: "input" });
  await app.user.type(input(), "Bauen");
  await app.user.click(screen.getByRole("option", { name: "make" }));
  expect(input()).toHaveValue("Bauen");
  expect(input()).toHaveFocus();
});

test("the picker offers every group of the catalog except session entries", async () => {
  const app = await setup([], { settings: { bookmarks: [{ name: "Arbeit", path: "/tmp/a\nb", color: "#ffffff", order: 0 }, { name: "Lang", path: `/${"ä".repeat(2200)}`, color: "#ffffff", order: 1 }] } });
  await app.menu(free(app), "Neuer Knopf …");
  expect(screen.getAllByRole("group").map(g => g.getAttribute("aria-label"))).toEqual(expect.arrayContaining(["Eigene Werkzeuge", "Befehle", "Lesezeichen"]));
  expect(screen.getByRole("option", { name: /Arbeit/ })).toBeInTheDocument();
  for (const name of [/Lang/, /Zu Tab/, /Werkzeugleiste anpassen/]) expect(screen.queryByRole("option", { name })).toBeNull();
});

test("edit keeps the other buttons; empty text follows the language", async () => {
  const app = await setup();
  await app.menu(app.own("Suchen"), "Bearbeiten …");
  const input = screen.getByLabelText("Text", { selector: "input" });
  await app.user.clear(input);
  await app.user.click(screen.getByRole("button", { name: "Speichern" }));
  expect(app.list()).toEqual([three[0], b("search", "", "search"), three[2]]);
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, language: "en" })));
  await waitFor(() => expect(app.shown()[0]).toBe("New folder"));
  fireEvent.contextMenu(app.own("New folder"));
  for (const name of ["Edit …", "Move left", "Move right", "Remove", "New button …", "Customize toolbar …"]) expect(screen.getByRole("menuitem", { name })).toBeInTheDocument();
});

test("Shift+F10 opens the toolbar menu, not the file menu; Escape returns the focus", async () => {
  const app = await setup();
  act(() => app.own("Suchen").focus());
  fireEvent.keyDown(app.own("Suchen"), { key: "F10", shiftKey: true });
  expect(screen.getByRole("menuitem", { name: "Entfernen" })).toBeInTheDocument();
  expect(app.store.getState().menu).toBeNull();
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(app.own("Suchen")).toHaveFocus();
});

test("moving with the keyboard keeps the focus on the button in both directions", async () => {
  const app = await setup();
  await app.keyMenu(app.own("Neuer Ordner"), "Nach rechts");
  expect(app.shown()).toEqual(["Suchen", "Neuer Ordner", "Bauen"]);
  await waitFor(() => expect(app.own("Neuer Ordner")).toHaveFocus());
  await app.keyMenu(app.own("Neuer Ordner"), "Nach links");
  expect(app.shown()).toEqual(["Neuer Ordner", "Suchen", "Bauen"]);
  await waitFor(() => expect(app.own("Neuer Ordner")).toHaveFocus());
});

test("what does not fit goes into the +n menu; a button moved there leaves the focus on it", async () => {
  // Fixed parts: icons, tools, field (120), connections; the rest is room for one button and +n.
  const probe = await setup();
  const fixed = [...probe.bar().children].filter(c => !c.matches(".own-buttons, .own-measure, .sp, .command-placeholder")).length * 50 + 120;
  probe.view.unmount();
  barWidth = fixed + 110;
  const app = await setup();
  expect(app.shown()).toEqual(["Neuer Ordner"]);
  const more = () => within(app.bar()).getByRole("button", { name: "2 weitere Knöpfe" });
  await app.user.click(more());
  await app.user.click(screen.getByRole("menuitem", { name: /Bauen/ }));
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
  await app.user.click(more());
  const entry = screen.getByRole("menuitem", { name: /Bauen/ });
  expect(fireEvent.keyDown(entry, { key: "Enter", repeat: true })).toBe(false);
  await app.user.keyboard("{Escape}");
  await app.keyMenu(app.own("Neuer Ordner"), "Nach rechts");
  await waitFor(() => expect(more()).toHaveFocus());
});

test("holding Enter triggers nothing twice: bar, bar menu, dialogs and tools menu", async () => {
  const app = await setup();
  const held = (el: HTMLElement) => fireEvent.keyDown(el, { key: "Enter", repeat: true });
  expect(held(app.own("Bauen"))).toBe(false);
  expect(fireEvent.keyDown(app.own("Bauen"), { key: "Enter" })).toBe(true);
  fireEvent.contextMenu(app.own("Bauen"));
  expect(held(screen.getByRole("menuitem", { name: "Entfernen" }))).toBe(false);
  await app.user.keyboard("{Escape}");
  app.customize();
  expect(held(screen.getByRole("button", { name: "Bauen: Entfernen" }))).toBe(false);
  await app.user.click(screen.getAllByRole("button", { name: "Schließen" }).at(-1)!);
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  expect(held(screen.getByRole("menuitem", { name: "make" }))).toBe(false);
});

test("remove and undo with the keyboard; Escape leaves the notice", async () => {
  const app = await setup();
  await app.keyMenu(app.own("Suchen"), "Entfernen");
  const undo = () => screen.getByRole("button", { name: "Rückgängig" });
  await waitFor(() => expect(undo()).toHaveFocus());
  await app.user.keyboard("{Enter}");
  expect(app.list()).toEqual(three);
  await waitFor(() => expect(app.own("Suchen")).toHaveFocus());
  await app.keyMenu(app.own("Bauen"), "Entfernen");
  await waitFor(() => expect(undo()).toHaveFocus());
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("button", { name: "Rückgängig" })).toBeNull();
  await waitFor(() => expect(app.own("Suchen")).toHaveFocus());
});

test("undo is out of reach while another button is edited and cannot hit the wrong one", async () => {
  const app = await setup();
  await app.menu(app.own("Neuer Ordner"), "Entfernen");
  await app.menu(app.own("Suchen"), "Bearbeiten …");
  expect(screen.queryByRole("button", { name: "Rückgängig" })).toBeNull();
  // The list changes underneath the dialog.
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, toolbarButtons: [b("goUp"), ...s.toolbarButtons!.map(x => ({ ...x }))] })));
  const input = screen.getByLabelText("Text", { selector: "input" });
  await app.user.clear(input); await app.user.type(input, "Finden");
  await app.user.click(screen.getByRole("button", { name: "Speichern" }));
  expect(app.list()).toEqual([b("goUp"), b("search", "Finden", "search"), three[2]]);
  await app.user.click(screen.getByRole("button", { name: "Rückgängig" }));
  expect(app.list()).toHaveLength(4);
});

test("customize dialog: reorder follows the focus, the last button can be brought back", async () => {
  const app = await setup(three.slice(0, 2));
  app.customize();
  await app.user.click(screen.getByRole("button", { name: "Neuer Ordner: Nach unten" }));
  expect(app.shown()).toEqual(["Suchen", "Neuer Ordner"]);
  expect(screen.getByRole("button", { name: /^Neuer Ordner: Nach oben/ })).toHaveFocus();
  await app.user.click(screen.getByRole("button", { name: "Suchen: Entfernen" }));
  await app.user.click(screen.getByRole("button", { name: "Neuer Ordner: Entfernen" }));
  expect(screen.getByText("Noch keine eigenen Knöpfe.")).toBeInTheDocument();
  await waitFor(() => expect(screen.getByRole("button", { name: "Rückgängig" })).toHaveFocus());
  await app.user.keyboard("{Enter}");
  expect(app.list()).toEqual([three[0]]);
  await waitFor(() => expect(screen.getByRole("button", { name: "Neuer Ordner: Entfernen" })).toHaveFocus());
});

test("palette opens the customize dialog; no more than 20 buttons", async () => {
  const app = await setup(Array.from({ length: MAX_BUTTONS }, () => b("search", "S")));
  await app.user.keyboard("{Control>}k{/Control}");
  await app.user.type(screen.getByRole("combobox", { name: "Befehlspalette" }), "Werkzeugleiste anp{Enter}");
  expect(within(screen.getByRole("dialog", { name: "Werkzeugleiste anpassen" })).getByRole("button", { name: "Neuer Knopf …" })).toBeDisabled();
});

test("deleted tool and unknown icon stay visible and lead to editing", async () => {
  const app = await setup([b("tool:weg", "Alt", "gibtsnicht"), b("search", "Suchen", "__proto__")]);
  await app.user.click(app.own("Alt"));
  expect(app.run).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "Knopf bearbeiten" })).toHaveTextContent("Den zugewiesenen Befehl gibt es nicht mehr.");
  expect(app.list()).toHaveLength(2);
});

test("a change in the settings window keeps the buttons", async () => {
  const app = await setup();
  expect(project(app.store.getState().settings)).not.toHaveProperty("toolbarButtons");
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, externalTools: [] })));
  expect(app.list()).toEqual(three);
  expect(app.own("Bauen")).toHaveClass("missing");
});

const state = (app: App) => app.store.getState();
const enabled = (app: App) => {
  const s = state(app), commands = createCommands(s, app.runtime.controller, createTranslator("de"), vi.fn());
  return (id: string) => commands.find(c => c.id === id)!.enabled(s);
};
const file = (app: App, w: 0 | 1) => app.names(w).find(n => /\.\w+$/.test(n))!;

test("a command that is not possible here is dimmed, does nothing and can still be edited", async () => {
  const app = await setup([b("copy"), b("deletePermanent")]);
  await app.user.click(app.row(0, file(app, 0)));
  expect(app.own("Kopieren")).not.toHaveAttribute("aria-disabled");
  const places = state(app).places!;
  for (const patch of [{ readOnly: true, mounted: true }, { readOnly: false, mounted: false }]) {
    act(() => app.store.dispatch({ type: "places", snapshot: { ...places, drives: [...places.drives, { ...places.drives[0]!, path: DOWNLOADS, fstab: undefined, ...patch }] }, announcement: "" }));
    for (const id of ["copy", "move", "pack"]) expect(enabled(app)(id), id).toBe(false);
  }
  await app.user.click(app.own("Kopieren"));
  expect(state(app).dialog).toBeNull();
  await app.menu(app.own("Kopieren"), "Bearbeiten …");
  expect(screen.getByRole("dialog", { name: "Knopf bearbeiten" })).toBeInTheDocument();
});

test("trash allows neither creating nor deleting nor going up", async () => {
  const app = await setup();
  await act(async () => { await app.runtime.controller.openPlace("trash:home"); });
  for (const id of ["makeDir", "makeFile", "move", "trash", "deletePermanent", "goUp", "edit"]) expect(enabled(app)(id), id).toBe(false);
});

test("permanent deletion from a button only opens the confirmation", async () => {
  const app = await setup([b("deletePermanent")]);
  const name = file(app, 0), start = vi.spyOn(app.runtime.controller, "confirmDelete");
  await app.user.click(app.row(0, name));
  await app.user.click(app.own("Endgültig löschen"));
  await waitFor(() => expect(state(app).dialog).toMatchObject({ kind: "delete", reason: "permanent" }));
  expect(start).not.toHaveBeenCalled();
  expect(state(app).jobs.jobs).toHaveLength(0);
  expect(app.names(0)).toContain(name);
});

test("new commands run and are only possible where they make sense", async () => {
  const app = await setup([b("goUp"), b("selectAll"), b("view"), b("compareFiles"), b("pack"), b("open")]);
  await app.user.click(app.row(0, ".."));
  for (const id of ["view", "edit", "pack", "deletePermanent"]) expect(enabled(app)(id), id).toBe(false);
  expect(enabled(app)("open")).toBe(true);
  await app.user.click(app.row(0, file(app, 0)));
  await app.user.click(app.row(1, file(app, 1)));
  for (const id of ["view", "edit", "pack", "deletePermanent", "compareFiles"]) expect(enabled(app)(id), id).toBe(true);
  act(() => app.runtime.controller.setActive(0));
  await app.user.click(app.own("Alles auswählen"));
  expect(app.selected(0).length).toBeGreaterThan(1);
  await app.user.click(app.own("Eine Ebene höher"));
  await waitFor(() => expect(state(app).listings[0].path).toBe(HOME));
});

/** These ids are stored in settings.json: renaming one breaks existing buttons. */
test("command ids are stable and every icon has a name", async () => {
  const app = await setup([]);
  const commands = createCommands(state(app), app.runtime.controller, createTranslator("de"), vi.fn());
  expect(commands.filter(c => c.group === "actions").map(c => c.id).sort()).toEqual([
    "closeTab", "compareDirs", "compareFiles", "connections", "copy", "customizeToolbar", "deletePermanent", "dupes", "edit", "focusSidebar", "goBack", "goForward", "goUp", "history", "import",
    "makeDir", "makeFile", "move", "multiRename", "new", "newTab", "open", "pack", "quickView", "rename", "search", "selectAll", "settings", "similar", "sortRules", "swapPanes", "system", "terminal",
    "theme:creme", "theme:graphit", "theme:komet", "theme:mokka", "theme:nebula", "theme:papier", "theme:schiefer", "theme:silber", "theme:spaceship", "theme:weiss", "theme:werkstatt", "toggleHidden", "toggleSidebar", "toggleSidebarIcons", "trash", "usage", "view", "view:clear", "view:details",
    "view:reload", "view:size:l", "view:size:m", "view:size:s", "view:thumbs", "whatsNew", "widePane",
  ]);
  await app.menu(free(app), "Neuer Knopf …");
  const icons = [...commands.map(c => c.icon)];
  for (const icon of icons) for (const table of [de, en]) expect(table, icon).toHaveProperty([`toolbar.icon.${icon}`]);
  for (const radio of screen.getAllByRole("radio")) expect(radio.getAttribute("aria-label")).not.toMatch(/^toolbar\.|undefined|^$/);
});

const drive = (app: App, path: string, patch: object) => {
  const places = state(app).places!;
  act(() => app.store.dispatch({ type: "places", snapshot: { ...places, drives: [...places.drives, { ...places.drives[0]!, path, readOnly: false, mounted: true, fstab: undefined, ...patch }] }, announcement: "" }));
};

test("Enter held on a button does not confirm the dialog it opens; a new press does", async () => {
  const app = await setup([b("trash")]);
  const trash = vi.spyOn(app.runtime.controller, "confirmTrash");
  await app.user.click(app.row(0, file(app, 0)));
  const button = app.own("In den Papierkorb");
  act(() => button.focus());
  fireEvent.keyDown(button, { key: "Enter" });
  await app.user.click(button);
  const confirm = await waitFor(() => { const el = document.activeElement as HTMLElement; expect(el.closest('[role="dialog"], [role="alertdialog"]')).not.toBeNull(); return el; });
  expect(fireEvent.keyDown(confirm, { key: "Enter", repeat: true })).toBe(false);
  expect(fireEvent.keyDown(confirm, { key: "Enter" })).toBe(true);
  expect(fireEvent.keyDown(confirm, { key: "Enter", repeat: true })).toBe(true);
  expect(trash).not.toHaveBeenCalled();
});

test("a read-only or unmounted folder refuses writing in catalog and controller, but not opening", async () => {
  const app = await setup([]);
  await app.user.click(app.row(0, file(app, 0)));
  for (const patch of [{ readOnly: true }, { mounted: false }]) {
    drive(app, DOCS, patch);
    for (const id of ["makeDir", "makeFile", "rename", "multiRename", "trash", "deletePermanent", "move"]) expect(enabled(app)(id), id).toBe(false);
    for (const id of ["copy", "view", "edit"]) expect(enabled(app)(id), id).toBe(true);
    for (const id of ["makeDir", "makeFile", "rename", "multiRename", "trash", "deletePermanent", "move"] as const) {
      act(() => app.runtime.controller.command(id));
      expect(state(app).dialog, id).toBeNull();
    }
  }
});

test("a read-only root alone does not lock folders below it", async () => {
  const app = await setup([]);
  const places = state(app).places!;
  act(() => app.store.dispatch({ type: "places", snapshot: { ...places, drives: [{ ...places.drives[0]!, path: "/", readOnly: true }] }, announcement: "" }));
  expect(enabled(app)("makeDir")).toBe(true);
});

test("servers offer neither trash nor packing onto them", async () => {
  const app = await setup([]);
  await app.user.click(app.row(0, file(app, 0)));
  const at = (w: 0 | 1, path: string) => { const s = state(app); return { ...s, listings: s.listings.map((l, i) => i === w ? { ...l, path } : l) as unknown as typeof s.listings, windows: s.windows.map((win, i) => i === w ? { ...win, tabs: win.tabs.map(t => ({ ...t, path })) } : win) as unknown as typeof s.windows }; };
  const commands = createCommands(state(app), app.runtime.controller, createTranslator("de"), vi.fn());
  const can = (id: string, s: ReturnType<typeof state>) => commands.find(c => c.id === id)!.enabled(s);
  expect(can("pack", state(app)) && can("trash", state(app))).toBe(true);
  expect(can("pack", at(1, "sftp:1!/srv"))).toBe(false);
  expect(can("copy", at(1, "sftp:1!/srv"))).toBe(true);
  expect(can("trash", at(0, "sftp:1!/srv"))).toBe(false);
  expect(can("deletePermanent", at(0, "sftp:1!/srv"))).toBe(true);
});

test("select all and open are not offered in the trash", async () => {
  const app = await setup();
  await act(async () => { await app.runtime.controller.openPlace("trash:home"); });
  for (const id of ["selectAll", "open"]) expect(enabled(app)(id), id).toBe(false);
});

test("packing stops when the target drive was unmounted while the dialog was open", async () => {
  const app = await setup([]);
  const places = await app.base.placesSnapshot();
  const usb = { ...places.drives[0]!, path: DOWNLOADS, device: "/dev/sdx1", readOnly: false, mounted: true, fstab: undefined };
  const snapshot = vi.spyOn(app.api, "placesSnapshot").mockResolvedValue({ ...places, drives: [...places.drives, usb] });
  const pack = vi.spyOn(app.api, "packArchive");
  await act(async () => { await app.runtime.controller.refreshPlaces(); });
  await app.user.click(app.row(0, file(app, 0)));
  act(() => app.runtime.controller.openPack(0));
  snapshot.mockResolvedValue(places); // gone without a trace: the folder below still exists
  let answer: string | null = null;
  await act(async () => { answer = await app.runtime.controller.submitPack("zip", "neu"); });
  expect(answer).toBe("Bitte zuerst einhängen.");
  expect(pack).not.toHaveBeenCalled();
});

test("the focus stays in the customize dialog after adding the 20th button", async () => {
  const app = await setup(Array.from({ length: MAX_BUTTONS - 1 }, () => b("search", "S")));
  app.customize();
  await app.user.click(screen.getByRole("button", { name: "Neuer Knopf …" }));
  await app.user.type(screen.getByRole("combobox"), "make{Enter}");
  await app.user.click(screen.getByRole("button", { name: "Hinzufügen" }));
  expect(app.list()).toHaveLength(MAX_BUTTONS);
  await waitFor(() => expect(screen.getByRole("dialog", { name: "Werkzeugleiste anpassen" })).toContainElement(document.activeElement as HTMLElement));
});
