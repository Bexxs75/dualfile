// #43 Thumbnail view: mode switch, per-folder memory, 2D keys, remote logic, states, big folders.
// jsdom has no layout: the grid falls back to 900 x 700 px (5 columns at size m) unless stubbed.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { activeTabOf } from "./app/state";
import type { DualfileApi, NativeDropEvent } from "./ipc/api";
import type { Entry } from "./ipc/types";
import { MB, THUMB_GAP, THUMB_PAD } from "./state/thumbs";
import { VIEW_STORAGE_KEY } from "./state/viewModes";
import { DOCS, DOWNLOADS, HOME, setupApp } from "./test-utils";

beforeEach(() => localStorage.clear());
afterEach(() => vi.restoreAllMocks());

const entry = (name: string, kind: Entry["kind"] = "file", size = 1000): Entry => ({ name, kind, size, modified: 1_700_000_000_000, mode: 0o644, uid: 1000, gid: 1000, ownerName: "t", groupName: "t", permissions: "rw-r--r--", hidden: false, linkTarget: null, brokenLink: false, error: null });
const pics = (n: number) => Array.from({ length: n }, (_, i) => entry(`pic${String(i).padStart(5, "0")}.jpg`));

interface Calls { gets: { batch: number; path: string; allowRemote: boolean }[]; cancels: number[] }
async function setup(opts: { settings?: Parameters<typeof setupApp>[0] extends infer S ? (S extends { settings?: infer T } ? T : never) : never; left?: string } = {}) {
  const calls: Calls = { gets: [], cancels: [] };
  const app = await setupApp({
    language: "en", left: opts.left ?? DOCS, right: DOWNLOADS, settings: opts.settings,
    wrap: (api): DualfileApi => ({
      ...api,
      thumbnailGet: (batch, path, allowRemote) => { calls.gets.push({ batch, path, allowRemote }); return api.thumbnailGet(batch, path, allowRemote); },
      thumbnailCancelBatch: (batch) => { calls.cancels.push(batch); return api.thumbnailCancelBatch(batch); },
    }),
  });
  return { ...app, calls };
}
type App = Awaited<ReturnType<typeof setupApp>>;
const show = (app: App, entries: Entry[], w: 0 | 1 = 0) => {
  const path = activeTabOf(app.runtime.store.getState(), w).path;
  act(() => app.runtime.store.dispatch({ type: "listing", w, path, entries }));
};
/** Makes the pane's tab and listing point at a remote folder without a real connection. */
const goRemote = (app: App, entries: Entry[]) => {
  const path = "sftp:nas!/photos";
  act(() => app.runtime.store.dispatch({ type: "window", w: 0, update: win => ({ ...win, tabs: win.tabs.map((t, i) => (i === win.activeTab ? { ...t, path } : t)) }) }));
  act(() => app.runtime.store.dispatch({ type: "listing", w: 0, path, entries }));
};
const thumbsOn = (app: App, w: 0 | 1 = 0) => act(() => app.runtime.controller.setViewMode(w, "thumbs"));
const tiles = (app: App, w: 0 | 1 = 0) => Array.from(app.pane(w).querySelectorAll<HTMLElement>(".tile"));
const cur = (app: App) => app.pane(0).querySelector(".tile.cur")?.getAttribute("aria-label");
const selected = (app: App) => tiles(app).filter(t => t.getAttribute("aria-selected") === "true").map(t => t.getAttribute("aria-label"));

