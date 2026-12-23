import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { DOCS, DOWNLOADS, setupApp } from "./test-utils";

afterEach(() => vi.useRealTimers());
const openHistory = async (app: Awaited<ReturnType<typeof setupApp>>) => {
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Verlauf der Änderungen …" }));
  return within(screen.getByRole("dialog", { name: "Verlauf der Änderungen …" }));
};

test("empty history, focus trap, Escape and return focus", async () => {
  const app = await setupApp();
  const trigger = screen.getByRole("button", { name: "Werkzeuge" });
  const panel = await openHistory(app);
  expect(panel.getByText("Noch keine Aktionen.")).toBeInTheDocument();
  const close = panel.getByRole("button", { name: "Schließen" });
  expect(close).toHaveFocus();
  await app.user.tab();
  expect(close).toHaveFocus();
  await app.user.tab({ shift: true });
  expect(close).toHaveFocus();
  await app.user.keyboard("{Escape}");
  expect(trigger).toHaveFocus();
});

test("move, rename and trash appear newest first; individual undo restores mock files", async () => {
  const app = await setupApp({ left: DOCS });
  await act(async () => { await app.api.move([`${DOCS}/notizen.txt`], DOWNLOADS); });
  await app.runJobs();
  await act(async () => { await app.api.rename(`${DOCS}/Änderungen.txt`, "neu.txt"); await app.api.trash([`${DOCS}/neu.txt`]); });
  const panel = await openHistory(app);
  const rows = panel.getAllByRole("listitem");
  expect(rows.map((row) => row.querySelector(".undo-label")?.textContent)).toEqual(["Papierkorb: neu.txt", "Umbenennen: Änderungen.txt", "Verschieben: notizen.txt"]);
  expect(rows[0]!.querySelector("time")?.textContent).toMatch(/^\d{2}:\d{2}$/);
  await app.user.click(within(rows[2]!).getByRole("button"));
  expect(within(rows[0]!).getByRole("button")).toBeDisabled();
  expect(panel.getByRole("button", { name: "Auftrag abbrechen" })).toBeInTheDocument();
  await app.runJobs();
  expect((await app.api.list(DOCS)).entries.some((e) => e.name === "notizen.txt")).toBe(true);
  expect(within(rows[2]!).getByRole("button")).toBeDisabled();
  expect(rows[2]).toHaveClass("undone");
  expect(app.names(0)).toContain("notizen.txt");
});

