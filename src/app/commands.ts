import { themeNames } from "../themes/tokens";
import type { Controller } from "./controller";
import { hitWriteBlock, copyBlock, SEARCH_COMMANDS, searchBlock, searchLabel } from "./search";
import { activeTabOf, focusedEntry, visibleEntries, type AppState } from "./state";
import type { IconName } from "../components/Icon";
import type { TranslationKey } from "../i18n";
import { localizeSpec, menuShortcut, viewShortcut, type Command, type ViewKey } from "../state/keymap";
import { isArchivePath, isSearchPath, isTrashPath, parseRemotePath } from "../state/paths";
import { entryPath } from "../state/selection";
import { transferBlock, writeBlock } from "../state/availability";
import { historyTarget } from "../state/tabs";

/** Order of the groups in the palette and in the button dialog. */
export const COMMAND_GROUPS = ["tools", "actions", "bookmarks", "filters", "connections", "tabs"] as const;
export type ToolKind = "usage" | "dupes" | "similar";
export interface PaletteCommand {
  id: string;
  title: string;
  icon: IconName;
  shortcut: string;
  group: typeof COMMAND_GROUPS[number];
  enabled: (state: AppState) => boolean;
  execute: () => void;
}
const ready = (s: AppState) => !s.listings[s.active].loading && !s.listings[s.active].error;
const inSearch = (s: AppState) => isSearchPath(activeTabOf(s, s.active).path);
const writable = (s: AppState) => ready(s) && (inSearch(s) ? !hitWriteBlock(s, s.active) : !writeBlock(s, activeTabOf(s, s.active).path));
const notTrash = (s: AppState) => !isTrashPath(activeTabOf(s, s.active).path);
const inList = (s: AppState) => !inSearch(s) && notTrash(s);
const transferable = (s: AppState, kind: "copy" | "move") => selected(s) && (kind === "copy" || writable(s)) && !copyBlock(s, s.active) && !transferBlock(s, kind, activeTabOf(s, s.active).path, activeTabOf(s, s.active === 0 ? 1 : 0).path);
const focusedFile = (s: AppState) => { const entry = ready(s) ? focusedEntry(s, s.active) : undefined; return !!entry && entry.name !== ".." && entry.kind !== "dir"; };
/** In a search tab the hit decides whether it lies inside an archive, not the tab. */
const editable = (s: AppState) => notTrash(s) && focusedFile(s) && !isArchivePath(entryPath(activeTabOf(s, s.active).path, focusedEntry(s, s.active)!));
const selected = (s: AppState) => {
  const selection = activeTabOf(s, s.active).selection;
  return ready(s) && visibleEntries(s, s.active).some((e, i) => e.name !== ".." && (selection.selected.size ? selection.selected.has(e.name) : i === selection.focus));
};
export function createCommands(state: AppState, controller: Controller, tr: (key: TranslationKey) => string, openTool: (kind: ToolKind) => void): PaletteCommand[] {
  const result: PaletteCommand[] = [];
  const add = (id: string, key: TranslationKey, icon: IconName, shortcut: string, execute: () => void, enabled: PaletteCommand["enabled"] = () => true) => {
    result.push({ id, title: tr(key), icon, shortcut, group: "actions", execute, enabled });
  };
  const command = (id: Command, key: TranslationKey, icon: IconName, enabled?: PaletteCommand["enabled"]) => add(id, key, icon, menuShortcut(id, state.settings.keybindings, state.settings.language), () => controller.command(id), s => (SEARCH_COMMANDS.has(id) || !inSearch(s)) && (enabled?.(s) ?? true));
  command("toggleSidebar", "sidebar.toggle", "sidebar");
  command("toggleSidebarIcons", "sidebar.toggleIcons", "sidebar");
  command("focusSidebar", "sidebar.focus", "sidebar");
  command("goBack", "action.back", "back", s => historyTarget(activeTabOf(s, s.active), "back") !== undefined);
  command("goForward", "action.forward", "forward", s => historyTarget(activeTabOf(s, s.active), "forward") !== undefined);
  command("swapPanes", "menu.view.swapPanes", "swap");
  command("toggleHidden", "menu.view.hidden", "hidden");
  command("terminal", "menu.view.terminal", "terminal");
  command("quickView", "menu.view.quickView", "preview");
  command("widePane", "menu.view.widePane", "wide");
  command("newTab", "action.newTab", "plus");
  command("closeTab", "action.closeTab", "close", s => s.windows[s.active].tabs.length > 1);
  command("copy", "action.copy", "copy", s => transferable(s, "copy"));
  command("move", "action.move", "swap", s => transferable(s, "move"));
  command("trash", "action.trash", "trash", s => selected(s) && writable(s) && !parseRemotePath(activeTabOf(s, s.active).path));
  command("rename", "action.rename", "edit", s => writable(s) && !!focusedEntry(s, s.active) && focusedEntry(s, s.active)?.name !== "..");
  command("makeDir", "action.newFolder", "dir", writable);
  command("makeFile", "action.newFile", "file", writable);
  command("sortRules", "action.sortRules", "dir", s => controller.canSort(s.active));
  command("multiRename", "action.multiRename", "rename", s => selected(s) && writable(s));
  command("open", "context.open", "right", s => ready(s) && notTrash(s) && !!focusedEntry(s, s.active));
  command("goUp", "action.up", "up", s => activeTabOf(s, s.active).path !== "/" && notTrash(s) && (!inSearch(s) || !!focusedEntry(s, s.active)));
  command("view", "keys.cmd.view", "text", focusedFile);
  command("edit", "keys.cmd.edit", "edit", editable);
  command("pack", "context.pack", "archive", s => transferable(s, "copy") && !parseRemotePath(activeTabOf(s, s.active === 0 ? 1 : 0).path));
  command("selectAll", "keys.cmd.selectAll", "check", s => ready(s) && notTrash(s));
  // Only opens the confirmation dialog; nothing is deleted without its token.
  command("deletePermanent", "action.deletePermanent", "close", s => selected(s) && writable(s));
  command("compareFiles", "context.compareFiles", "compare", s => ready(s) && !!controller.diffTargets());
  command("compareDirs", "action.compareDirs", "compare");
  add("usage", "space.button", "disk", "", () => openTool("usage"), s => !inSearch(s));
  add("dupes", "dupes.title", "copy", "", () => openTool("dupes"), s => !inSearch(s));
  add("similar", "similar.title", "images", "", () => openTool("similar"), s => !inSearch(s));
  add("history", "undo.history", "history", "Ctrl+Shift+Z", () => controller.openDialog({ kind: "history" }));
  add("whatsNew", "whatsNew.title", "history", "", () => controller.openWhatsNew(), s => s.outcome.kind !== "newerVersion");
  add("settings", "menu.view.settings", "settings", "Ctrl+,", () => controller.openSettings());
  command("search", "search.menu", "search", s => !searchBlock(activeTabOf(s, s.active).path));
  add("connections", "header.manageConnections", "connect", "Ctrl+N", () => controller.openDialog({ kind: "connections" }));
  add("new", "ssh.new", "import", "", () => { void controller.openConnectionEditor(); });
  for (const [action, key] of [["import", "ssh.import"], ["system", "system.import"]] as const) {
    add(action, key, "import", "", () => controller.openDialog({ kind: "connections", entry: { action } }));
  }
  add("customizeToolbar", "toolbar.customize", "settings", "", () => { document.dispatchEvent(new Event("dualfile:toolbar")); });
  // Ansicht (#43): gilt für das aktive Fenster.
  const view = (id: string, key: TranslationKey, icon: IconName, kind: ViewKey | null, execute: () => void) =>
    add(id, key, icon, kind ? viewShortcut(kind, state.settings.language) : "", execute, inList);
  view("view:thumbs", "view.cmd.thumbs", "grid", "thumbs", () => controller.setViewMode(state.active, "thumbs"));
  view("view:details", "view.cmd.details", "list", "details", () => controller.setViewMode(state.active, "details"));
  view("view:size:s", "view.cmd.size.s", "scale", "smaller", () => controller.setThumbSize(state.active, "s"));
  view("view:size:m", "view.cmd.size.m", "scale", null, () => controller.setThumbSize(state.active, "m"));
  view("view:size:l", "view.cmd.size.l", "scale", "larger", () => controller.setThumbSize(state.active, "l"));
  view("view:reload", "view.reload", "images", null, () => controller.reloadThumbnails(state.active));
  add("view:clear", "view.clearCache", "images", "", () => controller.openDialog({ kind: "thumbCacheClear" }));
  for (const theme of themeNames) {
    add(`theme:${theme}`, `settings.theme.${theme}`, "settings", "", () => controller.updateSettings(s => ({ ...s, theme })));
    result[result.length - 1]!.title = `${tr("palette.theme")}: ${tr(`settings.theme.${theme}`)}`;
  }
  // Sonst immer wählbar: Die Palette übergeht gesperrte Befehle stumm, der Start nennt dagegen den Grund.
  // Nur im Such-Tab gesperrt: Ein Werkzeug darf die Treffer ändern.
  for (const tool of state.settings.externalTools ?? []) result.push({
    id: `tool:${tool.id}`, title: tool.name, icon: "app", shortcut: localizeSpec(tool.shortcut, state.settings.language), group: "tools", enabled: s => !inSearch(s),
    execute: () => { void controller.runExternalTool(tool.id); },
  });
  for (const filter of state.settings.savedFilters ?? []) result.push({
    id: `filter:${filter.id}`, title: `${tr("palette.filter")}: ${filter.name}`, icon: "search", shortcut: "", group: "filters", enabled: () => true,
    execute: () => controller.applySavedFilter(filter.id),
  });
  for (const bookmark of state.settings.bookmarks) result.push({
    id: `bookmark:${bookmark.path}`, title: `${tr("palette.bookmark")}: ${bookmark.name}`, icon: "pin", shortcut: "", group: "bookmarks", enabled: () => true,
    execute: () => { void controller.openBookmark(bookmark.path); },
  });
  for (const { profile, connected } of state.connections) result.push({
    id: `connection:${profile.id}:${connected}`, title: `${tr(connected ? profile.protocol === "system" ? "system.unmount" : "ssh.disconnect" : "ssh.connect")}: ${profile.name}`, icon: connected ? "disconnect" : "connect", shortcut: "", group: "connections", enabled: () => true,
    execute: () => { if (connected && profile.protocol === "system") void controller.unmountPlace(`conn:${profile.id}`); else controller.openDialog({ kind: "connections", entry: { action: connected ? "disconnect" : "connect", profile } }); },
  });
  for (const w of [0, 1] as const) state.windows[w].tabs.forEach((tab, index) => result.push({
    id: `tab:${w}:${index}:${tab.path}`, title: `${tr("palette.tab")}: ${isSearchPath(tab.path) ? searchLabel(state.searches[tab.path], tr) : tab.path} (${w + 1} · ${index + 1})`, icon: "dir", shortcut: "", group: "tabs", enabled: () => true,
    execute: () => { controller.setActive(w); controller.selectTab(w, index); },
  }));
  return result;
}

/** Token/subsequence search, with character offsets preserved for highlighting. */
export function matchCommand(title: string, query: string): Set<number> | null {
  const fold = (s: string) => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replace(/ß/g, "ss").replace(/ae/g, "a").replace(/oe/g, "o").replace(/ue/g, "u");
  const chars: string[] = [], offsets: number[] = [];
  Array.from(title).forEach((char, i) => { for (const c of fold(char)) { chars.push(c); offsets.push(i); } });
  const text = chars.join("");
  const hits = new Set<number>();
  for (const token of fold(query).trim().split(/\s+/).filter(Boolean)) {
    let pos = 0;
    for (const char of token) {
      const found = text.indexOf(char, pos);
      if (found < 0) return null;
      hits.add(offsets[found]!); pos = found + 1;
    }
  }
  return hits;
}
