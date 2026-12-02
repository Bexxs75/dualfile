import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { createTab } from "./state/tabs";
import type { LaunchBatch } from "./ipc/types";
import { DOCS, DOWNLOADS, HOME, setupApp } from "./test-utils";

const empty: LaunchBatch = { targets: [], skipped: 0 };

/** Wraps the mock API with a backend queue like the Rust side: take hands the targets over once. */
function launchApi(initial: LaunchBatch) {
  let queue = initial;
  let signal: () => void = () => {};
  return {
    push(batch: LaunchBatch) {
      queue = { targets: [...queue.targets, ...batch.targets], skipped: queue.skipped + batch.skipped };
      signal();
    },
    wrap: (api: import("./ipc/api").DualfileApi) => ({
      ...api,
      takeLaunchTargets: async () => { const out = queue; queue = empty; return out; },
      onLaunchTargets: (h: () => void) => { signal = h; return () => {}; },
    }),
  };
}

const state = (app: Awaited<ReturnType<typeof setupApp>>) => app.runtime.store.getState();
const win0 = (app: Awaited<ReturnType<typeof setupApp>>) => state(app).windows[0];
const toastTexts = (app: Awaited<ReturnType<typeof setupApp>>) => state(app).toasts.map((t) => t.text);

describe("Übergebene Ordner und Dateien", () => {
  test("two launch events serialize while the first listing is still pending", async () => {
    const q = launchApi(empty);
    let release!: () => void;
    const blocked = new Promise<void>(resolve => { release = resolve; });
    let entered = false;
    const app = await setupApp({ wrap: api => ({ ...q.wrap(api), list: async (...args) => {
      if (args[0] === DOCS) { entered = true; await blocked; }
      return api.list(...args);
    } }) });
    act(() => q.push({ targets: [{ dir: DOCS, select: "notizen.txt" }], skipped: 0 }));
    await waitFor(() => expect(entered).toBe(true));
    act(() => q.push({ targets: [{ dir: HOME, select: null }], skipped: 0 }));
    expect(win0(app).tabs[win0(app).activeTab]?.path).toBe(DOCS);
    await act(async () => { release(); });
    await waitFor(() => expect(win0(app).tabs[win0(app).activeTab]?.path).toBe(HOME));
    expect(win0(app).tabs.find(tab => tab.path === DOCS)?.selection.focusedName).toBe("notizen.txt");
  });

  test("a failed launch closes only its own tab after tab positions change", async () => {
    const q = launchApi(empty);
    let reject!: (error: Error) => void;
    let entered = false;
    const failed = new Promise<never>((_, no) => { reject = no; });
    const app = await setupApp({ wrap: api => ({ ...q.wrap(api), list: (...args) => {
      if (args[0] === "/unreadable") { entered = true; return failed; }
      return api.list(...args);
    } }) });
    act(() => q.push({ targets: [{ dir: "/unreadable", select: null }], skipped: 0 }));
    await waitFor(() => expect(entered).toBe(true));
    act(() => app.runtime.store.dispatch({ type: "window", w: 0, update: win => ({ ...win, tabs: [createTab(DOCS), ...win.tabs], activeTab: win.activeTab + 1 }) }));
    await act(async () => { reject(new Error("unreadable")); });
    await waitFor(() => expect(win0(app).tabs.map(tab => tab.path)).toEqual([DOCS, HOME]));
  });

  test("ohne Ziele bleibt alles wie bisher", async () => {
    const q = launchApi(empty);
    const app = await setupApp({ wrap: q.wrap });
    expect(win0(app).tabs).toHaveLength(1);
    expect(win0(app).tabs[0]?.path).toBe(HOME);
    expect(toastTexts(app)).toEqual([]);
  });

  test("Erststart: ein Ordner öffnet in einem neuen Tab des aktiven Fensters und ist aktiv", async () => {
    const q = launchApi({ targets: [{ dir: DOCS, select: null }], skipped: 0 });
    const app = await setupApp({ wrap: q.wrap });
    await waitFor(() => expect(win0(app).tabs).toHaveLength(2));
    expect(win0(app).activeTab).toBe(1);
    expect(win0(app).tabs[1]?.path).toBe(DOCS);
    expect(win0(app).tabs[0]?.path).toBe(HOME);
    await waitFor(() => expect(app.names(0)).toContain("notizen.txt"));
    expect(state(app).windows[1].tabs).toHaveLength(1);
  });

  test("eine Datei öffnet den Elternordner und setzt den Cursor auf die Datei", async () => {
    const q = launchApi({ targets: [{ dir: DOCS, select: "notizen.txt" }], skipped: 0 });
    const app = await setupApp({ wrap: q.wrap });
    await waitFor(() => expect(app.focused(0)).toBe("notizen.txt"));
    expect(win0(app).tabs[win0(app).activeTab]?.path).toBe(DOCS);
  });

  test("mehrere Ziele ergeben je einen Tab; derselbe Ordner wird nicht doppelt geöffnet", async () => {
    const q = launchApi({
      targets: [{ dir: DOCS, select: null }, { dir: `${HOME}/Bilder`, select: null }, { dir: HOME, select: null }],
      skipped: 0,
    });
    const app = await setupApp({ wrap: q.wrap });
    // The tabs are inserted next to the active tab, so HOME (existing) is only activated.
    await waitFor(() => expect(win0(app).tabs).toHaveLength(3));
    expect(new Set(win0(app).tabs.map((t) => t.path))).toEqual(new Set([HOME, DOCS, `${HOME}/Bilder`]));
    expect(win0(app).tabs[win0(app).activeTab]?.path).toBe(HOME);
  });

  test("laufende Instanz: das Ereignis holt die Ziele ab, im aktiven (rechten) Fenster", async () => {
    const q = launchApi(empty);
    const app = await setupApp({ wrap: q.wrap });
    await app.user.keyboard("{Tab}");
    await waitFor(() => expect(state(app).active).toBe(1));
    act(() => q.push({ targets: [{ dir: DOCS, select: null }], skipped: 0 }));
    await waitFor(() => expect(state(app).windows[1].tabs).toHaveLength(2));
    expect(state(app).windows[1].tabs[state(app).windows[1].activeTab]?.path).toBe(DOCS);
    expect(state(app).windows[0].tabs).toHaveLength(1);
    expect(state(app).windows[1].tabs[0]?.path).toBe(DOWNLOADS);
  });

  test("ein Ordner, der sich nicht lesen lässt, hinterlässt keinen leeren Tab und meldet den Fehler", async () => {
    const q = launchApi({ targets: [{ dir: "/gibt/es/nicht", select: null }], skipped: 0 });
    const app = await setupApp({ wrap: q.wrap });
    await waitFor(() => expect(toastTexts(app).length).toBeGreaterThan(0));
    expect(win0(app).tabs).toHaveLength(1);
    expect(win0(app).tabs[0]?.path).toBe(HOME);
  });

  test("nicht übernommene Pfade erzeugen einen Hinweis, gültige öffnen trotzdem", async () => {
    const q = launchApi({ targets: [{ dir: DOCS, select: null }], skipped: 2 });
    const app = await setupApp({ wrap: q.wrap });
    expect(await screen.findByText("2 übergebene Pfade konnten nicht geöffnet werden.")).toBeInTheDocument();
    expect(win0(app).tabs).toHaveLength(2);
  });
});
