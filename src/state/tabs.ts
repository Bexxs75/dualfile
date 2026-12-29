import type { TabState, WindowSession } from "../ipc/types";
import { isSearchPath, normalizePath, parentPath, parseRemotePath, sameRemoteServer, type RemoteConnections } from "./paths";
import { createSelection, type SelectionState } from "./selection";

export interface FolderSize {
  modified: number | null;
  bytes: number | null;
  incomplete: boolean;
}
export type FolderSizes = ReadonlyMap<string, FolderSize>;

/** Ein Tab: persistierbarer Teil (`TabState`) plus flüchtiger Zustand (Auswahl, Verlauf). */
export interface Tab extends TabState {
  readonly identity: symbol;
  folderSizes?: FolderSizes;
  sortedSizes?: FolderSizes;
  selection: SelectionState;
  back: readonly string[];
  forward: readonly string[];
}

export interface WindowState {
  tabs: readonly Tab[];
  activeTab: number;
}

export function createTab(path: string, sort = "name", filter = "", lockRoot?: string): Tab {
  const tab: Tab = { identity: Symbol(), path: normalizePath(path), sort, filter, selection: createSelection(), back: [], forward: [] };
  if (lockRoot) tab.lockRoot = normalizePath(lockRoot);
  return tab;
}

/** A locked tab may only reach its lock root and folders below it. */
function withinLock(tab: Tab, target: string): boolean {
  if (!tab.lockRoot) return true;
  const root = tab.lockRoot; // "/", server and archive roots already end in "/"
  return target === root || target.startsWith(root.endsWith("/") ? root : root + "/");
}

/**
 * A reconnected server has a new ID: the tab's path, history and lock follow the ID of `target`,
 * but only from connections to the very same server and user, or the lock would be worth nothing.
 */
function followReconnect(tab: Tab, target: string, connections: RemoteConnections): Tab {
  const to = parseRemotePath(target)?.root;
  if (!to) return tab;
  const rebase = (p: string): string => {
    const from = parseRemotePath(p)?.root;
    return from && from !== to && sameRemoteServer(p, target, connections) ? to + p.slice(from.length) : p;
  };
  return {
    ...tab, path: rebase(tab.path), back: tab.back.map(rebase), forward: tab.forward.map(rebase),
    ...(tab.lockRoot ? { lockRoot: rebase(tab.lockRoot) } : {}),
  };
}

/** Toggle the folder lock of the tab at `index`: lock to its current folder, or unlock. */
export function toggleLock(w: WindowState, index: number): WindowState {
  const tab = w.tabs[index];
  if (!tab) return w;
  const next = { ...tab };
  if (tab.lockRoot) delete next.lockRoot;
  else next.lockRoot = tab.path;
  const tabs = w.tabs.slice();
  tabs[index] = next;
  return { ...w, tabs };
}

export const createWindow = (path: string): WindowState => ({ tabs: [createTab(path)], activeTab: 0 });

export const activeTab = (w: WindowState): Tab => w.tabs[w.activeTab] ?? w.tabs[0]!;

function replaceActive(w: WindowState, update: (tab: Tab) => Tab): WindowState {
  return { ...w, tabs: w.tabs.map((tab, i) => (i === w.activeTab ? update(tab) : tab)) };
}

/** Strg+T: Kopie des aktiven Tabs (samt Verlauf und Auswahl), direkt daneben, wird aktiv. */
export function newTab(w: WindowState): WindowState {
  const copy: Tab = { ...activeTab(w), identity: Symbol(), folderSizes: undefined, sortedSizes: undefined };
  const tabs = [...w.tabs.slice(0, w.activeTab + 1), copy, ...w.tabs.slice(w.activeTab + 1)];
  return { tabs, activeTab: w.activeTab + 1 };
}

/** Existing tab showing exactly this folder, or -1. */
export const findTab = (w: WindowState, path: string): number => {
  const target = normalizePath(path);
  return w.tabs.findIndex((tab) => tab.path === target);
};

