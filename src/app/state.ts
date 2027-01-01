import { persistentBookmarks } from "../state/bookmarks";
import { emptyContentKinds, type ContentKinds } from "./kindSniffer";
// Zustand der Oberfläche: beide Fenster (Tabs, Auswahl, Eintragsliste), Einstellungen, Aufträge,
// Dialoge und Meldungen. Reine Funktionen; alles Asynchrone liegt im Controller.
import type { UndoEntry as HistoryEntry, UndoResult, ConflictInfo, CoreEvent, DeletePlan, Entry, LoadOutcome, Settings } from "../ipc/types";
import type { RenamePreset, RenameSource } from "../state/multirename";
import { filterEntries } from "../state/filter";
import type { CompareSession, DiffSession } from "../state/compare";
import { isFinished, jobsReducer, closeJob, emptyJobs, type DeleteDialogModel, type JobsState, type OperationPlan } from "../state/operations";
import { entryPath, reconcile, type SelectionState } from "../state/selection";
import { visibleSort, sortEntries } from "../state/sort";
import { isSearchPath } from "../state/paths";
import { defaultPaneView, type PaneView } from "../state/viewModes";
import { activeTab, createWindow, fromSession, moveTab, setSelection, type WindowState, type FolderSize, type FolderSizes } from "../state/tabs";

export type WinIdx = 0 | 1;
export const otherWindow = (w: WinIdx): WinIdx => (w === 0 ? 1 : 0);

export interface PaneListing {
  /** Pfad, zu dem `entries` gehören; null = noch nichts geladen. */
  path: string | null;
  entries: readonly Entry[];
  error: string | null;
  loading: boolean;
}

export interface Toast {
  interruptedMoveId?: string;
  id: number;
  text: string;
  kind: "info" | "error";
}

export type JobKind = "copy" | "move" | "trash" | "delete" | "rename" | "extract" | "pack" | "compare" | "sync" | "undo";

export function holdsContentKinds(dialog: Dialog | null): boolean {
  switch (dialog?.kind) {
    case "trashConfirm":
    case "delete":
    case "transfer":
    case "pack":
    case "rename":
    case "sort":
    case "multiRename":
      return true;
    default:
      return false;
  }
}

export type Dialog =
  | { kind: "placeConfirm"; action: "mount" | "unmount" | "eject" | "powerOff" | "emptyTrash" | "releasePhone"; busy?: boolean; key?: string; target?: "active" | "other" | "tab" }
  | { kind: "trashConfirm"; paths: string[]; search?: boolean }
  | { kind: "trashPurge"; items: { id: string; name: string }[] }
  | { kind: "placeProperties"; key: string }
  | { kind: "whatsNew"; versions: readonly string[] }
  | { kind: "history" }
  | { kind: "connections"; entry?: { action: "import" | "system" | "connect" | "disconnect"; profile?: import("../ipc/types").ConnectionProfile; onConnected?: (root: string) => Promise<boolean> } }
  | { kind: "transfer"; plan: OperationPlan; from: WinIdx; checking?: "review" | "confirm"; review?: import("../ipc/types").TransferPreview }
  | { kind: "delete"; model: DeleteDialogModel; plan: DeletePlan; reason: "permanent" | "trashFailed" }
  | { kind: "rename"; w: WinIdx; dir: string; name: string; existing: readonly string[] }
  | { kind: "makeDir"; w: WinIdx; parent: string; existing: readonly string[] }
  | { kind: "makeFile"; w: WinIdx; parent: string; existing: readonly string[] }
  | { kind: "sort"; w: WinIdx; dir: string; names: readonly string[] | null; other: string | null }
  | { kind: "multiRename"; w: WinIdx; dir: string; sources: readonly RenameSource[]; existing: readonly string[] }
  /** Packen (Strg+Umschalt+P): Quellen des Fensters `w`, Ziel ist der Ordner des Gegenfensters. */
  | { kind: "pack"; w: WinIdx; sources: readonly string[]; sourceNames: readonly string[]; destination: string; drive: string; existing: readonly string[]; suggestion: string }
  /** Ein Archiv ließ sich nicht öffnen; `path` ist die Archivdatei, `external` sagt, ob „Extern öffnen“ möglich ist. */
  | { kind: "xdgMissing"; path: string }
  | { kind: "runProgram"; path: string; program: import("../ipc/types").Program }
  | { kind: "archiveError"; missingRar: boolean; path: string; message: string; external: boolean }
  | { kind: "properties"; entry: Entry; path: string; multiple?: boolean }
  | { kind: "pattern"; mode: "select" | "deselect"; w: WinIdx }
  | { kind: "settings"; tab?: "info" | "dateiliste" | "ausschluss" | "werkzeuge" }
  /** Bestätigung zum Leeren des Miniatur-Caches (#43). */
  | { kind: "thumbCacheClear"; busy?: boolean }
  | { kind: "log"; fromSettings?: boolean }
  /** `from`: Such-Tab, dessen Suche geändert wird. */
  | { kind: "search"; w: WinIdx; from?: string }
  | { kind: "bookmark"; path: string };

