import type { DualfileApi } from "../ipc/api";
import { joinPath } from "../state/paths";
import type { FolderSize } from "../state/tabs";
import { activeTabOf, focusedEntry, type Action, type AppState, type WinIdx } from "./state";

interface Request {
  id: number;
  tab: symbol;
  name: string;
  path: string;
  cancelled?: boolean;
  pending: FolderSize;
}

// One walker across both panes. Keep the pending object's identity to reject late
// answers even when a tab returns to the same path and marks the same name again.
export function createFolderSizes(api: DualfileApi, get: () => AppState, dispatch: (action: Action) => void) {
  let queue: Request[] = [];
  let running: Request | undefined;
  let nextId = 0;
  let disposed = false;

  function current(request: Request) {
    return !disposed && get().windows.some(win => win.tabs.some(tab =>
      tab.identity === request.tab && tab.folderSizes?.get(request.name) === request.pending));
  }

  async function pump() {
    if (running) return;
    while ((running = queue.shift())) {
      const request = running;
      let result: [number, boolean] | null;
      try {
        result = await api.folderSize(request.path, request.id);
      } catch {
        result = [0, true];
      }
      if (current(request)) {
        const value = result && { ...request.pending, bytes: result[0], incomplete: result[1] };
        running = undefined;
        dispatch({ type: "folderSize", tab: request.tab, name: request.name, value });
      }
    }
  }

  function mark(w: WinIdx) {
    const state = get(), tab = activeTabOf(state, w), entry = focusedEntry(state, w);
    if (!entry || entry.kind !== "dir" || entry.name === ".." || !tab.path.startsWith("/") ||
        tab.selection.selected.has(entry.name) || tab.folderSizes?.has(entry.name) || queue.length >= 32) return;
    const path = joinPath(tab.path, entry.name);
    const under = (root: string) => path === root || path.startsWith(root.replace(/\/$/, "") + "/");
    if (state.places?.networkMounts.some(m => m.mountedAt && under(m.mountedAt)) ||
        state.places?.drives.some(d => d.kind === "network" && under(d.path))) return;
    const pending = { modified: entry.modified, bytes: null, incomplete: false };
    const request = { id: ++nextId, tab: tab.identity, name: entry.name, path, pending };
    dispatch({ type: "folderSize", tab: tab.identity, name: entry.name, value: pending });
    queue.push(request);
    void pump();
  }

  function invalidate(changed: string) {
    for (const win of get().windows) for (const tab of win.tabs) {
      if (!tab.folderSizes?.size) continue;
      for (const name of tab.folderSizes.keys()) {
        const path = joinPath(tab.path, name);
        if (changed === path || changed.startsWith(path + "/")) {
          dispatch({ type: "folderSize", tab: tab.identity, name, value: null });
        }
      }
    }
  }

  function prune() {
    if (queue.length) queue = queue.filter(current);
    if (running && !current(running) && !running.cancelled) {
      running.cancelled = true;
      void api.cancelFolderSize(running.id).catch(() => {});
    }
  }
  return { mark, invalidate, prune, dispose() { disposed = true; prune(); } };
}