describe("mode switch (#43)", () => {
  test("button menu, palette-style command and shortcuts switch between list and tiles without touching the selection", async () => {
    const app = await setup();
    show(app, pics(8));
    expect(tiles(app)).toHaveLength(0);
    await app.user.click(within(app.pane(0)).getByRole("button", { name: /View mode/ }));
    await app.user.click(screen.getByRole("menuitemradio", { name: /^Thumbnails/ }));
    expect(app.pane(0).querySelector(".thumbs-pane")).not.toBeNull();
    expect(tiles(app).length).toBeGreaterThanOrEqual(8);
    await app.user.keyboard("{Control>}{Shift>}1{/Shift}{/Control}");
    expect(app.pane(0).querySelector(".thumbs-pane")).toBeNull();
    await app.user.keyboard("{Control>}{Shift>}2{/Shift}{/Control}");
    expect(app.pane(0).querySelector(".thumbs-pane")).not.toBeNull();
    // the other pane stays on details
    expect(app.pane(1).querySelector(".thumbs-pane")).toBeNull();
  });
  test("background context menu offers Show as Details / Thumbnails", async () => {
    const app = await setup();
    show(app, pics(3));
    fireEvent.contextMenu(app.pane(0).querySelector('[role="grid"]')!);
    await app.user.click(await screen.findByRole("menuitemradio", { name: /Show as Thumbnails/ }));
    expect(app.pane(0).querySelector(".thumbs-pane")).not.toBeNull();
    fireEvent.contextMenu(app.pane(0).querySelector('[role="grid"]')!);
    expect(await screen.findByRole("menuitemradio", { name: /Show as Thumbnails/ })).toHaveAttribute("aria-checked", "true");
  });
  test("palette lists the five view commands", async () => {
    const app = await setup();
    fireEvent.keyDown(document.activeElement!, { key: "k", ctrlKey: true });
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "thumbnail" } });
    const dialog = await screen.findByRole("dialog");
    const options = within(dialog).getAllByRole("option");
    for (const name of [/View: Thumbnails/, /Thumbnail size: Small/, /Thumbnail size: Large/, /Reload thumbnails/, /Clear thumbnail cache/]) {
      expect(options.some(o => name.test(o.textContent ?? ""))).toBe(true);
    }
    await app.user.click(options.find(o => /View: Thumbnails/.test(o.textContent ?? ""))!);
    expect(app.pane(0).querySelector(".thumbs-pane")).not.toBeNull();
  });
  test("size shortcuts step through s, m, l and stop at the ends", async () => {
    const app = await setup();
    thumbsOn(app);
    const size = () => app.runtime.store.getState().view[0].size ?? "m";
    expect(size()).toBe("m");
    await app.user.keyboard("{Control>}{Shift>}={/Shift}{/Control}");
    expect(size()).toBe("l");
    await app.user.keyboard("{Control>}{Shift>}={/Shift}{/Control}");
    expect(size()).toBe("l");
    act(() => app.runtime.controller.setThumbSize(0, "s"));
    expect(size()).toBe("s");
  });
});

describe("remembering per folder (#43)", () => {
  test("on: a thumbnail folder comes back as thumbnails, other folders stay details", async () => {
    const app = await setup();
    thumbsOn(app);
    act(() => app.runtime.controller.setThumbSize(0, "l"));
    expect(JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY)!)).toEqual([[expect.stringContaining("Dokumente"), "thumbs", "l"]]);
    await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
    expect(app.runtime.store.getState().view[0].mode).toBe("details");
    await act(async () => { await app.runtime.controller.navigateTo(0, DOCS); });
    expect(app.runtime.store.getState().view[0]).toMatchObject({ mode: "thumbs", size: "l" });
  });
  test("off: nothing is written, the pane keeps its mode in every folder", async () => {
    const app = await setup({ settings: { thumbRememberView: false } });
    thumbsOn(app);
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBeNull();
    await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
    expect(app.runtime.store.getState().view[0].mode).toBe("thumbs");
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBeNull();
  });
  test("off: an existing entry is not applied", async () => {
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify([[DOCS, "thumbs", "s"]]));
    const app = await setup({ settings: { thumbRememberView: false } });
    expect(app.runtime.store.getState().view[0].mode).toBe("details");
  });
  test("switching a folder back to details forgets it", async () => {
    const app = await setup();
    thumbsOn(app);
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).not.toBeNull();
    act(() => app.runtime.controller.setViewMode(0, "details"));
    expect(JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY) ?? "[]")).toEqual([]);
  });
  test("a remembered view is used when the app starts", async () => {
    localStorage.setItem(VIEW_STORAGE_KEY, JSON.stringify([[DOCS, "thumbs", "s"]]));
    const app = await setup();
    await waitFor(() => expect(app.runtime.store.getState().view[0]).toMatchObject({ mode: "thumbs", size: "s" }));
  });
});