export interface DragState {
  from: WinIdx;
  over: WinIdx | null;
  mode: "copy" | "move";
  x: number;
  y: number;
  /** Ordnerzeile unter dem Mauszeiger (in einem der beiden Fenster); Ablegen geht dann in diesen Ordner. */
  folder?: { w: WinIdx; name: string; path: string } | null;
  /** Files dragged in from outside Dualfile (native event); never an internal drag. */
  external?: boolean;
  /** Namen der gezogenen Einträge (nur interne Drags), für das Overlay. */
  names?: readonly string[];
  /** Ziel unter dem Zeiger (Ordnerzeile/-kachel, Pfadabschnitt oder Seitenleisten-Ort); nur interne Drags. */
  hover?: DragHover | null;
  /** Schlüssel des Ziels, dessen Spring-Loading-Wartezeit gerade läuft (pulsiert). */
  spring?: string | null;
}

/**
 * Ziel eines internen Drags. `drop`: "yes" = Ablegen öffnet den Transfer; "explain" = das Ziel nimmt das Ablegen
 * nur an, um die bisherige Meldung/Rückfrage zu zeigen (schreibgeschützt, nicht eingehängt, Papierkorb);
 * "no" = es entsteht kein Drop. Spring-Loading ist davon unabhängig.
 */
export interface DragHover {
  /** `folder:<w>:<pfad>`, `crumb:<w>:<pfad>` oder `place:<schlüssel>`. */
  key: string;
  /** Anzeigename des Ziels im Overlay. */
  label: string;
  drop: "yes" | "explain" | "no";
  /** Text des Overlays, wenn nicht abgelegt werden kann (sonst „Hier nicht ablegbar“). */
  note?: import("../i18n").TranslationKey;
}

export interface ContextMenuState {
  background?: boolean;
  /** Set when the menu was opened on a tab; its index. */
  tab?: number;
  w: WinIdx;
  x: number;
  y: number;
}

/** Der Lister zeigt die Datei, auf der der Fokus des Fensters `w` steht (Blättern verschiebt den Fokus). */
export interface ListerState {
  w: WinIdx;
}

/** Suche eines Such-Tabs; Schlüssel in `AppState.searches` ist sein Pfad (`search:1`). */
export interface SearchSession {
  removed?: ReadonlyMap<string, Entry>;
  root: string;
  options: import("../ipc/types").SearchOptions;
  phase: "running" | "done" | "failed";
  /** Auftrag, aus dem `entries` stammt. */
  jobId?: number;
  entries: readonly Entry[];
  /** Hinweis zu einem unvollständigen Ergebnis. */
  note: import("../i18n").TranslationKey | null;
  error: string;
}