/** A fresh tab (no history, no lock) for `path`, right next to the active one, becomes active. */
export function openFolderTab(w: WindowState, path: string): WindowState {
  // Die Spalten eines Suchergebnisses gibt es in einem Ordner nicht.
  const sort = isSearchPath(activeTab(w).path) ? undefined : activeTab(w).sort;
  const tabs = [...w.tabs.slice(0, w.activeTab + 1), createTab(path, sort), ...w.tabs.slice(w.activeTab + 1)];
  return { tabs, activeTab: w.activeTab + 1 };
}

/**
 * Strg+W. Der letzte Tab bleibt – ein Fenster ohne Tab hätte keinen Pfad. Schließt man einen Tab
 * vor dem aktiven, wandert der Index mit, damit derselbe Tab aktiv bleibt.
 */
export function closeTab(w: WindowState, index: number = w.activeTab): WindowState {
  if (w.tabs.length <= 1 || index < 0 || index >= w.tabs.length) return w;
  const tabs = w.tabs.filter((_, i) => i !== index);
  const active = index < w.activeTab ? w.activeTab - 1 : Math.min(w.activeTab, tabs.length - 1);
  return { tabs, activeTab: active };
}

type Windows = readonly [WindowState, WindowState];

/** Die Einfügelücke bezieht sich auf die Reihenfolge vor dem Entfernen des Tabs. */
export function moveTab(windows: Windows, from: 0 | 1, index: number, to: 0 | 1, slot: number): Windows {
  const source = windows[from], target = windows[to];
  const tab = source.tabs[index];
  if (!tab || !Number.isInteger(slot) || slot < 0 || slot > target.tabs.length) return windows;
  if (from !== to && source.tabs.length === 1) return windows;

  const next: [WindowState, WindowState] = [...windows];
  const tabs = target.tabs.slice();
  if (from === to) {
    tabs.splice(index, 1);
    if (slot > index) slot--;
  } else {
    next[from] = closeTab(source, index);
  }
  tabs.splice(slot, 0, tab);
  next[to] = { tabs, activeTab: slot };
  return next;
}

export function closeOthers(w: WindowState, keep: number): WindowState {
  if (keep < 0 || keep >= w.tabs.length || w.tabs.length <= 1) return w;
  return { tabs: [w.tabs[keep]!], activeTab: 0 };
}

export const nextTab = (w: WindowState): WindowState => ({ ...w, activeTab: (w.activeTab + 1) % w.tabs.length });
export const prevTab = (w: WindowState): WindowState => ({
  ...w,
  activeTab: (w.activeTab - 1 + w.tabs.length) % w.tabs.length,
});
export function selectTab(w: WindowState, index: number): WindowState {
  return index >= 0 && index < w.tabs.length ? { ...w, activeTab: index } : w;
}

/**
 * Wechselt den Ordner des aktiven Tabs. Der Filter gilt nur für den Ordner, in dem er getippt
 * wurde, und die Auswahl (Namen) wäre im neuen Ordner bedeutungslos – beides wird zurückgesetzt.
 * Derselbe Pfad ist kein Schritt im Verlauf.
 */
export function navigate(w: WindowState, path: string, connections: RemoteConnections = {}): WindowState {
  const target = normalizePath(path);
  return replaceActive(w, (tab) => {
    const current = tab.lockRoot ? followReconnect(tab, target, connections) : tab;
    if (!withinLock(current, target)) return tab;
    return target === current.path
      ? current
      : { ...current, path: target, folderSizes: undefined, sortedSizes: undefined, filter: "", chips: undefined, selection: createSelection(), back: [...current.back, current.path], forward: [] };
  });
}

/** Rücktaste: eine Ebene hoch; an der Wurzel bleibt es "/" (kein Verlaufseintrag). */
export function goUp(w: WindowState): WindowState {
  return navigate(w, parentPath(activeTab(w).path));
}

/** Next history step, or undefined if there is none or the lock forbids it. Entries outside the lock stay in the history for after unlocking. */
export function historyTarget(tab: Tab, direction: "back" | "forward"): string | undefined {
  const target = tab[direction].at(-1);
  return target !== undefined && withinLock(tab, target) ? target : undefined;
}

