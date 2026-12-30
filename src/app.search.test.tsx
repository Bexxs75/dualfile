import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, test, vi } from "vitest";
import { SEARCH_COMMANDS } from "./app/search";
import { activeTabOf, focusedFilePath, visibleEntries } from "./app/state";
import { createCommands } from "./app/commands";
import { CoreError, type DualfileApi } from "./ipc/api";
import type { SearchOptions } from "./ipc/types";
import type { Command } from "./state/keymap";
import { TRASH_PATH } from "./state/paths";
import { DOCS, DOWNLOADS, HOME, setupApp, type SetupOptions } from "./test-utils";

type App = Awaited<ReturnType<typeof setupApp>>;
const REASON = "Im Suchergebnis nicht möglich";
const NO_TARGET = "Suchergebnisse sind kein Zielordner.";
const state = (app: App) => app.runtime.store.getState();
const tabPath = (app: App, w: 0 | 1 = 0) => activeTabOf(state(app), w).path;
const openKey = (app: App) => app.user.keyboard("{Control>}{Shift>}s{/Shift}{/Control}");
async function startSearch(app: App, name: string, text = "") {
  await openKey(app);
  const dialog = await screen.findByRole("dialog", { name: "Dateien suchen" });
  if (name) fireEvent.change(within(dialog).getByLabelText("Dateiname"), { target: { value: name } });
  if (text) fireEvent.change(within(dialog).getByLabelText("Inhalt (optional)"), { target: { value: text } });
  await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
}
async function results(name = "*.txt", text = "", setup: SetupOptions = {}) {
  const app = await setupApp({ left: HOME, ...setup });
  await startSearch(app, name, text);
  await app.runJobs();
  await waitFor(() => expect(Object.values(state(app).searches)[0]?.phase).toBe("done"));
  return app;
}
/** Belegte Plätze des Kerns: vier weitere Suchen gelingen nur, wenn keiner mehr belegt ist. */
async function expectAllSlotsFree(app: App) {
  const ids: number[] = [];
  for (let i = 0; i < 4; i++) ids.push(await app.base.searchStart(DOCS, { name: "*" }));
  await app.runJobs();
  for (const id of ids) await app.base.searchClose(id);
}
/** Aufrufe, die von selbst laufen (Protokoll, freier Platz, Sitzung speichern, Einstellungsfenster). */
const BACKGROUND = ["logFrontend", "spaceFree", "settingsWindowPush", "saveSettings", "dragOutSet", "dragShift"];
/** Zeichnet jeden Aufruf der API auf. */
function recorder() {
  const calls: string[] = [];
  const args: unknown[][] = [];
  const wrap = (api: DualfileApi): DualfileApi => new Proxy(api, { get: (target, key) => {
    const value = Reflect.get(target, key) as unknown;
    return typeof value === "function" ? (...given: unknown[]) => { calls.push(String(key)); args.push(given); return (value as (...a: unknown[]) => unknown).apply(target, given); } : value;
  } });
  return { calls, args, wrap };
}

describe("Suche öffnen", () => {
  test("Menü Werkzeuge nennt Befehl und Taste, die Taste öffnet den Dialog", async () => {
    const app = await setupApp({ left: DOCS });
    await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
    const item = screen.getByRole("menuitem", { name: /Dateien suchen/ });
    expect(item).toHaveTextContent("Strg+Umsch+S");
    await app.user.click(item);
    expect(screen.getByRole("dialog", { name: "Dateien suchen" })).toBeInTheDocument();
    await app.user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await openKey(app);
    expect(screen.getByRole("dialog", { name: "Dateien suchen" })).toHaveTextContent(DOCS);
  });

  test("im Papierkorb gesperrt: Menü und Taste nennen denselben Grund", async () => {
    const app = await setupApp({ left: DOCS });
    act(() => app.runtime.controller.openTrash(0));
    await waitFor(() => expect(tabPath(app)).toBe(TRASH_PATH));
    await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
    const item = screen.getByRole("menuitem", { name: /Dateien suchen/ });
    expect(item).toHaveAttribute("aria-disabled", "true");
    const reason = "Im Papierkorb ist die Suche nicht möglich";
    expect(item.outerHTML).toContain(reason);
    await app.user.keyboard("{Escape}");
    act(() => app.runtime.controller.command("search"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await screen.findByText(reason)).toBeInTheDocument();
  });

  test("Schreibweise von Name und Inhalt getrennt; der Kern sucht nur den ersten Treffer je Datei", async () => {
    const calls: SearchOptions[] = [];
    const app = await setupApp({ left: DOCS, wrap: api => ({ ...api, searchStart: (root, options) => { calls.push(options); return api.searchStart(root, options); } }) });
    await openKey(app);
    const dialog = screen.getByRole("dialog");
    await app.user.type(within(dialog).getByLabelText("Dateiname"), "*.txt");
    await app.user.type(within(dialog).getByLabelText("Inhalt (optional)"), "Zeile");
    await app.user.click(within(dialog).getAllByLabelText("Groß-/Kleinschreibung beachten")[1]!);
    await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
    expect(calls).toEqual([expect.objectContaining({ name: "*.txt", nameCaseSensitive: false, text: "Zeile", textCaseSensitive: true, firstMatchOnly: true })]);
  });

  test("ungültiges Muster: Meldung im Dialog, kein Tab", async () => {
    const app = await setupApp({ left: HOME });
    await openKey(app);
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Inhalt (optional)"), { target: { value: "(" } });
    await app.user.click(within(dialog).getByLabelText("Regulärer Ausdruck"));
    await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    expect(state(app).windows[0].tabs).toHaveLength(1);
  });

  test("Dialog geschlossen, bevor der Kern eine Nummer vergeben hat: kein Tab, Suche abgebrochen", async () => {
    let release = () => {};
    const gate = new Promise<void>(resolve => { release = resolve; });
    const cancelled: number[] = [];
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api,
      searchStart: async (root, options) => { await gate; return api.searchStart(root, options); },
      cancelJob: id => { cancelled.push(id); return api.cancelJob(id); } }) });
    await openKey(app);
    fireEvent.change(screen.getByLabelText("Dateiname"), { target: { value: "*" } });
    await app.user.click(screen.getByRole("button", { name: "Suche starten" }));
    await app.user.keyboard("{Escape}");
    await act(async () => { release(); await gate; });
    await waitFor(() => expect(cancelled).toHaveLength(1));
    await app.runJobs();
    expect(state(app).windows[0].tabs).toHaveLength(1);
    await expectAllSlotsFree(app);
  });
});

