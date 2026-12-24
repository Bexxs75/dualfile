// Ausführbare Dateien starten (#159, GitHub #30).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { CoreError } from "./ipc/api";
import type { Program } from "./ipc/types";
import { archiveRootOf } from "./state/paths";
import { DOCS, DOWNLOADS, setupApp, type SetupOptions } from "./test-utils";

const program: Program = { kind: "binary", executable: true, token: "stand-1" };

async function setup(options: SetupOptions = {}, found: Program | null = program) {
  const run = vi.fn<(path: string, token: string, makeExecutable: boolean) => Promise<void>>(async () => {});
  const open = vi.fn<(path: string) => Promise<void>>(async () => {});
  const check = vi.fn<(path: string) => Promise<Program | null>>(async () => found);
  const app = await setupApp({ left: DOCS, right: DOWNLOADS, ...options, wrap: api => ({ ...api, programCheck: check, programRun: run, openExternal: open }) });
  const name = app.names(0).find(n => /\.(txt|md|pdf)$/.test(n))!;
  const toasts = () => app.runtime.store.getState().toasts.map(t => t.text);
  return { ...app, run, open, check, name, path: `${DOCS}/${name}`, toasts };
}
const dialog = () => screen.findByRole("alertdialog");
const settle = () => act(async () => { await new Promise(done => setTimeout(done, 20)); });

test("double click asks first: the dialog names the file, Cancel has the focus, only Start starts it", async () => {
  const app = await setup();
  await app.user.dblClick(app.row(0, app.name));
  const box = await dialog();
  expect(box).toHaveTextContent(app.path);
  expect(within(box).getByRole("button", { name: "Abbrechen" })).toHaveFocus();
  expect(app.run).not.toHaveBeenCalled();
  await app.user.click(within(box).getByRole("button", { name: "Starten" }));
  await waitFor(() => expect(app.run.mock.calls).toEqual([[app.path, "stand-1", false]]));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(app.open).not.toHaveBeenCalled();
  await waitFor(() => expect(app.toasts().join()).toContain(`„${app.name}“ gestartet`));
});

test("neither holding Enter nor pressing it twice confirms the start", async () => {
  const app = await setup();
  await app.user.click(app.row(0, app.name));
  await app.user.keyboard("{Enter>}");
  const box = await dialog();
  const start = within(box).getByRole("button", { name: "Starten" });
  // KDE weigert sich, Programme als Dokument zu öffnen; der Knopf brächte hier nur eine Fehlermeldung.
  expect(within(box).queryByRole("button", { name: "Mit Standardprogramm öffnen" })).toBeNull();
  for (const button of [document.activeElement!, start]) expect(fireEvent.keyDown(button, { key: "Enter", repeat: true })).toBe(false);
  await app.user.keyboard("{/Enter}{Enter}");
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  await settle();
  expect(app.run).not.toHaveBeenCalled();
});

test("a further click of the double click does not hit Start", async () => {
  const app = await setup();
  await app.user.dblClick(app.row(0, app.name));
  fireEvent.click(within(await dialog()).getByRole("button", { name: "Starten" }), { detail: 3 });
  await settle();
  expect(app.run).not.toHaveBeenCalled();
});

test("the context menu asks the same question, and the file can be opened normally instead", async () => {
  const app = await setup({}, { ...program, kind: "script" });
  fireEvent.contextMenu(app.row(0, app.name));
  await app.user.click(await screen.findByRole("menuitem", { name: /^Öffnen/ }));
  const box = await dialog();
  await app.user.click(within(box).getByRole("button", { name: "Mit Standardprogramm öffnen" }));
  await waitFor(() => expect(app.open).toHaveBeenCalledWith(app.path));
  expect(app.run).not.toHaveBeenCalled();
});

