import { act, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { activeTabOf } from "./app/state";
import { DOCS, HOME, setupApp } from "./test-utils";

/** GitHub #20: Der Ordner, auf den der Tab beschränkt ist, ist in der Pfadzeile markiert und mit einem Klick erreichbar. */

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