describe("Such-Tab", () => {
  test("eigener Tab mit Ordner, Datei, Größe, Datum; Fundstelle nur bei Inhaltssuche", async () => {
    const app = await results("notizen*");
    expect(state(app).windows[0].tabs.map(t => t.path)).toEqual([HOME, tabPath(app)]);
    expect(within(app.pane(0)).getByRole("tab", { name: "Suche: notizen*" })).toHaveAttribute("aria-selected", "true");
    expect(app.row(0, "notizen.txt")).toHaveTextContent("./Dokumente");
    expect(within(app.pane(0)).getAllByRole("columnheader").map(h => h.textContent)).toEqual(["Ordner", "Datei", "Größe", "Geändert"]);
    expect(within(app.pane(0)).getByText("1 Treffer")).toBeInTheDocument();
    await expectAllSlotsFree(app);
    await startSearch(app, "notizen*", "Zeile");
    await app.runJobs();
    expect(await within(app.pane(0)).findByRole("columnheader", { name: "Erster Treffer" })).toBeInTheDocument();
    expect(app.row(0, "notizen.txt").querySelector("mark")).toHaveTextContent("Zeile");
  });

  test.each([["de", ["1 Treffer", "3 Treffer"]], ["en", ["1 result", "3 results"]]] as const)("Zahl: Ordner sind Treffer, keine Dateien; die Auftragsleiste nennt dieselbe Zahl (%s)", async (language, labels) => {
    for (const [i, options] of [{ name: "notizen*" }, { name: "x" }].entries()) {
      const hit = (name: string, kind: "file" | "dir") => ({ identity: name, path: `${HOME}/${name}`, kind, size: 0, modified: null, line: null, excerpt: null, matchStart: 0, matchLen: 0 });
      const hits = [hit("a", "file"), hit("b", "dir"), hit("c", "dir")].slice(0, i ? 3 : 1);
      const app = await setupApp({ left: HOME, language, wrap: api => ({ ...api, searchPage: async (id, offset, limit) => {
        const page = await api.searchPage(id, offset, limit);
        return { ...page, total: hits.length, hits: hits.slice(offset), summary: { ...page.summary, total: hits.length } };
      } }) });
      await openKey(app);
      fireEvent.change(screen.getByLabelText(language === "de" ? "Dateiname" : "File name"), { target: { value: options.name } });
      await app.user.click(screen.getByRole("button", { name: language === "de" ? "Suche starten" : "Start search" }));
      await app.runJobs();
      expect(await within(app.pane(0)).findByText(labels[i]!)).toBeInTheDocument();
      expect(document.querySelector(".job .job-meta")).toHaveTextContent(labels[i]!);
      act(() => app.runtime.controller.closeTab(0, 1));
      // Ohne Ergebnis bleibt, was der Auftrag selbst zählt: durchsuchte Ordner.
      await waitFor(() => expect(document.querySelector(".job .job-meta")).toHaveTextContent(language === "de" ? /^\d+ Ordner durchsucht$/ : /^\d+ folders? searched$/));
      app.view.unmount();
    }
  });

  test("Englisch", async () => {
    const app = await setupApp({ left: HOME, language: "en" });
    await openKey(app);
    const dialog = screen.getByRole("dialog", { name: "Find files" });
    await app.user.type(within(dialog).getByLabelText("File name"), "notizen*");
    await app.user.click(within(dialog).getByRole("button", { name: "Start search" }));
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toEqual(["notizen.txt"]));
    expect(within(app.pane(0)).getByRole("tab", { name: "Search: notizen*" })).toBeInTheDocument();
    expect(within(app.pane(0)).getByText("1 result")).toBeInTheDocument();
  });

  test("versteckte Treffer erscheinen auch, wenn versteckte Dateien ausgeblendet sind; kein „..“", async () => {
    const app = await results(".bash*");
    expect(state(app).showHidden).toBe(false);
    expect(app.names(0)).toEqual([".bashrc"]);
  });

  test("jede Spalte sortiert in beide Richtungen", async () => {
    const app = await results("*.txt", "e");
    const get: Record<string, (e: ReturnType<typeof visibleEntries>[number]) => string | number> = { Ordner: e => e.hit!.dir, Datei: e => e.hit!.label, Größe: e => e.size, Geändert: e => e.modified!, "Erster Treffer": e => e.hit!.excerpt!.trim() };
    const collator = new Intl.Collator("de", { numeric: true, sensitivity: "base" });
    for (const [name, value] of Object.entries(get)) {
      const header = within(app.pane(0)).getByRole("columnheader", { name });
      for (let i = 0; i < 2; i++) {
        await app.user.click(within(header).getByRole("button"));
        const sign = header.getAttribute("aria-sort") === "ascending" ? 1 : -1;
        const values = visibleEntries(state(app), 0).map(value);
        expect(values.length).toBeGreaterThan(3);
        for (let n = 1; n < values.length; n++) {
          const [a, b] = [values[n - 1]!, values[n]!];
          expect(sign * (typeof a === "number" ? a - (b as number) : collator.compare(a, b as string))).toBeLessThanOrEqual(0);
        }
      }
    }
  });

  test("Tabwechsel behält Treffer, Markierung und Sortierung", async () => {
    const app = await results();
    const names = app.names(0);
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.click(within(app.pane(0)).getByRole("tab", { name: "demo" }));
    await waitFor(() => expect(app.names(0)).toContain("Dokumente"));
    await app.user.click(within(app.pane(0)).getByRole("tab", { name: "Suche: *.txt" }));
    await waitFor(() => expect(app.names(0)).toEqual(names));
    expect(app.selected(0)).toEqual(["notizen.txt"]);
  });

  test("Filter, Muster und Tippen arbeiten mit dem Dateinamen", async () => {
    const app = await results();
    act(() => app.runtime.controller.setFilter(0, "Dokumente"));
    expect(app.names(0)).toEqual([]);
    act(() => app.runtime.controller.setFilter(0, "notizen"));
    expect(app.names(0)).toEqual(["notizen.txt"]);
    act(() => app.runtime.controller.clearFilter(0));
    act(() => app.runtime.controller.applyPattern("select", 0, "notizen.txt"));
    expect(app.selected(0)).toEqual(["notizen.txt"]);
    act(() => app.runtime.controller.typeahead("n"));
    expect(app.focused(0)).toBe("notizen.txt");
  });

  test("Ordner-Treffer und „Im Ordner zeigen“ öffnen einen neuen Tab, die Liste bleibt", async () => {
    const app = await results("Dokumente;notizen*");
    const search = tabPath(app);
    await app.user.dblClick(app.row(0, "Dokumente"));
    await waitFor(() => expect(tabPath(app)).toBe(DOCS));
    expect(activeTabOf(state(app), 0)).toMatchObject({ sort: "name", back: [] });
    expect(state(app).windows[0].tabs.map(t => t.path)).toEqual([HOME, search, DOCS]);
    await app.user.click(within(app.pane(0)).getByRole("tab", { name: /^Suche/ }));
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.keyboard("{Backspace}");
    await waitFor(() => expect(tabPath(app)).toBe(DOCS));
    expect(app.focused(0)).toBe("notizen.txt");
    expect(state(app).windows[0].tabs.map(t => t.path)).toContain(search);
  });

  test("Öffnen, F3, F4, Eigenschaften und Pfad kopieren bekommen den vollen Pfad des Treffers", async () => {
    const opened: string[] = [];
    const app = await results("notizen*", "", { wrap: api => ({ ...api, openExternal: async path => { opened.push(path); } }) });
    const full = `${DOCS}/notizen.txt`;
    const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await app.user.dblClick(app.row(0, "notizen.txt"));
    await app.user.keyboard("{F4}");
    await waitFor(() => expect(opened).toEqual([full, full]));
    await act(() => app.runtime.controller.copyPath(0));
    expect(write).toHaveBeenCalledWith(full);
    act(() => app.runtime.controller.openProperties(0));
    expect(screen.getByRole("dialog")).toHaveTextContent(full);
    expect(within(screen.getByRole("dialog")).getByText("notizen.txt")).toBeInTheDocument();
    await app.user.keyboard("{Escape}");
    await app.user.keyboard("{F3}");
    expect(focusedFilePath(state(app), 0)).toBe(full);
    expect(await screen.findByRole("dialog", { name: /notizen\.txt/ })).not.toHaveAccessibleName(new RegExp(DOCS));
  });

  test("Treffer in Archiven: F4 ist gesperrt, „Im Ordner zeigen“ öffnet den Archivordner", async () => {
    const opened: string[] = [];
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api, openExternal: async path => { opened.push(path); } }) });
    await openKey(app);
    fireEvent.change(screen.getByLabelText("Dateiname"), { target: { value: "*" } });
    await app.user.click(screen.getByLabelText("In Archiven suchen"));
    await app.user.click(screen.getByRole("button", { name: "Suche starten" }));
    await app.runJobs();
    await waitFor(() => expect(app.names(0).length).toBeGreaterThan(5));
    const index = visibleEntries(state(app), 0).findIndex(e => e.kind === "file" && e.name.includes("!"));
    expect(index).toBeGreaterThan(-1);
    const hit = visibleEntries(state(app), 0)[index]!;
    act(() => app.runtime.controller.clickRow(0, index, { ctrl: false, shift: false }));
    expect(screen.getByRole("button", { name: /F4/ })).toBeDisabled();
    await app.user.keyboard("{F4}");
    expect(opened).toEqual([]);
    await app.user.keyboard("{Backspace}");
    await waitFor(() => expect(tabPath(app)).toBe(hit.hit!.dir));
    expect(app.focused(0)).toBe(hit.hit!.label);
  });

  test("Nichts gefunden: Hinweis statt leerer Liste", async () => {
    const app = await results("*.gibtsnicht");
    expect(within(app.pane(0)).getByText("Nichts gefunden")).toBeInTheDocument();
  });

  test("Abbrechen zeigt Teiltreffer und den Grund", async () => {
    const app = await setupApp({ left: HOME });
    await startSearch(app, "*");
    await act(async () => { await app.scheduler.step(); await app.scheduler.step(); });
    await app.user.click(within(app.pane(0)).getByRole("button", { name: "Suche abbrechen" }));
    await app.runJobs();
    expect(await within(app.pane(0)).findByText(/Suche abgebrochen/)).toBeInTheDocument();
    expect(app.names(0).length).toBeGreaterThan(0);
    await expectAllSlotsFree(app);
  });

  test("vor dem Start abgebrochen (Kern hat kein Ergebnis): Hinweis statt Fehler", async () => {
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api, searchPage: async () => { throw new CoreError("weg", "notFound"); } }) });
    await startSearch(app, "*");
    await app.user.click(within(app.pane(0)).getByRole("button", { name: "Suche abbrechen" }));
    await app.runJobs();
    expect(await within(app.pane(0)).findByText(/Suche abgebrochen/)).toBeInTheDocument();
    expect(within(app.pane(0)).queryByRole("alert")).toBeNull();
  });

  test("Tab schließen bricht die laufende Suche ab: nach vieren startet die fünfte", async () => {
    const app = await setupApp({ left: HOME });
    for (let i = 0; i < 4; i++) {
      await startSearch(app, "*");
      await app.user.keyboard("{Control>}w{/Control}");
      await waitFor(() => expect(state(app).searches).toEqual({}));
    }
    await app.runJobs();
    await startSearch(app, "notizen*");
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toEqual(["notizen.txt"]));
    await expectAllSlotsFree(app);
  });

  test("ein kopierter Such-Tab hält das Ergebnis, bis beide geschlossen sind", async () => {
    const app = await results("notizen*");
    await app.user.keyboard("{Control>}t{/Control}");
    await app.user.keyboard("{Control>}w{/Control}");
    expect(app.names(0)).toEqual(["notizen.txt"]);
    await app.user.keyboard("{Control>}w{/Control}");
    await waitFor(() => expect(state(app).searches).toEqual({}));
  });

  test("„Suche ändern“ ist vorbelegt und ersetzt das Ergebnis im selben Tab; Strg+R sucht erneut", async () => {
    const app = await results("notizen*");
    const path = tabPath(app);
    await app.user.click(within(app.pane(0)).getByRole("button", { name: "Suche ändern" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent(`Suchen in: ${HOME}`);
    expect(within(dialog).getByLabelText("Dateiname")).toHaveValue("notizen*");
    fireEvent.change(within(dialog).getByLabelText("Dateiname"), { target: { value: "Datei2.txt" } });
    await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toEqual(["Datei2.txt"]));
    expect(tabPath(app)).toBe(path);
    expect(state(app).windows[0].tabs).toHaveLength(2);
    await app.base.makeDir(HOME, "neu");
    await app.base.makeFile(`${HOME}/neu`, "Datei2.txt");
    await app.user.keyboard("{Control>}r{/Control}");
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toEqual(["Datei2.txt", "Datei2.txt"]));
    await expectAllSlotsFree(app);
  });

  test("Such-Tabs landen nicht in der gespeicherten Sitzung und nicht in der Ordnerüberwachung", async () => {
    const watched: string[][] = [];
    const app = await results("notizen*", "", { wrap: api => ({ ...api, watch: paths => { watched.push([...paths]); return api.watch(paths); } }) });
    await act(() => app.runtime.controller.saveNow());
    const { settings } = await app.base.loadSettings();
    expect(JSON.stringify(settings.session)).not.toContain("search:");
    expect(watched.flat().some(p => p.startsWith("search:"))).toBe(false);
  });
});

