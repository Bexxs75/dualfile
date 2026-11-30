import { describe, expect, test } from "vitest";
import spaceshipCss from "../styles/spaceship.css?raw";
import { watchZoomed, type ZoomWindow } from "./zoomed";

function fake(state: { max: boolean; full: boolean }, fail = false) {
  let handler: () => void = () => {};
  let unlistened = false;
  const win: ZoomWindow = {
    isMaximized: () => fail ? Promise.reject(new Error("x")) : Promise.resolve(state.max),
    isFullscreen: () => Promise.resolve(state.full),
    onResized: h => { handler = h; return Promise.resolve(() => { unlistened = true; }); },
  };
  return { win, resize: () => handler(), get unlistened() { return unlistened; } };
}
const tick = () => new Promise(r => setTimeout(r, 0));

describe("data-zoomed (#95)", () => {
  test("normales Fenster: kein Attribut, Maximieren und Vollbild setzen es, Zurück entfernt es", async () => {
    const root = document.createElement("html");
    const state = { max: false, full: false };
    const f = fake(state);
    const stop = watchZoomed(root, f.win);
    expect(root.dataset.zoomed).toBe("1"); // bis zur ersten Antwort eckig
    await tick();
    expect(root.dataset.zoomed).toBeUndefined();
    state.max = true; f.resize(); await tick();
    expect(root.dataset.zoomed).toBe("1");
    state.max = false; state.full = true; f.resize(); await tick();
    expect(root.dataset.zoomed).toBe("1");
    state.full = false; f.resize(); await tick();
    expect(root.dataset.zoomed).toBeUndefined();
    stop(); expect(f.unlistened).toBe(true);
  });
  test("Fehler der Fenster-API: Ecken bleiben eckig", async () => {
    const root = document.createElement("html");
    watchZoomed(root, fake({ max: false, full: false }, true).win);
    await tick();
    expect(root.dataset.zoomed).toBe("1");
  });
  test("CSS: Füllung deckend eckig bei data-zoomed und in niedrigen Fenstern, Hauptfenster transparent", () => {
    expect(spaceshipCss).toMatch(/\[data-zoomed\][^{]*::before \{ border-radius: 0; \}/);
    expect(spaceshipCss).toMatch(/max-height: 699px\)[\s\S]*::before \{ border-radius: 0; \}/);
    expect(spaceshipCss).toContain("--sp-edge: 0px;");
    expect(spaceshipCss).not.toMatch(/\n:root\[data-fm="(?!spaceship)/); // nichts für andere Designs
  });
});
