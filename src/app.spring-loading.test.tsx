import { act, createEvent, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import { activeTabOf, visibleEntries } from "./app/state";
import type { NativeDropEvent } from "./ipc/api";
import { DOCS, DOWNLOADS, HOME, setupApp } from "./test-utils";

/** #79: Spring-Loading, Pfadabschnitte als Ablageziele, Drag-Overlay. */

type App = Awaited<ReturnType<typeof setupApp>>;
const ARCHIVE = `archive:${DOWNLOADS}/rezept-paket.tar.gz!/`;
const transfer = () => ({ setData: vi.fn(), effectAllowed: "", dropEffect: "" });
const pathOf = (app: App, w: 0 | 1) => activeTabOf(app.runtime.store.getState(), w).path;
const dragOf = (app: App) => app.runtime.store.getState().drag;
const lastToast = (app: App) => app.runtime.store.getState().toasts.at(-1)?.text;
const advance = async (ms: number) => { await act(async () => { await vi.advanceTimersByTimeAsync(ms); }); };
const hint = () => document.querySelector<HTMLElement>(".drag-hint");
const place = (key: string) => document.querySelector<HTMLElement>(`[data-place-key="${key}"]`)!;
const crumb = (app: App, w: 0 | 1, name: string | RegExp = "demo") => within(app.pane(w).querySelector<HTMLElement>(".crumb-path")!).getByRole("button", { name });
const startDrag = (app: App, w: 0 | 1, name: string) => fireEvent.dragStart(app.row(w, name), { dataTransfer: transfer() });

afterEach(() => { vi.useRealTimers(); localStorage.clear(); });

// jsdom kennt kein DragEvent: Umschalt, Zeigerposition und relatedTarget von Hand setzen.
function over(target: HTMLElement, options: { shift?: boolean; type?: "dragOver" | "dragEnter"; x?: number; y?: number } = {}) {
  const dataTransfer = transfer();
  const event = createEvent[options.type ?? "dragOver"](target, { dataTransfer, clientX: options.x ?? 0, clientY: options.y ?? 0 });
  Object.defineProperty(event, "shiftKey", { value: options.shift === true });
  fireEvent(target, event);
  return { event, dataTransfer };
}
function dropOn(target: HTMLElement, shift = false) {
  const event = createEvent.drop(target, { dataTransfer: transfer() });
  Object.defineProperty(event, "shiftKey", { value: shift });
  fireEvent(target, event);
  return event;
}
/** dragleave wie WebKit: ohne relatedTarget, nur mit Zeigerposition. */
function leaveAt(target: HTMLElement, x: number, y: number) {
  const event = createEvent.dragLeave(target);
  Object.defineProperties(event, { clientX: { value: x }, clientY: { value: y }, relatedTarget: { value: null } });
  fireEvent(target, event);
}
/** dragleave mit eindeutigem relatedTarget (Element außerhalb des Ziels). */
function leaveTo(target: HTMLElement, related: Element) {
  const event = createEvent.dragLeave(target);
  Object.defineProperty(event, "relatedTarget", { value: related });
  fireEvent(target, event);
}
const rect = (target: HTMLElement) => vi.spyOn(target, "getBoundingClientRect").mockReturnValue({ left: 10, right: 100, top: 10, bottom: 60, x: 10, y: 10, width: 90, height: 50, toJSON: () => ({}) });
async function readOnlyDrive(app: App, path: string) {
  act(() => app.base.devPlug({ path, name: "Nur lesen", kind: "partition", mounted: true, readOnly: true }));
  await act(async () => { await app.runtime.controller.refreshPlaces(); });
}
const tile = (app: App, w: 0 | 1, name: string) => {
  const index = visibleEntries(app.runtime.store.getState(), w).findIndex(e => e.name === name);
  return app.pane(w).querySelector<HTMLElement>(`.tile[data-entry-index="${index}"]`)!;
};

describe("Pfadabschnitte als Ablageziele", () => {
  test("Brotkrumen-Drop ohne Umschalt öffnet „Kopieren“ mit dem Abschnitt als Ziel", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    startDrag(app, 0, "notizen.txt");
    const target = crumb(app, 1);
    const enter = over(target, { type: "dragEnter" });
    expect(enter.event.defaultPrevented).toBe(true); // WebKit braucht ein abgebrochenes dragenter
    const moved = over(target);
    expect(moved.event.defaultPrevented).toBe(true);
    expect(moved.dataTransfer.dropEffect).toBe("copy");
    expect(target).toHaveClass("drop-into");
    expect(dragOf(app)?.folder).toEqual({ w: 1, name: "demo", path: HOME });
    expect(hint()).toHaveTextContent(`Kopieren nach ${HOME}`);
    dropOn(target);
    expect(app.dialog()).toHaveAccessibleName("Kopieren");
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(HOME);
    expect(dragOf(app)).toBeNull();
  });

  test("Brotkrumen-Drop mit Umschalt öffnet „Verschieben“ mit dem Abschnitt als Ziel", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    startDrag(app, 0, "notizen.txt");
    const target = crumb(app, 1);
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    const moved = over(target, { shift: true });
    expect(moved.dataTransfer.dropEffect).toBe("move");
    expect(hint()).toHaveTextContent(`Verschieben nach ${HOME}`);
    dropOn(target, true);
    expect(app.dialog()).toHaveAccessibleName("Verschieben");
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(HOME);
  });

  test("Brotkrume eines übergeordneten Ordners im Quellfenster ist ebenfalls Ziel (nach oben verschieben)", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    startDrag(app, 0, "notizen.txt");
    expect(over(crumb(app, 0)).event.defaultPrevented).toBe(true);
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    dropOn(crumb(app, 0), true);
    expect(app.dialog()).toHaveAccessibleName("Verschieben");
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(HOME);
  });

  test("der eigene Quellordner im Quellfenster ist kein Ziel: kein Hinweis, Drag bleibt unberührt, Ablegen tut nichts", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    startDrag(app, 0, "notizen.txt");
    const own = crumb(app, 0, "Dokumente");
    over(own);
    expect(own).not.toHaveClass("drop-into");
    expect(dragOf(app)?.hover ?? null).toBeNull();
    expect(hint()).toBeNull();
    const before = dragOf(app);
    let handled = true;
    act(() => { handled = app.runtime.controller.dropOnPath(0, DOCS); });
    expect(handled).toBe(false);
    expect(dragOf(app)).toBe(before);
    dropOn(own);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("Brotkrume innerhalb des gezogenen Ordners: nicht ablegbar, es entsteht kein Drop und kein Transfer", async () => {
    const app = await setupApp({ left: HOME, right: `${HOME}/Projekte/dualfile` });
    startDrag(app, 0, "Projekte");
    const target = crumb(app, 1, "Projekte");
    const moved = over(target);
    expect(moved.event.defaultPrevented).toBe(false);
    expect(moved.dataTransfer.dropEffect).toBe("none");
    expect(target).not.toHaveClass("drop-into");
    expect(hint()).toHaveTextContent("Hier nicht ablegbar");
    expect(hint()).not.toHaveTextContent("Kopieren nach");
    dropOn(target); // ein Browser liefert dieses drop nicht; auch ein künstliches darf nichts auslösen
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(app.runtime.store.getState().jobs.jobs).toHaveLength(0);
  });

  test("Brotkrume in einem Archiv: Ablegen zeigt weiter die Schreibschutz-Meldung statt eines Transfers", async () => {
    const app = await setupApp({ left: DOCS, right: `${ARCHIVE}rezepte` });
    startDrag(app, 0, "notizen.txt");
    const target = crumb(app, 1, /rezept-paket/);
    expect(over(target).event.defaultPrevented).toBe(true);
    expect(target).not.toHaveClass("drop-into");
    expect(hint()).toHaveTextContent("Ziel ist schreibgeschützt");
    expect(hint()).not.toHaveTextContent("Kopieren nach");
    dropOn(target);
    expect(lastToast(app)).toContain("schreibgeschützt");
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("Spring-Loading wechselt das Gegenüber-Fenster", () => {
  test("Zeiger verlässt das Fenster (#191): kein Wechsel bei Zeile, Brotkrume und Seitenleiste; beim Zurückkommen wieder", async () => {
    let fire: (e: NativeDropEvent) => void = () => {};
    const app = await setupApp({ left: DOCS, right: DOWNLOADS, wrap: api => ({ ...api, onNativeDrop: h => { fire = h; return () => {}; } }) });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    for (const target of [() => crumb(app, 1), () => place("xdg:home")]) {
      over(target());
      expect(target()).toHaveClass("spring-loading");
      act(() => fire({ type: "left", paths: [], x: 0, y: 0 }));
      expect(target()).not.toHaveClass("spring-loading");
      expect(dragOf(app)).toMatchObject({ over: null, folder: null, hover: null });
      await advance(3000);
      expect(pathOf(app, 1)).toBe(DOWNLOADS);
    }
    over(crumb(app, 1));
    await advance(1250);
    expect(pathOf(app, 1)).toBe(HOME);
    over(app.row(1, "Bilder"));
    act(() => fire({ type: "left", paths: [], x: 0, y: 0 }));
    await advance(3000);
    expect(pathOf(app, 1)).toBe(HOME);
    over(app.row(1, "Bilder"));
    await advance(1250);
    expect(pathOf(app, 1)).toBe(`${HOME}/Bilder`);
  });

  test("Ordnerzeile: kein Wechsel vor Ablauf, danach wechselt das Gegenüber-Fenster in den Ordner", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "Bilder");
    over(target, { type: "dragEnter" });
    expect(target).toHaveClass("spring-loading");
    await advance(1249);
    expect(pathOf(app, 1)).toBe(HOME);
    over(target); // wiederholtes dragover startet die Wartezeit nicht neu
    await advance(1);
    expect(pathOf(app, 1)).toBe(`${HOME}/Bilder`);
    expect(pathOf(app, 0)).toBe(DOCS);
    expect(app.row(0, "notizen.txt")).toBeInTheDocument();
  });

  test("Ordnerkachel: kein Wechsel vor Ablauf, danach wechselt das Gegenüber-Fenster in den Ordner", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    act(() => app.runtime.controller.setViewMode(1, "thumbs"));
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = tile(app, 1, "Bilder");
    over(target, { type: "dragEnter" });
    expect(target).toHaveClass("spring-loading");
    await advance(1249);
    expect(pathOf(app, 1)).toBe(HOME);
    await advance(1);
    expect(pathOf(app, 1)).toBe(`${HOME}/Bilder`);
    expect(pathOf(app, 0)).toBe(DOCS);
  });

  test("Brotkrume: kein Wechsel vor Ablauf, danach wechselt das Gegenüber-Fenster zum Abschnitt", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = crumb(app, 1);
    over(target);
    expect(target).toHaveClass("spring-loading");
    await advance(1249);
    expect(pathOf(app, 1)).toBe(DOWNLOADS);
    await advance(1);
    expect(pathOf(app, 1)).toBe(HOME);
    expect(pathOf(app, 0)).toBe(DOCS);
  });

  test("Seitenleisten-Ort: kein Wechsel vor Ablauf, danach wechselt das Gegenüber-Fenster zum Ort", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = place("xdg:home");
    over(target);
    expect(target).toHaveClass("spring-loading");
    await advance(1249);
    expect(pathOf(app, 1)).toBe(DOWNLOADS);
    await advance(1);
    expect(pathOf(app, 1)).toBe(HOME);
    expect(pathOf(app, 0)).toBe(DOCS);
  });

  test("Seitenleisten-Ort: Ziel ist das Fenster gegenüber der Drag-Quelle, nicht das aktive Fenster", async () => {
    const app = await setupApp({ left: DOWNLOADS, right: DOCS });
    vi.useFakeTimers();
    startDrag(app, 1, "notizen.txt");
    act(() => app.runtime.controller.setActive(1));
    over(place("xdg:home"));
    await advance(1250);
    expect(pathOf(app, 0)).toBe(HOME);
    expect(pathOf(app, 1)).toBe(DOCS);
  });

  test("Seitenleisten-Ort mit veraltetem Remote-Pfad wechselt über navigatePlace zur aktuellen Wurzel", async () => {
    const saved = "sftp:stale!/";
    const app = await setupApp({ left: DOCS, right: HOME, settings: { bookmarks: [{ path: saved, name: "Entfernt", color: "#123456", order: 0 }] } });
    const { newSshProfile } = await import("./components/dialogs/ConnectionProfileForm");
    await act(async () => {
      const connection = await app.api.connectionSave({ ...newSshProfile(), name: "Live", host: "host", user: "demo" });
      const connected = await app.api.connectionConnect(connection.profile.id, "demo");
      if (connected.state === "needsTrust") await app.api.connectionTrust(connection.profile.id, "once", connected.fingerprint);
      await app.runtime.controller.refreshConnections();
    });
    const state = app.runtime.store.getState();
    const live = state.connections.find(c => c.connected)!;
    const remote = Object.values(state.remoteConnections).find(c => c.connected)!;
    act(() => app.runtime.store.dispatch({ type: "connections", entries: state.connections, remote: { ...state.remoteConnections, stale: { ...remote, connected: false } } }));
    const list = vi.spyOn(app.api, "list");
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(place(`bookmark:${saved}`));
    await advance(1250);
    expect(list).toHaveBeenCalledWith(live.root);
    expect(list).not.toHaveBeenCalledWith(saved);
    expect(pathOf(app, 1)).toBe(live.root);
  });

  test("Zielwechsel startet die Wartezeit neu; nach dem Wechsel läuft sie für das neue Ziel erneut", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(app.row(1, "Bilder"));
    await advance(1000);
    over(app.row(1, "Projekte"));
    expect(app.row(1, "Bilder")).not.toHaveClass("spring-loading");
    await advance(1000);
    expect(pathOf(app, 1)).toBe(HOME);
    await advance(250);
    expect(pathOf(app, 1)).toBe(`${HOME}/Projekte`);
    over(app.row(1, "dualfile"));
    await advance(1249);
    expect(pathOf(app, 1)).toBe(`${HOME}/Projekte`);
    await advance(1);
    expect(pathOf(app, 1)).toBe(`${HOME}/Projekte/dualfile`);
  });

  test("nach dem Wechsel sind Ordnerziel, Hover und Overlay zurückgesetzt, bis das nächste dragover neu bewertet", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(app.row(1, "Projekte"));
    expect(hint()).toHaveTextContent(`Kopieren nach ${HOME}/Projekte`);
    await advance(1250);
    expect(pathOf(app, 1)).toBe(`${HOME}/Projekte`);
    expect(dragOf(app)).toMatchObject({ folder: null, hover: null, spring: null, over: null });
    expect(hint()).toBeNull();
    // Ablegen auf der freien Fläche meint jetzt den neuen Ordner, nicht mehr das alte Ziel.
    over(app.pane(1));
    expect(hint()).toHaveTextContent(`Kopieren nach ${HOME}/Projekte`);
    dropOn(app.pane(1));
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(`${HOME}/Projekte`);
  });

  test("schlägt der Wechsel fehl, wird bei stehendem Zeiger nicht erneut versucht; erst nach Verlassen wieder", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    const baseList = app.api.list.bind(app.api);
    const list = vi.spyOn(app.api, "list").mockImplementation(async p => { if (p === `${HOME}/Bilder`) throw new Error("nicht lesbar"); return baseList(p); });
    const tries = () => list.mock.calls.filter(([p]) => p === `${HOME}/Bilder`).length;
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "Bilder");
    over(target);
    await advance(1250);
    expect(pathOf(app, 1)).toBe(HOME);
    expect(tries()).toBe(1);
    over(target);
    expect(target).not.toHaveClass("spring-loading");
    await advance(3000);
    expect(tries()).toBe(1);
    leaveTo(target, app.pane(0));
    over(target);
    expect(target).toHaveClass("spring-loading");
    await advance(1250);
    expect(tries()).toBe(2);
  });

  test("ändert der Wechsel den Pfad nicht, wird ebenfalls nicht erneut scharf gestellt", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    const baseList = app.api.list.bind(app.api);
    const list = vi.spyOn(app.api, "list").mockImplementation(async p => baseList(p === `${HOME}/Bilder` ? HOME : p));
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(app.row(1, "Bilder"));
    await advance(1250);
    over(app.row(1, "Bilder"));
    await advance(3000);
    expect(list.mock.calls.filter(([p]) => p === `${HOME}/Bilder`)).toHaveLength(1);
    expect(pathOf(app, 1)).toBe(HOME);
  });
});