describe("Such-Tab verlassen und verschieben", () => {
  test("Fenster tauschen und Tab hinüberziehen behalten das Ergebnis, auch bei laufender Suche", async () => {
    const app = await setupApp({ left: HOME });
    await startSearch(app, "notizen*");
    act(() => app.runtime.controller.command("swapPanes"));
    act(() => app.runtime.controller.moveTab(1, 1));
    act(() => app.runtime.controller.moveTab(0, state(app).windows[0].tabs.findIndex(t => t.path.startsWith("search:"))));
    await app.runJobs();
    await waitFor(() => expect(app.names(1)).toEqual(["notizen.txt"]));
    expect(within(app.pane(1)).getByText("1 Treffer")).toBeInTheDocument();
    act(() => app.runtime.controller.command("swapPanes"));
    await waitFor(() => expect(app.names(0)).toEqual(["notizen.txt"]));
    expect(Object.values(state(app).searches)[0]).toMatchObject({ phase: "done", note: "search.stop.some" }); // nicht abgebrochen; die Demo hat einen gesperrten Ordner
  });

  test("Papierkorb, Ort und Archiv-Treffer öffnen einen neuen Tab; der Such-Tab bleibt", async () => {
    const app = await results("*.tar.gz");
    const search = tabPath(app);
    const c = app.runtime.controller;
    act(() => c.clickRow(0, 0, { ctrl: false, shift: false }));
    const hit = visibleEntries(state(app), 0)[0]!.name;
    const ways: [string, () => unknown][] = [
      [TRASH_PATH, () => c.openTrash(0)], [DOCS, () => c.navigateTo(0, DOCS)], [`archive:${hit}!/`, () => c.command("open")],
    ];
    for (const [target, go] of ways) {
      const count = state(app).windows[0].tabs.length;
      await act(async () => { await go(); });
      await waitFor(() => expect(tabPath(app)).toBe(target));
      expect(state(app).windows[0].tabs).toHaveLength(count + 1);
      expect(state(app).windows[0].tabs.flatMap(t => [...t.back, ...t.forward]).some(p => JSON.stringify(p).includes("search:"))).toBe(false);
      await act(async () => { c.selectTab(0, state(app).windows[0].tabs.findIndex(t => t.path === search)); });
      expect(app.names(0)).toHaveLength(1);
    }
  });

  test("Treffer in Archiven: Enter und F3 bekommen den Pfad im Archiv", async () => {
    const opened: string[] = [];
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api, openExternal: async path => { opened.push(path); } }) });
    await openKey(app);
    fireEvent.change(screen.getByLabelText("Dateiname"), { target: { value: "*.txt" } });
    await app.user.click(screen.getByLabelText("In Archiven suchen"));
    await app.user.click(screen.getByRole("button", { name: "Suche starten" }));
    await app.runJobs();
    await waitFor(() => expect(app.names(0).length).toBeGreaterThan(5));
    const index = visibleEntries(state(app), 0).findIndex(e => e.name.includes("!/"));
    const path = visibleEntries(state(app), 0)[index]!.name;
    act(() => app.runtime.controller.clickRow(0, index, { ctrl: false, shift: false }));
    await act(async () => { app.runtime.controller.command("open"); });
    expect(opened).toEqual([path]);
    expect(focusedFilePath(state(app), 0)).toBe(path);
    await app.user.keyboard("{F3}");
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  test("Schnellansicht und Dateivergleich lesen den vollen Pfad; „search:“ ist nirgends zu sehen", async () => {
    const { calls, args, wrap } = recorder();
    const app = await results("notizen*", "", { wrap });
    await app.user.click(app.row(0, "notizen.txt"));
    calls.length = 0; args.length = 0;
    await act(async () => { app.runtime.controller.command("quickView"); });
    await waitFor(() => expect(JSON.stringify(args)).toContain(`${DOCS}/notizen.txt`));
    expect(document.body.innerHTML).not.toContain("search:");
    await act(async () => { app.runtime.controller.command("quickView"); });
    act(() => app.runtime.controller.clickRow(1, visibleEntries(state(app), 1).findIndex(e => e.kind === "file"), { ctrl: false, shift: false }));
    act(() => app.runtime.controller.clickRow(0, 0, { ctrl: false, shift: false }));
    await act(async () => { app.runtime.controller.command("compareFiles"); });
    expect(JSON.stringify(state(app).diff)).toContain(`${DOCS}/notizen.txt`);
    expect(document.body.innerHTML).not.toContain("search:");
  });

  test("Abbruch in der Auftragsleiste vor dem ersten Ergebnis ist kein Fehler", async () => {
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api, searchPage: async () => { throw new CoreError("weg", "notFound"); } }) });
    await startSearch(app, "*");
    await app.user.click(screen.getByRole("button", { name: "Auftrag abbrechen" }));
    await app.runJobs();
    expect(await within(app.pane(0)).findByText(/Suche abgebrochen/)).toBeInTheDocument();
  });

  test("Wechsel auf reine Namenssuche verlässt die Sortierung nach Fundstelle", async () => {
    const app = await results("*.txt", "e");
    await app.user.click(within(app.pane(0)).getByRole("button", { name: "Erster Treffer" }));
    expect(activeTabOf(state(app), 0).sort).toMatch(/^match/);
    await app.user.click(within(app.pane(0)).getByRole("button", { name: "Suche ändern" }));
    fireEvent.change(screen.getByLabelText("Inhalt (optional)"), { target: { value: "" } });
    await app.user.click(screen.getByRole("button", { name: "Suche starten" }));
    await app.runJobs();
    expect(activeTabOf(state(app), 0).sort).toBe("folder");
  });
});