export interface AppState {
  searches: Readonly<Record<string, SearchSession>>;
  places: import("../ipc/types").PlacesSnapshot | null;
  placesAnnouncement: string;
  sidebarFocus: string | null;
  connections: readonly import("../ipc/types").ConnectionEntry[];
  remoteConnections: import("../state/paths").RemoteConnections;
  phase: "loading" | "ready";
  home: string;
  settings: Settings;
  /** State at program start (memory only, never saved); the baseline for the "modified" markers. */
  settingsBase: import("../ipc/types").SettingsBase | null;
  outcome: LoadOutcome;
  saveError: string;
  noticeVisible: boolean;
  windows: readonly [WindowState, WindowState];
  listings: readonly [PaneListing, PaneListing];
  contentKinds: readonly [ContentKinds, ContentKinds];
  /** Name, auf den der Fokus nach dem nächsten Laden springen soll (nach Umbenennen, Hochgehen …). */
  pendingFocus: readonly [string | null, string | null];
  active: WinIdx;
  showHidden: boolean;
  pathEditing: WinIdx | null;
  jobs: JobsState;
  jobKinds: Readonly<Record<number, JobKind>>;
  jobDestinations: Readonly<Record<number, string>>;
  jobsExpanded: boolean;
  closeRequested: number | null;
  itemErrors: readonly import("../ipc/types").ItemErrorInfo[];
  conflicts: readonly ConflictInfo[];
  dialog: Dialog | null;
  menu: ContextMenuState | null;
  toasts: readonly Toast[];
  nextToastId: number;
  history: readonly HistoryEntry[];
  undoBusy: boolean;
  undoJob: number | null;
  undoResults: Readonly<Record<number, UndoResult>>;
  undoToast: HistoryEntry | null;
  drag: DragState | null;
  lister: ListerState | null;
  /** Schnellansicht (Strg+Q): zeigt die fokussierte Datei des aktiven Fensters anstelle des anderen. */
  quickView: boolean;
  /** Volle Breite (GH #28): Nur das aktive Fenster ist zu sehen. Gilt nur für die Sitzung; schließt die Schnellansicht aus. */
  wide: boolean;
  terminal: boolean;
  /** Vergleichsdialog (Strg+Umschalt+D) samt Abgleich; `null` = geschlossen. */
  compare: CompareSession | null;
  /** Textvergleich zweier Dateien; liegt über dem Vergleichsdialog. */
  diff: DiffSession | null;
  /**
   * Voreinstellungen des Mehrfach-Umbenennens. Nur im Sitzungsspeicher: `Settings` und der Rust-Kern
   * kennen dafür kein Feld, und der Kern wird in diesem Schritt nicht geändert.
   */
  renamePresets: readonly RenamePreset[];
  /** Ansichtsmodus je Fenster (Details oder Miniaturen, #43); nur Sitzungszustand, der Ordner wird im localStorage gemerkt. */
  view: readonly [PaneView, PaneView];
}

export const defaultSettings: Settings = {
  sidebarMode: "full", sidebarWidth: 210, sidebarCollapsed: [], sidebarHidden: [], sidebarDiscovery: false,
  settingsWindowSizeMode: "ask", settingsWindowSize: { width: 0, height: 0 },
  version: 10,
  exclusions: { rules: [], builtin: [], useGitignore: false },
  transferReview: "conflicts",
  verifyPolicy: "auto",
  thumbSize: "m",
  thumbRememberView: true,
  thumbMaxFileMb: 256,
  thumbRemote: "ask",
  thumbCacheLimitMb: 512,
  theme: "schiefer",
  accent: "#4f8cff",
  accentAutomatic: true,
  showParentEntry: true,
  showMountBanner: true,
  confirmRun: true,
  rightButton: "menu",
  springLoad: true,
  springLoadDelayMs: 1250,
  terminalHeight: 260,
  terminalShell: "login",
  terminalColors: "green",
  terminalBg: "#102030",
  terminalFg: "#f0e6d2",
  extensionColumn: false,
  showPermissionsColumn: false,
  showUidColumn: false,
  showGidColumn: false,
  paneTintStrength: 100,
  checkUpdatesOnStart: true,
  trayEnabled: false,
  titleBar: "auto",
  startMenuPrompted: false,
  startMenuPromptCount: 0,
  autostartPrompted: false,
  dismissedUpdateVersion: "",
  lastUpdateCheck: null,
  lastSeenVersion: null,
  density: "normal",
  fontSize: 14,
  fontWeight: "normal",
  language: "auto",
  savedFilters: [],
  externalTools: [],
  toolbarButtons: [],
  sort: { rules: [] },
  bookmarks: [],
  paneColorLeft: "",
  paneColorRight: "",
  keybindings: {},
  columnWidths: {},
  ownerColumnWidths: {},
  columnOrder: {},
  session: {
    windows: [
      { tabs: [{ path: "", sort: "name", filter: "" }], activeTab: 0 },
      { tabs: [{ path: "", sort: "name", filter: "" }], activeTab: 0 },
    ],
    activeWindow: 0,
  },
};

