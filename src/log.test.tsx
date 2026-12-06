import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { setupApp } from "./test-utils";

const settingsDialog = async (app: Awaited<ReturnType<typeof setupApp>>) => {
  act(() => app.runtime.controller.openDialog({ kind: "settings" }));
  const dlg = within(await screen.findByRole("dialog", { name: "Einstellungen" }));
  await app.user.click(dlg.getByRole("tab", { name: "Info & Hilfe" }));
  return dlg;
};

test("Info: Fehlersuche zeigt Ort und Größe, öffnet Ordner, Issue und Logdialog", async () => {
  const logOpenFolder = vi.fn(async () => {});
  const openUrl = vi.fn(async () => {});
  const app = await setupApp({ wrap: api => ({ ...api, logOpenFolder, openUrl, reportIssueUrl: async () => "https://github.com/x/new" }) });
  const dlg = await settingsDialog(app);
  const section = within(dlg.getByRole("region", { name: "Fehlersuche" }));
  expect(await section.findByText("~/.local/state/dualfile/dualfile.log")).toBeInTheDocument();
  expect(section.getByText("38 KB")).toBeInTheDocument();
  await app.user.click(section.getByRole("button", { name: "Ordner öffnen" }));
  expect(logOpenFolder).toHaveBeenCalled();
  await app.user.click(section.getByRole("button", { name: "Problem auf GitHub melden" }));
  expect(openUrl).toHaveBeenCalledWith("https://github.com/x/new");
  await app.user.click(section.getByRole("button", { name: "Logdatei ansehen …" }));
  expect(await screen.findByRole("dialog", { name: "Logdatei" })).toBeInTheDocument();
});

test("Logdialog aus den Einstellungen: Schließen führt zurück zum Info-Reiter", async () => {
  const app = await setupApp();
  const dlg = await settingsDialog(app);
  await app.user.click(await dlg.findByRole("button", { name: "Logdatei ansehen …" }));
  const log = within(await screen.findByRole("dialog", { name: "Logdatei" }));
  await app.user.click(log.getByRole("button", { name: "Schließen" }));
  const back = within(await screen.findByRole("dialog", { name: "Einstellungen" }));
  expect(back.getByRole("tab", { name: "Info & Hilfe" })).toHaveAttribute("aria-selected", "true");
});

test("Logdialog: anonymisiert vorab, Umschalter liest ohne Anonymisierung, Kopieren und Speichern", async () => {
  const logRead = vi.fn(async (anonymize: boolean) => (anonymize ? "ERROR ~/a <server-1>" : "ERROR /home/demo/a 10.0.0.1"));
  const logSave = vi.fn(async (dir: string) => `${dir}/dualfile-log-1.txt`);
  const app = await setupApp({ wrap: api => ({ ...api, logRead, logSave }) });
  const writeText = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  act(() => app.runtime.controller.openDialog({ kind: "log" }));
  const dlg = within(await screen.findByRole("dialog", { name: "Logdatei" }));
  expect(await dlg.findByText("<server-1>")).toBeInTheDocument();
  expect(logRead).toHaveBeenLastCalledWith(true);
  await app.user.click(dlg.getByRole("checkbox", { name: /Anonymisieren/ }));
  await waitFor(() => expect(logRead).toHaveBeenLastCalledWith(false));
  expect(await dlg.findByText(/10\.0\.0\.1/)).toBeInTheDocument();
  await app.user.click(dlg.getByRole("button", { name: "Kopieren" }));
  expect(writeText).toHaveBeenCalledWith("ERROR /home/demo/a 10.0.0.1");
  expect(dlg.getByRole("status")).toHaveTextContent("In die Zwischenablage kopiert");
  await app.user.click(dlg.getByRole("button", { name: "Im aktuellen Ordner speichern" }));
  const dir = logSave.mock.calls[0]![0];
  expect(dir.startsWith("/")).toBe(true);
  expect(logSave).toHaveBeenCalledWith(dir, false);
  expect(dlg.getByRole("status")).toHaveTextContent(`Gespeichert: ${dir}/dualfile-log-1.txt`);
});

