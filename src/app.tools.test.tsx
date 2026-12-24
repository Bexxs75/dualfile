// Eigene Werkzeuge (GH #26): Einstellungen, Start über Menü, Palette und Taste.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, onTestFinished, test, vi } from "vitest";
import { CoreError, type DualfileApi } from "./ipc/api";
import type { ExternalTool, ToolContext } from "./ipc/types";
import { REBINDABLE_COMMANDS, RESERVED_SPECS } from "./state/keymap";
import { DOCS, DOWNLOADS, HOME, setupApp, type SetupOptions } from "./test-utils";

const compare: ExternalTool = { id: "t1", name: "Vergleich", program: "bcompare", args: ["%fl", "%fr"], shortcut: "F10" };
const shell: ExternalTool = { id: "t2", name: "Konsole hier", program: "konsole", args: ["--workdir", "%dc"], shortcut: "" };

async function setup(options: SetupOptions = {}) {
  const run = vi.fn<(id: string, context: ToolContext) => Promise<void>>(async () => {});
  const save = vi.fn<DualfileApi["saveSettings"]>();
  const app = await setupApp({
    left: DOCS, right: DOWNLOADS, ...options, settings: { externalTools: [compare, shell], ...options.settings },
    wrap: api => {
      save.mockImplementation(api.saveSettings);
      const wrapped = { ...api, externalToolRun: run, saveSettings: (s: Parameters<typeof save>[0]) => save(s) };
      return options.wrap ? options.wrap(wrapped) : wrapped;
    },
  });
  const tools = () => app.runtime.store.getState().settings.externalTools!;
  const toasts = () => app.runtime.store.getState().toasts.map(t => t.text);
  return { ...app, run, save, tools, toasts };
}
type App = Awaited<ReturnType<typeof setup>>;
const file = (app: App, w: 0 | 1) => app.names(w).find(n => /\.\w+$/.test(n))!;
async function choose(app: App) {
  const names = [file(app, 0), file(app, 1)] as const;
  await app.user.click(app.row(1, names[1]));
  await app.user.click(app.row(0, names[0]));
  return names;
}
async function openPage(app: App) {
  await act(async () => { await app.runtime.controller.openSettings("werkzeuge"); });
  return screen.findByRole("heading", { name: "Werkzeuge" });
}

test("menu, palette and key start the same tool with the selection of both panes", async () => {
  const app = await setup();
  const [left, right] = await choose(app);
  const expected = ["t1", { active: "l", left: { dir: DOCS, files: [`${DOCS}/${left}`], dirs: [] }, right: { dir: DOWNLOADS, files: [`${DOWNLOADS}/${right}`], dirs: [] } }];
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Vergleich" }));
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
  await app.user.keyboard("{Control>}k{/Control}");
  await app.user.type(screen.getByRole("combobox", { name: "Befehlspalette" }), "Vergleich{Enter}");
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(2));
  fireEvent.keyDown(document.body, { key: "F10" });
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(3));
  for (const call of app.run.mock.calls) expect(call).toEqual(expected);
});

test("one tool with %ml %mr gets files and folders, and the form offers both", async () => {
  const app = await setup({ left: HOME, settings: { externalTools: [{ ...compare, args: ["%ml", "%mr"] }] } });
  await app.user.click(app.row(1, file(app, 1)));
  await app.user.click(app.row(0, "Dokumente"));
  const loose = app.names(0).find(n => /\w\.\w+$/.test(n))!;
  await app.user.keyboard("{Control>}");
  await app.user.click(app.row(0, loose));
  await app.user.keyboard("{/Control}");
  fireEvent.keyDown(document.body, { key: "F10" });
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
  expect(app.run.mock.calls[0]![1]).toMatchObject({ left: { files: [`${HOME}/${loose}`], dirs: [DOCS] }, right: { files: [`${DOWNLOADS}/${file(app, 1)}`], dirs: [] } });
  await openPage(app);
  await app.user.click(screen.getByRole("button", { name: "Vergleich: Bearbeiten" }));
  fireEvent.change(screen.getByLabelText("Argumente"), { target: { value: "" } });
  await app.user.click(screen.getByRole("button", { name: "%mc: Alles Markierte, Aktiv" }));
  expect(screen.getByLabelText("Argumente")).toHaveValue("%mc");
});