const emptyListing: PaneListing = { path: null, entries: [], error: null, loading: false };

export function initialState(): AppState {
  return {
    searches: {},
    places: null, placesAnnouncement: "", sidebarFocus: null,
    connections: [], remoteConnections: {},
    phase: "loading",
    home: "/",
    settings: defaultSettings,
    settingsBase: null,
    outcome: { kind: "fresh" },
    saveError: "",
    noticeVisible: false,
    windows: [createWindow("/"), createWindow("/")],
    listings: [emptyListing, emptyListing],
    contentKinds: [emptyContentKinds(), emptyContentKinds()],
    pendingFocus: [null, null],
    active: 0,
    showHidden: false,
    pathEditing: null,
    jobs: emptyJobs,
    jobKinds: {},
    jobDestinations: {},
    jobsExpanded: true, closeRequested: null, itemErrors: [],
    conflicts: [],
    dialog: null,
    menu: null,
    toasts: [],
    nextToastId: 1,
    history: [], undoBusy: false, undoJob: null, undoResults: {}, undoToast: null,
    drag: null,
    lister: null,
    quickView: false,
    wide: false,
    terminal: false,
    compare: null,
    diff: null,
    renamePresets: [],
    view: [defaultPaneView, defaultPaneView],
  };
}

// ---------------------------------------------------------------- Sichtbare Einträge

const UP_ENTRY: Entry = {
  name: "..",
  kind: "dir",
  size: 0,
  modified: null,
  mode: null,
  hidden: false,
  linkTarget: null,
  brokenLink: false,
  error: null,
};
const NONE: readonly Entry[] = [];

interface VisibleCache {
  sortedSizes?: FolderSizes;
  raw: readonly Entry[];
  key: string;
  result: readonly Entry[];
}
const caches: [VisibleCache | null, VisibleCache | null] = [null, null];

/**
 * Was ein Fenster zeigt: „..“ (außer in der Wurzel), gefiltert, sortiert. Das Ergebnis wird je
 * Fenster zwischengespeichert, damit Tastendrücke bei 5000 Einträgen nicht jedes Mal neu sortieren.
 */
export function visibleEntries(state: AppState, w: WinIdx): readonly Entry[] {
  const tab = activeTab(state.windows[w]);
  const listing = state.listings[w];
  if (listing.path !== tab.path) return NONE;
  const kinds = state.contentKinds[w];
  const key = `${kinds.generation}:${kinds.version}\u0000${tab.path}\u0000${tab.sort}\u0000${state.settings.showPermissionsColumn === true}\u0000${state.settings.showUidColumn === true}\u0000${state.settings.showGidColumn === true}\u0000${tab.filter}\u0000${JSON.stringify(tab.chips)}\u0000${tab.chips?.modified ? Math.floor(Date.now() / 1000) : ""}\u0000${state.showHidden}\u0000${state.settings.showParentEntry !== false}`;
  const cached = caches[w];
  if (cached && cached.raw === listing.entries && cached.key === key && cached.sortedSizes === tab.sortedSizes) return cached.result;
  const spec = visibleSort(tab.sort, state.settings);
  const base = tab.path === "/" || isSearchPath(tab.path) || state.settings.showParentEntry === false ? listing.entries : [UP_ENTRY, ...listing.entries];
  const result = sortEntries(filterEntries(base, tab.filter, state.showHidden, tab.chips, undefined, kinds.kinds), spec.key, spec.direction, tab.sortedSizes);
  caches[w] = { raw: listing.entries, key, result, sortedSizes: tab.sortedSizes };
  return result;
}

// ---------------------------------------------------------------- Aktionen