describe("Befunde der Prüfung", () => {
  const history = [{ id: 7, time: Date.UTC(2026, 10, 12), kind: "copy", undone: false, blocked: null, count: 1, first: "notizen.txt", more: 0 }];

  test("Rückgängig über die Meldung funktioniert im aktiven Such-Tab", async () => {
    const undone: number[] = [];
    const app = await results("notizen*", "", { wrap: api => ({ ...api, undoRun: async id => { undone.push(id); return { jobId: 1, ok: true, done: 1, remaining: 0, cancelled: false, errors: [], items: [], more: 0, removedDirs: 0, keptCopies: 0 }; } }) });
    act(() => app.runtime.store.dispatch({ type: "undoState", patch: { history: history as never, undoToast: history[0] as never } }));
    await app.user.click(screen.getByRole("button", { name: /^Rückgängig:/ }));
    expect(tabPath(app)).toMatch(/^search:/);
    expect(undone).toEqual([7]);
  });

  test("Fenster tauschen während einer Auflistung: der Such-Tab bleibt, der Ordner lädt drüben", async () => {
    let hold: Promise<void> | null = null;
    let release = () => {};
    const app = await setupApp({ left: DOCS, right: HOME, wrap: api => ({ ...api, list: async path => { const wait = hold; const listing = await api.list(path); await wait; return listing; } }) });
    act(() => app.runtime.controller.setActive(1));
    await startSearch(app, "notizen*");
    await app.runJobs();
    const search = tabPath(app, 1);
    hold = new Promise<void>(resolve => { release = resolve; });
    let moving: Promise<unknown> = Promise.resolve();
    act(() => { moving = app.runtime.controller.navigateTo(0, DOWNLOADS); });
    hold = null;
    act(() => app.runtime.controller.command("swapPanes"));
    await act(async () => { release(); await moving; });
    expect(state(app).windows[0].tabs.map(t => t.path)).toEqual([HOME, search]);
    expect(tabPath(app, 0)).toBe(search);
    expect(tabPath(app, 1)).toBe(DOCS);
    await waitFor(() => expect(app.names(1)).toContain("notizen.txt"));
  });

  test("Oberfläche während laufender Suchen beendet: der Kern gibt alle Plätze frei", async () => {
    const app = await setupApp({ left: HOME });
    for (let i = 0; i < 4; i++) await startSearch(app, "*");
    act(() => app.runtime.controller.dispose());
    await app.runJobs();
    await expectAllSlotsFree(app);
  });

  test("Oberfläche beendet, bevor der Kern eine Nummer vergeben hat: Platz wird frei", async () => {
    let release = () => {};
    const gate = new Promise<void>(resolve => { release = resolve; });
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api, searchStart: async (root, options) => { await gate; return api.searchStart(root, options); } }) });
    act(() => { for (let i = 0; i < 4; i++) void app.runtime.controller.startSearch(0, HOME, { name: "*" }); });
    act(() => app.runtime.controller.dispose());
    await act(async () => { release(); await gate; });
    await app.runJobs();
    await expectAllSlotsFree(app);
  });

  test("Strg+R behält Fokus und Markierung gleichnamiger Treffer", async () => {
    const app = await setupApp({ left: HOME });
    await app.base.makeDir(HOME, "Zweitort");
    await app.base.makeFile(`${HOME}/Zweitort`, "notizen.txt");
    await startSearch(app, "notizen.txt");
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toEqual(["notizen.txt", "notizen.txt"]));
    const second = visibleEntries(state(app), 0)[1]!.name;
    act(() => app.runtime.controller.clickRow(0, 1, { ctrl: false, shift: false }));
    await app.user.keyboard("{Control>}r{/Control}");
    expect(Object.values(state(app).searches)[0]!.phase).toBe("running");
    await app.runJobs();
    await waitFor(() => expect(Object.values(state(app).searches)[0]!.phase).toBe("done"));
    expect(focusedFilePath(state(app), 0)).toBe(second);
    expect([...activeTabOf(state(app), 0).selection.selected]).toEqual([second]);
  });

  test("„Im Ordner zeigen“ blendet versteckte Dateien ein, wenn der Treffer eine ist", async () => {
    const app = await results(".bashrc");
    await app.user.keyboard("{Backspace}");
    await waitFor(() => expect(tabPath(app)).toBe(HOME));
    await waitFor(() => expect(app.focused(0)).toBe(".bashrc"));
    expect(state(app).showHidden).toBe(true);
    expect(await screen.findByText("Versteckte Dateien sichtbar", { selector: ".toast *, .toast" })).toBeInTheDocument();
  });
});

describe("Befehle im Such-Tab", () => {
  // Record erzwingt Vollständigkeit: ein neuer Befehl muss hier eingeordnet werden, gesperrt ist er von selbst.
  const ALL: Record<Exclude<Command, `bookmark${number}`>, "allowed" | "blocked"> = {
    moveUp: "allowed", moveDown: "allowed", moveLeft: "allowed", moveRight: "allowed", extendLeft: "allowed", extendRight: "allowed",
    home: "allowed", end: "allowed", pageUp: "allowed", pageDown: "allowed", extendUp: "allowed", extendDown: "allowed",
    extendHome: "allowed", extendEnd: "allowed", extendPageUp: "allowed", extendPageDown: "allowed",
    toggleSelection: "allowed", selectByPattern: "allowed", deselectByPattern: "allowed", invertSelection: "allowed", selectAll: "allowed", escape: "allowed",
    open: "allowed", goUp: "allowed", view: "allowed", edit: "allowed", quickView: "allowed", widePane: "allowed", compareFiles: "allowed",
    newTab: "allowed", closeTab: "allowed", nextTab: "allowed", prevTab: "allowed", switchPane: "allowed", swapPanes: "allowed",
    refresh: "allowed", search: "allowed", toggleHidden: "allowed", terminal: "allowed",
    toggleSidebar: "allowed", toggleSidebarIcons: "allowed", focusSidebar: "allowed",
    clipboardCopy: "allowed", clipboardCut: "allowed", clipboardPaste: "blocked",
    goBack: "blocked", goForward: "blocked", reviewCopy: "allowed", reviewMove: "allowed", copy: "allowed", move: "allowed",
    rename: "allowed", multiRename: "blocked", sortRules: "blocked", pack: "blocked", compareDirs: "blocked",
    makeDir: "blocked", makeFile: "blocked", trash: "allowed", deletePermanent: "allowed", pathInput: "blocked", undo: "blocked",
  };
  const blocked = (Object.keys(ALL) as (keyof typeof ALL)[]).filter(c => ALL[c] === "blocked");
  /** Nichts geschah: kein API-Aufruf außer den von selbst laufenden, kein Dialog, kein Vergleich, dafür der Grund. */
  function expectRefused(app: App, calls: string[], what: string, reason: string | RegExp = REASON) {
    expect(calls.filter(c => !BACKGROUND.includes(c)), what).toEqual([]);
    expect(state(app).dialog, what).toBeNull();
    expect(state(app).compare, what).toBeNull();
    expect(state(app).drag, what).toBeNull();
    const last = state(app).toasts.at(-1)?.text ?? "";
    expect(last, what).toMatch(reason);
  }
  const clearToasts = (app: App) => act(() => { for (const t of state(app).toasts) app.runtime.controller.removeToast(t.id); });

  test("die Erlaubnisliste entspricht der Einordnung", () => {
    expect([...SEARCH_COMMANDS].filter(c => !c.startsWith("bookmark")).sort()).toEqual((Object.keys(ALL) as (keyof typeof ALL)[]).filter(c => ALL[c] === "allowed").sort());
  });

  test("jeder andere Befehl wird abgelehnt und nennt den Grund", async () => {
    const { calls, wrap } = recorder();
    const app = await results("notizen*", "", { wrap });
    await app.user.click(app.row(0, "notizen.txt"));
    for (const command of blocked) {
      clearToasts(app); calls.length = 0;
      await act(async () => { app.runtime.controller.command(command); });
      expectRefused(app, calls, command);
      expect(state(app).pathEditing).toBeNull();
    }
  });

  test("Tasten: F7, Strg+M, Strg+Z, Strg+D und Miniaturen", async () => {
    const { calls, wrap } = recorder();
    const app = await results("notizen*", "", { wrap });
    await app.user.click(app.row(0, "notizen.txt"));
    for (const keys of ["{F7}", "{Shift>}{F7}{/Shift}", "{Control>}m{/Control}", "{Control>}z{/Control}", "{Control>}d{/Control}", "{Control>}l{/Control}", "{Control>}{Shift>}p{/Shift}{/Control}", "{Control>}{Shift>}[Digit2]{/Shift}{/Control}"]) {
      clearToasts(app); calls.length = 0;
      await app.user.keyboard(keys);
      expectRefused(app, calls, keys);
    }
    expect(state(app).settings.bookmarks).toEqual([]);
    expect(state(app).view[0].mode).toBe("details");
  });

  test("direkt aufrufbare Funktionen prüfen selbst", async () => {
    const { calls, wrap } = recorder();
    const app = await results("notizen*;*.tar.gz", "", { wrap });
    const c = app.runtime.controller;
    const archive = visibleEntries(state(app), 0).findIndex(e => e.name.endsWith(".tar.gz"));
    act(() => c.clickRow(0, archive, { ctrl: false, shift: false }));
    const direct: Record<string, () => unknown> = {
      multiRename: () => c.openMultiRename(0), pack: () => c.openPack(0), duplicate: () => c.duplicate(0),
      extract: () => c.extractArchiveFile(0), extractHere: () => c.extractArchiveFile(0, true),
      pin: () => c.togglePin(0), usage: () => c.openTool("usage"), thumbs: () => c.setViewMode(0, "thumbs"), size: () => c.setThumbSize(0, "l"), step: () => c.stepThumbSize(0, 1),
      lock: () => c.toggleTabLock(0, 1),
    };
    for (const [name, run] of Object.entries(direct)) {
      clearToasts(app); calls.length = 0;
      await act(async () => { await run(); });
      expectRefused(app, calls, name);
    }
    expect(c.canMultiRename(0)).toBe(false);
    expect(c.canPack(0)).toBe(false);
    expect(c.canSort(0)).toBe(false);
    act(() => c.openSort(0));
    expect(state(app).dialog).toBeNull();
    expect(c.bookmarkTarget(0)).toBeNull();
  });

  test("Ziehen bietet nur einen Platzhalter an, Umschalt verschiebt", async () => {
    const { calls, wrap } = recorder();
    const app = await results("notizen*", "", { wrap });
    const row = app.row(0, "notizen.txt");
    expect(row).toHaveAttribute("draggable", "true");
    calls.length = 0;
    const c = app.runtime.controller;
    const transfer = { setData: vi.fn(), effectAllowed: "" };
    fireEvent.dragStart(row, { dataTransfer: transfer });
    expect(transfer.effectAllowed).toBe("copyMove");
    expect(transfer.setData.mock.calls).toEqual([["application/x-dualfile-search", "internal"], ["text/uri-list", "dualfile-drag:out"]]);
    act(() => c.dropOnPlace("home"));
    expect(state(app)).toMatchObject({ drag: null, dialog: null });
    expect(calls).toContain("dragOutSet");
    vi.spyOn(app.base, "dragShift").mockReturnValue(true);
    fireEvent.dragStart(row, { dataTransfer: transfer });
    fireEvent(app.pane(1), new MouseEvent("dragover", { bubbles: true, shiftKey: true }));
    expect(state(app).drag?.mode).toBe("move");
    await act(async () => { fireEvent(app.pane(1), new MouseEvent("drop", { bubbles: true, shiftKey: true })); });
    expect(state(app).dialog).toMatchObject({ kind: "transfer", plan: { kind: "move", sources: [DOCS + "/notizen.txt"] } });
  });

  test("das Suchergebnis ist nie Ziel: F5/F6, Ablegen von innen und außen, Packen", async () => {
    const { calls, wrap } = recorder();
    const app = await results("Dokumente;notizen*", "", { wrap });
    const c = app.runtime.controller;
    act(() => c.clickRow(1, visibleEntries(state(app), 1).findIndex(e => e.kind === "file"), { ctrl: false, shift: false }));
    const folder = visibleEntries(state(app), 0).findIndex(e => e.kind === "dir");
    const tries: Record<string, () => unknown> = {
      F5: () => c.command("copy"), F6: () => c.command("move"), review: () => c.command("reviewCopy"), pack: () => c.command("pack"),
      drop: () => { c.dragStart(1, 1); c.drop(0); }, external: () => c.dropPaths([`${DOWNLOADS}/x`], tabPath(app)),
    };
    for (const [name, run] of Object.entries(tries)) {
      clearToasts(app); calls.length = 0;
      await act(async () => { await run(); });
      expect(calls.filter(x => !BACKGROUND.includes(x)), name).toEqual([]);
      expect(state(app).dialog, name).toBeNull();
      expect(state(app).toasts.at(-1)?.text, name).toBe(NO_TARGET);
    }
    act(() => { c.dragStart(1, 1); });
    expect(c.dragOverFolder(0, folder, false, 0, 0)).toBe(false);
    expect(c.dropOnFolder(0, folder)).toBe(false);
    act(() => c.dragEnd());
    clearToasts(app); calls.length = 0;
    act(() => c.command("compareDirs"));
    expectRefused(app, calls, "compareDirs", REASON);
    for (const name of [/F5/, /F6/]) expect(screen.getByRole("button", { name })).toBeDisabled();
  });

  test("F-Leiste: Ansehen, Bearbeiten und Kopieren sind frei", async () => {
    const app = await results("notizen*");
    const bar = screen.getByRole("toolbar", { name: "Funktionstasten" });
    const free = within(bar).getAllByRole("button").filter(b => !(b as HTMLButtonElement).disabled).map(b => b.querySelector("kbd")!.textContent);
    expect(free).toEqual(["F2", "F3", "F4", "F5", "F6", "F8", "⇧F8"]);
    expect(app.names(0)).toEqual(["notizen.txt"]);
  });

  test("Kontextmenü: erlaubte Einträge frei, der Rest gesperrt mit Grund", async () => {
    const app = await results("notizen*;*.tar.gz");
    for (const name of ["notizen.txt", app.names(0).find(n => n.endsWith(".tar.gz"))!]) {
      fireEvent.contextMenu(app.row(0, name));
      const items = within(screen.getByRole("menu")).getAllByRole("menuitem");
      const free = items.filter(i => !(i as HTMLButtonElement).disabled).map(i => i.getAttribute("aria-label"));
      // „Dateien vergleichen“ erscheint nur, wenn drüben auch eine Datei gewählt ist.
      expect(free.filter(l => l !== "Dateien vergleichen …")).toEqual(["Öffnen", "Im Ordner zeigen", "Ansehen", "Bearbeiten", "Kopieren", "Ausschneiden", "Kopieren nach …", "Verschieben", "Umbenennen", "Pfad kopieren", "Eigenschaften", "In den Papierkorb", "Endgültig löschen"]);
      for (const item of items.filter(i => (i as HTMLButtonElement).disabled)) expect(item).toHaveTextContent(REASON);
      await app.user.keyboard("{Escape}");
    }
    fireEvent.contextMenu(within(app.pane(0)).getByRole("grid"));
    expect(screen.getAllByRole("menuitem").filter(i => !(i as HTMLButtonElement).disabled).map(i => i.getAttribute("aria-label"))).toEqual(["Alles auswählen", "Erneut suchen", "Suche ändern"]);
  });

  test("Befehlspalette: jeder freigegebene Eintrag ist erlaubt oder berührt keine Treffer", async () => {
    const app = await results("notizen*");
    await app.user.click(app.row(0, "notizen.txt"));
    const commands = createCommands(state(app), app.runtime.controller, app.runtime.controller.tr, () => {});
    const free = commands.filter(c => c.enabled(state(app)) && c.group === "actions").map(c => c.id).filter(id => !id.startsWith("theme:"));
    expect(free.sort()).toEqual(["move", "rename", "trash", "deletePermanent", "copy", "closeTab", "connections", "customizeToolbar", "edit", "focusSidebar", "goUp", "history", "import", "new", "newTab", "open", "quickView", "search", "selectAll", "settings", "swapPanes", "system", "terminal", "toggleHidden", "toggleSidebar", "toggleSidebarIcons", "view", "view:clear", "whatsNew", "widePane"].sort());
    expect(commands.find(c => c.group === "tabs" && c.title.includes("Suche: notizen*"))).toBeDefined();
    await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
    expect(screen.getByRole("menuitem", { name: /Speicherbelegung/ }).outerHTML).toContain(REASON);
  });

  test("nach dem Wechsel in ein normales Fenster geht alles wieder", async () => {
    const app = await results("notizen*");
    await app.user.click(within(app.pane(0)).getByRole("tab", { name: "demo" }));
    await waitFor(() => expect(app.names(0)).toContain("Dokumente"));
    await app.user.click(app.row(0, "Dokumente"));
    await app.user.keyboard("{F5}");
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });
});

