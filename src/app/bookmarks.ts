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
  report: (key: TranslationKey) => void;
  navigatePlace: (w: WinIdx, path: string) => Promise<unknown>;
}

export function createBookmarksFeature(deps: BookmarksDeps) {
  const { get, updateSettings, navigatePlace, report } = deps;

  function pinBookmarkPath(raw: string, color?: string, index?: number): boolean {
    const path = bookmarkOps.bookmarkPath(raw, get());
    if (!path) { report("bookmarks.unsupported"); return false; }
    const result = bookmarkOps.pin(get().settings.bookmarks, path, undefined, color);
    if (!result.ok) { report("bookmarks.invalid"); return false; }
    let bookmarks = result.bookmarks;
    if (index !== undefined) {
      const from = bookmarks.findIndex(b => bookmarkOps.isPinned([b], path));
      const moved = bookmarkOps.move(bookmarks, from, Math.min(index, bookmarks.length - 1));
      if (moved.ok) bookmarks = moved.bookmarks;
    }
    updateSettings(s => ({ ...s, bookmarks }));
    return true;
  }

  function togglePin(w: WinIdx = get().active): void {
    const raw = activeTabOf(get(), w).path;
    const path = bookmarkOps.bookmarkPath(raw, get());
    const bookmarks = get().settings.bookmarks;
    if (path && bookmarkOps.isPinned(bookmarks, path)) return unpinBookmark(path);
    pinBookmarkPath(raw, accentPresets[bookmarks.length % accentPresets.length]);
  }

  async function openBookmark(path: string): Promise<void> {
    await navigatePlace(get().active, path);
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
      if (!result.ok) return result.error === "invalidBookmark" ? "bookmarks.invalid" : result.error === "invalidColor" ? "bookmarks.invalidColor" : "error.name.empty";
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

  return { pinBookmarkPath, togglePin, openBookmark, openBookmarkNumber, editBookmark, unpinBookmark, moveBookmark };
}