export type Action =
  | { type: "search"; path: string; session: SearchSession | null }
  | { type: "contentKinds"; w: WinIdx; value: ContentKinds }
  | { type: "places"; snapshot: import("../ipc/types").PlacesSnapshot; announcement: string }
  | { type: "sidebarFocus"; key: string | null }
  | { type: "connections"; entries: readonly import("../ipc/types").ConnectionEntry[]; remote: import("../state/paths").RemoteConnections }
  | { type: "jobsExpanded"; expanded: boolean }
  | { type: "closeRequested"; count: number | null }
  | { type: "itemErrorAdd"; error: import("../ipc/types").ItemErrorInfo }
  | { type: "itemErrorDone"; jobId: number }
  | { type: "undoState"; patch: Partial<Pick<AppState, "history" | "undoBusy" | "undoJob" | "undoResults" | "undoToast">> }
  | { type: "saveError"; error: string }
  | { type: "init"; settings: Settings; outcome: LoadOutcome; home: string }
  | {
      type: "window";
      w: WinIdx;
      update: (window: WindowState) => WindowState;
      /** Mit dem Ergebnis des Ladens zusammen anwenden (ein Schritt, kein Flackern). */
      listing?: { path: string; entries: readonly Entry[] };
      focusName?: string | null;
    }
  | { type: "folderSize"; tab: symbol; name: string; value: FolderSize | null }
  | { type: "listing"; w: WinIdx; path: string; entries: readonly Entry[]; clearSizes?: boolean }
  | { type: "listingError"; w: WinIdx; path: string; message: string }
  | { type: "listingLoading"; w: WinIdx }
  | { type: "selection"; w: WinIdx; update: (selection: SelectionState, entries: readonly Entry[]) => SelectionState }
  | { type: "pendingFocus"; w: WinIdx; name: string | null }
  | { type: "active"; w: WinIdx }
  | { type: "moveTab"; from: WinIdx; index: number; to: WinIdx; slot: number }
  | { type: "swap" }
  | { type: "view"; w: WinIdx; patch: Partial<PaneView> }
  | { type: "settingsBase"; base: import("../ipc/types").SettingsBase | null }
  | { type: "settings"; update: (settings: Settings) => Settings }
  | { type: "toggleHidden" }
  | { type: "pathEdit"; w: WinIdx | null }
  | { type: "job"; event: CoreEvent }
  | { type: "closeJob"; id: number }
  | { type: "jobKind"; id: number; kind: JobKind; destination?: string }
  | { type: "conflictAdd"; conflict: ConflictInfo }
  | { type: "conflictDone"; jobId: number }
  | { type: "dialog"; dialog: Dialog | null }
  | { type: "menu"; menu: ContextMenuState | null }
  | { type: "toastAdd"; interruptedMoveId?: string; text: string; kind: Toast["kind"] }
  | { type: "toastRemove"; id: number }
  | { type: "drag"; drag: DragState | null }
  | { type: "lister"; lister: ListerState | null }
  | { type: "quickView"; on: boolean }
  | { type: "wide"; on: boolean }
  | { type: "terminal"; on: boolean }
  | { type: "compare"; update: (session: CompareSession | null) => CompareSession | null }
  | { type: "diff"; update: (session: DiffSession | null) => DiffSession | null }
  | { type: "renamePresets"; presets: readonly RenamePreset[] }
  | { type: "dismissNotice" };

const hasNotice = (outcome: LoadOutcome): boolean => outcome.kind !== "fresh" && outcome.kind !== "loaded";

function withWindow(state: AppState, w: WinIdx, window: WindowState): AppState {
  const windows: [WindowState, WindowState] = [state.windows[0], state.windows[1]];
  windows[w] = window;
  return { ...state, windows };
}

/** Gleicht Fokus und Markierung des aktiven Tabs eines Fensters mit der sichtbaren Liste ab. */
function reconcileWindow(state: AppState, w: WinIdx): AppState {
  const tab = activeTab(state.windows[w]);
  if (state.listings[w].path !== tab.path) return state; // lädt noch: Markierung nicht anfassen
  const entries = visibleEntries(state, w);
  const pending = state.pendingFocus[w];
  let selection = tab.selection;
  if (pending !== null) selection = { ...selection, focusedName: pending, anchorName: pending };
  const reconciled = reconcile(selection, entries);
  // Filters hide marks; only an actual listing removal discards them.
  reconciled.selected = reconcile(selection, filterEntries(state.listings[w].entries, "", state.showHidden)).selected;
  const next = withWindow(state, w, setSelection(state.windows[w], reconciled));
  if (pending === null) return next;
  const pendingFocus: [string | null, string | null] = [next.pendingFocus[0], next.pendingFocus[1]];
  pendingFocus[w] = null;
  return { ...next, pendingFocus };
}