export function back(w: WindowState): WindowState {
  return replaceActive(w, (tab) => {
    const previous = historyTarget(tab, "back");
    if (previous === undefined) return tab;
    return {
      ...tab,
      path: previous, folderSizes: undefined, sortedSizes: undefined,
      filter: "", chips: undefined,
      selection: createSelection(),
      back: tab.back.slice(0, -1),
      forward: [...tab.forward, tab.path],
    };
  });
}

export function forward(w: WindowState): WindowState {
  return replaceActive(w, (tab) => {
    const next = historyTarget(tab, "forward");
    if (next === undefined) return tab;
    return {
      ...tab,
      path: next, folderSizes: undefined, sortedSizes: undefined,
      filter: "", chips: undefined,
      selection: createSelection(),
      back: [...tab.back, tab.path],
      forward: tab.forward.slice(0, -1),
    };
  });
}

/** Resolve a history target to its current connection ID without adding a navigation step. */
export function resolveHistory(w: WindowState, direction: "back" | "forward", path: string, connections: RemoteConnections): WindowState {
  if (historyTarget(activeTab(w), direction) === undefined) return w;
  const target = normalizePath(path);
  const moved = replaceActive(direction === "back" ? back(w) : forward(w), (tab) => ({ ...followReconnect(tab, target, connections), path: target }));
  return withinLock(activeTab(moved), target) ? moved : w;
}

export const setSort = (w: WindowState, sort: string): WindowState => replaceActive(w, (tab) => ({ ...tab, sort, sortedSizes: sort.startsWith("size") ? tab.folderSizes : undefined }));
export const setChips = (w: WindowState, chips: import("../ipc/types").FilterChips): WindowState => replaceActive(w, tab => ({ ...tab, chips }));
export const clearFilter = (w: WindowState): WindowState => replaceActive(w, tab => ({ ...tab, filter: "", chips: undefined }));
export const setFilter = (w: WindowState, filter: string): WindowState => replaceActive(w, (tab) => ({ ...tab, filter }));
export const setSelection = (w: WindowState, selection: SelectionState): WindowState =>
  replaceActive(w, (tab) => ({ ...tab, selection }));

// Direct server addresses may carry user and host names and are refused by the core when
// saving; saved connections (`conn:`) and local folders are kept.
const UNSAVED_PATH = /^(ftp|ftps|sftp|smb|nfs|webdav|plugin|trash|search):/;

export function toSession(w: WindowState): WindowSession {
  const kept = w.tabs.filter((tab) => !UNSAVED_PATH.test(tab.path));
  // A pane that only had unsaved tabs must still store one tab: the core repairs `tabs: []`
  // on load and reports it as a repaired settings file. An empty path becomes the fallback
  // path in `fromSession`; no address, host or user name is stored.
  if (kept.length === 0) return { tabs: [{ path: "", sort: "name", filter: "" }], activeTab: 0 };
  const active = kept.indexOf(w.tabs[w.activeTab]!);
  return {
    tabs: kept.map(({ path, sort, filter, lockRoot }) => (lockRoot ? { path, sort, filter, lockRoot } : { path, sort, filter })),
    activeTab: active < 0 ? 0 : active,
  };
}

/**
 * Sitzung → Zustand. Die Einstellungsdatei kann von Hand verändert sein: kein Tab ergibt einen
 * Tab auf `fallbackPath`, ein ungültiger Aktiv-Index wird auf den ersten Tab gesetzt.
 */
export function fromSession(session: WindowSession, fallbackPath: string): WindowState {
  const tabs = session.tabs.map((t) => createTab(t.path || fallbackPath, t.sort, t.filter, t.lockRoot));
  if (tabs.length === 0) return createWindow(fallbackPath);
  const valid = Number.isInteger(session.activeTab) && session.activeTab >= 0 && session.activeTab < tabs.length;
  return { tabs, activeTab: valid ? session.activeTab : 0 };
}