describe("Spring-Loading: Abbruch der Wartezeit", () => {
  async function waiting() {
    const app = await setupApp({ left: DOCS, right: HOME });
    const list = vi.spyOn(app.api, "list");
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "Bilder");
    over(target, { type: "dragEnter" });
    await advance(600);
    const untouched = async () => {
      await advance(3000);
      expect(list).not.toHaveBeenCalledWith(`${HOME}/Bilder`);
      expect(pathOf(app, 1)).toBe(HOME);
      expect(vi.getTimerCount()).toBe(0);
    };
    return { app, target, untouched };
  }

  test("Verlassen des Ziels bricht die Wartezeit ab", async () => {
    const { app, target, untouched } = await waiting();
    leaveTo(target, app.pane(0));
    expect(target).not.toHaveClass("spring-loading");
    expect(hint()).toBeNull();
    await untouched();
  });

  test("Weiterziehen auf die freie Fläche des Fensters bricht die Wartezeit ab", async () => {
    const { app, target, untouched } = await waiting();
    over(app.pane(1));
    expect(target).not.toHaveClass("spring-loading");
    await untouched();
  });

  test("drop bricht die Wartezeit ab", async () => {
    const { app, target, untouched } = await waiting();
    dropOn(target);
    expect(app.dialog()).toHaveAccessibleName("Kopieren");
    await untouched();
  });

  test("dragend bricht die Wartezeit ab", async () => {
    const { app, untouched } = await waiting();
    fireEvent.dragEnd(app.row(0, "notizen.txt"));
    expect(dragOf(app)).toBeNull();
    await untouched();
  });

  test("Escape bricht die Wartezeit und den Drag ab", async () => {
    const { app, untouched } = await waiting();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(dragOf(app)).toBeNull();
    expect(hint()).toBeNull();
    await untouched();
  });

  test("ein neuer dragstart bricht eine noch laufende Wartezeit ab", async () => {
    const { app, untouched } = await waiting();
    startDrag(app, 0, "notizen.txt");
    expect(dragOf(app)?.spring ?? null).toBeNull();
    await untouched();
  });

  test("Unmount/dispose räumt den Timer ab (kein Leck)", async () => {
    const { app, untouched } = await waiting();
    app.view.unmount();
    await untouched();
  });

  test("ein spätes dragleave des alten Ziels bricht das neue Ziel nicht ab", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const old = app.row(1, "Bilder"), next = app.row(1, "Projekte");
    over(old, { type: "dragEnter" });
    await advance(500);
    over(next, { type: "dragEnter" });
    leaveTo(old, next);
    await advance(1250);
    expect(pathOf(app, 1)).toBe(`${HOME}/Projekte`);
  });
});