describe("Kopieren aus Suchergebnissen", () => {
  test.each(["never", "conflicts", "always"] as const)("gleiche Zielnamen erfordern Prüfung bei %s", async transferReview => {
    const { wrap, calls } = recorder();
    const app = await setupApp({ left: HOME, right: DOWNLOADS, settings: { transferReview }, wrap });
    await app.base.makeFile(HOME, "notizen.txt");
    await startSearch(app, "notizen.txt");
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toHaveLength(2));
    await app.user.keyboard("{Control>}a{/Control}{F5}");
    if (transferReview !== "always") {
      const dialog = await screen.findByRole("dialog");
      for (const dir of [HOME, DOCS]) expect(dialog).toHaveTextContent(dir + "/notizen.txt");
      await app.user.keyboard("{Enter}");
    }
    await waitFor(() => expect(state(app).dialog).toMatchObject({ review: { rows: [
      { conflict: "duplicateTarget" }, { conflict: "duplicateTarget" },
    ] } }));
    expect(calls).toContain("planTransfer");
    expect(calls.filter(c => ["duplicate", "copy", "move", "runTransfer"].includes(c))).toEqual([]);
  });

  test("nur der markierte gleichnamige Treffer wird bei Nie über den Plan kopiert", async () => {
    const { wrap, calls, args } = recorder();
    const app = await setupApp({ left: HOME, right: DOWNLOADS, settings: { transferReview: "never" }, wrap });
    await app.base.makeFile(HOME, "notizen.txt");
    await startSearch(app, "notizen.txt");
    await app.runJobs();
    await waitFor(() => expect(app.names(0)).toHaveLength(2));
    const index = visibleEntries(state(app), 0).findIndex(e => e.name === DOCS + "/notizen.txt");
    act(() => app.runtime.controller.clickRow(0, index, { ctrl: false, shift: false }));
    await app.user.keyboard("{F5}{Enter}");
    await app.runJobs();
    expect(args[calls.indexOf("planTransfer")]?.[0]).toEqual([DOCS + "/notizen.txt"]);
    expect(calls).toContain("runTransfer");
    expect(calls).not.toContain("copy");
    expect(app.names(1)).toContain("notizen.txt");
  });

  test.each([true, false])("Ersetzung vor dem Dialog oder bei offenem Dialog (vorher %s)", async before => {
    const { wrap, calls } = recorder();
    const app = await results("notizen.txt", "", { wrap });
    await app.user.click(app.row(0, "notizen.txt"));
    if (!before) await app.user.keyboard("{F5}");
    await app.base.rename(DOCS + "/notizen.txt", "alt.txt");
    await app.base.makeFile(DOCS, "notizen.txt");
    await app.user.keyboard(before ? "{F5}" : "{Enter}");
    expect(state(app).dialog).toBeNull();
    expect(calls).not.toContain("runTransfer");
    expect(calls).not.toContain("copy");
    expect(app.names(1)).not.toContain("notizen.txt");
  });
});

test("Umschalt+F5 und F5 zeigen samePath statt einer automatischen Kopie", async () => {
  const { calls, wrap } = recorder();
  const app = await results("notizen.txt", "", { right: DOCS, settings: { transferReview: "never" }, wrap });
  await app.user.click(app.row(0, "notizen.txt"));
  await app.user.keyboard("{Shift>}{F5}{/Shift}");
  const same = () => expect(state(app).dialog).toMatchObject({ review: { rows: [{ conflict: "samePath" }] } });
  await waitFor(same);
  act(() => app.runtime.controller.closeDialog());
  await app.user.keyboard("{F5}{Enter}");
  await waitFor(same);
  expect(calls).not.toContain("duplicate");
});

