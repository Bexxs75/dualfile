import { useAppState, useController, useT } from "../app/context";
import { hitWriteBlock, copyBlock, SEARCH_COMMANDS } from "../app/search";
import { activeTabOf, focusedEntry, otherWindow } from "../app/state";
import { isArchivePath, isSearchPath } from "../state/paths";
import type { TranslationKey } from "../i18n";
import type { Command } from "../state/keymap";

const KEYS: { label: string; text: TranslationKey; command: Command; danger?: boolean }[] = [
  { label: "F2", text: "fkey.f2", command: "rename" },
  { label: "F3", text: "fkey.f3", command: "view" },
  { label: "F4", text: "fkey.f4", command: "edit" },
  { label: "F5", text: "fkey.f5", command: "copy" },
  { label: "F6", text: "fkey.f6", command: "move" },
  { label: "F7", text: "fkey.f7", command: "makeDir" },
  { label: "F8", text: "fkey.f8", command: "trash", danger: true },
  { label: "⇧F8", text: "fkey.shiftF8", command: "deletePermanent", danger: true },
];

/** Schreibende Befehle: in einem Archivfenster ausgegraut. */
const WRITES = new Set<Command>(["edit", "rename", "move", "makeDir", "trash", "deletePermanent"]);

/** F-Tasten-Leiste: dieselben Befehle wie die Tastatur, klickbar. */
export function FKeys() {
  const controller = useController();
  const tr = useT();
  const search = useAppState((state) => isSearchPath(activeTabOf(state, state.active).path));
  const hitReason = useAppState(state => hitWriteBlock(state, state.active));
  const copyReason = useAppState(state => copyBlock(state, state.active));
  const searchTarget = useAppState((state) => isSearchPath(activeTabOf(state, otherWindow(state.active)).path));
  // Im Such-Tab entscheidet der Treffer, ob er in einem Archiv liegt.
  const readOnly = useAppState((state) => isArchivePath(activeTabOf(state, state.active).path) || isArchivePath(focusedEntry(state, state.active)?.hit ? focusedEntry(state, state.active)!.name : ""));
  const targetReadOnly = useAppState((state) => isArchivePath(activeTabOf(state, otherWindow(state.active)).path));
  return (
    <div className="fkeys" role="toolbar" aria-label={tr("ui.fkeys")}>
      {KEYS.map((key) => {
        const reason: TranslationKey | null = search && !SEARCH_COMMANDS.has(key.command) ? "search.reasonReadonly"
          : hitReason && WRITES.has(key.command) && key.command !== "edit" ? hitReason
          : key.command === "copy" && copyReason ? copyReason
          : searchTarget && (key.command === "copy" || key.command === "move") ? "search.noTarget"
          : (readOnly && (!search || key.command === "edit") && WRITES.has(key.command)) || (targetReadOnly && (key.command === "copy" || key.command === "move")) ? "error.readOnly" : null;
        return (
        <button
          key={key.label}
          type="button"
          className={key.danger ? "danger" : undefined}
          disabled={reason !== null}
          title={reason ? tr(reason) : undefined}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => controller.command(key.command)}
        >
          <kbd>{key.label}</kbd>{" "}<span>{tr(key.text)}</span>
        </button>
        );
      })}
    </div>
  );
}