test("holding the key does not start more processes, and a text field keeps its keys", async () => {
  const app = await setup();
  await choose(app);
  fireEvent.keyDown(document.body, { key: "F10", repeat: true });
  fireEvent.keyDown(app.pane(0).querySelector("input")!, { key: "F10" });
  const sidebar = document.querySelector<HTMLElement>(".sidebar button")!;
  fireEvent.keyDown(sidebar, { key: "F10" });
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
});

/** Hält Speichervorgänge an, bis `open` sie freigibt oder scheitern lässt. */
function gate() {
  let waiting: Promise<void> | undefined, settle: (ok: boolean) => void = () => {};
  return {
    wrap: (api: DualfileApi): DualfileApi => ({ ...api, saveSettings: async s => { await waiting; return api.saveSettings(s); } }),
    close: () => { waiting = new Promise((resolve, reject) => { settle = ok => ok ? resolve() : reject(new CoreError("voll", "io")); }); waiting.catch(() => {}); },
    open: (ok = true) => settle(ok),
  };
}

test("the selection at the moment of the key press counts, not a later one", async () => {
  const saving = gate(), app = await setup({ wrap: saving.wrap });
  const [left] = await choose(app);
  saving.close();
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, fontSize: 15 })));
  const done = app.runtime.controller.runExternalTool("t1");
  await act(async () => { await app.runtime.controller.navigateTo(0, HOME); app.runtime.controller.setActive(1); });
  expect(app.run).not.toHaveBeenCalled();
  await act(async () => { saving.open(); await done; });
  expect(app.run).toHaveBeenCalledTimes(1);
  expect(app.run.mock.calls[0]![1]).toMatchObject({ active: "l", left: { dir: DOCS, files: [`${DOCS}/${left}`] } });
});

test("a tool changed while saving or a failed save starts nothing", async () => {
  const saving = gate(), app = await setup({ wrap: saving.wrap });
  await choose(app);
  saving.close();
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, fontSize: 15 })));
  let done = app.runtime.controller.runExternalTool("t1");
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, externalTools: [{ ...compare, program: "anders" }, shell] })));
  await act(async () => { saving.open(); await done; });
  expect(app.toasts().at(-1)).toBe("Vergleich nicht gestartet: Das Werkzeug wurde gerade geändert.");

  saving.close();
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, fontSize: 16 })));
  done = app.runtime.controller.runExternalTool("t1");
  await act(async () => { saving.open(false); await done; });
  expect(app.toasts().at(-1)).toContain("voll");
  expect(app.run).not.toHaveBeenCalled();
});

test("settings of a newer version start nothing and say why", async () => {
  const app = await setup({ wrap: api => ({ ...api, loadSettings: async () => ({ ...await api.loadSettings(), outcome: { kind: "newerVersion", version: 99 } }) }) });
  await act(() => app.runtime.controller.runExternalTool("t1"));
  expect(app.toasts().at(-1)).toContain("neueren Version");
  expect(app.run).not.toHaveBeenCalled();
});

test("errors name the tool and the pane and stay out of the log", async () => {
  const app = await setup();
  const log = vi.spyOn(app.api, "logFrontend");
  app.run.mockRejectedValueOnce(new CoreError("bcompare", "toolNoFiles", "r")).mockRejectedValueOnce(new CoreError("bcompare", "toolNotFound"));
  await act(() => app.runtime.controller.runExternalTool("t1"));
  expect(app.toasts().at(-1)).toBe("Vergleich nicht gestartet: Markiere im rechten Fenster mindestens eine Datei.");
  await act(() => app.runtime.controller.runExternalTool("t1"));
  expect(app.toasts().at(-1)).toBe("Vergleich nicht gestartet: Programm „bcompare“ nicht gefunden.");
  app.run.mockRejectedValueOnce(new CoreError("xdg-open", "toolLauncher"));
  await act(() => app.runtime.controller.runExternalTool("t1"));
  expect(app.toasts().at(-1)).toContain("Befehl einer Programmverknüpfung");
  await act(() => app.runtime.controller.runExternalTool("gone"));
  expect(app.toasts().at(-1)).toBe("Dieses Werkzeug gibt es nicht mehr.");
  expect(log).not.toHaveBeenCalled();
});