function withContentKinds(state: AppState, w: WinIdx, value: ContentKinds): AppState {
  const contentKinds: [ContentKinds, ContentKinds] = [...state.contentKinds];
  contentKinds[w] = value;
  return { ...state, contentKinds };
}

function resetContentKinds(state: AppState, w: WinIdx): AppState {
  return withContentKinds(state, w, emptyContentKinds(state.contentKinds[w].generation + 1));
}

function checkFolderSizes(state: AppState, w: WinIdx, entries: readonly Entry[]): AppState {
  const win = state.windows[w], tab = activeTab(win);
  if (!tab.folderSizes?.size) return state;
  const folderSizes = new Map<string, FolderSize>();
  for (const entry of entries) {
    const size = tab.folderSizes.get(entry.name);
    if (size && entry.kind === "dir" && !entry.error && entry.modified != null && entry.modified === size.modified) {
      folderSizes.set(entry.name, size);
    }
  }
  const sortedSizes = tab.sortedSizes && new Map([...tab.sortedSizes].filter(([name]) => folderSizes.has(name)));
  const tabs = win.tabs.slice();
  tabs[win.activeTab] = { ...tab, folderSizes, sortedSizes };
  return withWindow(state, w, { ...win, tabs });
}

function withListing(state: AppState, w: WinIdx, path: string, entries: readonly Entry[], clearSizes = false): AppState {
  if (activeTab(state.windows[w]).path !== path) return state;
  const listings: [PaneListing, PaneListing] = [state.listings[0], state.listings[1]];
  state = checkFolderSizes(state, w, clearSizes ? [] : entries);
  listings[w] = { path, entries, error: null, loading: false };
  return reconcileWindow(resetContentKinds({ ...state, listings }, w), w);
}

function withPending(state: AppState, w: WinIdx, name: string | null): AppState {
  const pendingFocus: [string | null, string | null] = [state.pendingFocus[0], state.pendingFocus[1]];
  pendingFocus[w] = name;
  return { ...state, pendingFocus };
}