describe("Spring-Loading: dragleave ohne relatedTarget (WebKit)", () => {
  const cases = [
    { name: "Ordnerzeile", right: HOME, pick: (app: App) => app.row(1, "Bilder"), goal: `${HOME}/Bilder` },
    { name: "Brotkrume", right: DOWNLOADS, pick: (app: App) => crumb(app, 1), goal: HOME },
    { name: "Seitenleisten-Ort", right: DOWNLOADS, pick: () => place("xdg:home"), goal: HOME },
  ];
  test.each(cases)("$name: Zeiger innerhalb des Rechtecks bricht nie ab", async ({ right, pick, goal }) => {
    const app = await setupApp({ left: DOCS, right });
    vi.useFakeTimers();
    const target = pick(app);
    rect(target);
    startDrag(app, 0, "notizen.txt");
    over(target, { type: "dragEnter", x: 40, y: 30 });
    await advance(700);
    leaveAt(target, 40, 30); // Wechsel zwischen Kindelementen (Symbol → Beschriftung)
    expect(target).toHaveClass("spring-loading");
    await advance(549);
    expect(pathOf(app, 1)).toBe(right);
    await advance(1);
    expect(pathOf(app, 1)).toBe(goal);
  });

  test.each(cases)("$name: Zeiger außerhalb bricht erst ab, wenn kein dragover auf demselben Ziel folgt", async ({ right, pick, goal }) => {
    const app = await setupApp({ left: DOCS, right });
    vi.useFakeTimers();
    const target = pick(app);
    rect(target);
    startDrag(app, 0, "notizen.txt");
    over(target, { type: "dragEnter", x: 40, y: 30 });
    await advance(400);
    // Unklare Koordinaten (0/0), aber das nächste dragover kommt auf demselben Ziel: Wartezeit läuft weiter.
    leaveAt(target, 0, 0);
    await advance(50);
    over(target, { x: 40, y: 30 });
    await advance(799);
    expect(target).toHaveClass("spring-loading");
    expect(pathOf(app, 1)).toBe(right);
    // Wirklich verlassen: es folgt nichts mehr.
    leaveAt(target, 101, 30);
    await advance(80);
    expect(target).not.toHaveClass("spring-loading");
    await advance(3000);
    expect(pathOf(app, 1)).toBe(right);
    // Erneutes Betreten beginnt eine volle Wartezeit.
    over(target, { x: 40, y: 30 });
    await advance(1249);
    expect(pathOf(app, 1)).toBe(right);
    await advance(1);
    expect(pathOf(app, 1)).toBe(goal);
  });

  test("läuft die Wartezeit während eines noch offenen Verlassens ab, wird nicht gewechselt", async () => {
    const app = await setupApp({ left: DOCS, right: HOME, settings: { springLoadDelayMs: 500 } });
    vi.useFakeTimers();
    const target = app.row(1, "Bilder");
    rect(target);
    startDrag(app, 0, "notizen.txt");
    over(target, { x: 40, y: 30 });
    await advance(450);
    leaveAt(target, 101, 30);
    await advance(3000);
    expect(pathOf(app, 1)).toBe(HOME);
    expect(dragOf(app)?.hover ?? null).toBeNull();
  });
});