describe("keyboard in the grid (#43)", () => {
  async function grid() {
    const app = await setup();
    show(app, pics(23));
    thumbsOn(app);
    await app.user.click(app.pane(0).querySelector('[role="grid"]') as HTMLElement);
    return app;
  }
  test("arrows move in two dimensions with 5 columns, Home and End jump", async () => {
    const app = await grid();
    await app.user.keyboard("{Home}");
    expect(cur(app)).toBe("..");
    await app.user.keyboard("{ArrowRight}");
    expect(cur(app)).toBe("pic00000.jpg");
    await app.user.keyboard("{ArrowDown}");
    expect(cur(app)).toBe("pic00005.jpg");
    await app.user.keyboard("{ArrowLeft}{ArrowUp}");
    expect(cur(app)).toBe("..");
    await app.user.keyboard("{End}");
    expect(cur(app)).toBe("pic00022.jpg");
    await app.user.keyboard("{ArrowDown}");
    expect(cur(app)).toBe("pic00022.jpg");
  });
  test("Space marks and moves on, Shift+arrow extends, Ctrl+A selects all, counter follows", async () => {
    const app = await grid();
    await app.user.keyboard("{Home}{ArrowRight}");
    await app.user.keyboard(" ");
    expect(selected(app)).toEqual(["pic00000.jpg"]);
    expect(cur(app)).toBe("pic00001.jpg");
    await app.user.keyboard("{Shift>}{ArrowDown}{/Shift}");
    expect(selected(app)).toContain("pic00006.jpg");
    expect(within(app.pane(0)).getByText(/\d+ of 23 selected/)).toBeInTheDocument();
    await app.user.keyboard("{Control>}a{/Control}");
    expect(within(app.pane(0)).getByText(/23 of 23 selected/)).toBeInTheDocument();
  });
  test("Enter on a folder tile opens it", async () => {
    const app = await setup({ left: HOME });
    show(app, [entry("Dokumente", "dir"), ...pics(3)]);
    thumbsOn(app);
    await app.user.click(app.pane(0).querySelector('[role="grid"]') as HTMLElement);
    await app.user.keyboard("{Home}{ArrowRight}{Enter}");
    await waitFor(() => expect(activeTabOf(app.runtime.store.getState(), 0).path).toBe(DOCS));
  });
});

describe("loading and states (#43)", () => {
  test("RAW without a preview is unreadable; HEIC and HEIF retain symbol tiles", async () => {
    const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "unreadable" }));
    const app = await setupApp({ language: "en", left: DOCS, wrap: api => ({ ...api, thumbnailGet: gets }) });
    show(app, [entry("photo.CR3"), entry("phone.heic"), entry("phone.heif")]);
    thumbsOn(app);
    await waitFor(() => expect(within(app.pane(0)).getByText("Can’t be read")).toBeInTheDocument());
    expect(within(app.pane(0)).getAllByText("No preview")).toHaveLength(2);
    expect(gets).toHaveBeenCalledTimes(1);
    expect(gets.mock.calls[0]![1]).toMatch(/photo\.CR3$/);
  });

  test("asks for visible pictures only, never for folders or other formats, with one batch", async () => {
    const app = await setup();
    show(app, [entry("Sub", "dir"), entry("a.jpg"), entry("b.txt"), entry("c.svg"), entry("d.png"), entry("e.TIF")]);
    thumbsOn(app);
    await waitFor(() => expect(app.calls.gets.map(g => g.path.split("/").pop()).sort()).toEqual(["a.jpg", "c.svg", "d.png", "e.TIF"]));
    expect(new Set(app.calls.gets.map(g => g.batch)).size).toBe(1);
    expect(app.calls.gets.every(g => !g.allowRemote)).toBe(true);
  });
  test("footer counts Thumbnails x of y once pictures arrive", async () => {
    const app = await setup({ left: `${HOME}/Bilder` });
    thumbsOn(app);
    await app.runJobs();
    await waitFor(() => expect(app.pane(0).querySelectorAll(".tp img")).toHaveLength(3));
    expect(within(app.pane(0)).getByText(/Thumbnails 3 of 3/)).toBeInTheDocument();
  });
  test("unreadable, too large and unsupported files show their states with a caption", async () => {
    const app = await setup({ settings: { thumbMaxFileMb: 64 } });
    show(app, [entry("kaputt.jpg"), entry("riesig.jpg", "file", 70 * 1024 * 1024), entry("film.wmv"), entry("logo.svgz")]);
    thumbsOn(app);
    await app.runJobs();
    await waitFor(() => expect(within(app.pane(0)).getByText("Can’t be read")).toBeInTheDocument());
    expect(within(app.pane(0)).getByText("Larger than 64 MB")).toBeInTheDocument();
    expect(within(app.pane(0)).getAllByText("No preview")).toHaveLength(2);
    expect(app.calls.gets.some(g => g.path.endsWith("riesig.jpg"))).toBe(false);
  });
  test("leaving the folder or the mode cancels the running batch", async () => {
    const app = await setup();
    show(app, pics(30));
    thumbsOn(app);
    await waitFor(() => expect(app.calls.gets.length).toBeGreaterThan(0));
    const batch = app.calls.gets[0]!.batch;
    await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
    await waitFor(() => expect(app.calls.cancels).toContain(batch));
    app.calls.cancels.length = 0;
    show(app, pics(30));
    thumbsOn(app);
    await waitFor(() => expect(new Set(app.calls.gets.map(g => g.batch)).size).toBeGreaterThan(1));
    const second = app.calls.gets[app.calls.gets.length - 1]!.batch;
    act(() => app.runtime.controller.setViewMode(0, "details"));
    await waitFor(() => expect(app.calls.cancels).toContain(second));
  });
  test("reload thumbnails asks again under a new batch", async () => {
    const app = await setup();
    show(app, pics(2));
    thumbsOn(app);
    await app.runJobs();
    const before = app.calls.gets.length;
    act(() => app.runtime.controller.reloadThumbnails(0));
    await waitFor(() => expect(app.calls.gets.length).toBe(before + 2));
  });
});