test("Toast: nur Fehler haben den Knopf; Fehler werden geloggt, ein Fehler dabei bleibt still", async () => {
  const logFrontend = vi.fn(async () => { throw new Error("kaputt"); });
  const app = await setupApp({ wrap: api => ({ ...api, logFrontend }) });
  act(() => app.runtime.controller.toast("Hallo"));
  expect(screen.queryByRole("button", { name: "Details in der Logdatei" })).toBeNull();
  expect(logFrontend).not.toHaveBeenCalled();
  act(() => app.runtime.controller.toast(`Böse\n${"x".repeat(3000)}`, "error"));
  expect(logFrontend).toHaveBeenCalledTimes(1);
  const [level, message] = logFrontend.mock.calls[0] as unknown as [string, string];
  expect(level).toBe("error");
  expect(message).toHaveLength(2000);
  expect(message).not.toContain("\n");
  await app.user.click(screen.getByRole("button", { name: "Details in der Logdatei" }));
  expect(await screen.findByRole("dialog", { name: "Logdatei" })).toBeInTheDocument();
  expect(app.runtime.store.getState().toasts.filter(t => t.kind === "error")).toHaveLength(0);
});

test.each(["ctrlKey", "metaKey"] as const)("Log select-all stays inside the viewer (%s)", async modifier => {
  const text = "ERROR ~/a <server-1>\nsecond line";
  const app = await setupApp({ wrap: api => ({ ...api, logRead: async () => text }) });
  act(() => app.runtime.controller.openDialog({ kind: "log" }));
  const viewer = await screen.findByRole("region", { name: "Inhalt der Logdatei" });
  await waitFor(() => expect(viewer.textContent).toBe(text));
  // Copy is disabled while loading; the initial fallback focus must also stay in the dialog.
  const initial = document.activeElement as HTMLElement;
  expect(app.dialog()).toContainElement(initial);
  expect(fireEvent.keyDown(initial, { key: "a", [modifier]: true })).toBe(false);
  expect(window.getSelection()?.toString()).toBe(text);
  const checkbox = screen.getByRole("checkbox");
  checkbox.focus();
  expect(checkbox).toHaveFocus();
  window.getSelection()?.removeAllRanges();
  expect(fireEvent.keyDown(checkbox, { key: "a", [modifier]: true })).toBe(false);
  expect(window.getSelection()?.toString()).toBe(text);
  expect(window.getSelection()?.getRangeAt(0).commonAncestorContainer).toBe(viewer);
  const button = screen.getByRole("button", { name: "Kopieren" });
  button.focus();
  expect(button).toHaveFocus();
  expect(fireEvent.keyDown(button, { key: "a", [modifier]: true })).toBe(false);
  expect(window.getSelection()?.toString()).toBe(text);
  expect(window.getSelection()?.getRangeAt(0).commonAncestorContainer).toBe(viewer);
  expect(fireEvent.keyDown(viewer, { key: "a" })).toBe(true);
  window.getSelection()?.removeAllRanges();
});

test.each(["ctrlKey", "metaKey"] as const)("properties select-all from the default button stays within the details (%s)", async modifier => {
  const app = await setupApp();
  act(() => app.runtime.controller.openDialog({ kind: "properties", path: "/example/file.txt", entry: {
    name: "file.txt", kind: "file", size: 12, modified: null, mode: null,
    hidden: false, linkTarget: null, brokenLink: false, error: null,
  } }));
  const details = app.dialog().querySelector(".props") as HTMLElement;
  expect(details.tabIndex).toBe(-1);
  const button = app.dialog().querySelector("[data-autofocus]") as HTMLElement;
  expect(button).toHaveFocus();
  expect(fireEvent.keyDown(button, { key: "a", [modifier]: true })).toBe(false);
  expect(window.getSelection()?.getRangeAt(0).commonAncestorContainer).toBe(details);
  expect(window.getSelection()?.toString()).toContain("/example/file.txt");
  window.getSelection()?.removeAllRanges();
});

test.each(["input", "textarea", "contenteditable"])("dialog select-all leaves %s editing native", async kind => {
  const app = await setupApp({ wrap: api => ({ ...api, logRead: async () => "log content" }) });
  act(() => app.runtime.controller.openDialog({ kind: "log" }));
  const viewer = await screen.findByRole("region", { name: "Inhalt der Logdatei" });
  await waitFor(() => expect(viewer).toHaveTextContent("log content"));
  const input = document.createElement(kind === "contenteditable" ? "div" : kind);
  if (kind === "contenteditable") input.setAttribute("contenteditable", "true");
  else (input as HTMLInputElement).value = "editable content";
  app.dialog().append(input);
  input.focus();
  for (const modifier of ["ctrlKey", "metaKey"]) {
    expect(fireEvent.keyDown(input, { key: "a", [modifier]: true })).toBe(true);
    expect(window.getSelection()?.toString()).not.toBe("log content");
  }
  if (kind !== "contenteditable") {
    await app.user.keyboard("{Control>}a{/Control}");
    const field = input as HTMLInputElement;
    expect(field.selectionStart).toBe(0);
    expect(field.selectionEnd).toBe(field.value.length);
  }
  input.remove();
});