describe("Spring-Loading: wo es nicht greift", () => {
  test("Ordnerzeilen im Quellfenster lösen nie Spring-Loading aus", async () => {
    const app = await setupApp({ left: HOME, right: DOWNLOADS });
    vi.useFakeTimers();
    startDrag(app, 0, "Dokumente");
    const target = app.row(0, "Bilder");
    expect(over(target).event.defaultPrevented).toBe(true); // Ablegeziel bleibt sie
    expect(target).toHaveClass("drop-into");
    expect(target).not.toHaveClass("spring-loading");
    await advance(3000);
    expect(pathOf(app, 0)).toBe(HOME);
    expect(pathOf(app, 1)).toBe(DOWNLOADS);
    expect(vi.getTimerCount()).toBe(0);
  });

  test("Brotkrumen im Quellfenster lösen nie Spring-Loading aus", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = crumb(app, 0);
    over(target);
    expect(target).toHaveClass("drop-into");
    expect(target).not.toHaveClass("spring-loading");
    await advance(3000);
    expect(pathOf(app, 0)).toBe(DOCS);
    expect(pathOf(app, 1)).toBe(DOWNLOADS);
  });

  test("der aktuelle Ordner des Gegenüber-Fensters (letzte Brotkrume, eigener Ort) federt nicht", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(crumb(app, 1));
    expect(crumb(app, 1)).toHaveClass("drop-into");
    expect(crumb(app, 1)).not.toHaveClass("spring-loading");
    over(place("xdg:home"));
    expect(place("xdg:home")).not.toHaveClass("spring-loading");
    await advance(3000);
    expect(vi.getTimerCount()).toBe(0);
  });

  test("Drags von außen werden von Brotkrumen und Orten nicht als internes Ziel behandelt", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    vi.useFakeTimers();
    act(() => app.runtime.store.dispatch({ type: "drag", drag: { from: 1, over: 1, external: true, mode: "copy", x: 0, y: 0 } }));
    const before = dragOf(app);
    act(() => {
      expect(app.runtime.controller.dragOverPath(1, HOME, false, 5, 5)).toBe(false);
      app.runtime.controller.dragOverPlace("xdg:home", false, 5, 5);
    });
    expect(dragOf(app)).toBe(before);
    await advance(3000);
    expect(pathOf(app, 1)).toBe(DOWNLOADS);
  });
});