describe("large folders (#43)", () => {
  test("only the tiles in and near the viewport are in the DOM, the focus tile stays", async () => {
    const app = await setup();
    show(app, pics(50_000));
    thumbsOn(app);
    const count = tiles(app).length;
    expect(count).toBeGreaterThan(0);
    expect(count).toBeLessThan(200);
    expect(app.calls.gets.length).toBeLessThanOrEqual(400);
    await app.user.click(app.pane(0).querySelector('[role="grid"]') as HTMLElement);
    await app.user.keyboard("{End}");
    expect(cur(app)).toBe("pic49999.jpg");
    expect(tiles(app).length).toBeLessThan(200);
  });
});

describe("remote locations (#43)", () => {
  test("ask: a hint and no download; the button loads this folder with allowRemote and limits", async () => {
    const app = await setup();
    goRemote(app, pics(3));
    thumbsOn(app);
    await waitFor(() => expect(screen.queryByText("Thumbnails are off on remote locations.")).not.toBeNull());
    expect(app.calls.gets).toHaveLength(0);
    await app.user.click(screen.getByRole("button", { name: "Load for this folder" }));
    await waitFor(() => expect(app.calls.gets.length).toBeGreaterThan(0));
    expect(app.calls.gets.every(g => g.allowRemote)).toBe(true);
    expect(screen.queryByText("Thumbnails are off on remote locations.")).toBeNull();
  });
  test("never: no hint, no request, only symbols", async () => {
    const app = await setup({ settings: { thumbRemote: "never" } });
    goRemote(app, pics(3));
    thumbsOn(app);
    await app.runJobs();
    expect(screen.queryByText("Thumbnails are off on remote locations.")).toBeNull();
    expect(app.calls.gets).toHaveLength(0);
  });
  test("always: loads without asking", async () => {
    const app = await setup({ settings: { thumbRemote: "always" } });
    goRemote(app, pics(3));
    thumbsOn(app);
    await waitFor(() => expect(app.calls.gets.length).toBe(3));
    expect(app.calls.gets.every(g => g.allowRemote)).toBe(true);
    expect(screen.queryByText("Thumbnails are off on remote locations.")).toBeNull();
  });
});

describe("settings (#43)", () => {
  test("group Thumbnails on the File list page with the five settings, found by search", async () => {
    const app = await setup();
    await app.user.keyboard("{Control>},{/Control}");
    const dialog = app.dialog();
    await app.user.click(within(dialog).getByRole("tab", { name: /File list/ }));
    expect(within(dialog).getByText("Thumbnails", { selector: "h3, h4, legend, .group-title, *" })).toBeInTheDocument();
    for (const label of ["Default size", "Remember view per folder", "Largest image to read", "On remote locations", "Cache size limit"]) {
      expect(within(dialog).getAllByText(label).length).toBeGreaterThan(0);
    }
    await app.user.type(within(dialog).getByPlaceholderText(/Search settings/), "cache");
    expect(dialog.textContent).toContain("Cache size limit");
    expect(dialog.textContent).not.toContain("Show permissions");
  });
  test("changed values count as Modified and cache clearing asks first", async () => {
    const app = await setup();
    const clear = vi.spyOn(app.api, "thumbnailCacheClear");
    await app.user.keyboard("{Control>},{/Control}");
    const dialog = app.dialog();
    await app.user.click(within(dialog).getByRole("tab", { name: /File list/ }));
    await app.user.selectOptions(within(dialog).getByLabelText("On remote locations"), "never");
    expect(app.runtime.store.getState().settings.thumbRemote).toBe("never");
    expect(within(dialog).getByRole("button", { name: /Modified \(1\)/ })).toBeInTheDocument();
    await app.user.click(within(dialog).getByRole("button", { name: /Clear thumbnail cache/ }));
    expect(clear).not.toHaveBeenCalled();
    await app.user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(clear).not.toHaveBeenCalled();
    await app.user.click(within(dialog).getByRole("button", { name: /Clear thumbnail cache/ }));
    await app.user.click(within(dialog).getByRole("button", { name: "Clear now" }));
    await waitFor(() => expect(clear).toHaveBeenCalledTimes(1));
  });
});