test("missing and occupied paths are shown per item; partial success remains retryable", async () => {
  const app = await setupApp({ left: DOCS });
  await act(async () => { await app.api.move([`${DOCS}/notizen.txt`, `${DOCS}/Änderungen.txt`, `${DOCS}/Bericht 2026-01.txt`], DOWNLOADS); });
  await app.runJobs();
  await act(async () => {
    await app.api.rename(`${DOWNLOADS}/notizen.txt`, "changed.txt");
    await app.api.makeDir(DOCS, "Änderungen.txt");
  });
  const panel = await openHistory(app);
  await app.user.click(panel.getByRole("button", { name: /^Rückgängig: Verschieben:/ }));
  await app.runJobs();
  expect(panel.getByText("1 von 3 zurückgenommen, 2 nicht")).toBeInTheDocument();
  expect(panel.getByText("Ziel nicht gefunden (Eintrag verschoben oder gelöscht)")).toBeInTheDocument();
  expect(panel.getByText(/notizen.txt \(Ziel nicht gefunden/)).toBeInTheDocument();
  expect(panel.getByText("Zurückgesetzt")).toBeInTheDocument();
  expect(panel.getByText("Übersprungen")).toBeInTheDocument();
  expect(panel.getByText("Der Ursprungspfad ist belegt")).toBeInTheDocument();
  expect(panel.getByRole("button", { name: /^Rückgängig: Verschieben:/ })).toBeEnabled();
  expect(screen.queryByText(DOWNLOADS, { exact: false, selector: ".job-errors" })).toBeNull();
});

test("Ctrl/Cmd Z avoid text and dialog focus; Shift opens history", async () => {
  const app = await setupApp({ left: DOCS });
  await act(async () => { await app.api.rename(`${DOCS}/notizen.txt`, "neu.txt"); });
  const spy = vi.spyOn(app.api, "undoRun");
  await app.user.keyboard("{Control>}f{/Control}");
  fireEvent.keyDown(document.activeElement!, { key: "z", ctrlKey: true });
  expect(spy).not.toHaveBeenCalled();
  await app.user.keyboard("{Escape}");
  fireEvent.keyDown(document.activeElement!, { key: "Z", ctrlKey: true, shiftKey: true });
  expect(screen.getByRole("dialog", { name: "Verlauf der Änderungen …" })).toBeInTheDocument();
  fireEvent.keyDown(document.activeElement!, { key: "z", ctrlKey: true });
  expect(spy).not.toHaveBeenCalled();
  await app.user.keyboard("{Escape}");
  fireEvent.keyDown(document.activeElement!, { key: "z", metaKey: true });
  await app.runJobs();
  expect(spy).toHaveBeenCalledTimes(1);
  expect((await app.api.undoList())[0]?.undone).toBe(true);
});

test("toast replaces previous action and pauses its six seconds on hover and focus", async () => {
  const app = await setupApp({ left: DOCS });
  vi.useFakeTimers();
  await act(async () => { await app.api.rename(`${DOCS}/notizen.txt`, "neu.txt"); });
  expect(document.querySelectorAll(".undo-toast")).toHaveLength(1);
  act(() => vi.advanceTimersByTime(2000));
  await act(async () => { await app.api.makeDir(DOCS, "Ordner"); });
  const toast = document.querySelector<HTMLElement>(".undo-toast")!;
  expect(toast).toHaveTextContent("Ordner anlegen");
  expect(document.querySelectorAll(".undo-toast")).toHaveLength(1);
  fireEvent.mouseEnter(toast);
  act(() => vi.advanceTimersByTime(10000));
  expect(toast).toBeInTheDocument();
  act(() => within(toast).getByRole("button").focus());
  fireEvent.mouseLeave(toast);
  act(() => vi.advanceTimersByTime(10000));
  expect(toast).toBeInTheDocument();
  act(() => within(toast).getByRole("button").blur());
  act(() => vi.advanceTimersByTime(5999));
  expect(toast).toBeInTheDocument();
  act(() => vi.advanceTimersByTime(1));
  expect(toast).not.toBeInTheDocument();
});

test("undo rejections never expose backend text", async () => {
  const app = await setupApp({ left: DOCS, wrap: (api) => ({ ...api, undoRun: async () => { throw new Error("/secret/system-error"); } }) });
  await act(async () => { await app.api.makeDir(DOCS, "Ordner"); });
  const panel = await openHistory(app);
  await app.user.click(panel.getByRole("button", { name: /^Rückgängig: Ordner anlegen:/ }));
  await waitFor(() => expect(panel.getByText("Dateisystemfehler")).toBeInTheDocument());
  expect(document.body).not.toHaveTextContent("/secret/system-error");
});

test("running undo can be cancelled from history and retried", async () => {
  const app = await setupApp({ left: DOCS });
  await act(async () => { await app.api.trash([`${DOCS}/notizen.txt`, `${DOCS}/Änderungen.txt`]); });
  const panel = await openHistory(app);
  await app.user.click(panel.getByRole("button", { name: /^Rückgängig: Papierkorb:/ }));
  await app.user.click(panel.getByRole("button", { name: "Auftrag abbrechen" }));
  await app.runJobs();
  expect(panel.getByText("Rücknahme abgebrochen")).toBeInTheDocument();
  expect(panel.getByRole("button", { name: /^Rückgängig: Papierkorb:/ })).toBeEnabled();
  await app.user.click(panel.getByRole("button", { name: /^Rückgängig: Papierkorb:/ }));
  await app.runJobs();
  expect((await app.api.undoList())[0]?.undone).toBe(true);
});

test("English labels and all fixed error codes; backend labels are never displayed", async () => {
  const app = await setupApp({ language: "en", wrap: (api) => ({ ...api,
    undoList: async () => [{ id: 1, time: 0, kind: "move", label: "/private/backend-message", undone: false }],
    undoRun: async () => ({ jobId: 1, ok: false, done: 3, remaining: 2, cancelled: false, items: [], more: 0, removedDirs: 0, keptCopies: 0, errors: ["changed", "conflict", "alreadyUndone", "notFound", "unsupported", "notLocal", "io"] }),
  }) });
  expect(document.querySelector(".undo-toast")).toBeNull();
  await app.user.click(screen.getByRole("button", { name: "Tools" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Change history …" }));
  const panel = within(screen.getByRole("dialog"));
  await app.user.click(panel.getByRole("button", { name: "Undo: Move" }));
  expect(panel.getByText("3 of 5 undone, 2 remaining")).toBeInTheDocument();
  expect(panel.getByRole("status").querySelectorAll("p")).toHaveLength(7);
  expect(document.body).not.toHaveTextContent("/private/backend-message");
});

test("undo after a partly failed move says which copies it leaves, in the message and in the history", async () => {
  const app = await setupApp({ wrap: (api) => ({ ...api,
    undoList: async () => [{ id: 1, time: 0, kind: "move", label: "x", undone: false }],
    undoRun: async () => ({ jobId: 1, ok: true, done: 1, remaining: 0, cancelled: false, items: [], more: 0, removedDirs: 0, keptCopies: 1, errors: [] }),
  }) });
  const panel = await openHistory(app);
  await app.user.click(panel.getByRole("button", { name: "Rückgängig: Verschieben" }));
  const text = "1 Kopie bleibt am Ziel. Ihre Quelle wurde beim Verschieben nicht entfernt und liegt weiter am ursprünglichen Ort.";
  expect(panel.getByText(text)).toBeInTheDocument();
  expect(document.querySelector(".toast")).toHaveTextContent(`1 rückgängig gemacht. ${text}`);
});

test("an undo across drives that came back only in part explains where things lie, in German and English", async () => {
  for (const [language, open, button, texts] of [
    ["de", ["Werkzeuge", "Verlauf der Änderungen …"], "Rückgängig: Verschieben", [
      "Zugriff verweigert", "Am ursprünglichen Ort ist nicht genug Platz",
      "Zurückkopiert. Die Kopie am Ziel bleibt, weil nicht sicher ist, dass beide noch übereinstimmen",
      "Nur teilweise zurückgeholt. Am Ziel bleibt, was dort neu ist oder nicht sicher gelöscht werden konnte; schon Zurückkopiertes liegt dann an beiden Orten",
    ]],
    ["en", ["Tools", "Change history …"], "Undo: Move", [
      "Access denied", "Not enough space at the original place",
      "Copied back. The copy at the destination was kept because it is not certain that both still match",
      "Only partly restored. Whatever is new at the destination or could not be deleted safely stays there; anything already copied back then exists in both places",
    ]],
  ] as const) {
    const app = await setupApp({ language, wrap: (api) => ({ ...api,
      undoList: async () => [{ id: 1, time: 0, kind: "move", label: "x", undone: false }],
      undoRun: async () => ({ jobId: 1, ok: false, done: 0, remaining: 1, cancelled: false, items: [], more: 0, removedDirs: 0, keptCopies: 0, errors: ["denied", "noSpace", "retained", "partlyBack"] }),
    }) });
    await app.user.click(screen.getByRole("button", { name: open[0] }));
    await app.user.click(screen.getByRole("menuitem", { name: open[1] }));
    const panel = within(screen.getByRole("dialog"));
    await app.user.click(panel.getByRole("button", { name: button }));
    for (const text of texts) expect(panel.getByText(text)).toBeInTheDocument();
    app.view.unmount();
  }
});

test("Ctrl+N opens the connections dialog and Escape closes it", async () => {
  const app = await setupApp();
  fireEvent.keyDown(document.activeElement!, { key: "n", ctrlKey: true });
  expect(await screen.findByRole("dialog", { name: /Verbindungen/ })).toBeInTheDocument();
  await app.user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog", { name: /Verbindungen/ })).toBeNull());
});

test("undo toast stays operable while a dialog is open, and Escape still closes the dialog afterwards", async () => {
  const app = await setupApp({ left: DOCS });
  await act(async () => { await app.api.rename(`${DOCS}/notizen.txt`, "neu.txt"); });
  const toast = within(document.querySelector<HTMLElement>(".undo-toast")!);
  await app.user.click(screen.getByRole("button", { name: "Werkzeuge" }));
  await app.user.click(screen.getByRole("menuitem", { name: "Verlauf der Änderungen …" }));
  expect(screen.getByRole("dialog", { name: "Verlauf der Änderungen …" })).toBeInTheDocument();
  const button = toast.getByRole("button", { name: /Rückgängig/ });
  expect(button).toBeEnabled();
  expect(document.querySelector(".undo-toast")).not.toHaveAttribute("inert");
  const spy = vi.spyOn(app.api, "undoRun");
  await app.user.click(button);
  await app.runJobs();
  expect(spy).toHaveBeenCalledTimes(1);
  expect((await app.api.undoList())[0]?.undone).toBe(true);
  // Der Fokus liegt jetzt im Hinweis, außerhalb des Dialogs: Esc muss den Dialog trotzdem schließen.
  act(() => button.focus());
  await app.user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Verlauf der Änderungen …" })).toBeNull());
});

test("history shows the count of empty folders removed during undo", async () => {
  const app = await setupApp({ left: DOCS });
  const archive = `archive:${DOWNLOADS}/rezept-paket.tar.gz!/README.md`;
  await act(async () => { await app.api.copy([archive], DOCS, "extract"); });
  await app.runJobs();
  const panel = await openHistory(app);
  await app.user.click(panel.getByRole("button", { name: /^Rückgängig: Kopieren:/ }));
  await app.runJobs();
  expect(panel.getByText("1 selbst angelegter leerer Ordner entfernt")).toBeInTheDocument();
  expect(panel.getByRole("status")).toHaveTextContent("README.md");
  expect((await app.api.list(DOCS)).entries.map(entry => entry.name)).not.toContain("extract");
});