describe("Spring-Loading hängt nur an der Erreichbarkeit, nicht an der Ablegbarkeit", () => {
  test("schreibgeschützter Ordner im Gegenüber-Fenster federt, obwohl dort nicht abgelegt werden kann", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    await readOnlyDrive(app, `${HOME}/Bilder`);
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "Bilder");
    over(target);
    expect(target).toHaveClass("spring-loading");
    expect(target).not.toHaveClass("drop-into");
    expect(hint()).toHaveTextContent("Ziel ist schreibgeschützt");
    await advance(1250);
    expect(pathOf(app, 1)).toBe(`${HOME}/Bilder`);
  });

  test("Archivordner im Gegenüber-Fenster federt, obwohl dort nicht abgelegt werden kann", async () => {
    const app = await setupApp({ left: DOCS, right: ARCHIVE });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "rezepte");
    over(target);
    expect(target).toHaveClass("spring-loading");
    expect(hint()).not.toHaveTextContent("Kopieren nach");
    await advance(1250);
    expect(pathOf(app, 1)).toBe(`${ARCHIVE}rezepte`);
  });

  test("schreibgeschützter Seitenleisten-Ort federt, obwohl dort nicht abgelegt werden kann", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    await readOnlyDrive(app, HOME);
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = place("xdg:home");
    over(target);
    expect(target).toHaveClass("spring-loading");
    expect(hint()).toHaveTextContent("Ziel ist schreibgeschützt");
    await advance(1250);
    expect(pathOf(app, 1)).toBe(HOME);
  });

  test("der gezogene Ordner selbst federt im Gegenüber-Fenster, obwohl er kein Ablegeziel ist", async () => {
    const app = await setupApp({ left: HOME, right: HOME });
    vi.useFakeTimers();
    startDrag(app, 0, "Dokumente");
    const target = app.row(1, "Dokumente");
    over(target);
    expect(target).toHaveClass("spring-loading");
    await advance(1250);
    expect(pathOf(app, 1)).toBe(DOCS);
    expect(pathOf(app, 0)).toBe(HOME);
    expect(app.row(0, "Dokumente")).toBeInTheDocument();
  });

  test("nicht eingehängter, deaktivierter und Papierkorb-Ort federn nicht", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    act(() => app.base.devPlug({ name: "Gesperrter Stick", path: "", kind: "removable", mounted: false, deviceActions: { key: "locked:1", removable: true, encrypted: true, optical: false } }));
    await act(async () => { await app.runtime.controller.refreshPlaces(); });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    for (const target of [place("trash:home"), screen.getByRole("treeitem", { name: /^NAS \(fstab\)/ }), screen.getByRole("treeitem", { name: /^Gesperrter Stick/ })]) {
      over(target);
      expect(target).not.toHaveClass("spring-loading");
      await advance(3000);
      expect(pathOf(app, 1)).toBe(DOWNLOADS);
    }
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("Einstellungen", () => {
  test("Aus-Schalter: ohne springLoad wechselt nichts, Ablegen bleibt möglich", async () => {
    const app = await setupApp({ left: DOCS, right: HOME, settings: { springLoad: false, springLoadDelayMs: 500 } });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "Bilder");
    over(target);
    expect(target).not.toHaveClass("spring-loading");
    expect(target).toHaveClass("drop-into");
    await advance(5000);
    expect(pathOf(app, 1)).toBe(HOME);
    expect(vi.getTimerCount()).toBe(0);
    dropOn(target);
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(`${HOME}/Bilder`);
  });

  test("eigene Verzögerung: gewechselt wird erst nach springLoadDelayMs", async () => {
    const app = await setupApp({ left: DOCS, right: HOME, settings: { springLoadDelayMs: 2000 } });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(app.row(1, "Bilder"));
    await advance(1999);
    expect(pathOf(app, 1)).toBe(HOME);
    await advance(1);
    expect(pathOf(app, 1)).toBe(`${HOME}/Bilder`);
  });

  test("Verzögerung außerhalb 500–3000 ms wird geklemmt", async () => {
    const app = await setupApp({ left: DOCS, right: HOME, settings: { springLoadDelayMs: 10 } });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    over(app.row(1, "Bilder"));
    await advance(499);
    expect(pathOf(app, 1)).toBe(HOME);
    await advance(1);
    expect(pathOf(app, 1)).toBe(`${HOME}/Bilder`);
  });

  test("Einstellungsdialog: Schalter und Regler unter „Dateiliste“ speichern springLoad und springLoadDelayMs", async () => {
    const app = await setupApp({ settings: { springLoad: true, springLoadDelayMs: 1250 } });
    await app.user.click(screen.getByRole("button", { name: /Einstellungen/ }));
    await app.user.click(screen.getByRole("tab", { name: "Dateiliste" }));
    const toggle = screen.getByRole("switch", { name: "Ordner beim Ziehen automatisch öffnen" });
    const slider = screen.getByRole("slider", { name: "Wartezeit bis zum Öffnen beim Ziehen" });
    expect(toggle).toBeChecked();
    expect(slider).toHaveValue("1250");
    expect(slider).toHaveAttribute("min", "500");
    expect(slider).toHaveAttribute("max", "3000");
    await app.user.click(toggle);
    fireEvent.change(slider, { target: { value: "2000" } });
    await waitFor(async () => {
      const settings = (await app.api.loadSettings()).settings;
      expect(settings.springLoad).toBe(false);
      expect(settings.springLoadDelayMs).toBe(2000);
    });
    expect(slider).toHaveAttribute("aria-valuetext", "2000 ms");
  });
});