describe("review findings THUMB-001..006 (#43)", () => {
  const profile = (id: string) => ({ profile: { id, name: "NAS", protocol: "sftp", host: "nas" } as never, connected: true, endpoint: "" });
  const goTo = (app: App, path: string, entries: Entry[]) => {
    act(() => app.runtime.store.dispatch({ type: "window", w: 0, update: win => ({ ...win, tabs: win.tabs.map((t, i) => (i === win.activeTab ? { ...t, path } : t)) }) }));
    act(() => app.runtime.store.dispatch({ type: "listing", w: 0, path, entries }));
  };

  test("THUMB-001: a native drop onto a folder tile targets that folder", async () => {
    let fire: (e: NativeDropEvent) => void = () => {};
    const app = await setupApp({ language: "en", left: DOCS, right: DOWNLOADS, wrap: api => ({ ...api, onNativeDrop: h => { fire = h; return () => {}; } }) });
    const path = activeTabOf(app.runtime.store.getState(), 0).path;
    act(() => app.runtime.store.dispatch({ type: "listing", w: 0, path, entries: [entry("Alben", "dir"), ...pics(3)] }));
    act(() => app.runtime.controller.setViewMode(0, "thumbs"));
    const spy = vi.fn<(x: number, y: number) => Element | null>();
    (document as unknown as { elementFromPoint: typeof spy }).elementFromPoint = spy;
    try {
      spy.mockReturnValue(app.pane(0).querySelector('.tile[aria-label="Alben"]'));
      act(() => fire({ type: "over", paths: ["/tmp/ext/a.txt"], x: 10, y: 10 }));
      expect(app.runtime.store.getState().drag).toMatchObject({ external: true, folder: { name: "Alben" } });
      await act(async () => fire({ type: "drop", paths: ["/tmp/ext/a.txt"], x: 10, y: 10 }));
      expect(app.runtime.store.getState().dialog).toMatchObject({ kind: "transfer", plan: { destination: `${path}/Alben` } });
    } finally {
      delete (document as unknown as { elementFromPoint?: unknown }).elementFromPoint;
    }
  });

  test("THUMB-002: after changing the largest image the new batch starts only once the setting is saved, and too large tiles are asked again", async () => {
    const events: string[] = [];
    const app = await setupApp({
      language: "en", left: DOCS, right: DOWNLOADS, settings: { thumbMaxFileMb: 64 },
      wrap: (api): DualfileApi => ({
        ...api,
        saveSettings: async settings => { events.push(`save:${settings.thumbMaxFileMb}`); return api.saveSettings(settings); },
        thumbnailGet: (batch, path, allowRemote) => { events.push(`get:${path.split("/").pop()}`); return api.thumbnailGet(batch, path, allowRemote); },
      }),
    });
    show(app, [entry("big.jpg", "file", 100 * MB)]);
    act(() => app.runtime.controller.setViewMode(0, "thumbs"));
    await waitFor(() => expect(within(app.pane(0)).getByText("Larger than 64 MB")).toBeInTheDocument());
    expect(events).not.toContain("get:big.jpg");
    act(() => app.runtime.controller.updateSettings(s => ({ ...s, thumbMaxFileMb: 256 })));
    await waitFor(() => expect(events).toContain("get:big.jpg"));
    expect(events).toContain("save:256");
    expect(events.indexOf("save:256")).toBeLessThan(events.indexOf("get:big.jpg"));
    await waitFor(() => expect(within(app.pane(0)).queryByText("Larger than 64 MB")).toBeNull());
  });

  test("THUMB-003: a remote folder keeps its view after reconnecting (new connection id, same profile)", async () => {
    const app = await setup();
    const connect = (id: string) => act(() => app.runtime.store.dispatch({ type: "connections", entries: [], remote: { [id]: profile("p1") } }));
    connect("c1");
    goTo(app, "sftp:c1!/photos", pics(3));
    act(() => app.runtime.controller.setViewMode(0, "thumbs"));
    act(() => app.runtime.controller.setThumbSize(0, "l"));
    await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
    expect(app.runtime.store.getState().view[0].mode).toBe("details");
    connect("c2");
    goTo(app, "sftp:c2!/photos", pics(3));
    await waitFor(() => expect(app.runtime.store.getState().view[0]).toMatchObject({ mode: "thumbs", size: "l" }));
  });

  test("THUMB-006: size is remembered even when the folder is switched to details", async () => {
    const app = await setup();
    act(() => app.runtime.controller.setThumbSize(0, "l"));
    act(() => app.runtime.controller.setViewMode(0, "details"));
    await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
    await act(async () => { await app.runtime.controller.navigateTo(0, DOCS); });
    expect(app.runtime.store.getState().view[0]).toMatchObject({ mode: "details", size: "l" });
    act(() => app.runtime.controller.setViewMode(0, "thumbs"));
    expect(app.runtime.controller.thumbSizeOf(0)).toBe("l");
    expect(JSON.parse(localStorage.getItem(VIEW_STORAGE_KEY)!)).toEqual([[expect.stringContaining("Dokumente"), "thumbs", "l"]]);
  });

  describe("THUMB-005: the cursor is revealed", () => {
    const tops = new WeakMap<Element, number>();
    const protoTop = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop")!;
    const protoClient = Object.getOwnPropertyDescriptor(Element.prototype, "clientHeight")!;
    const protoOffset = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetHeight")!;
    beforeEach(() => {
      Object.defineProperty(HTMLElement.prototype, "scrollTop", { configurable: true, get() { return this.classList.contains("thumbs") ? tops.get(this) ?? 0 : protoTop.get!.call(this); }, set(v: number) { if (this.classList.contains("thumbs")) tops.set(this, v); } });
      Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return this.classList.contains("thumbs") ? 400 : protoClient.get!.call(this); } });
      Object.defineProperty(HTMLElement.prototype, "offsetHeight", { configurable: true, get() { return this.classList.contains("tile") ? 120 : protoOffset.get!.call(this); } });
    });
    afterEach(() => {
      delete (HTMLElement.prototype as unknown as Record<string, unknown>).scrollTop;
      delete (HTMLElement.prototype as unknown as Record<string, unknown>).clientHeight;
      delete (HTMLElement.prototype as unknown as Record<string, unknown>).offsetHeight;
    });
    const focusAt = (app: App, focus: number) => act(() => app.runtime.store.dispatch({ type: "selection", w: 0, update: s => ({ ...s, focus }) }));
    const grid = (app: App) => app.pane(0).querySelector<HTMLElement>(".thumbs")!;
    const expectVisible = (app: App, index: number) => {
      const el = grid(app);
      const top = THUMB_PAD + Math.floor(index / 5) * (120 + THUMB_GAP);
      expect(el.scrollTop).toBeGreaterThan(0);
      expect(top).toBeGreaterThanOrEqual(el.scrollTop);
      expect(top + 120).toBeLessThanOrEqual(el.scrollTop + 400);
    };

    test("switching from details with a far cursor scrolls the grid to it", async () => {
      const app = await setup();
      show(app, pics(200));
      focusAt(app, 150);
      thumbsOn(app);
      await waitFor(() => expectVisible(app, 150));
    });
    test("End on the last entry reveals it again after the grid was scrolled away", async () => {
      const app = await setup();
      show(app, pics(200));
      focusAt(app, 200);
      thumbsOn(app);
      await waitFor(() => expectVisible(app, 200));
      act(() => { grid(app).scrollTop = 0; });
      fireEvent.keyDown(grid(app), { key: "End" });
      await waitFor(() => expectVisible(app, 200));
    });
    test("scrolling by hand does not snap back to the cursor", async () => {
      const app = await setup();
      show(app, pics(200));
      focusAt(app, 150);
      thumbsOn(app);
      await waitFor(() => expectVisible(app, 150));
      act(() => { grid(app).scrollTop = 0; fireEvent.scroll(grid(app)); });
      show(app, pics(200));
      await act(async () => { await new Promise(r => setTimeout(r, 30)); });
      expect(grid(app).scrollTop).toBe(0);
    });
    test("reverse: switching from thumbnails to details scrolls the detail list to the cursor row", async () => {
      const app = await setup();
      show(app, pics(200));
      focusAt(app, 150);
      thumbsOn(app);
      const scrolled = vi.fn();
      Element.prototype.scrollIntoView = function (this: Element) { scrolled(this.id); };
      try {
        act(() => app.runtime.controller.setViewMode(0, "details"));
        await waitFor(() => expect(scrolled).toHaveBeenCalledWith("pane0-row-150"));
      } finally {
        delete (Element.prototype as unknown as Record<string, unknown>).scrollIntoView;
      }
    });
  });
});