test("without the question a program starts once, however long Enter is held", async () => {
  const app = await setup({ settings: { confirmRun: false } });
  await app.user.click(app.row(0, app.name));
  const list = within(app.pane(0)).getByRole("grid");
  fireEvent.keyDown(list, { key: "Enter" });
  await waitFor(() => expect(app.run).toHaveBeenCalledTimes(1));
  await settle();
  for (let i = 0; i < 3; i++) fireEvent.keyDown(list, { key: "Enter", repeat: true });
  await settle();
  expect(app.run).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("a second Enter during a slow check opens no second question and replaces no dialog", async () => {
  const app = await setup();
  let answer: (p: Program) => void = () => {};
  app.check.mockImplementation(() => new Promise(done => { answer = done; }));
  await app.user.click(app.row(0, app.name));
  await app.user.keyboard("{Enter}{Enter}");
  expect(app.check).toHaveBeenCalledTimes(1);
  act(() => app.runtime.controller.command("search"));
  await act(async () => answer(program));
  expect(app.runtime.store.getState().dialog?.kind).toBe("search");
});

test("documents open as before, also when the check fails, and F4 never starts anything", async () => {
  const app = await setup({}, null);
  await app.user.dblClick(app.row(0, app.name));
  await waitFor(() => expect(app.open).toHaveBeenCalledTimes(1));
  app.check.mockRejectedValue(new CoreError("weg", "notFound"));
  await app.user.dblClick(app.row(0, app.name));
  await waitFor(() => expect(app.open).toHaveBeenCalledTimes(2));
  app.check.mockResolvedValue(program);
  await app.user.keyboard("{F4}");
  await waitFor(() => expect(app.open).toHaveBeenCalledTimes(3));
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test.each(["{Enter}", "{F4}"])("a refused menu entry says why and can still be viewed (%s)", async key => {
  const app = await setup({}, null);
  app.open.mockRejectedValue(new CoreError("", "launcherNotOpened"));
  await app.user.click(app.row(0, app.name));
  await app.user.keyboard(key);
  await waitFor(() => expect(app.toasts().join()).toContain("F3 zeigt ihren Inhalt"));
  await app.user.keyboard("{F3}");
  await waitFor(() => expect(app.runtime.store.getState().lister).not.toBeNull());
});

test("files in archives are not even checked", async () => {
  const app = await setup({ left: archiveRootOf(`${DOWNLOADS}/rezept-paket.tar.gz`) });
  await app.user.dblClick(app.row(0, app.names(0).find(n => /\.\w+$/.test(n) && !/\.(zip|tar|gz)$/.test(n))!));
  await waitFor(() => expect(app.open).toHaveBeenCalled());
  expect(app.check).not.toHaveBeenCalled();
});

test.each([["binary", 0], ["script", 1]] as const)("search results start nothing (%s)", async (kind, opened) => {
  const app = await setup({}, { ...program, kind });
  act(() => app.runtime.controller.command("search"));
  fireEvent.change(await screen.findByLabelText("Dateiname"), { target: { value: app.name } });
  fireEvent.submit(screen.getByLabelText("Dateiname").closest("form")!);
  await app.runJobs();
  await waitFor(() => expect(app.names(0)).toEqual([app.name]));
  await app.user.dblClick(app.row(0, app.name));
  await waitFor(() => expect(app.check).toHaveBeenCalled());
  await settle();
  expect(app.open).toHaveBeenCalledTimes(opened);
  expect(app.run).not.toHaveBeenCalled();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  if (!opened) expect(app.toasts().join()).toContain("Im Suchergebnis startet Dualfile keine Programme");
});

test.each([
  ["runChanged", "", "inzwischen geändert"], ["runInterpreter", "", "Interpreter"], ["runFormat", "", "nicht für dieses System"],
  ["runEnded", "Code 127", "Code 127"], ["runStart", "kaputt", "kaputt"],
])("a failed start says why (%s)", async (kind, reason, text) => {
  const app = await setup({ settings: { confirmRun: false } });
  app.run.mockRejectedValue(new CoreError(reason, kind));
  await app.user.dblClick(app.row(0, app.name));
  await waitFor(() => expect(app.toasts().join()).toContain(text));
  expect(app.toasts().join()).toContain(app.name);
  expect(app.toasts().join()).not.toContain("Unbekannter Fehler");
});

test("the Flatpak version says that it cannot start programs", async () => {
  const app = await setup();
  app.check.mockRejectedValue(new CoreError("", "runFlatpak"));
  await app.user.dblClick(app.row(0, app.name));
  await waitFor(() => expect(app.toasts().join()).toContain("Flatpak"));
  expect(app.open).not.toHaveBeenCalled();
});

test("the question can be switched off in the settings and is on by default", async () => {
  const app = await setup();
  expect(app.runtime.store.getState().settings.confirmRun).not.toBe(false);
  await act(async () => { await app.runtime.controller.openSettings("dateiliste"); });
  const box = await screen.findByRole("switch", { name: /Vor dem Starten von Programmen nachfragen/ });
  expect(box).toBeChecked();
  await app.user.click(box);
  await waitFor(() => expect(app.runtime.store.getState().settings.confirmRun).toBe(false));
});

test("the dialog shows characters that could disguise the name", async () => {
  const app = await setup();
  const path = `${DOCS}/foto\u202egnp.\u200bsh\n\u00a0x  y`;
  act(() => app.runtime.controller.openDialog({ kind: "runProgram", path, program }));
  const box = await dialog();
  const shown = "foto⟨U+202E⟩gnp.⟨U+200B⟩sh⟨U+000A⟩⟨U+00A0⟩x  y";
  expect(box.querySelector(".run-path")!.textContent).toBe(`${DOCS}/${shown}`);
  expect(box.querySelector("header")!.textContent).toContain(`„${shown}“ starten?`);
});

test("a search hit behind a link stays blocked if the tab changes while the link is followed", async () => {
  const app = await setup({ settings: { confirmRun: false } });
  const { controller, store } = app.runtime;
  act(() => controller.command("search"));
  fireEvent.change(await screen.findByLabelText("Dateiname"), { target: { value: app.name } });
  fireEvent.submit(screen.getByLabelText("Dateiname").closest("form")!);
  await app.runJobs();
  await waitFor(() => expect(app.names(0)).toEqual([app.name]));
  const { listings } = store.getState();
  const link = listings[0].entries.find(e => e.name !== "..")!;
  Object.assign(link, { kind: "symlink", brokenLink: false });
  let fail: () => void = () => {};
  const list = vi.spyOn(app.api, "list").mockImplementation(() => new Promise((_, no) => { fail = () => no(new CoreError("", "notDirectory")); }));
  act(() => controller.activateRow(0, listings[0].entries.indexOf(link)));
  await waitFor(() => expect(list).toHaveBeenCalled());
  list.mockRestore();
  await act(async () => { controller.selectTab(0, 0); });
  expect(store.getState().windows[0].activeTab).toBe(0);
  await act(async () => fail());
  await waitFor(() => expect(app.check).toHaveBeenCalled());
  await settle();
  expect(app.run).not.toHaveBeenCalled();
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("at full width only the visible pane's program starts, and the pane stays wide", async () => {
  const app = await setup();
  const other = app.names(1).find(n => /\.\w+$/.test(n) && !/\.(zip|tar|gz|7z|rar|iso)$/.test(n))!;
  await app.user.click(app.row(0, app.name));
  act(() => app.runtime.controller.command("widePane"));
  await app.user.keyboard("{Enter}");
  await app.user.click(within(await dialog()).getByRole("button", { name: "Starten" }));
  await waitFor(() => expect(app.run.mock.calls).toEqual([[app.path, "stand-1", false]]));
  expect(app.runtime.store.getState().wide).toBe(true);
  // Tab bringt das andere Fenster nach vorn: Enter meint jetzt dessen Zeile.
  await app.user.keyboard("{Tab}");
  await app.user.click(app.row(1, other));
  await app.user.keyboard("{Enter}");
  expect(await dialog()).toHaveTextContent(`${DOWNLOADS}/${other}`);
  expect(app.run).toHaveBeenCalledTimes(1);
});

test("at full width a held Enter opens the question once and does not confirm it", async () => {
  const app = await setup();
  await app.user.click(app.row(0, app.name));
  act(() => app.runtime.controller.command("widePane"));
  const list = within(app.pane(0)).getByRole("grid");
  fireEvent.keyDown(list, { key: "Enter" });
  const box = await dialog();
  for (let i = 0; i < 3; i++) fireEvent.keyDown(document.activeElement!, { key: "Enter", repeat: true });
  await settle();
  expect(box).toBeInTheDocument();
  expect(app.check).toHaveBeenCalledTimes(1);
  expect(app.run).not.toHaveBeenCalled();
});

test("search results at full width start nothing either", async () => {
  const app = await setup({ settings: { confirmRun: false } });
  act(() => app.runtime.controller.command("search"));
  fireEvent.change(await screen.findByLabelText("Dateiname"), { target: { value: app.name } });
  fireEvent.submit(screen.getByLabelText("Dateiname").closest("form")!);
  await app.runJobs();
  await waitFor(() => expect(app.names(0)).toEqual([app.name]));
  act(() => app.runtime.controller.command("widePane"));
  await app.user.click(app.row(0, app.name));
  await app.user.keyboard("{Enter}");
  await waitFor(() => expect(app.toasts().join()).toContain("Im Suchergebnis startet Dualfile keine Programme"));
  expect(app.run).not.toHaveBeenCalled();
  expect(app.runtime.store.getState().wide).toBe(true);
});

const download: Program = { ...program, executable: false };

test.each([true, false])("a program without the permission always asks, says what will change and does it only on consent (confirmRun %s)", async confirmRun => {
  const app = await setup({ settings: { confirmRun } }, download);
  await app.user.click(app.row(0, app.name));
  await app.user.keyboard("{Enter>}");
  const box = await dialog();
  expect(box).toHaveTextContent(`„${app.name}“ ausführbar machen und starten?`);
  expect(box).toHaveTextContent("Ausführen-Recht");
  expect(within(box).getByRole("button", { name: "Abbrechen" })).toHaveFocus();
  await app.user.keyboard("{/Enter}{Enter}");
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(app.run).not.toHaveBeenCalled();
  await app.user.dblClick(app.row(0, app.name));
  expect(within(await dialog()).queryByRole("button", { name: "Mit Standardprogramm öffnen" })).toBeNull();
  await app.user.click(within(await dialog()).getByRole("button", { name: "Ausführbar machen und starten" }));
  await waitFor(() => expect(app.run.mock.calls).toEqual([[app.path, "stand-1", true]]));
});

test.each([["runPermission", "Operation not permitted", "Operation not permitted"], ["runDrive", "", "noexec"], ["runNotExecutable", "", "Ausführen-Recht"]])("a permission that cannot be added is explained (%s)", async (kind, reason, text) => {
  const app = await setup({}, download);
  app.run.mockRejectedValue(new CoreError(reason, kind));
  await app.user.dblClick(app.row(0, app.name));
  await app.user.click(within(await dialog()).getByRole("button", { name: /starten/i }));
  await waitFor(() => expect(app.toasts().join()).toContain(text));
  expect(app.toasts().join()).not.toContain("Unbekannter Fehler");
});
