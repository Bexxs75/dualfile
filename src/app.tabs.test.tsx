import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { DOCS, DOWNLOADS, HOME, setupApp } from "./test-utils";

const tab = (path: string) => ({ path, sort: "name", filter: "" });
async function setupTabs() {
  const app = await setupApp({ settings: { session: { activeWindow: 1, windows: [
    { tabs: [tab(HOME), tab(DOCS)], activeTab: 0 },
    { tabs: [tab(DOWNLOADS)], activeTab: 0 },
  ] } } });
  const [first, second] = within(app.pane(0)).getAllByRole("tab");
  const right = within(app.pane(1)).getByRole("tab");
  for (const [i, button] of [first, second, right].entries()) {
    vi.spyOn(button.parentElement!, "getBoundingClientRect").mockReturnValue(new DOMRect(i * 100, 0, 100, 30));
  }
  const bar = right.closest<HTMLElement>("[data-tab-pane]")!;
  const plus = bar.querySelector<HTMLElement>(".plus")!;
  vi.spyOn(plus, "getBoundingClientRect").mockReturnValue(new DOMRect(300, 0, 30, 30));
  Object.defineProperty(document, "elementFromPoint", {
    configurable: true, value: (x: number) => x < 200 ? second : x < 300 ? right : x < 330 ? plus : bar,
  });
  // fireEvent pointers are not active pointers, so jsdom (31.1+) would throw on capturing them.
  for (const button of [first, second, right]) button.setPointerCapture = vi.fn();
  return { ...app, first, second, right, plus, state: app.runtime.store.getState };
}
afterEach(() => {
  Reflect.deleteProperty(document, "elementFromPoint");
  vi.restoreAllMocks();
});

test("Klick ohne Bewegung wählt den Tab", async () => {
  const { user, second, state } = await setupTabs();
  await user.click(second);
  expect(state().active).toBe(0);
  expect(state().windows[0].activeTab).toBe(1);
});

test("Ziehen über die Schwelle ordnet um, ohne Datei-Drag", async () => {
  const { first, runtime, api, state } = await setupTabs();
  const start = vi.spyOn(runtime.controller, "dragStart");
  const out = vi.spyOn(api, "dragOutSet");
  fireEvent.pointerDown(first, { clientX: 10 });
  fireEvent.pointerMove(first, { clientX: 14 });
  expect(document.querySelector("[data-insert]")).toBeNull();
  fireEvent.pointerMove(first, { clientX: 180 });
  expect(document.querySelector(".plus[data-insert]")).toBeTruthy();
  expect(state().drag).toBeNull();
  fireEvent.pointerUp(first, { clientX: 180 });
  fireEvent.click(first, { detail: 1 });
  expect(state().windows[0].tabs.map(t => t.path)).toEqual([DOCS, HOME]);
  expect(state().windows[0].activeTab).toBe(1);
  expect(start).not.toHaveBeenCalled();
  expect(out).not.toHaveBeenCalled();
});

test("Escape verwirft die Marke und verhindert den anschließenden Klick", async () => {
  const { second, state } = await setupTabs();
  const before = state().windows;
  fireEvent.pointerDown(second, { clientX: 110 });
  fireEvent.mouseDown(second);
  fireEvent.pointerMove(second, { clientX: 220 });
  fireEvent.keyDown(document, { key: "Escape" });
  expect(document.querySelector("[data-insert]")).toBeNull();
  fireEvent.pointerUp(second, { clientX: 220 });
  fireEvent.click(second, { detail: 1 });
  expect(state().windows).toBe(before);
  expect(state().active).toBe(1);
});

test("anderes Pane nimmt den Tab an, letzter Tab bleibt zurück", async () => {
  const { second, first, right, state } = await setupTabs();
  fireEvent.pointerDown(second, { clientX: 110 });
  fireEvent.pointerMove(second, { clientX: 220 });
  expect(right.parentElement).toHaveAttribute("data-insert");
  fireEvent.pointerUp(second, { clientX: 220 });
  expect(state().windows[1].tabs.map(t => t.path)).toEqual([DOCS, DOWNLOADS]);
  fireEvent.pointerDown(first, { clientX: 10 });
  fireEvent.pointerMove(first, { clientX: 220 });
  expect(document.documentElement.dataset.tabDrag).toBe("blocked");
  expect(document.querySelector("[data-insert]")).toBeNull();
  fireEvent.pointerUp(first, { clientX: 220 });
  expect(state().windows[0].tabs).toHaveLength(1);
});

test("Freiraum rechts vom Plus fügt am Ende ein und schützt den letzten Tab", async () => {
  const { first, second, plus, state } = await setupTabs();
  fireEvent.pointerDown(second, { clientX: 110 });
  fireEvent.pointerMove(second, { clientX: 380 });
  expect(plus).toHaveAttribute("data-insert");
  fireEvent.pointerUp(second, { clientX: 380 });
  expect(state().windows[1].tabs.map(t => t.path)).toEqual([DOWNLOADS, DOCS]);
  expect(state().windows[1].activeTab).toBe(1);
  fireEvent.pointerDown(first, { clientX: 10 });
  fireEvent.pointerMove(first, { clientX: 380 });
  expect(plus).not.toHaveAttribute("data-insert");
  expect(document.documentElement.dataset.tabDrag).toBe("blocked");
  fireEvent.pointerUp(first, { clientX: 380 });
  expect(state().windows[0].tabs).toHaveLength(1);
});

test("Marke folgt der geänderten Ziel-Tableiste auch bei ruhendem Zeiger", async () => {
  const { second, right, plus, runtime } = await setupTabs();
  fireEvent.pointerDown(second, { clientX: 110 });
  fireEvent.pointerMove(second, { clientX: 220 });
  expect(right.parentElement).toHaveAttribute("data-insert");
  vi.mocked(right.parentElement!.getBoundingClientRect).mockReturnValue(new DOMRect(200, 0, 30, 30));
  act(() => runtime.controller.toggleTabLock(1, 0));
  expect(right.parentElement).not.toHaveAttribute("data-insert");
  expect(plus).toHaveAttribute("data-insert");
  fireEvent.pointerCancel(second);
  expect(plus).not.toHaveAttribute("data-insert");
});

test("Umschalt+F10 öffnet das Tabmenü mit Verschieben", async () => {
  const { first, state } = await setupTabs();
  const item = () => screen.getByRole("menuitem", { name: "In das andere Pane verschieben" });
  fireEvent.keyDown(first, { key: "F10", shiftKey: true });
  fireEvent.click(item());
  expect(state().windows[1].tabs[1]?.path).toBe(HOME);
  fireEvent.contextMenu(first);
  expect(item()).toBeDisabled();
});