describe("frozen p2 regressions (#43)", () => {
  test.each(["ask", "never", "always"] as const)("network mount uses %s policy after remote_off", async mode => {
    const gets = vi.fn<DualfileApi["thumbnailGet"]>(async (_batch, _path, allow) => ({ status: allow ? "unreadable" : "remote_off" }));
    const app = await setupApp({ language: "en", left: DOCS, settings: { thumbRemote: mode }, wrap: api => ({ ...api, thumbnailGet: gets }) });
    show(app, pics(2));
    thumbsOn(app);
    await waitFor(() => expect(gets).toHaveBeenCalled());
    if (mode === "ask") {
      await app.user.click(await screen.findByRole("button", { name: "Load for this folder" }));
    }
    if (mode !== "never") await waitFor(() => expect(gets.mock.calls.filter(c => c[2])).toHaveLength(2));
    else {
      await app.runJobs();
      expect(gets.mock.calls.every(c => !c[2])).toBe(true);
      expect(screen.queryByRole("note")).toBeNull();
      expect(app.pane(0).querySelector("[aria-busy=true]")).toBeNull();
      expect(app.pane(0).textContent).toContain("Thumbnails off (remote)");
    }
    await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
    expect(screen.queryByText("Thumbnails are off on remote locations.")).toBeNull();
  });

  test("initial batch waits for a pending Details limit save to be acknowledged", async () => {
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    let block = false;
    const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "unreadable" }));
    const app = await setupApp({ language: "en", left: DOCS, settings: { thumbMaxFileMb: 64 }, wrap: api => ({ ...api,
      thumbnailGet: gets,
      saveSettings: async settings => { if (block) await pending; return api.saveSettings(settings); },
    }) });
    block = true;
    show(app, [entry("big.jpg", "file", 100 * MB)]);
    act(() => app.runtime.controller.updateSettings(s => ({ ...s, thumbMaxFileMb: 256 })));
    thumbsOn(app);
    await act(async () => { await Promise.resolve(); });
    expect(gets).not.toHaveBeenCalled();
    await act(async () => { release(); await pending; });
    await waitFor(() => expect(gets).toHaveBeenCalledTimes(1));
  });

  test("failed strict synchronization still loads and reload retries saving", async () => {
    let fail = false;
    const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "unreadable" }));
    const app = await setupApp({ language: "en", left: `${HOME}/Bilder`, wrap: api => ({ ...api,
      thumbnailGet: gets,
      saveSettings: async settings => { if (fail) throw new Error("save blocked"); return api.saveSettings(settings); },
    }) });
    const save = vi.spyOn(app.runtime.controller, "saveNow");
    fail = true;
    act(() => app.runtime.controller.updateSettings(s => ({ ...s, thumbCacheLimitMb: 1024 })));
    thumbsOn(app);
    await waitFor(() => expect(app.runtime.store.getState().toasts.some(t => t.text.includes("save blocked"))).toBe(true));
    await waitFor(() => expect(gets).toHaveBeenCalledTimes(3));
    expect(save).toHaveBeenCalledTimes(1);
    fail = false;
    act(() => app.runtime.controller.reloadThumbnails(0));
    await waitFor(() => expect(gets).toHaveBeenCalledTimes(6));
    expect(save).toHaveBeenCalledTimes(2);
  });

  test("archive pictures request thumbnails and unsupported entries stay symbols", async () => {
    const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "ok", mime: "image/png", bytes: [1], width: 1, height: 1 }));
    const app = await setupApp({ language: "en", left: DOCS, wrap: api => ({ ...api, thumbnailGet: gets }) });
    const path = `archive:${DOCS}/photos.zip!/`;
    act(() => app.runtime.store.dispatch({ type: "window", w: 0, update: win => ({ ...win, tabs: win.tabs.map((t, i) => i === win.activeTab ? { ...t, path } : t) }) }));
    show(app, [...pics(1), entry("logo.svgz"), entry("clip.mp4")]);
    thumbsOn(app);
    await waitFor(() => expect(app.pane(0).querySelectorAll(".tp img")).toHaveLength(1));
    expect(gets).toHaveBeenCalledTimes(1);
    expect(gets.mock.calls[0]![1]).toContain("photos.zip!/pic00000.jpg");
  });
});