test.each(["F5", "F6", "c", "x"])("Nie: Ausschlussregeln gelten auch für %s", async key => {
  const { calls, wrap } = recorder();
  const app = await results("notizen.txt", "", { wrap, settings: { transferReview: "never", exclusions: {
    useGitignore: false, builtin: [], rules: [{ id: "test", enabled: true, note: "", scope: "everywhere",
      kind: { glob: { target: "folders", pattern: "Dokumente", ignoreCase: false } } }],
  } } });
  await app.user.click(app.row(0, "notizen.txt"));
  await app.user.keyboard(key.startsWith("F") ? `{${key}}{Enter}` : `{Control>}${key}{/Control}{Tab}{Control>}v{/Control}{Enter}`);
  await waitFor(() => expect(state(app).dialog).toMatchObject({ review: { rows: [{ conflict: "excluded" }] } }));
  expect(calls.filter(c => ["duplicate", "copy", "move", "runTransfer"].includes(c))).toEqual([]);
});

test("F5 entpackt Archivtreffer mit Kennung, gemischte Orte bleiben gesperrt", async () => {
  const { calls, wrap, args } = recorder();
  const app = await setupApp({ left: HOME, right: DOCS, wrap });
  await openKey(app);
  fireEvent.change(screen.getByLabelText("Dateiname"), { target: { value: "*" } });
  await app.user.click(screen.getByLabelText("In Archiven suchen"));
  await app.user.click(screen.getByRole("button", { name: "Suche starten" }));
  await app.runJobs();
  await waitFor(() => expect(app.names(0).length).toBeGreaterThan(5));
  const entries = visibleEntries(state(app), 0);
  const index = entries.findIndex(e => e.name.endsWith("!/README.md"));
  expect(index).toBeGreaterThan(-1);
  const local = entries.findIndex(e => e.name.endsWith("/notizen.txt"));
  const c = app.runtime.controller;
  act(() => { c.clickRow(0, index, { ctrl: false, shift: false }); c.clickRow(0, local, { ctrl: true, shift: false }); });
  expect(screen.getByRole("button", { name: /F5/ })).toBeDisabled();
  await app.user.keyboard("{F5}");
  expect(state(app).dialog).toBeNull();
  act(() => c.clickRow(0, index, { ctrl: false, shift: false }));
  for (const command of ["rename", "trash", "deletePermanent", "move", "reviewMove"] as const) {
    await act(async () => { c.command(command); });
    expect(state(app).dialog).toBeNull();
  }
  act(() => { expect(c.dragStart(0, index)).toEqual([]); c.dragEnd(); });
  expect(args.filter((_, i) => calls[i] === "dragOutSet").every(a => !(a[0] as string[]).length)).toBe(true);
  await app.user.keyboard("{F5}");
  expect(await screen.findByRole("dialog")).toHaveAccessibleName("Entpacken");
  await app.user.keyboard("{Enter}");
  await app.runJobs();
  expect(args[calls.indexOf("copy")]).toEqual([[entries[index]!.name], DOCS, undefined, { root: HOME, identities: [entries[index]!.hit!.identity] }]);
  expect(calls).not.toContain("planTransfer");
  expect(app.names(1)).toContain("README.md");
});

test("Kopierdialog zeigt den ganzen Ordner und die einzelne Datei mit Pfad", async () => {
  const app = await results("Dokumente;*.txt", "", { right: HOME + "/Bilder" });
  await app.user.keyboard("{Control>}a{/Control}{F5}");
  const dialog = await screen.findByRole("dialog");
  expect(dialog).toHaveTextContent(DOCS);
  expect(dialog).toHaveTextContent(DOWNLOADS + "/Datei1.txt");
  expect(dialog).not.toHaveTextContent(DOCS + "/notizen.txt");
  const plan = state(app).dialog;
  expect(plan?.kind === "transfer" && plan.plan.sources).toContain(DOCS);
});

describe("Lokale Treffer ändern", () => {
  for (const [command, key] of [["rename", "{F2}"], ["move", "{F6}"], ["reviewMove", "{Shift>}{F6}{/Shift}"], ["trash", "{F8}"], ["deletePermanent", "{Shift>}{F8}{/Shift}"]] as const) {
    test.each([true, false])(`${command}: Ersetzung vor dem Dialog (%s) oder beim Bestätigen`, async before => {
      const app = await results("notizen.txt", "", { right: DOWNLOADS, settings: { transferReview: "never" } });
      const c = app.runtime.controller;
      const path = DOCS + "/notizen.txt";
      await app.user.click(app.row(0, "notizen.txt"));
      if (!before) {
        await app.user.keyboard(key);
        expect(state(app).dialog).not.toBeNull();
      }
      await act(async () => {
        await app.base.rename(path, "alt.txt");
        await app.base.makeFile(DOCS, "notizen.txt");
      });
      if (before) {
        await app.user.keyboard(key);
        expect(state(app).dialog).toBeNull();
      } else {
        const d = state(app).dialog!;
        await act(async () => {
          if (d.kind === "rename") await c.submitRename("weg.txt");
          else if (d.kind === "delete") await c.confirmDelete(d.model.token);
          else if (d.kind === "trashConfirm") await c.confirmTrash();
          else if (d.kind === "transfer" && d.review) await c.runReviewedTransfer(d.plan, d.review.token, [0]);
          else if (d.kind === "transfer") await c.confirmTransfer(d.plan, DOWNLOADS);
          else throw new Error(d.kind);
        });
      }
      await app.runJobs();
      expect((await app.base.list(DOCS)).entries).toContainEqual(expect.objectContaining({ name: "notizen.txt", size: 0 }));
      expect(app.names(1)).not.toContain("notizen.txt");
      await waitFor(() => expect(visibleEntries(state(app), 0)[0]?.hit?.changed).toBe(true));
    });
  }

  test("Umbenennen übernimmt neue Pfade und Kennungen für den Ordner und seine Treffer", async () => {
    const app = await results("Dokumente;notizen.txt");
    await app.user.click(app.row(0, "Dokumente"));
    await app.user.keyboard("{F2}");
    expect(state(app).dialog).toMatchObject({ kind: "rename", dir: HOME, name: "Dokumente" });
    await act(async () => { expect(await app.runtime.controller.submitRename("Neu")).toBeNull(); });
    const entries = visibleEntries(state(app), 0);
    expect(entries.map(e => e.name).sort()).toEqual([HOME + "/Neu", HOME + "/Neu/notizen.txt"]);
    await app.base.checkSearchSources(entries.map(e => e.name), { root: HOME, identities: entries.map(e => e.hit!.identity) });
  });

  test("Verschieben entfernt Treffer im Ordner, Rückgängig lädt sie wieder", async () => {
    const app = await results("Dokumente;notizen.txt", "", { right: DOWNLOADS, settings: { transferReview: "never" } });
    await app.user.click(app.row(0, "Dokumente"));
    await app.user.keyboard("{F6}{Enter}");
    await app.runJobs();
    await waitFor(() => expect(visibleEntries(state(app), 0)).toHaveLength(0));
    act(() => { void app.runtime.controller.undo(); });
    await app.runJobs();
    await waitFor(() => expect(visibleEntries(state(app), 0).some(e => e.name === DOCS + "/notizen.txt")).toBe(true));
    expect(visibleEntries(state(app), 0).some(e => e.hit?.changed)).toBe(false);
  });

  test("Umbenennen aktualisiert den direkten Elternordner ohne Änderungsmarke", async () => {
    const app = await results("Dokumente;notizen.txt", "", { wrap: api => ({
      ...api, refreshSearchHits: async hits => {
        const updates = await api.refreshSearchHits(hits);
        return updates.map((update, i) => hits[i]![0] === DOCS
          ? { identity: "new-parent", kind: "dir" as const, size: 0, modified: 123 } : update);
      },
    }) });
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.keyboard("{F2}");
    await act(async () => { expect(await app.runtime.controller.submitRename("neu.txt")).toBeNull(); });
    const parent = visibleEntries(state(app), 0).find(e => e.name === DOCS)!;
    expect(parent.hit!.identity).toBe("new-parent");
    expect(parent.hit!.changed).toBeFalsy();
  });

  test("Papierkorb-Ausfall behält beide gleichnamigen Quellen und die ursprünglichen Kennungen", async () => {
    const trash = vi.fn(async () => { throw new CoreError("offline", "io"); });
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api, trash }) });
    await app.base.makeFile(HOME, "notizen.txt");
    await startSearch(app, "notizen.txt");
    await app.runJobs();
    await app.user.keyboard("{Control>}a{/Control}{F8}");
    const paths = [HOME + "/notizen.txt", DOCS + "/notizen.txt"];
    await act(async () => { await app.runtime.controller.confirmTrash(); });
    expect(state(app).dialog).toMatchObject({ kind: "delete", reason: "trashFailed" });
    expect(screen.getAllByRole("listitem").map(e => e.textContent)).toEqual(expect.arrayContaining(paths));
    expect(trash).toHaveBeenCalledWith(expect.arrayContaining(paths), expect.objectContaining({ root: HOME }));
    const d = state(app).dialog!;
    if (d.kind !== "delete") throw new Error();
    await act(async () => {
      await app.base.rename(paths[1]!, "alt.txt");
      await app.base.makeFile(DOCS, "notizen.txt");
      await app.runtime.controller.confirmDelete(d.model.token);
    });
    expect((await app.base.list(DOCS)).entries.some(e => e.name === "notizen.txt")).toBe(true);
  });

  test("Löschdialog listet den Ordner und die weitere Quelle unabhängig vom Inhalt", async () => {
    const app = await results("Dokumente;Downloads");
    await app.user.keyboard("{Control>}a{/Control}{Shift>}{F8}{/Shift}");
    const dialog = screen.getByRole("alertdialog");
    expect(within(dialog).getAllByRole("listitem").map(e => e.textContent).sort()).toEqual([DOCS, DOWNLOADS].sort());
  });
});

