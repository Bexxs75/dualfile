import { useEffect } from "react";
import { CLIPBOARD_KEYS, eventToSpec, mapKey, viewKeyCommand, type KeyContext, type Command } from "../state/keymap";
import type { Controller } from "./controller";
import type { AppStore } from "./controller";
import { activeTabOf } from "./state";
import { isModalOpen } from "../components/Modal";

type GlobalAction = "palette" | "connections" | "settings" | "filter" | "pin" | "undoHistory";
export const SIDEBAR_COMMANDS = new Set<Command | GlobalAction>(["palette", "connections", "settings", "filter", "pin", "undo", "undoHistory", "toggleSidebar", "toggleSidebarIcons", "focusSidebar", "switchPane", "newTab", "closeTab", "nextTab", "prevTab", "pathInput", "refresh", "toggleHidden", "swapPanes", "terminal", "quickView", "widePane", "bookmark1", "bookmark2", "bookmark3", "bookmark4", "bookmark5", "bookmark6", "bookmark7", "bookmark8", "bookmark9"]);
const CTRL_ACTIONS: Partial<Record<string, GlobalAction | "undo">> = { k: "palette", p: "palette", n: "connections", ",": "settings", f: "filter", d: "pin", z: "undo" };
const INPUT_TAGS = new Set(["INPUT", "TEXTAREA", "SELECT"]);

/**
 * Globaler Tastaturhandler. Zuordnung über `mapKey` (Kontext Liste/Eingabe); solange ein Dialog,
 * eine Rückfrage oder das Kontextmenü offen ist, gehört die Tastatur dem Dialog. Dazu kommen
 * wenige Kürzel außerhalb der Tabelle: Strg+, (Einstellungen), Strg+D (anheften), Strg+F (Filter),
 * Umschalt+F10 und Menütaste (Kontextmenü).
 */
