// Leerzeichen gehören zum Dateinamen: Keine Ansicht darf sie zusammenziehen oder an der Kürzungsstelle verschlucken.
import { act, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { Entry } from "./ipc/types";
import css from "./styles/app.css?raw";
import spaceship from "./styles/spaceship.css?raw";
import { DOCS, setupApp } from "./test-utils";

const NAMES = ["bericht alt.txt", "zwei  Leerzeichen.txt", " vorn.txt", "hinten .txt", "ohne endung ", "a b"];
const FOLDER = " Mein  Ordner ";
let style: HTMLStyleElement;
beforeEach(() => { style = document.head.appendChild(document.createElement("style")); style.textContent = css + spaceship; });
afterEach(() => style.remove());
/** Das Element, das den Text zeichnet, bewahrt Leerzeichen selbst (als Flex-Element erbt es den Wert vom Namen). */
const keeps = (element: Element | null | undefined) => expect(getComputedStyle(element!).whiteSpace, element?.outerHTML).toMatch(/^pre/);

const entry = (name: string, kind: Entry["kind"] = "file"): Entry => ({ name, kind, size: 5, modified: 0, mode: null, hidden: false, linkTarget: null, brokenLink: false, error: null });
const app = () => setupApp({ left: `${DOCS}/${FOLDER}`, wrap: api => ({ ...api, list: async (...args) => {
  const listing = await api.list(DOCS, ...args.slice(1) as []);
  return { ...listing, path: args[0], entries: [entry(FOLDER, "dir"), ...NAMES.map(name => entry(name))] };
} }) });

test("Liste, Reiter und Pfadleiste", async () => {
  const { pane } = await app();
  const names = [...pane(0).querySelectorAll(".row .nm")];
  expect(names.map(n => n.getAttribute("title"))).toEqual(expect.arrayContaining([...NAMES, FOLDER]));
  for (const name of names) {
    keeps(name);
    const title = name.getAttribute("title")!;
    expect(title === ".." || title.startsWith(name.textContent!)).toBe(true);
  }
  keeps(pane(0).querySelector("[role=tab]"));
  keeps(pane(0).querySelector(".crumb:last-child button"));
});

test("Kacheln", async () => {
  const { pane, runtime } = await app();
  act(() => runtime.controller.setViewMode(0, "thumbs"));
  await waitFor(() => expect(pane(0).querySelector(".tile")).not.toBeNull());
  for (const name of pane(0).querySelectorAll(".tile .tn")) keeps(name);
});

test("Zeilenumbruch im Namen bleibt in der Zeile", async () => {
  const { pane } = await setupApp({ left: DOCS, wrap: api => ({ ...api, list: async (...args) => ({ ...await api.list(...args), entries: [entry("a\nb")] }) }) });
  expect([...pane(0).querySelectorAll(".row .nm")].find(n => n.getAttribute("title") === "a\nb")!.textContent).toBe("a b");
});

test("Übrige Stellen mit Dateinamen", () => {
  const { container } = render(<>
    <div className="list hits"><div className="row"><span className="fo x" /></div></div>
    <div className="row"><span className="lt x" /></div>
    <div className="quick-path x" /><span className="search-what x" />
    <div className="sidebar-entry"><span className="place-name x" /></div>
    <div className="drag-hint"><span className="drag-name x" /></div>
    <span className="job-name x" /><div className="job-errors"><ul><li className="x" /></ul></div>
    <div className="toast x" /><div className="toast undo-toast"><span className="x" /></div><span className="undo-label x" />
    <ul className="undo-history"><li><ul><li className="x" /></ul></li></ul>
    <div className="plan-row"><div role="gridcell" className="x" /></div><div className="plan-preview"><p className="x" /></div>
    <div className="dlg"><div className="body"><p className="x" /><ul className="names"><li className="x" /></ul><dl className="props"><dd className="x" /></dl><code className="x" /></div></div>
    <table className="tbl"><tbody><tr><td className="old x" /><td className="new x" /></tr></tbody></table>
    <div className="space-dialog"><nav><button className="x" /></nav><ul><li className="x" /></ul></div>
    <div className="space-row"><span className="x" /></div><p className="space-path x" /><label className="dupe-entry"><span className="x" /></label>
  </>);
  for (const element of container.querySelectorAll(".x")) keeps(element);
});