test.each(["cancelled", "failed"] as const)("Papierkorb %s aktualisiert nur betroffene Treffer, auch unter Ordnern", async outcome => {
  const submit = vi.fn(async () => 999);
  const app = await setupApp({ left: HOME, wrap: api => ({ ...api, trash: submit }) });
  await app.base.makeFile(HOME, "Dokumente2");
  await app.base.makeFile(HOME, "rest");
  await startSearch(app, "Dokumente*;notizen.txt;rest");
  await app.runJobs();
  const c = app.runtime.controller;
  const choose = (path: string) => c.clickRow(0, visibleEntries(state(app), 0).findIndex(e => e.name === path), { ctrl: true, shift: false });
  act(() => { choose(DOCS); choose(DOCS + "/notizen.txt"); choose(HOME + "/rest"); });
  await act(() => c.trashSelection());
  act(() => { void c.confirmTrash(); });
  expect(submit).toHaveBeenCalledWith([DOCS, HOME + "/rest"], expect.objectContaining({ root: HOME }));
  await act(async () => {
    await app.base.trash([DOCS]);
    for (const name of ["rest", "Dokumente2"]) {
      await app.base.rename(HOME + "/" + name, name + ".old");
      await app.base.makeFile(HOME, name);
    }
    app.runtime.store.dispatch({ type: "job", event: { type: "job", status: {
      id: 999, name: "Papierkorb", state: outcome, queuePosition: null, etaSeconds: null, lane: null, bytesDone: 0, bytesTotal: 0, filesDone: 1, bytesPerSecond: 0,
      failed: outcome === "failed" ? [{ path: HOME + "/rest", message: "Fehler" }] : [], skipped: [], warnings: [],
    } } });
  });
  const entries = visibleEntries(state(app), 0);
  expect(entries.map(e => [e.name, !!e.hit?.changed])).toEqual([[HOME + "/Dokumente2", false], [HOME + "/rest", true]]);
  expect(state(app).dialog).toBeNull();
});

test.each(["rename", "move", "trash", "deletePermanent", "drag"] as const)("Nur der markierte gleichnamige Treffer geht an %s", async action => {
  const { calls, args, wrap } = recorder();
  const app = await setupApp({ left: HOME, right: DOWNLOADS, wrap, settings: { transferReview: "never" } });
  await app.base.makeFile(HOME, "notizen.txt");
  await startSearch(app, "notizen.txt");
  await app.runJobs();
  const c = app.runtime.controller;
  const path = DOCS + "/notizen.txt";
  const index = visibleEntries(state(app), 0).findIndex(e => e.name === path);
  const search = { root: HOME, identities: [visibleEntries(state(app), 0)[index]!.hit!.identity] };
  act(() => c.clickRow(0, index, { ctrl: true, shift: false }));
  if (action === "drag") {
    act(() => { c.dragStart(0, index); c.dragEnd(); });
    expect(args[calls.indexOf("dragOutSet")]).toEqual([[path], search]);
    return;
  }
  await act(async () => { c.command(action); });
  const d = state(app).dialog!;
  await act(async () => {
    if (d.kind === "rename") await c.submitRename("neu.txt");
    else if (d.kind === "delete") await c.confirmDelete(d.model.token);
    else if (d.kind === "trashConfirm") await c.confirmTrash();
    else if (d.kind === "transfer") await c.confirmTransfer(d.plan, DOWNLOADS);
    else throw new Error(d.kind);
  });
  await app.runJobs();
  const method = { rename: "rename", move: "planTransfer", trash: "trash", deletePermanent: "planDelete" }[action];
  expect(args[calls.indexOf(method)]).toEqual(action === "rename" ? [path, "neu.txt", search] : action === "move" ? [[path], DOWNLOADS, true, search] : [[path], search]);
  expect(calls).not.toContain("move");
  expect(visibleEntries(state(app), 0).map(e => e.name)).toEqual(action === "rename" ? [HOME + "/notizen.txt", DOCS + "/neu.txt"] : [HOME + "/notizen.txt"]);
});

test("Eine verspätete Suchseite bringt keinen inzwischen gelöschten Treffer zurück", async () => {
  let release = () => {};
  const gate = new Promise<void>(resolve => { release = resolve; });
  let hold = false;
  const app = await results("notizen.txt", "", { wrap: api => ({ ...api, searchPage: async (...args) => {
    const page = await api.searchPage(...args);
    if (hold) await gate;
    return page;
  } }) });
  hold = true;
  await app.user.keyboard("{Control>}r{/Control}");
  await app.runJobs();
  expect(state(app).searches[tabPath(app)]?.phase).toBe("running");
  await app.user.keyboard("{F8}{Enter}");
  await waitFor(() => expect(visibleEntries(state(app), 0)).toHaveLength(0));
  await act(async () => { release(); await gate; });
  await waitFor(() => expect(state(app).searches[tabPath(app)]).toMatchObject({ phase: "done", entries: [] }));
});

test("Normales Löschen zeigt nur Plannamen, die Suche höchstens fünf Pfade", async () => {
  const app = await setupApp({ left: HOME });
  await app.user.click(app.row(0, "Dokumente"));
  await app.user.keyboard("{Shift>}{F8}{/Shift}");
  expect(app.alertDialog()).not.toHaveTextContent(HOME);
  await app.user.keyboard("{Escape}");
  for (let i = 0; i < 7; i++) await app.base.makeFile(HOME, "hit" + i);
  await startSearch(app, "hit*");
  await app.runJobs();
  await app.user.keyboard("{Control>}a{/Control}{Shift>}{F8}{/Shift}");
  const items = within(app.alertDialog()).getAllByRole("listitem");
  expect(items.filter(li => li.textContent?.startsWith(HOME))).toHaveLength(5);
  expect(items.at(-1)).toHaveTextContent("2");
});

test.each([
  ["pending", "wird noch geprüft"], ["excluded", "Ausschlussregel"], ["io", "konnte nicht geprüft werden"],
])("Drag nach außen meldet %s, interner Drop bleibt still", async (kind, message) => {
  const app = await results("Dokumente", "", { wrap: api => ({
    ...api, dragOutSet: async paths => {
      if (!paths.length) return;
      if (kind === "pending") return new Promise<void>(() => {});
      throw new CoreError("check", kind);
    },
  }) });
  const c = app.runtime.controller;
  await act(async () => { c.dragStart(0, 0); });
  expect(state(app).toasts.some(t => t.text.includes(message))).toBe(false);
  act(() => c.drop(1));
  expect(state(app).toasts.some(t => t.text.includes(message))).toBe(false);
  act(() => c.closeDialog());
  await act(async () => { c.dragStart(0, 0); });
  act(() => c.dragEnd());
  await waitFor(() => expect(state(app).toasts.at(-1)?.text).toContain(message), { timeout: 2000 });
});