describe("Drag-Overlay", () => {
  async function fourSelected() {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    const names = app.names(0).filter(n => n !== "..").slice(0, 4);
    expect(names).toHaveLength(4);
    for (const name of names) fireEvent.click(app.row(0, name), { ctrlKey: true });
    startDrag(app, 0, names[0]!);
    return { app, names };
  }
  function expectItems(names: string[]) {
    const box = hint()!;
    expect(box).toHaveAttribute("role", "status");
    expect(within(box).getByText("4 Elemente")).toBeInTheDocument();
    for (const name of names.slice(0, 3)) expect(within(box).getByText(name)).toBeInTheDocument();
    expect(within(box).queryByText(names[3]!)).toBeNull();
    expect(within(box).getByText("+1 weitere")).toBeInTheDocument();
  }

  test("über dem anderen Fenster: drei Namen, „+1 weitere“, Anzahl, Modus live mit Umschalt", async () => {
    const { app, names } = await fourSelected();
    over(app.pane(1), { x: 300, y: 200 });
    expectItems(names);
    expect(hint()).toHaveTextContent(`Kopieren nach ${DOWNLOADS}`);
    expect(hint()).toHaveTextContent("Umschalt gedrückt halten zum Verschieben");
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    over(app.pane(1), { x: 300, y: 200, shift: true });
    expect(hint()).toHaveTextContent(`Verschieben nach ${DOWNLOADS}`);
    expect(hint()).toHaveTextContent("Ohne Umschalt wird kopiert");
    expect(hint()).not.toHaveTextContent("Umschalt gedrückt halten");
  });

  test("über einem Seitenleisten-Ort: Namen, „+N“, Anzahl und „Kopieren/Verschieben nach <Ort>“", async () => {
    const { app, names } = await fourSelected();
    over(place("xdg:home"));
    expectItems(names);
    expect(hint()).toHaveTextContent("Kopieren nach Home-Ordner");
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    over(place("xdg:home"), { shift: true });
    expect(hint()).toHaveTextContent("Verschieben nach Home-Ordner");
    expect(hint()).toHaveTextContent("Ohne Umschalt wird kopiert");
  });

  test("über einer Brotkrume: Namen, „+N“, Anzahl und „Kopieren/Verschieben nach <Pfad>“", async () => {
    const { app, names } = await fourSelected();
    over(crumb(app, 1));
    expectItems(names);
    expect(hint()).toHaveTextContent(`Kopieren nach ${HOME}`);
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    over(crumb(app, 1), { shift: true });
    expect(hint()).toHaveTextContent(`Verschieben nach ${HOME}`);
  });

  test("genau drei Einträge: alle Namen, kein „+N“", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    const names = app.names(0).filter(n => n !== "..").slice(0, 3);
    for (const name of names) fireEvent.click(app.row(0, name), { ctrlKey: true });
    startDrag(app, 0, names[0]!);
    over(app.pane(1));
    expect(hint()).toHaveTextContent("3 Elemente");
    for (const name of names) expect(within(hint()!).getByText(name)).toBeInTheDocument();
    expect(hint()).not.toHaveTextContent("weitere");
  });

  test.each([
    { language: "de" as const, count: "1 Element", copy: `Kopieren nach ${HOME}`, shift: "Umschalt gedrückt halten zum Verschieben", release: "Ohne Umschalt wird kopiert" },
    { language: "en" as const, count: "1 item", copy: `Copy to ${HOME}`, shift: "Hold Shift to move", release: "Without Shift the items are copied" },
  ])("Einzahl und modusabhängiger Umschalt-Hinweis ($language)", async ({ language, count, copy, shift, release }) => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS, language });
    startDrag(app, 0, "notizen.txt");
    over(crumb(app, 1));
    expect(within(hint()!).getByText(count)).toBeInTheDocument();
    expect(hint()).toHaveTextContent("notizen.txt");
    expect(hint()).toHaveTextContent(copy);
    expect(hint()).toHaveTextContent(shift);
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    over(crumb(app, 1), { shift: true });
    expect(hint()).toHaveTextContent(release);
    expect(hint()).not.toHaveTextContent(shift);
  });

  test("nicht ablegbares Ziel: neutraler Text mit Namen und Anzahl, kein „Kopieren nach“", async () => {
    const app = await setupApp({ left: HOME, right: HOME });
    startDrag(app, 0, "Dokumente");
    over(app.row(1, "Dokumente"));
    expect(hint()).toHaveTextContent("1 Element");
    expect(hint()).toHaveTextContent("Dokumente");
    expect(hint()).toHaveTextContent("Hier nicht ablegbar");
    expect(hint()).not.toHaveTextContent("Kopieren nach");
    expect(hint()).not.toHaveTextContent("Umschalt");
  });

  test("Papierkorb-Ort: „In den Papierkorb“ statt „Kopieren nach“", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    startDrag(app, 0, "notizen.txt");
    over(place("trash:home"));
    expect(hint()).toHaveTextContent("notizen.txt");
    expect(hint()).toHaveTextContent("In den Papierkorb");
    expect(hint()).not.toHaveTextContent("Kopieren nach");
  });
});

