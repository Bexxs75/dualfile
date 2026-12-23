// Papierkorb-Ansicht: Tab öffnen, Einträge wiederherstellen oder endgültig löschen. Die Auflistung
// selbst lädt die Komponente; hier liegen nur die Abläufe, die etwas anstoßen.
import { CoreError, type DualfileApi } from "../ipc/api";
import type { TrashEntry } from "../ipc/types";
import type { TranslationKey, TranslationParams } from "../i18n";
import { isTrashPath, TRASH_PATH } from "../state/paths";
import * as tabs from "../state/tabs";
import { otherWindow, type Action, type AppState, type WinIdx } from "./state";

export interface TrashDeps {
  api: DualfileApi;
  get: () => AppState;
  dispatch: (action: Action) => void;
  tr: (key: TranslationKey, params?: TranslationParams) => string;
  toast: (text: string, kind?: "info" | "error") => void;
  fail: (error: unknown) => void;
  selectTab: (w: WinIdx, index: number) => void;
  refreshPlaces: () => Promise<void>;
  navigateTo: (w: WinIdx, path: string, focusName?: string | null) => Promise<unknown>;
}

export function createTrashFeature(deps: TrashDeps) {
  const { api, get, dispatch, tr, toast, fail, selectTab, refreshPlaces, navigateTo } = deps;

  /** Tells open trash views to reload their list. */
  const trashChanged = (): void => { document.dispatchEvent(new CustomEvent("dualfile:trash-changed")); };
  /** Opens (or selects) the trash view tab in window `w`. */
  function openTrash(w: WinIdx): void {
    dispatch({ type: "active", w });
    const index = get().windows[w].tabs.findIndex(t => isTrashPath(t.path));
    if (index >= 0) return selectTab(w, index);
    dispatch({
      type: "window", w, listing: { path: TRASH_PATH, entries: [] },
      update: win => { const opened = tabs.newTab(win); return { ...opened, tabs: opened.tabs.map((t, i) => i === opened.activeTab ? tabs.createTab(TRASH_PATH) : t) }; },
    });
  }
  async function openSystemTrash(): Promise<void> {
    try { await api.trashOpenSystem(); } catch { toast(tr("sidebar.trashUnavailable"), "error"); }
  }
  async function trashRestore(items: readonly TrashEntry[]): Promise<void> {
    if (!items.length) return;
    try {
      await api.trashRestore(items.map(item => item.id));
      toast(items.length === 1 ? tr("trash.restoredOne", { name: items[0]!.name, where: items[0]!.originalParent }) : tr("trash.restoredMany", { count: items.length }));
    } catch (error) {
      if (error instanceof CoreError && error.kind === "exists") toast(tr("trash.restoreExists", { count: items.length, name: items[0]!.name }), "error");
      else fail(error);
    }
    trashChanged();
    void refreshPlaces();
  }
  function askTrashPurge(items: readonly TrashEntry[]): void {
    if (items.length) dispatch({ type: "dialog", dialog: { kind: "trashPurge", items: items.map(({ id, name }) => ({ id, name })) } });
  }
  async function confirmTrashPurge(): Promise<void> {
    const dialog = get().dialog;
    if (dialog?.kind !== "trashPurge") return;
    dispatch({ type: "dialog", dialog: null });
    try {
      toast(tr("trash.purged", { count: await api.trashPurge(dialog.items.map(item => item.id)) }));
    } catch (error) { fail(error); }
    trashChanged();
    void refreshPlaces();
  }
  /** Shows the original folder of a trashed item in the other pane. */
  const openTrashOriginal = (w: WinIdx, item: TrashEntry): void => {
    dispatch({ type: "wide", on: false });
    void navigateTo(otherWindow(w), item.originalParent, item.name);
  };

  return { trashChanged, openTrash, openSystemTrash, trashRestore, askTrashPurge, confirmTrashPurge, openTrashOriginal };
}