describe("Datei-Zwischenablage", () => {
  test("Strg+C/V im Quellordner prüft die Kennung vor dem Duplizieren", async () => {
    const { wrap, calls, args } = recorder();
    const app = await setupApp({ left: DOCS, wrap });
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.keyboard("{Control>}cv{/Control}");
    expect(calls.indexOf("checkSearchSources")).toBeGreaterThan(-1);
    expect(calls.indexOf("duplicate")).toBeGreaterThan(calls.indexOf("checkSearchSources"));
    expect(args[calls.indexOf("duplicate")]).toEqual([[DOCS + "/notizen.txt"]]);
    await app.runJobs();
    await app.base.rename(DOCS + "/notizen.txt", "alt.txt");
    await app.user.keyboard("{Control>}v{/Control}");
    expect(calls.filter(c => c === "duplicate")).toHaveLength(1);
  });

  test.each(["c", "x"])("fehlgeschlagenes Strg+%s leert die Zwischenablage", async key => {
    const app = await setupApp({ left: DOCS, wrap: api => ({ ...api,
      clipboardIdentities: vi.fn(api.clipboardIdentities).mockImplementationOnce(api.clipboardIdentities)
        .mockRejectedValueOnce(new CoreError("Fehler", "invalidInput")),
    }) });
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.keyboard("{Control>}c{/Control}");
    await app.user.click(app.row(0, "Änderungen.txt"));
    await app.user.keyboard(`{Control>}${key}{/Control}`);
    expect(screen.getByText(/Die Eingabe ist ungültig/)).toBeInTheDocument();
    expect(app.runtime.controller.hasClipboard()).toBe(false);
    await app.user.keyboard("{Tab}{Control>}v{/Control}");
    expect(state(app).dialog).toBeNull();
  });

  test("mehr als 20.000 Einträge melden die Grenze vor dem IPC-Aufruf", async () => {
    const { wrap, calls } = recorder();
    const app = await setupApp({ left: DOCS, wrap });
    const file = visibleEntries(state(app), 0).find(e => e.name === "notizen.txt")!;
    const entries = Array.from({ length: 20_001 }, (_, i) => ({ ...file, name: String(i) }));
    act(() => {
      app.runtime.store.dispatch({ type: "listing", w: 0, path: DOCS, entries });
      app.runtime.controller.command("selectAll");
      app.runtime.controller.command("clipboardCopy");
    });
    expect(screen.getByText(/höchstens 20.000 Einträge/)).toBeInTheDocument();
    expect(calls).not.toContain("clipboardIdentities");
  });

  test("laufendes Verschieben sperrt erneutes Einfügen derselben Auswahl", async () => {
    const { wrap, calls } = recorder();
    const app = await setupApp({ left: DOCS, wrap });
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.keyboard("{Control>}x{/Control}{Tab}{Control>}v{/Control}{Enter}");
    expect(calls).toContain("runTransfer");
    await app.user.keyboard("{Control>}v{/Control}");
    expect(state(app).dialog).toBeNull();
    expect(calls.filter(c => c === "checkSearchSources")).toHaveLength(1);
    await app.runJobs();
  });

  test("geänderte Reste sperren unveränderte Dateien nicht und erhalten keine neue Kennung", async () => {
    const { wrap, calls } = recorder();
    const app = await setupApp({ left: DOCS, wrap, settings: { transferReview: "always" } });
    await app.user.keyboard("{Control>}ax{/Control}{Tab}{Control>}v{/Control}");
    const first = state(app).dialog;
    if (first?.kind !== "transfer" || !first.review) throw Error("Plan fehlt");
    expect(first.plan.sources.length).toBeGreaterThan(2);
    await act(async () => {
      await app.runtime.controller.runReviewedTransfer(first.plan, first.review!.token, [0]);
      app.runtime.controller.closeDialog();
    });
    await app.runJobs();
    vi.spyOn(app.api, "checkSearchSources").mockRejectedValueOnce(new CoreError("temporär", "io"));
    await app.user.keyboard("{Control>}v{/Control}");
    expect(state(app).dialog).toBeNull();
    expect(app.runtime.controller.hasClipboard()).toBe(true);
    await app.base.rename(first.plan.sources[1]!, "alt.txt");
    await app.base.makeFile(DOCS, first.plan.sourceNames[1]!);
    await app.user.keyboard("{Control>}v{/Control}");
    expect(state(app).dialog).toMatchObject({ plan: { sources: first.plan.sources.slice(2),
      search: { identities: first.plan.search!.identities.slice(2) } } });
    expect(calls.filter(c => c === "clipboardIdentities")).toHaveLength(1);
    expect(screen.getByText("Die Quelle hat sich geändert")).toBeInTheDocument();
  });

  test.each(["aaa.txt", "zzz.txt"])("neuer Suchtreffer %s unterbricht die rechte Maustaste nicht", async name => {
    const app = await results("notizen.txt", "", { settings: { rightButton: "mark" } });
    const row = app.row(0, "notizen.txt");
    const hit = visibleEntries(state(app), 0)[0]!;
    fireEvent.mouseDown(row, { button: 2, buttons: 2 });
    act(() => app.runtime.store.dispatch({ type: "listing", w: 0, path: tabPath(app),
      entries: [hit, { ...hit, name: DOCS + "/" + name }] }));
    fireEvent.mouseUp(row, { button: 2 });
    expect(app.selected(0)).toEqual(["notizen.txt"]);
  });

  test("rechte Taste markiert Treffer und Kopieren behält die Suchwurzel nach dem Schließen", async () => {
    const { wrap, calls, args } = recorder();
    const app = await results("notizen.txt", "", { wrap, settings: { rightButton: "mark", transferReview: "never" } });
    const row = app.row(0, "notizen.txt");
    fireEvent.mouseDown(row, { button: 2, buttons: 2 });
    fireEvent.contextMenu(row, { button: 2 });
    fireEvent.mouseUp(row, { button: 2 });
    expect(state(app).menu).toBeNull();
    expect(app.selected(0)).toEqual(["notizen.txt"]);
    const identity = visibleEntries(state(app), 0)[0]!.hit!.identity;
    await app.user.keyboard("{Control>}cvw{/Control}{Tab}{Control>}v{/Control}");
    expect(state(app).dialog).toMatchObject({ kind: "transfer", plan: { destination: DOWNLOADS } });
    await app.user.keyboard("{Enter}");
    await app.runJobs();
    expect(args[calls.indexOf("planTransfer")]).toEqual([[DOCS + "/notizen.txt"], DOWNLOADS, false, { root: HOME, identities: [identity] }]);
    expect(calls).toContain("runTransfer");
    expect(calls).not.toContain("copy");
    expect(app.names(1)).toContain("notizen.txt");
  });

  test.each([true, false])("Ersetzung vor dem Einfügen oder im Dialog (vorher %s)", async before => {
    const { wrap, calls } = recorder();
    const app = await setupApp({ left: DOCS, wrap, settings: { transferReview: "never" } });
    await app.user.click(app.row(0, "notizen.txt"));
    await app.user.keyboard("{Control>}x{/Control}{Tab}");
    if (!before) await app.user.keyboard("{Control>}v{/Control}");
    expect(!!state(app).dialog).toBe(!before);
    await app.base.rename(DOCS + "/notizen.txt", "alt.txt");
    await app.base.makeFile(DOCS, "notizen.txt");
    await app.user.keyboard(before ? "{Control>}v{/Control}" : "{Enter}");
    expect(state(app).dialog).toBeNull();
    expect(calls.filter(c => ["move", "runTransfer"].includes(c))).toEqual([]);
    expect(app.runtime.controller.hasClipboard()).toBe(true);
  });

  test("nach Teilerfolg bleiben nur nicht verschobene Dateien mit ihrer Kennung", async () => {
    const app = await setupApp({ left: DOCS, settings: { transferReview: "always" } });
    await app.user.keyboard("{Control>}ax{/Control}{Tab}{Control>}v{/Control}");
    const first = state(app).dialog;
    if (first?.kind !== "transfer" || !first.review) throw Error("Plan fehlt");
    expect(first.plan.sources.length).toBeGreaterThan(1);
    await act(async () => {
      await app.runtime.controller.runReviewedTransfer(first.plan, first.review!.token, [0]);
      app.runtime.controller.closeDialog();
    });
    await app.runJobs();
    await app.user.keyboard("{Control>}v{/Control}");
    const rest = state(app).dialog;
    if (rest?.kind !== "transfer" || !rest.review) throw Error("Rest fehlt");
    expect(rest.plan.sources).toEqual(first.plan.sources.slice(1));
    expect(rest.plan.search!.identities).toEqual(first.plan.search!.identities.slice(1));
    await act(async () => {
      await app.runtime.controller.runReviewedTransfer(rest.plan, rest.review!.token, rest.plan.sources.map((_, i) => i));
    });
    await app.runJobs();
    expect(app.runtime.controller.hasClipboard()).toBe(false);
  });

  test("beim Ausführen ersetzte Datei wird beim nächsten Einfügen verworfen", async () => {
    const { wrap, calls, args } = recorder();
    const app = await setupApp({ left: DOCS, settings: { transferReview: "never" }, wrap });
    await app.user.keyboard("{Control>}ax{/Control}{Tab}{Control>}v{/Control}{Enter}");
    expect(calls).toContain("runTransfer");
    await app.base.rename(DOCS + "/notizen.txt", "alt.txt");
    await app.base.makeFile(DOCS, "notizen.txt");
    await app.runJobs();
    expect(app.names(1)).not.toContain("notizen.txt");
    expect(app.names(1)).toContain("Änderungen.txt");
    await app.user.keyboard("{Control>}v{/Control}");
    expect(args[calls.lastIndexOf("checkSearchSources")]?.[0]).toEqual([DOCS + "/notizen.txt"]);
    expect(app.runtime.controller.hasClipboard()).toBe(false);
    expect(state(app).dialog).toBeNull();
  });

  test("Textauswahl, Eingaben, Schnellansicht und eigene Tasten haben Vorrang", async () => {
    const run = vi.fn(async () => {});
    const app = await setupApp({ left: DOCS, settings: { keybindings: { refresh: "Ctrl+X" },
      externalTools: [{ id: "tool", name: "Test", program: "test", args: [], shortcut: "Ctrl+C" }] },
      wrap: api => ({ ...api, externalToolRun: run }) });
    await app.user.click(app.row(0, "notizen.txt"));
    const press = (target: HTMLElement, key: string) => fireEvent.keyDown(target, { key, ctrlKey: true });
    const selection = window.getSelection()!;
    selection.selectAllChildren(app.row(0, "notizen.txt"));
    expect(press(document.body, "c")).toBe(true);
    expect(press(document.body, "x")).toBe(false);
    selection.removeAllRanges();
    expect(press(app.pane(0).querySelector("input")!, "v")).toBe(true);
    press(document.body, "c");
    await waitFor(() => expect(run).toHaveBeenCalledOnce());
    press(document.body, "x");
    act(() => app.runtime.controller.command("quickView"));
    expect(press(document.querySelector(".quick")!, "x")).toBe(false);
    expect(press(document.querySelector(".quick")!, "v")).toBe(true);
    expect(app.runtime.controller.hasClipboard()).toBe(false);
  });
});
