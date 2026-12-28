// Dateisuche: Such-Tabs und ihre Läufe. Der Kern hält höchstens vier Ergebnisse; deshalb werden
// alle Seiten sofort geladen und der Platz in jedem Fall wieder freigegeben. Das Ergebnis liegt
// danach nur im Zustand (`AppState.searches`), solange ein Tab darauf zeigt.
import { CoreError, type DualfileApi } from "../ipc/api";
import { MAX_SEARCH_PAGE, type Entry, type JobStatus, type SearchHit, type SearchOptions, type SearchSummary } from "../ipc/types";
import type { TranslationKey, TranslationParams } from "../i18n";
import type { Command } from "../state/keymap";
import { baseName, isSearchPath, isTrashPath, parentPath, parseRemotePath } from "../state/paths";
import * as tabs from "../state/tabs";
import { selectedSources } from "../state/selection";
import { searchCopyBlock } from "../state/operations";
import { activeTabOf, visibleEntries, type Action, type AppState, type SearchSession, type WinIdx } from "./state";

/**
 * Befehle, die in einem Such-Tab laufen: ansehen, markieren und alles, was die Treffer nicht
 * berührt. Alles Übrige ist gesperrt, neue Befehle also von selbst, bis sie hier stehen.
 */
export const SEARCH_COMMANDS: ReadonlySet<string> = new Set<Command>([
  "moveUp", "moveDown", "moveLeft", "moveRight", "extendLeft", "extendRight", "home", "end", "pageUp", "pageDown",
  "extendUp", "extendDown", "extendHome", "extendEnd", "extendPageUp", "extendPageDown",
  "toggleSelection", "selectByPattern", "deselectByPattern", "invertSelection", "selectAll", "escape",
  "copy", "reviewCopy", "open", "goUp", "view", "edit", "quickView", "widePane", "compareFiles", "refresh", "search",
  "newTab", "closeTab", "nextTab", "prevTab", "switchPane", "swapPanes", "toggleHidden", "terminal",
  "toggleSidebar", "toggleSidebarIcons", "focusSidebar",
  "bookmark1", "bookmark2", "bookmark3", "bookmark4", "bookmark5", "bookmark6", "bookmark7", "bookmark8", "bookmark9",
]);

export function copyBlock(state: AppState, w: WinIdx): TranslationKey | null {
  const { path, selection } = activeTabOf(state, w);
  return isSearchPath(path) ? searchCopyBlock(selectedSources({ path, ...selection, entries: visibleEntries(state, w) })) : null;
}

/** Warum an diesem Ort nicht gesucht werden kann; `null`, wenn es geht. */
export function searchBlock(path: string): TranslationKey | null {
  return isTrashPath(path) ? "search.noTrash" : parseRemotePath(path) ? "search.noServer" : null;
}

/** Hinweis zu einem unvollständigen Ergebnis; `null` als Übersicht: schon vor dem Start abgebrochen. */
export function searchNote(summary: SearchSummary | null): TranslationKey | null {
  if (!summary) return "search.stop.cancelled";
  if (!summary.incomplete) return null;
  return summary.stopped ? `search.stop.${summary.stopped}` : "search.stop.some";
}

/** Ein echter Ordner zu einem Fensterpfad: im Such-Tab der Ordner, in dem gesucht wurde. */
export const realFolder = (state: AppState, path: string): string => (isSearchPath(path) ? state.searches[path]?.root ?? state.home : path);

export function searchLabel(session: SearchSession | undefined, tr: SearchDeps["tr"]): string {
  const { name, text } = session?.options ?? {};
  return `${tr("search.tab")}: ${name || (text ? tr("search.quoted", { text }) : "")}`;
}

const toEntry = ({ identity, path, kind, size, modified, line, excerpt, matchStart, matchLen }: SearchHit): Entry => ({
  name: path, kind, size, modified, mode: null, hidden: false, linkTarget: null, brokenLink: false, error: null,
  hit: { identity, label: baseName(path), dir: parentPath(path), line, excerpt, matchStart, matchLen },
});

interface SearchRun {
  /** Der Kern hat die Suche angenommen (Muster gültig, Platz frei). */
  started: Promise<number>;
  result: Promise<{ hits: SearchHit[]; summary: SearchSummary | null }>;
  /** Bricht ab; `result` liefert dann, was bis dahin gefunden wurde. */
  cancel: () => void;
}

export interface SearchDeps {
  api: DualfileApi;
  get: () => AppState;
  dispatch: (action: Action) => void;
  waitForJob: (id: number) => Promise<JobStatus | null>;
  describeError: (error: unknown, context?: { path?: string }) => string;
  tr: (key: TranslationKey, params?: TranslationParams) => string;
  toast: (text: string) => void;
  /** Lädt die Liste eines Fensters neu; im Such-Tab kommt sie aus dem Zustand. */
  reload: (w: WinIdx) => Promise<void>;
}

