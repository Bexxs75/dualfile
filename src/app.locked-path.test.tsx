import { act, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { activeTabOf } from "./app/state";
import { DOCS, HOME, setupApp } from "./test-utils";

/** GitHub #20: Der Ordner, auf den der Tab beschränkt ist, ist in der Pfadzeile markiert und mit einem Klick erreichbar. */

afterEach(() => vi.unstubAllGlobals());

type App = Awaited<ReturnType<typeof setupApp>>;
const tab = (app: App) => activeTabOf(app.runtime.store.getState(), 0);
const path = (app: App) => within(app.pane(0)).getByRole("navigation");
const markers = (app: App) => path(app).querySelectorAll(".crumb.locked");

test.each([
  ["de", "demo – Tab ist auf diesen Ordner beschränkt"],
  ["en", "demo – tab is locked to this folder"],
] as const)("marks the locked folder and jumps back by click and keyboard (%s)", async (language, name) => {
  const app = await setupApp({ language, left: HOME });
  expect(markers(app)).toHaveLength(0);
  act(() => app.runtime.controller.toggleTabLock(0, 0));
  expect(markers(app)).toHaveLength(1);

  const jumps = [
    (marker: HTMLElement) => app.user.click(marker),
    async (marker: HTMLElement) => { act(() => marker.focus()); await app.user.keyboard("{Enter}"); },
  ];
  for (const jump of jumps) {
    await act(async () => { await app.runtime.controller.navigateTo(0, DOCS); });
    expect(tab(app).path).toBe(DOCS);
    expect(markers(app)).toHaveLength(1);
    const marker = within(path(app)).getByRole("button", { name });
    expect(marker).toHaveAttribute("title", name);
    expect(marker).toHaveAttribute("tabindex", "0");
    expect(marker.querySelector("svg")).not.toBeNull();
    await jump(marker);
    expect(tab(app).path).toBe(HOME);
    expect(tab(app).lockRoot).toBe(HOME);
  }

  act(() => app.runtime.controller.toggleTabLock(0, 0));
  expect(markers(app)).toHaveLength(0);
});

test("back stays inside the lock and its button is disabled at the locked folder", async () => {
  const app = await setupApp({ left: HOME });
  await act(async () => { await app.runtime.controller.navigateTo(0, DOCS); });
  const button = within(app.pane(0)).getByRole("button", { name: "Zurück" });
  expect(button).toBeEnabled();
  act(() => app.runtime.controller.toggleTabLock(0, 0));
  expect(button).toBeDisabled();
  await act(async () => { await app.runtime.controller.goBack(0); });
  expect(tab(app).path).toBe(DOCS);
  act(() => app.runtime.controller.toggleTabLock(0, 0));
  expect(button).toBeEnabled();
});

test("Enter on the marker activates its pane", async () => {
  const app = await setupApp({ left: HOME });
  act(() => app.runtime.controller.toggleTabLock(0, 0));
  await act(async () => { await app.runtime.controller.navigateTo(0, DOCS); });
  act(() => app.runtime.controller.setActive(1));
  act(() => path(app).querySelector<HTMLElement>(".locked button")!.focus());
  expect(app.runtime.store.getState().active).toBe(1);
  await app.user.keyboard("{Enter}");
  expect(tab(app).path).toBe(HOME);
  expect(app.runtime.store.getState().active).toBe(0);
});

test("the path bar aligns to its end again when it is resized", async () => {
  const observed = new Map<Element, () => void>();
  vi.stubGlobal("ResizeObserver", class {
    constructor(private callback: () => void) {}
    observe(el: Element) { observed.set(el, this.callback); }
    unobserve() {}
    disconnect() {}
  });
  const app = await setupApp({ left: DOCS });
  const nav = path(app);
  Object.defineProperty(nav, "scrollWidth", { value: 400 });
  nav.scrollLeft = 0;
  observed.get(nav)?.();
  expect(nav.scrollLeft).toBe(400);
});