export function reducer(state: AppState, action: Action): AppState {
  switch (action.type) {
    case "search": {
      const { [action.path]: _, ...rest } = state.searches;
      return { ...state, searches: action.session ? { ...rest, [action.path]: action.session } : rest };
    }
    case "contentKinds": {
      const current = state.contentKinds[action.w];
      if (action.value.generation !== current.generation ||
          holdsContentKinds(state.dialog)) return state;
      const next = withContentKinds(state, action.w, action.value);
      return current.version === action.value.version ? next : reconcileWindow(next, action.w);
    }
    case "places": return { ...state, places: action.snapshot, placesAnnouncement: action.announcement };
    case "sidebarFocus": return { ...state, sidebarFocus: action.key };
    case "connections": return { ...state, connections: action.entries, remoteConnections: action.remote };
    case "jobsExpanded": return { ...state, jobsExpanded: action.expanded };
    case "closeRequested": return { ...state, closeRequested: action.count };
    case "itemErrorAdd": return { ...state, itemErrors: [...state.itemErrors, action.error] };
    case "itemErrorDone": return { ...state, itemErrors: state.itemErrors.filter(e => e.jobId !== action.jobId) };
    case "undoState": return { ...state, ...action.patch };
    case "init": {
      const session = action.settings.session;
      const windows: [WindowState, WindowState] = [
        session.windows[0] ? fromSession(session.windows[0], action.home) : createWindow(action.home),
        session.windows[1] ? fromSession(session.windows[1], action.home) : createWindow(action.home),
      ];
      return {
        ...state,
        phase: "ready",
        home: action.home,
        settings: action.settings,
        settingsBase: state.settingsBase ?? { settings: action.settings, autostart: null },
        outcome: action.outcome,
        noticeVisible: hasNotice(action.outcome),
        windows,
        active: session.activeWindow === 1 ? 1 : 0,
      };
    }
    case "window": {
      let next = withWindow(state, action.w, action.update(state.windows[action.w]));
      const before = activeTabOf(state, action.w), after = activeTabOf(next, action.w);
      if (before.identity !== after.identity ||
          state.windows[action.w].tabs.length !== next.windows[action.w].tabs.length ||
          before.path !== after.path || !!before.chips?.groups?.length !== !!after.chips?.groups?.length) {
        next = resetContentKinds(next, action.w);
      }
      if (action.focusName !== undefined) next = withPending(next, action.w, action.focusName);
      if (action.listing) return withListing(next, action.w, action.listing.path, action.listing.entries);
      return reconcileWindow(next, action.w);
    }
    case "folderSize": {
      for (const w of [0, 1] as const) {
        const win = state.windows[w], tabs = win.tabs.slice();
        const index = tabs.findIndex(t => t.identity === action.tab);
        if (index < 0) continue;
        const tab = tabs[index]!;
        const folderSizes = new Map(tab.folderSizes);
        if (action.value) folderSizes.set(action.name, action.value);
        else folderSizes.delete(action.name);
        const sortedSizes = !action.value && tab.sortedSizes?.has(action.name)
          ? new Map([...tab.sortedSizes].filter(([name]) => name !== action.name)) : tab.sortedSizes;
        tabs[index] = { ...tab, folderSizes, sortedSizes };
        return withWindow(state, w, { ...win, tabs });
      }
      return state;
    }
    case "listing":
      return withListing(state, action.w, action.path, action.entries, action.clearSizes);
    case "listingError": {
      if (activeTab(state.windows[action.w]).path !== action.path) return state;
      const listings: [PaneListing, PaneListing] = [state.listings[0], state.listings[1]];
      state = checkFolderSizes(state, action.w, []);
      listings[action.w] = { path: action.path, entries: [], error: action.message, loading: false };
      return resetContentKinds({ ...state, listings }, action.w);
    }
    case "listingLoading": {
      const listings: [PaneListing, PaneListing] = [state.listings[0], state.listings[1]];
      listings[action.w] = { ...listings[action.w], loading: true };
      return reconcileWindow(resetContentKinds({ ...state, listings }, action.w), action.w);
    }
    case "selection": {
      const tab = activeTab(state.windows[action.w]);
      const entries = visibleEntries(state, action.w);
      return withWindow(state, action.w, setSelection(state.windows[action.w], action.update(tab.selection, entries)));
    }
    case "pendingFocus":
      return withPending(state, action.w, action.name);
    case "active":
      return state.active === action.w ? state : { ...state, active: action.w };
    case "moveTab": {
      const { from, index, to, slot } = action;
      const windows = moveTab(state.windows, from, index, to, slot);
      if (windows === state.windows) return state;
      let next: AppState = { ...state, windows, active: to };
      for (const w of [0, 1] as const) {
        if (windows[w] !== state.windows[w]) next = reconcileWindow(resetContentKinds(next, w), w);
      }
      return next;
    }
    case "swap": {
      const caches0 = caches[0];
      caches[0] = caches[1];
      caches[1] = caches0;
      const swapped: AppState = {
        ...state,
        windows: [state.windows[1], state.windows[0]],
        contentKinds: [emptyContentKinds(state.contentKinds[0].generation + 1), emptyContentKinds(state.contentKinds[1].generation + 1)],
        listings: [state.listings[1], state.listings[0]],
        pendingFocus: [state.pendingFocus[1], state.pendingFocus[0]],
        view: [state.view[1], state.view[0]],
      };
      return reconcileWindow(reconcileWindow(swapped, 0), 1);
    }
    case "view": {
      const view: [PaneView, PaneView] = [state.view[0], state.view[1]];
      view[action.w] = { ...view[action.w], ...action.patch };
      return { ...state, view };
    }
    case "saveError": return { ...state, saveError: action.error };
    case "settingsBase": return { ...state, settingsBase: action.base };
    case "settings": {
      const next = { ...state, settings: action.update(state.settings) };
      // These settings change the visible order (".." entry, hidden owner sort), so cursor and selection follow by name.
      const same = (next.settings.showParentEntry !== false) === (state.settings.showParentEntry !== false)
        && (next.settings.showPermissionsColumn === true) === (state.settings.showPermissionsColumn === true)
        && (next.settings.showUidColumn === true) === (state.settings.showUidColumn === true)
        && (next.settings.showGidColumn === true) === (state.settings.showGidColumn === true);
      return same ? next : reconcileWindow(reconcileWindow(next, 0), 1);
    }
    case "toggleHidden": {
      const next = { ...state, showHidden: !state.showHidden };
      return reconcileWindow(reconcileWindow(next, 0), 1);
    }
    case "pathEdit":
      return { ...state, pathEditing: action.w };
    case "job": {
      const jobs = jobsReducer(state.jobs, action.event);
      if (action.event.type !== "job") return { ...state, jobs };
      const status = action.event.status;
      const conflicts = isFinished(status.state)
        ? state.conflicts.filter((conflict) => conflict.jobId !== status.id)
        : state.conflicts;
      return { ...state, jobs, conflicts, itemErrors: isFinished(status.state) ? state.itemErrors.filter(e => e.jobId !== status.id) : state.itemErrors };
    }
    case "closeJob":
      return { ...state, jobs: closeJob(state.jobs, action.id) };
    case "jobKind":
      return { ...state, jobKinds: { ...state.jobKinds, [action.id]: action.kind },
        jobDestinations: action.destination ? { ...state.jobDestinations, [action.id]: action.destination } : state.jobDestinations };
    case "conflictAdd":
      return { ...state, conflicts: [...state.conflicts, action.conflict] };
    case "conflictDone": {
      const index = state.conflicts.findIndex((conflict) => conflict.jobId === action.jobId);
      if (index < 0) return state;
      return { ...state, conflicts: state.conflicts.filter((_, i) => i !== index) };
    }
    case "dialog":
      return { ...state, dialog: action.dialog, menu: null };
    case "menu":
      return { ...state, menu: action.menu };
    case "toastAdd":
      return {
        ...state,
        toasts: [...state.toasts.filter((toast, index) => toast.kind === "error" || index >= state.toasts.length - 3), { id: state.nextToastId, interruptedMoveId: action.interruptedMoveId, text: action.text, kind: action.kind }],
        nextToastId: state.nextToastId + 1,
      };
    case "toastRemove":
      return { ...state, toasts: state.toasts.filter((toast) => toast.id !== action.id) };
    case "drag":
      return { ...state, drag: action.drag };
    case "lister":
      return { ...state, lister: action.lister, menu: null };
    case "terminal":
      return state.terminal === action.on ? state : { ...state, terminal: action.on };
    case "quickView":
      return state.quickView === action.on ? state : { ...state, quickView: action.on, wide: state.wide && !action.on };
    case "wide":
      return state.wide === action.on ? state : { ...state, wide: action.on, quickView: state.quickView && !action.on };
    case "compare": {
      const compare = action.update(state.compare);
      return compare === state.compare ? state : { ...state, compare, menu: null };
    }
    case "diff": {
      const diff = action.update(state.diff);
      return diff === state.diff ? state : { ...state, diff, menu: null };
    }
    case "renamePresets":
      return { ...state, renamePresets: action.presets };
    case "dismissNotice":
      return { ...state, noticeVisible: false };
  }
}

// ---------------------------------------------------------------- Abfragen

/** Eintrag mit dem Fokus eines Fensters (auch Ordner und „..“). */
export function focusedEntry(state: AppState, w: WinIdx): Entry | undefined {
  return visibleEntries(state, w)[activeTab(state.windows[w]).selection.focus];
}

/** Pfad der fokussierten Datei (Datei oder Link, nie Ordner und „..“) oder null. */
export function focusedFilePath(state: AppState, w: WinIdx): string | null {
  const entry = focusedEntry(state, w);
  if (!entry || entry.kind === "dir" || entry.name === "..") return null;
  return entryPath(activeTab(state.windows[w]).path, entry);
}

/** Der Teil der Einstellungen, der auf die Platte soll: inklusive aktueller Sitzung. */
export function settingsToPersist(state: AppState, toSession: (w: WindowState) => Settings["session"]["windows"][number]): Settings {
  return {
    ...state.settings,
    bookmarks: persistentBookmarks(state.settings.bookmarks),
    session: { windows: [toSession(state.windows[0]), toSession(state.windows[1])], activeWindow: state.active },
  };
}

export const activeTabOf = (state: AppState, w: WinIdx) => activeTab(state.windows[w]);
