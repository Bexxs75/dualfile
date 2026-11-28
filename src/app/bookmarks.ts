// Lesezeichen-Abläufe (Merken, Öffnen, Bearbeiten, Verschieben). Der Zustand liegt in den
// Einstellungen (`Settings.bookmarks`); geschrieben wird nur über `updateSettings` des Controllers.
import type { Settings } from "../ipc/types";
import type { TranslationKey } from "../i18n";
import * as bookmarkOps from "../state/bookmarks";
import { accentPresets } from "../themes/tokens";
import { activeTabOf, type AppState, type WinIdx } from "./state";

export interface BookmarksDeps {
  get: () => AppState;
  updateSettings: (update: (settings: Settings) => Settings) => void;
  navigateTo: (w: WinIdx, path: string) => Promise<unknown>;
}

export function createBookmarksFeature(deps: BookmarksDeps) {
  const { get, updateSettings, navigateTo } = deps;

  function togglePin(w: WinIdx = get().active): void {
    const path = activeTabOf(get(), w).path;
    const bookmarks = get().settings.bookmarks;
    if (bookmarkOps.isPinned(bookmarks, path)) return updateSettings((s) => ({ ...s, bookmarks: bookmarkOps.unpin(s.bookmarks, path) }));
    const color = accentPresets[bookmarks.length % accentPresets.length];
    const result = bookmarkOps.pin(bookmarks, path, path === "/" ? "/" : undefined, color);
    if (result.ok) updateSettings((s) => ({ ...s, bookmarks: result.bookmarks }));
  }

  async function openBookmark(path: string): Promise<void> {
    await navigateTo(get().active, path);
  }

  function openBookmarkNumber(n: number): void {
    const bookmark = bookmarkOps.byShortcut(get().settings.bookmarks, n);
    if (bookmark) void openBookmark(bookmark.path);
  }

  /** Liefert einen Fehlerschlüssel oder null. */
  function editBookmark(path: string, change: { name?: string; color?: string }): TranslationKey | null {
    let bookmarks = get().settings.bookmarks;
    for (const step of [
      change.name === undefined ? null : () => bookmarkOps.rename(bookmarks, path, change.name ?? ""),
      change.color === undefined ? null : () => bookmarkOps.setColor(bookmarks, path, change.color ?? ""),
    ]) {
      if (!step) continue;
      const result = step();
      if (!result.ok) return result.error === "invalidColor" ? "bookmarks.invalidColor" : "error.name.empty";
      bookmarks = result.bookmarks;
    }
    updateSettings((s) => ({ ...s, bookmarks }));
    return null;
  }

  const unpinBookmark = (path: string): void =>
    updateSettings((s) => ({ ...s, bookmarks: bookmarkOps.unpin(s.bookmarks, path) }));

  function moveBookmark(from: number, to: number): void {
    const result = bookmarkOps.move(get().settings.bookmarks, from, to);
    if (result.ok) updateSettings((s) => ({ ...s, bookmarks: result.bookmarks }));
  }

  return { togglePin, openBookmark, openBookmarkNumber, editBookmark, unpinBookmark, moveBookmark };
}
