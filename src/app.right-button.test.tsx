import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { setupApp } from "./test-utils";

afterEach(() => { vi.useRealTimers(); });

function press(row: HTMLElement) {
  const down = { button: 2, buttons: 2, clientX: 20, clientY: 40 };
  fireEvent.mouseDown(row, down);
  // WebKitGTK öffnet das Menü schon vor mouseup.
  fireEvent.contextMenu(row, down);
}
const release = (row: HTMLElement) => fireEvent.mouseUp(row, { button: 2 });
const move = (row: HTMLElement) => fireEvent.mouseMove(row, { buttons: 2, clientX: 20, clientY: 90 });

test("Standard öffnet das Menü, die Dateilisten-Einstellung wird gespeichert", async () => {
  const app = await setupApp();
  press(app.rows(0)[1]!);
  expect(screen.getByRole("menu")).toBeInTheDocument();
  await app.user.keyboard("{Escape}");
  await app.user.click(screen.getByRole("button", { name: /Einstellungen/ }));
  await app.user.click(screen.getByRole("tab", { name: "Dateiliste" }));
  const choice = screen.getByRole("combobox", { name: "Rechte Maustaste" });
  expect(choice).toHaveDisplayValue("Kontextmenü öffnen");
  await app.user.selectOptions(choice, "Markieren");
  await waitFor(async () => expect((await app.api.loadSettings()).settings.rightButton).toBe("mark"));
});

test.each(["details", "thumbs"] as const)("%s: umschalten, übersprungene Einträge und Rückweg", async mode => {
  const app = await setupApp({ settings: { rightButton: "mark", thumbRememberView: false } });
  act(() => app.runtime.controller.setViewMode(0, mode));
  const rows = [...app.pane(0).querySelectorAll<HTMLElement>("[data-entry-index]")];
  const selected = () => rows.filter(row => row.getAttribute("aria-selected") === "true").map(r => rows.indexOf(r));
  press(rows[0]!);
  release(rows[0]!);
  expect(selected()).toEqual([]);
  press(rows[2]!);
  expect(screen.queryByRole("menu")).toBeNull();
  release(rows[2]!);
  expect(selected()).toEqual([2]);
  press(rows[1]!);
  move(rows[4]!);
  expect(selected()).toEqual([1, 2, 3, 4]);
  move(rows[0]!);
  release(rows[0]!);
  expect(selected()).toEqual([1, 2, 3, 4]);
  press(rows[4]!);
  move(rows[2]!);
  release(rows[2]!);
  expect(selected()).toEqual([1]);
  press(rows[1]!);
  release(rows[1]!);
  expect(selected()).toEqual([]);
});

test("Halten öffnet nach 500 ms das Menü ohne Umschalten", async () => {
  const app = await setupApp({ settings: { rightButton: "mark" } });
  const row = app.rows(0)[1]!;
  fireEvent.click(row);
  vi.useFakeTimers();
  press(row);
  act(() => vi.advanceTimersByTime(499));
  expect(screen.queryByRole("menu")).toBeNull();
  act(() => vi.advanceTimersByTime(1));
  release(row);
  expect(screen.getByRole("menu")).toBeInTheDocument();
  expect(row).toHaveAttribute("aria-selected", "true");
});

test.each(["Escape", "blur"])("%s beendet Halten und Ziehen", async reason => {
  const app = await setupApp({ settings: { rightButton: "mark" } });
  const rows = app.rows(0);
  const cancel = () => reason === "Escape" ? fireEvent.keyDown(document, { key: "Escape" }) : fireEvent.blur(window);
  vi.useFakeTimers();
  press(rows[1]!);
  cancel();
  release(rows[1]!);
  expect(app.selected(0)).toEqual([]);
  press(rows[1]!);
  move(rows[2]!);
  cancel();
  move(rows[4]!);
  release(rows[4]!);
  act(() => vi.advanceTimersByTime(600));
  expect(app.selected(0)).toHaveLength(2);
  expect(screen.queryByRole("menu")).toBeNull();
});

test.each(["ContextMenu", "F10"])("%s öffnet das Menü weiterhin", async key => {
  const app = await setupApp({ settings: { rightButton: "mark" } });
  fireEvent.keyDown(app.rows(0)[1]!, { key, shiftKey: key === "F10" });
  expect(screen.getByRole("menu")).toBeInTheDocument();
});

test("Zittern an der Zeilengrenze markiert nur den gedrückten Eintrag", async () => {
  const app = await setupApp({ settings: { rightButton: "mark" } });
  const rows = app.rows(0);
  press(rows[1]!);
  fireEvent.mouseMove(rows[2]!, { buttons: 2, clientX: 20, clientY: 42 });
  fireEvent.mouseUp(rows[2]!, { button: 2, clientX: 20, clientY: 42 });
  expect(app.selected(0)).toHaveLength(1);
  expect(rows[1]).toHaveAttribute("aria-selected", "true");
});

test("Neu berechnete Liste mit gleichen Einträgen beendet das Ziehen nicht", async () => {
  const app = await setupApp({ settings: { rightButton: "mark" } });
  press(app.rows(0)[1]!);
  move(app.rows(0)[2]!);
  // Ändert den Schlüssel des Listen-Zwischenspeichers, wie auch der Filter „Geändert“ jede Sekunde.
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, showPermissionsColumn: true })));
  move(app.rows(0)[4]!);
  release(app.rows(0)[4]!);
  expect(app.selected(0)).toHaveLength(4);
});