export function createSearchFeature({ api, get, dispatch, waitForJob, describeError, tr, toast, reload }: SearchDeps) {
  /** Der jeweils gültige Lauf je Such-Tab; ein abgelöster Lauf räumt sich selbst auf. */
  const runs = new Map<string, SearchRun>();
  let nextTab = 1;

  function run(root: string, options: SearchOptions): SearchRun {
    let job: number | null = null;
    let cancelled = false;
    // Ein schon beendeter Auftrag lässt sich nicht mehr abbrechen; sein Ergebnis kommt dann ganz.
    const stop = (id: number): void => void api.cancelJob(id).catch(() => {});
    // Ein Treffer je Datei: der Pfad ist im Such-Tab der eindeutige Name.
    const started = api.searchStart(root, { ...options, firstMatchOnly: true }).then(id => {
      job = id;
      if (cancelled) stop(id);
      return id;
    });
    const load = async () => {
      const id = await started;
      const status = await waitForJob(id);
      if (!status) stop(id); // Oberfläche beendet; `searchClose` unten gibt den Platz frei, sobald der Lauf endet
      if (status?.state === "failed") throw new Error(status.failed[0]?.message ?? status.name);
      const hits: SearchHit[] = [];
      try {
        for (;;) {
          const page = await api.searchPage(id, hits.length, MAX_SEARCH_PAGE);
          hits.push(...page.hits);
          if (page.hits.length === 0 || hits.length >= page.total) return { hits, summary: page.summary };
        }
      } catch (error) {
        // Auch über die Auftragsleiste abgebrochen, bevor es ein Ergebnis gab.
        if ((cancelled || status?.state === "cancelled") && error instanceof CoreError && error.kind === "notFound") return { hits, summary: null };
        throw error;
      } finally {
        await api.searchClose(id).catch(() => {});
      }
    };
    const result = load();
    result.catch(() => {}); // gemeldet wird in `follow` bzw. über `started`
    return { started, result, cancel: () => { if (cancelled) return; cancelled = true; if (job !== null) stop(job); } };
  }

  function put(path: string, session: SearchSession): void {
    dispatch({ type: "search", path, session });
    for (const w of [0, 1] as const) if (activeTabOf(get(), w).path === path) void reload(w);
  }

  /** Macht `mine` zum gültigen Lauf des Tabs und trägt sein Ergebnis ein. */
  async function follow(path: string, root: string, options: SearchOptions, mine: SearchRun, shown: readonly Entry[] = []): Promise<void> {
    runs.get(path)?.cancel();
    runs.set(path, mine);
    const session: SearchSession = { root, options, phase: "running", entries: shown, note: null, error: "" };
    put(path, session);
    let next: SearchSession;
    try {
      const { hits, summary } = await mine.result;
      next = { ...session, phase: "done", jobId: await mine.started, entries: hits.map(toEntry), note: searchNote(summary) };
    } catch (error) {
      next = { ...session, phase: "failed", entries: [], error: describeError(error, { path: root }) };
    }
    if (runs.get(path) !== mine) return;
    runs.delete(path);
    put(path, next);
  }

  /** Startet aus dem offenen Dialog; Rückgabe: Meldung für den Dialog oder null. `from`: Ergebnis in diesem Tab ersetzen. */
  async function startSearch(w: WinIdx, root: string, options: SearchOptions, from?: string): Promise<string | null> {
    const dialog = get().dialog;
    const mine = run(root, options);
    try { await mine.started; } catch (error) { return describeError(error, { path: root }); }
    if (get().dialog !== dialog) { mine.cancel(); return null; } // inzwischen geschlossen
    dispatch({ type: "dialog", dialog: null });
    const path = from ?? `search:${nextTab++}`;
    // Erst der Tab, dann die Suche: ein Ergebnis ohne Tab würde sofort aufgeräumt.
    if (!from) dispatch({ type: "window", w, update: win => tabs.setSort(tabs.openFolderTab(win, path), "folder") });
    // Ohne Inhaltssuche gibt es die Spalte „Erster Treffer“ nicht mehr.
    else if (!options.text && activeTabOf(get(), w).sort.startsWith("match")) dispatch({ type: "window", w, update: win => tabs.setSort(win, "folder") });
    void follow(path, root, options, mine);
    return null;
  }
  /** Die alten Treffer bleiben bis zum neuen Ergebnis stehen; so behält die Liste Fokus und Markierung. */
  function searchAgain(path: string): void {
    const session = get().searches[path];
    if (session && session.phase !== "running") void follow(path, session.root, session.options, run(session.root, session.options), session.entries);
  }
  const cancelSearch = (path: string): void => runs.get(path)?.cancel();

  /** Strg+Umschalt+S; im Such-Tab dessen Suche ändern. */
  function openSearch(w: WinIdx = get().active): void {
    const path = activeTabOf(get(), w).path;
    const block = searchBlock(path);
    if (block) return toast(tr(block));
    dispatch({ type: "dialog", dialog: { kind: "search", w, ...(isSearchPath(path) ? { from: path } : {}) } });
  }

  /** Nach jeder Änderung der Tabs: Ergebnisse ohne Tab verwerfen, laufende Suchen dabei abbrechen. */
  function dropClosedSearches(): void {
    const { searches, windows } = get();
    for (const path of Object.keys(searches)) {
      if (windows.some(win => win.tabs.some(tab => tab.path === path))) continue;
      runs.get(path)?.cancel();
      runs.delete(path);
      dispatch({ type: "search", path, session: null });
    }
  }

  return { startSearch, searchAgain, cancelSearch, openSearch, dropClosedSearches };
}