export function useGlobalKeys(store: AppStore, controller: Controller): void {
  // Holding Enter only repeats on the element where it was pressed. If the focus moves meanwhile (a button opens a
  // confirmation), the repeats would otherwise confirm it.
  useEffect(() => {
    let pressed: EventTarget | null = null;
    const guard = (event: KeyboardEvent): void => {
      if (event.key !== "Enter") return;
      if (!event.repeat) pressed = event.target;
      else if (event.target !== pressed) { event.preventDefault(); event.stopImmediatePropagation(); }
    };
    window.addEventListener("keydown", guard, true);
    return () => window.removeEventListener("keydown", guard, true);
  }, []);
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent): void {
      if (event.defaultPrevented || event.isComposing) return;
      const state = store.getState();
      if (state.phase !== "ready") return;
      if (isModalOpen()) return;
      if (state.closeRequested !== null || state.itemErrors.length > 0 || state.dialog !== null || state.conflicts.length > 0 || state.menu !== null || state.lister !== null || state.compare !== null || state.diff !== null) return;
      const target = event.target instanceof HTMLElement ? event.target : null;
      const typing = target !== null && (INPUT_TAGS.has(target.tagName) || target.isContentEditable);
      const spec = eventToSpec(event);
      // Eigene Werkzeugtasten gehen der Datei-Zwischenablage vor.
      const runTool = (): boolean => {
        if (typing) return false;
        const tool = spec && state.settings.externalTools?.find(t => t.shortcut === spec);
        if (!tool) return false;
        event.preventDefault();
        if (!event.repeat) void controller.runExternalTool(tool.id);
        return true;
      };
      if (target?.closest('[role="dialog"], [role="alertdialog"], [role="menu"]')) return;
      if (target?.closest(".terminal-panel")) return;
      if (spec && Object.values(CLIPBOARD_KEYS).some(key => key === spec)) {
        if (typing || target?.closest(".quick, .lister, [contenteditable=true]") || window.getSelection()?.toString()) return;
        if (runTool()) return;
      }
      if (target?.closest(".sidebar")) {
        const command = mapKey(event, "list", state.settings.keybindings);
        const plainCtrl = event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey;
        const global: GlobalAction | "undo" | undefined = plainCtrl
          ? CTRL_ACTIONS[event.key.toLowerCase()]
          : !event.altKey && event.ctrlKey !== event.metaKey && event.key.toLowerCase() === "z" ? (event.shiftKey ? "undoHistory" : "undo") : undefined;
        const action = global ?? command;
        if (!action && runTool()) return;
        if (!action || !SIDEBAR_COMMANDS.has(action)) return;
        if (!global && command) { event.preventDefault(); controller.command(command); if (command === "switchPane") controller.focusFileList(); return; }
      }
      const context: KeyContext = typing ? "input" : "list";
      // Ein fokussierter Knopf löst sich mit Enter/Leertaste selbst aus.
      if (!typing && (event.key === "Enter" || event.key === " ") && target?.closest("button")) return;

      if (!typing && !event.altKey && (event.ctrlKey !== event.metaKey) && event.key.toLowerCase() === "z") {
        event.preventDefault();
        if (!event.repeat) {
          if (event.shiftKey) controller.openDialog({ kind: "history" });
          else controller.command("undo");
        }
        return;
      }
      const mod = event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey;
      if (mod && ["k", "p"].includes(event.key.toLowerCase())) {
        event.preventDefault();
        if (!event.repeat) document.dispatchEvent(new CustomEvent("dualfile:command-palette"));
        return;
      }
      if (mod && event.key.toLowerCase() === "n" && !typing) {
        event.preventDefault();
        controller.openDialog({ kind: "connections" });
        return;
      }
      if (mod && event.key === ",") {
        event.preventDefault();
        controller.openSettings();
        return;
      }
      if (mod && event.key.toLowerCase() === "d" && !typing) {
        event.preventDefault();
        controller.togglePin();
        return;
      }
      if ((mod && event.key.toLowerCase() === "f") || (!typing && !event.ctrlKey && !event.altKey && !event.metaKey && event.key === "/")) {
        event.preventDefault();
        document.dispatchEvent(new CustomEvent("dualfile:focus-filter", { detail: state.active }));
        return;
      }
      if (!typing && (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10"))) {
        event.preventDefault();
        const row = document.querySelector<HTMLElement>(`[data-pane="${state.active}"] .row.cur, [data-pane="${state.active}"] .tile.cur`);
        const box = row?.getBoundingClientRect();
        controller.openContextMenu(state.active, row ? activeTabOf(state, state.active).selection.focus : null, box ? box.left + 24 : 80, box ? box.bottom : 120);
        return;
      }

      // Ansicht (#43): Strg+Umschalt+1/2 Details/Miniaturen, +-/+= kleiner/größer; gilt für das aktive Fenster.
      const viewKey = typing ? null : viewKeyCommand(event);
      if (viewKey) {
        event.preventDefault();
        if (event.repeat && (viewKey === "details" || viewKey === "thumbs")) return;
        if (viewKey === "details" || viewKey === "thumbs") controller.setViewMode(state.active, viewKey === "details" ? "details" : "thumbs");
        else controller.stepThumbSize(state.active, viewKey === "larger" ? 1 : -1);
        return;
      }
      // Im Kachelraster bewegen auch links/rechts den Fokus (in der Liste haben sie keine Bedeutung).
      if (context === "list" && !event.ctrlKey && !event.altKey && !event.metaKey && (event.key === "ArrowLeft" || event.key === "ArrowRight") && state.view[state.active].mode === "thumbs") {
        event.preventDefault();
        controller.command(event.key === "ArrowLeft" ? (event.shiftKey ? "extendLeft" : "moveLeft") : (event.shiftKey ? "extendRight" : "moveRight"));
        return;
      }

      // Outside the file lists, Tab follows the native order (toolbar and toast buttons).
      if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey && target?.closest("button")) return;
      const command = mapKey(event, context, state.settings.keybindings);
      if (command) {
        event.preventDefault();
        // Gehaltenes Enter öffnet nur einmal: Es soll kein Programm mehrfach oder im nächsten Ordner starten.
        if (event.repeat && (command === "open" || command in CLIPBOARD_KEYS)) return;
        controller.command(command, event.key);
        return;
      }
      if (runTool()) return;
      if (context === "list" && controller.isTypeaheadKey(event)) {
        event.preventDefault();
        controller.typeahead(event.key);
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [store, controller]);
}