test("persistent cancellation ends as Can’t be read and reload retries unreadable", async () => {
  let calls = 0;
  const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: ++calls <= 24 ? "cancelled" : "unreadable" }));
  const app = await setupApp({ language: "en", left: `${HOME}/Bilder`, wrap: api => ({ ...api, thumbnailGet: gets }) });
  thumbsOn(app);
  await waitFor(() => expect(app.pane(0).textContent).toContain("Can’t be read"));
  await waitFor(() => expect(app.pane(0).querySelector("[aria-busy=true]")).toBeNull());
  const before = gets.mock.calls.length;
  expect(before).toBeLessThanOrEqual(12);
  act(() => app.runtime.controller.reloadThumbnails(0));
  await waitFor(() => expect(gets.mock.calls.length).toBeGreaterThan(before));
  await waitFor(() => expect(app.pane(0).querySelector("[aria-busy=true]")).toBeNull());
  expect(gets.mock.calls.length - before).toBeLessThanOrEqual(12);
});
test("confirmed limits avoid strict saves on navigation and reload", async () => {
  const app = await setup({ settings: { thumbRememberView: false } });
  const save = vi.spyOn(app.runtime.controller, "saveNow");
  show(app, pics(1)); thumbsOn(app);
  await waitFor(() => expect(app.calls.gets).toHaveLength(1));
  expect(save).toHaveBeenCalledTimes(1);
  act(() => app.runtime.controller.reloadThumbnails(0));
  await waitFor(() => expect(app.calls.gets).toHaveLength(2));
  await act(async () => { await app.runtime.controller.navigateTo(0, HOME); });
  show(app, pics(1));
  expect(save).toHaveBeenCalledTimes(1);
  act(() => app.runtime.controller.updateSettings(s => ({ ...s, thumbCacheLimitMb: 1024 })));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
});
test("newerVersion skips strict persistence and still loads", async () => {
  const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "unreadable" }));
  const app = await setupApp({ language: "en", left: DOCS, wrap: api => ({ ...api,
    loadSettings: async () => { const loaded = await api.loadSettings(); return { ...loaded, outcome: { kind: "newerVersion", version: 999 } }; },
    thumbnailGet: gets,
  }) });
  const save = vi.spyOn(app.runtime.controller, "saveNow");
  show(app, pics(1)); thumbsOn(app);
  await waitFor(() => expect(gets).toHaveBeenCalledTimes(1));
  expect(save).not.toHaveBeenCalled();
});