describe("Kein früheres Ablegeziel geht verloren", () => {
  test.each([
    { kind: "Papierkorb", toast: null },
    { kind: "nicht eingehängter Ort", toast: "Bitte zuerst einhängen." },
    { kind: "deaktivierter Ort", toast: "Bitte zuerst einhängen." },
    { kind: "getrennte Verbindung", toast: "Bitte zuerst verbinden." },
  ])("$kind: dragenter/dragover werden angenommen, das drop erreicht dropOnPlace und zeigt die bisherige Reaktion", async ({ kind, toast }) => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    if (kind === "deaktivierter Ort") {
      act(() => app.base.devPlug({ name: "Gesperrter Stick", path: "", kind: "removable", mounted: false, deviceActions: { key: "locked:1", removable: true, encrypted: true, optical: false } }));
      await act(async () => { await app.runtime.controller.refreshPlaces(); });
    }
    if (kind === "getrennte Verbindung") {
      const { newSshProfile } = await import("./components/dialogs/ConnectionProfileForm");
      await act(async () => {
        await app.api.connectionSave({ ...newSshProfile(), name: "Offline", host: "host", user: "demo" });
        await app.runtime.controller.refreshConnections();
      });
    }
    const target = kind === "Papierkorb" ? place("trash:home")
      : screen.getByRole("treeitem", { name: kind === "deaktivierter Ort" ? /^Gesperrter Stick/ : kind === "getrennte Verbindung" ? /^Offline/ : /^NAS \(fstab\)/ });
    const dropped = vi.spyOn(app.runtime.controller, "dropOnPlace");
    startDrag(app, 0, "notizen.txt");
    for (const type of ["dragEnter", "dragOver"] as const) {
      const moved = over(target, { type });
      expect(moved.event.defaultPrevented).toBe(true);
      expect(moved.dataTransfer.dropEffect).not.toBe("none");
    }
    expect(hint()).toHaveTextContent("notizen.txt");
    expect(hint()).not.toHaveTextContent("Kopieren nach");
    if (toast) expect(hint()).toHaveTextContent(toast);
    const event = dropOn(target);
    expect(event.defaultPrevented).toBe(true);
    expect(dropped).toHaveBeenCalledWith(target.dataset.placeKey);
    expect(dragOf(app)).toBeNull();
    if (toast === null) expect(app.runtime.store.getState().dialog).toEqual({ kind: "trashConfirm", paths: [`${DOCS}/notizen.txt`] });
    else {
      expect(app.runtime.store.getState().dialog).toBeNull();
      expect(lastToast(app)).toBe(toast);
    }
  });

  test("gewöhnlicher Ort: Ablegen öffnet weiter den Transfer mit dem Ort als Ziel", async () => {
    const app = await setupApp({ left: DOCS, right: DOWNLOADS });
    startDrag(app, 0, "notizen.txt");
    const target = place("xdg:home");
    expect(over(target).event.defaultPrevented).toBe(true);
    expect(target).toHaveClass("drop-over");
    vi.spyOn(app.api, "dragShift").mockReturnValue(true);
    dropOn(target, true);
    expect(app.dialog()).toHaveAccessibleName("Verschieben");
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(HOME);
  });

  test("schreibgeschützte Ordnerzeile: das drop kommt an und zeigt weiter die Schreibschutz-Meldung", async () => {
    const app = await setupApp({ left: DOCS, right: HOME });
    await readOnlyDrive(app, `${HOME}/Bilder`);
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "Bilder");
    const moved = over(target);
    expect(moved.event.defaultPrevented).toBe(true);
    expect(moved.dataTransfer.dropEffect).toBe("copy");
    expect(hint()).toHaveTextContent("Ziel ist schreibgeschützt");
    dropOn(target);
    expect(lastToast(app)).toContain("schreibgeschützt");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(dragOf(app)).toBeNull();
  });

  test("Ordnerzeile in einem Archiv: das drop kommt an und zeigt weiter die Schreibschutz-Meldung", async () => {
    const app = await setupApp({ left: DOCS, right: ARCHIVE });
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "rezepte");
    expect(over(target).event.defaultPrevented).toBe(true);
    dropOn(target);
    expect(lastToast(app)).toContain("schreibgeschützt");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  test("Zeile mit Lesefehler: Ablegen öffnet wie bisher den Transfer in diesen Ordner, federt aber nicht", async () => {
    const app = await setupApp({ left: DOCS, right: `${HOME}/Projekte` });
    vi.useFakeTimers();
    startDrag(app, 0, "notizen.txt");
    const target = app.row(1, "gesperrt");
    expect(over(target).event.defaultPrevented).toBe(true);
    expect(target).not.toHaveClass("spring-loading");
    await advance(3000);
    expect(pathOf(app, 1)).toBe(`${HOME}/Projekte`);
    dropOn(target);
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(`${HOME}/Projekte/gesperrt`);
  });

  test("ein abgelehntes Ziel verbraucht den Drag nicht: danach nimmt das Fenster das Ablegen weiter an", async () => {
    const app = await setupApp({ left: HOME, right: `${HOME}/Projekte` });
    startDrag(app, 0, "Projekte");
    over(app.row(1, "dualfile")); // liegt im gezogenen Ordner: nicht ablegbar
    expect(hint()).toHaveTextContent("Hier nicht ablegbar");
    expect(dragOf(app)).not.toBeNull();
    startDrag(app, 0, "Dokumente");
    over(app.row(0, "Dokumente")); // eigene Zeile im Quellfenster: kein Ziel, Drag bleibt bestehen
    expect(dragOf(app)).not.toBeNull();
    over(app.pane(1), { x: 300, y: 200 });
    expect(hint()).toHaveTextContent(`Kopieren nach ${HOME}/Projekte`);
    dropOn(app.pane(1));
    expect(app.dialog()).toHaveAccessibleName("Kopieren");
    expect(within(app.dialog()).getByRole("textbox")).toHaveValue(`${HOME}/Projekte`);
  });
});

