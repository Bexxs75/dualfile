import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { activeTabOf } from "./app/state";
import { DOCS, HOME, setupApp } from "./test-utils";

type App = Awaited<ReturnType<typeof setupApp>>;
const openKey = (app: App) => app.user.keyboard("{Control>}{Shift>}s{/Shift}{/Control}");
async function startSearch(app: App, name: string, text = "") {
  await openKey(app);
  const dialog = await screen.findByRole("dialog", { name: "Dateien suchen" });
  if (name) await app.user.type(within(dialog).getByLabelText("Dateiname"), name);
  if (text) await app.user.type(within(dialog).getByLabelText("Inhalt (optional)"), text);
  await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
  return dialog;
}
/** Belegte Plätze des Kerns: vier weitere Suchen gelingen nur, wenn keiner mehr belegt ist. */
async function expectAllSlotsFree(app: App) {
  const ids: number[] = [];
  for (let i = 0; i < 4; i++) ids.push(await app.base.searchStart(DOCS, { name: "*" }));
  await app.runJobs();
  for (const id of ids) await app.base.searchClose(id);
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

  test("Englisch", async () => {
    const app = await setupApp({ left: DOCS, language: "en" });
    await openKey(app);
    expect(screen.getByRole("dialog", { name: "Find files" })).toBeInTheDocument();
  });

  test("im Papierkorb gesperrt: Menü und Taste nennen denselben Grund", async () => {
    const app = await setupApp({ left: DOCS });
    act(() => app.runtime.controller.openTrash(0));
    await waitFor(() => expect(activeTabOf(app.runtime.store.getState(), 0).path).toBe("trash:"));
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
});

describe("Suchablauf", () => {
  test("Treffer mit Ordner, Größe und Datum; ein Klick zeigt die Datei in ihrem Ordner", async () => {
    const app = await setupApp({ left: HOME });
    const dialog = await startSearch(app, "notizen*");
    await app.runJobs();
    const row = (await within(dialog).findByRole("button", { name: "notizen.txt" })).closest("tr")!;
    expect(row).toHaveTextContent("./Dokumente");
    expect(within(row).getAllByRole("cell")).toHaveLength(4);
    await app.user.click(within(row).getByRole("button"));
    await waitFor(() => expect(activeTabOf(app.runtime.store.getState(), 0).path).toBe(DOCS));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(app.focused(0)).toBe("notizen.txt");
  });

  test("Schreibweise von Name und Inhalt getrennt; der Kern bekommt den Schalter für den ersten Treffer", async () => {
    const calls: unknown[] = [];
    const app = await setupApp({ left: DOCS, wrap: api => ({ ...api, searchStart: (root, options) => { calls.push(options); return api.searchStart(root, options); } }) });
    await openKey(app);
    const dialog = screen.getByRole("dialog");
    await app.user.type(within(dialog).getByLabelText("Dateiname"), "*.txt");
    await app.user.type(within(dialog).getByLabelText("Inhalt (optional)"), "Zeile");
    await app.user.click(within(dialog).getAllByLabelText("Groß-/Kleinschreibung beachten")[1]!);
    await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
    expect(calls).toEqual([expect.objectContaining({ name: "*.txt", nameCaseSensitive: false, text: "Zeile", textCaseSensitive: true, firstMatchOnly: true })]);
    await app.runJobs();
    expect(await within(dialog).findByRole("columnheader", { name: "Erster Treffer" })).toBeInTheDocument();
  });

  test("Abbrechen lässt den Dialog offen, zeigt Teiltreffer und den Grund", async () => {
    const app = await setupApp({ left: HOME });
    const dialog = await startSearch(app, "*");
    await act(async () => { await app.scheduler.step(); await app.scheduler.step(); });
    await app.user.click(within(dialog).getByRole("button", { name: "Suche abbrechen" }));
    await app.runJobs();
    expect(await within(dialog).findByText(/Suche abgebrochen/)).toBeInTheDocument();
    expect(within(dialog).getAllByRole("row").length).toBeGreaterThan(1);
    await expectAllSlotsFree(app);
  });

  test("Schließen gibt laufende Suchen frei: nach vieren startet die fünfte", async () => {
    const app = await setupApp({ left: HOME });
    for (let i = 0; i < 4; i++) {
      await startSearch(app, "*");
      await app.user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog")).toBeNull();
    }
    await app.runJobs();
    const dialog = await startSearch(app, "notizen*");
    await app.runJobs();
    expect(await within(dialog).findByRole("button", { name: "notizen.txt" })).toBeInTheDocument();
    await app.user.keyboard("{Escape}");
    await expectAllSlotsFree(app);
  });

  test("Schließen, bevor der Kern eine Nummer vergeben hat, bricht die Suche danach ab", async () => {
    let release = () => {};
    const gate = new Promise<void>(resolve => { release = resolve; });
    const cancelled: number[] = [];
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api,
      searchStart: async (root, options) => { await gate; return api.searchStart(root, options); },
      cancelJob: id => { cancelled.push(id); return api.cancelJob(id); } }) });
    await startSearch(app, "*");
    await app.user.keyboard("{Escape}");
    await act(async () => { release(); await gate; });
    await waitFor(() => expect(cancelled).toHaveLength(1));
    await app.runJobs();
    await expectAllSlotsFree(app);
  });

  test("vor dem Start abgebrochen (Kern hat kein Ergebnis): Hinweis statt Fehler", async () => {
    const app = await setupApp({ left: HOME, wrap: api => ({ ...api,
      searchPage: async (id, offset, limit) => { const page = await api.searchPage(id, offset, limit); if (page.summary.cancelled) { const { CoreError } = await import("./ipc/api"); throw new CoreError("weg", "notFound"); } return page; } }) });
    const dialog = await startSearch(app, "*");
    await app.user.click(within(dialog).getByRole("button", { name: "Suche abbrechen" }));
    await app.runJobs();
    expect(await within(dialog).findByText(/Suche abgebrochen/)).toBeInTheDocument();
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });

  test("ungültiges Muster: Meldung im Dialog", async () => {
    const app = await setupApp({ left: HOME });
    await openKey(app);
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Inhalt (optional)"), { target: { value: "(" } });
    await app.user.click(within(dialog).getByLabelText("Regulärer Ausdruck"));
    await app.user.click(within(dialog).getByRole("button", { name: "Suche starten" }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
  });
});