test("add, split, take a key from a command, edit, reorder and delete", async () => {
  const app = await setup();
  const reveal = vi.fn();
  Object.assign(Element.prototype, { scrollIntoView: reveal });
  onTestFinished(() => { delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView; });
  await openPage(app);
  await app.user.click(screen.getByRole("button", { name: "Werkzeug hinzufügen" }));
  const form = () => within(screen.getByRole("dialog", { name: /Neues Werkzeug|Werkzeug bearbeiten/ }));
  await app.user.click(form().getByRole("button", { name: "Speichern" }));
  expect(form().getByText("Gib einen Namen ein.")).toBeInTheDocument();
  expect(app.tools()).toHaveLength(2);
  await app.user.type(form().getByLabelText("Name"), "Bilder");
  fireEvent.change(form().getByLabelText("Programm"), { target: { value: "gimp --new %fc" } });
  await app.user.click(form().getByRole("button", { name: "Aufteilen" }));
  expect(form().getByLabelText("Programm")).toHaveValue("gimp");
  expect(form().getByLabelText("Argumente")).toHaveValue("--new %fc");
  await app.user.click(form().getByRole("button", { name: "Ändern" }));
  fireEvent.keyDown(window, { key: "F3" });
  expect(form().getByRole("alert")).toHaveTextContent("„Ansehen“ hat danach keine Taste mehr.");
  expect(reveal.mock.contexts).toContain(form().getByRole("alert"));
  await app.user.click(form().getByRole("button", { name: "Ersetzen" }));
  await app.user.click(form().getByRole("button", { name: "Speichern" }));
  expect(app.tools()[2]).toMatchObject({ name: "Bilder", program: "gimp", args: ["--new", "%fc"], shortcut: "F3" });
  expect(app.tools()[2]!.id).toMatch(/^[0-9a-f-]{36}$/);
  expect(app.runtime.store.getState().settings.keybindings).toEqual({ view: "" });
  await app.user.click(screen.getByRole("button", { name: "Bilder nach oben" }));
  expect(app.tools().map(t => t.name)).toEqual(["Vergleich", "Bilder", "Konsole hier"]);
  await app.user.click(screen.getByRole("button", { name: "Vergleich: Löschen" }));
  await app.user.click(within(screen.getByRole("alertdialog", { name: "Löschen" })).getByRole("button", { name: "Löschen" }));
  expect(app.tools().map(t => t.name)).toEqual(["Bilder", "Konsole hier"]);
  await waitFor(() => expect(app.save.mock.lastCall?.[0].externalTools).toEqual(app.tools()));
});

test("Escape closes only the form; the script warning does not block saving", async () => {
  const app = await setup();
  await openPage(app);
  await app.user.click(screen.getByRole("button", { name: "Vergleich: Bearbeiten" }));
  fireEvent.change(screen.getByLabelText("Programm"), { target: { value: "sh" } });
  fireEvent.change(screen.getByLabelText("Argumente"), { target: { value: "-c 'x %fc'" } });
  expect(screen.getByText(/Ein Dateiname kann hier als Befehl/)).toBeInTheDocument();
  await app.user.click(screen.getByLabelText("Name"));
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog", { name: "Werkzeug bearbeiten" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Werkzeuge" })).toBeInTheDocument();
  expect(app.tools()[0]).toEqual(compare);
});

test("the keyboard page asks before taking a tool's key, and the old owner ends without one", async () => {
  const app = await setup();
  await act(async () => { await app.runtime.controller.openSettings("werkzeuge"); });
  await app.user.click(screen.getByRole("tab", { name: /Tastatur/ }));
  const row = (name: string) => within(screen.getByText(name, { selector: ".keys-name" }).closest<HTMLElement>(".keys-row")!);
  await app.user.click(row("Umbenennen").getByRole("button", { name: "Ändern" }));
  fireEvent.keyDown(window, { key: "F10" });
  expect(row("Umbenennen").getByRole("alert")).toHaveTextContent("F10 ist bereits „Vergleich“ zugewiesen.");
  expect(app.tools()[0]!.shortcut).toBe("F10");
  await app.user.click(row("Umbenennen").getByRole("button", { name: "Ersetzen" }));
  expect(app.tools()[0]!.shortcut).toBe("");
  await app.user.click(row("Ansehen").getByRole("button", { name: "Ändern" }));
  fireEvent.keyDown(window, { key: "F5" });
  await app.user.click(row("Ansehen").getByRole("button", { name: "Ersetzen" }));
  expect(app.runtime.store.getState().settings.keybindings).toEqual({ rename: "F10", view: "F5", copy: "" });
});