describe("Nicht ablegbar heißt: es entsteht kein Drop", () => {
  test.each([{ shift: false }, { shift: true }])("gezogener Ordner X über Zeile X im Gegenüber-Fenster (gleiches Verzeichnis) löst keinen Transfer aus (Umschalt=$shift)", async ({ shift }) => {
    const app = await setupApp({ left: HOME, right: HOME });
    const copy = vi.spyOn(app.api, "copy"), move = vi.spyOn(app.api, "move");
    startDrag(app, 0, "Dokumente");
    const target = app.row(1, "Dokumente");
    for (const type of ["dragEnter", "dragOver"] as const) {
      const moved = over(target, { type, shift });
      expect(moved.event.defaultPrevented).toBe(false);
      expect(moved.dataTransfer.dropEffect).toBe("none");
    }
    expect(target).not.toHaveClass("drop-into");
    expect(app.pane(1)).not.toHaveClass("drop"); // das Ereignis fällt nicht zum Fenster durch
    expect(hint()).toHaveTextContent("Hier nicht ablegbar");
    // Ein Browser liefert hier kein drop; auch ein spätes/künstliches darf weder Transfer noch Fenster-Drop auslösen.
    dropOn(target, shift);
    await act(async () => { await Promise.resolve(); });
    expect(app.runtime.store.getState().dialog).toBeNull();
    expect(dragOf(app)).toBeNull();
    expect(copy).not.toHaveBeenCalled();
    expect(move).not.toHaveBeenCalled();
    expect(app.runtime.store.getState().jobs.jobs).toHaveLength(0);
  });

  test("Unterordner des gezogenen Ordners im Gegenüber-Fenster ist ebenfalls kein Ablegeziel", async () => {
    const app = await setupApp({ left: HOME, right: `${HOME}/Projekte` });
    startDrag(app, 0, "Projekte");
    const moved = over(app.row(1, "dualfile"));
    expect(moved.event.defaultPrevented).toBe(false);
    expect(moved.dataTransfer.dropEffect).toBe("none");
    dropOn(app.row(1, "dualfile"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("dragover dispatcht nur bei Änderung", () => {
  test.each(["Ordnerzeile", "Brotkrume", "Seitenleisten-Ort", "Fensterfläche"])("%s: stehender Zeiger dispatcht nichts; Umschalt und ein neues 6-px-Raster schon", async kind => {
    const app = await setupApp({ left: DOCS, right: HOME });
    startDrag(app, 0, "notizen.txt");
    const c = app.runtime.controller;
    const index = visibleEntries(app.runtime.store.getState(), 1).findIndex(e => e.name === "Bilder");
    const hover = (shift: boolean, x: number) => {
      if (kind === "Ordnerzeile") c.dragOverFolder(1, index, shift, x, 12);
      else if (kind === "Brotkrume") c.dragOverPath(1, "/home", shift, x, 12);
      else if (kind === "Seitenleisten-Ort") c.dragOverPlace("xdg:downloads", shift, x, 12);
      else c.dragOver(1, shift, x, 12);
    };
    act(() => hover(false, 12));
    const drag = dragOf(app);
    expect(drag).toMatchObject({ x: 12, y: 12 });
    const notify = vi.fn(), unsubscribe = app.runtime.store.subscribe(notify);
    act(() => { hover(false, 13); hover(false, 12); hover(false, 14); });
    expect(notify).not.toHaveBeenCalled();
    expect(dragOf(app)).toBe(drag);
    act(() => hover(true, 12));
    expect(notify).toHaveBeenCalledTimes(1);
    expect(dragOf(app)?.mode).toBe("move");
    act(() => hover(true, 16));
    expect(notify).toHaveBeenCalledTimes(2);
    expect(dragOf(app)?.x).toBe(18);
    unsubscribe();
  });
});