test("local videos request the shared pipeline and missing ffmpeg stays a symbol", async () => {
  const gets = vi.fn<DualfileApi["thumbnailGet"]>(async () => ({ status: "unsupported" }));
  const app = await setupApp({ language: "en", left: DOCS, wrap: api => ({ ...api, thumbnailGet: gets, systemCheck: async () => ({ ...await api.systemCheck(), ffmpeg: false, distro: "fed" as const }) }) });
  show(app, [entry("clip.mp4")]);
  thumbsOn(app);
  await waitFor(() => expect(gets).toHaveBeenCalledTimes(1));
  await waitFor(() => expect(app.pane(0).querySelector("[aria-busy=true]")).toBeNull());
  expect(within(app.pane(0)).getByText("No preview")).toBeInTheDocument();
  expect(await within(app.pane(0)).findByText("sudo dnf install ffmpeg-free")).toBeInTheDocument();
  await app.user.click(within(app.pane(0)).getByRole("button", { name: "Open system check" }));
  expect(await screen.findByRole("table", { name: "Helper programs" })).toBeInTheDocument();
  expect(app.pane(0).textContent).not.toContain("Can’t be read");
});

test("remote videos never request previews even with always enabled", async () => {
  const app = await setup({ settings: { thumbRemote: "always" } });
  goRemote(app, [entry("clip.mp4")]);
  thumbsOn(app);
  await app.runJobs();
  expect(app.calls.gets).toHaveLength(0);
});