test("resetting everything keeps the tools and gives default keys back to their commands", async () => {
  const app = await setup({ settings: { externalTools: [{ ...compare, shortcut: "F3" }, { ...shell, shortcut: "F10" }], keybindings: { view: "" } } });
  await openPage(app);
  await app.user.click(screen.getByRole("button", { name: "Alles auf Standard …" }));
  await app.user.click(document.querySelector<HTMLElement>(".settings-footer .tb")!);
  expect(app.tools().map(t => [t.name, t.shortcut])).toEqual([["Vergleich", ""], ["Konsole hier", "F10"]]);
  expect(app.runtime.store.getState().settings.keybindings).toEqual({});
});

test("every key the editor accepts without asking starts the tool, and a taken key no longer runs its command", async () => {
  const letters = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"], numbers = Array.from({ length: 12 }, (_, i) => `F${i + 1}`);
  const all = [...numbers, ...numbers.map(n => `Shift+${n}`), ...letters.map(c => `Ctrl+${c}`), ...letters.map(c => `Ctrl+Shift+${c}`), "Ctrl+`"];
  const open = all.filter(spec => !RESERVED_SPECS.has(spec));
  const app = await setup({ settings: { keybindings: Object.fromEntries(REBINDABLE_COMMANDS.map(c => [c, ""])) } });
  const wrong: string[] = [];
  for (const spec of open) {
    act(() => app.runtime.controller.updateSettings(s => ({ ...s, externalTools: [{ ...compare, args: [], shortcut: spec }] })));
    app.run.mockClear();
    const key = spec.split("+").at(-1)!;
    await act(async () => {
      fireEvent.keyDown(document.body, { key: key.length === 1 && !spec.includes("Shift") ? key.toLowerCase() : key, ctrlKey: spec.includes("Ctrl"), shiftKey: spec.includes("Shift") });
      await app.runtime.controller.saveNow(true);
    });
    const { dialog, lister, menu } = app.runtime.store.getState();
    if (app.run.mock.calls.length !== 1 || dialog || lister || menu) wrong.push(spec);
  }
  expect(open).toEqual(expect.arrayContaining(["F3", "Shift+F8", "Ctrl+A"]));
  expect(wrong).toEqual([]);
});

test.each(["F9", "Shift+F9"])("taking %s from an older binding does not give it back to the sidebar", async spec => {
  const app = await setup({ settings: { externalTools: [{ ...compare, args: [], shortcut: "" }], keybindings: { copy: spec } } });
  await openPage(app);
  await app.user.click(screen.getByRole("button", { name: "Vergleich: Bearbeiten" }));
  await app.user.click(screen.getByRole("button", { name: "Ändern" }));
  const press = { key: "F9", shiftKey: spec !== "F9" };
  fireEvent.keyDown(window, press);
  await app.user.click(screen.getByRole("button", { name: "Ersetzen" }));
  await app.user.click(screen.getByRole("button", { name: "Speichern" }));
  act(() => app.runtime.store.dispatch({ type: "dialog", dialog: null }));
  const before = app.runtime.store.getState().settings.sidebarMode;
  fireEvent.keyDown(document.body, press);
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
  expect(app.runtime.store.getState().settings.sidebarMode).toBe(before);
});

test("an open quotation mark in the program is reported instead of splitting and losing text", async () => {
  const app = await setup();
  await openPage(app);
  await app.user.click(screen.getByRole("button", { name: "Vergleich: Bearbeiten" }));
  const text = 'gimp --new "mein bild';
  fireEvent.change(screen.getByLabelText("Programm"), { target: { value: text } });
  await app.user.click(screen.getByRole("button", { name: "Speichern" }));
  expect(screen.queryByRole("button", { name: "Aufteilen" })).toBeNull();
  expect(screen.getByText("Ein Anführungszeichen ist nicht geschlossen.")).toBeInTheDocument();
  expect(screen.getByLabelText("Programm")).toHaveValue(text);
  expect(app.tools()[0]).toEqual(compare);
});
