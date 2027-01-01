import { createFolderSizes } from "./folderSizes";
import * as availability from "../state/availability";
import { isToolError, trimContext, usesSide } from "../state/tools";
import { KindSniffer } from "./kindSniffer";
import { PLAN_ROW_LIMIT, transferSpace } from "../state/planReview";
import { hasChips } from "../state/filter";
import { buildPlaces, inside } from "../state/places";
import { systemPlaceExists } from "../ipc/systemPlaces";
import { currentVersion, releaseNotes } from "../release-notes";
import { selectReleaseVersions, seenVersionOnClose } from "../state/releaseNotes";
import { formatJobPresentation } from "../state/jobPresentation";
// Verbindet Zustand, Zustandsmodule und die API: alle Abläufe, die etwas anstoßen (Laden, Kopieren,
// Löschen …). Komponenten rufen nur diese Methoden und lesen den Zustand.
import { CoreError, type DualfileApi, type NativeDropEvent } from "../ipc/api";
import type { ConflictInfo, CoreEvent, Entry, JobStatus, PackFormat, Program, RenameItem, Resolution, Settings, ThumbSize } from "../ipc/types";
import { createTranslator, errorKey, resolveLanguage, type Language, type TranslationKey, type TranslationParams } from "../i18n";
import type { Command } from "../state/keymap";
import { bookmarkNumber } from "../state/keymap";
import * as bookmarkOps from "../state/bookmarks";
import { nameError } from "../state/names";
import { deletePreset, emptyTags, sanitizePresets, savePreset, type MultiRenameRules } from "../state/multirename";
import {
  confirmDelete as confirmDeleteToken,
  deleteDialogModel,
  failureReason,
  isFinished,
  planOperation,
  planPaths,
  withDestination,
  type OperationKind,
  type OperationPlan,
  type PaneSnapshot,
} from "../state/operations";
import { currentRemotePath, displayPath, parseRemotePath, archiveHostFolder, archiveRootOf, archiveBaseName, baseName, isArchiveName, isArchivePath, isSearchPath, isTrashPath, joinPath, normalizePath, parentPath } from "../state/paths";
import { suggestPackBase } from "../state/pack";
import * as sel from "../state/selection";
import { entryLabel } from "../state/fileGroup";
import { formatSort, toggleSort, visibleSort, type SortKey } from "../state/sort";
import * as tabs from "../state/tabs";
import { forgetView, rememberView, rememberedView, stepSize, viewKey, type ViewMode } from "../state/viewModes";
import { createTypeahead, isTypeaheadKey, typeahead as typeaheadStep } from "../state/typeahead";
import { createBookmarksFeature } from "./bookmarks";
import { createCompareFeature } from "./compare";
import { hitWriteBlock, copyBlock, createSearchFeature, realFolder, SEARCH_COMMANDS } from "./search";
import { createTrashFeature } from "./trash";
import type { Store } from "./store";
import {
  type Dialog,
  activeTabOf,
  focusedEntry,
  otherWindow,
  settingsToPersist,
  visibleEntries,
  type Action,
  type AppState,
  type DragState,
  type JobKind,
  type WinIdx,
} from "./state";

export interface Timers {
  set(callback: () => void, ms: number): unknown;
  clear(handle: unknown): void;
}

export interface ControllerOptions {
  /** Wartezeit bis zum Speichern nach einer Änderung (entprellt). */
  saveDelayMs?: number;
  toastMs?: number;
  /** Erfolgreich beendete Aufträge verschwinden nach dieser Zeit aus der Liste. */
  jobDismissMs?: number;
  clock?: () => number;
  navigatorLanguage?: string;
  timers?: Timers;
}

const realTimers: Timers = {
  set: (callback, ms) => setTimeout(callback, ms),
  clear: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
};

/** Fehlerarten, bei denen der Papierkorb nicht „ausgefallen“ ist: hier hilft endgültiges Löschen nicht. */
const NO_FALLBACK_KINDS = new Set(["changedSincePlan", "invalidInput", "notFound", "invalidPath", "invalidName", "cancelled", "invalidTarget", "readOnly"]);

export type AppStore = Store<AppState, Action>;

export function createController(api: DualfileApi, store: AppStore, options: ControllerOptions = {}) {
  const timers = options.timers ?? realTimers;
  const saveDelay = options.saveDelayMs ?? 400;
  const toastMs = options.toastMs ?? 4500;
  const jobDismissMs = options.jobDismissMs ?? 8000;
  const clock = options.clock ?? (() => Date.now());
  const navLanguage = options.navigatorLanguage ?? (typeof navigator === "undefined" ? undefined : navigator.language);

  const get = (): AppState => store.getState();
  const dispatch = (action: Action): void => store.dispatch(action);
  const language = (): Language => resolveLanguage(get().settings.language, navLanguage);
  const tr = (key: TranslationKey, params?: TranslationParams): string => createTranslator(language())(key, params);

  const folderSizes = createFolderSizes(api, get, dispatch);
  const compareFeature = createCompareFeature({ api, get, dispatch, tr, toast, describeError, flushExclusions });

  const reqSeq: [number, number] = [0, 0];
  const pageSize: [number, number] = [10, 10];
  let typeaheadState = createTypeahead();
  const timerHandles = new Set<unknown>();
  let unsubscribeEvents: (() => void) | null = null;
  let kindSniffer: KindSniffer | undefined;
  let unsubscribeStore: (() => void) | null = null;
  let disposed = false;
  /** Spring-Loading: genau ein Ziel/Timer; `fired` bleibt bis zum Verlassen stehen, wenn der Wechsel nichts änderte. */
  let spring: { key: string; timer: unknown; fired: boolean } | null = null;
  /** Entprelltes Verlassen (WebKit meldet dragleave oft ohne relatedTarget). */
  let leave: { key: string; timer: unknown } | null = null;

  const unmounting = new Set<string>();
  let placesRequest: Promise<void> | null = null;
  let placesAgain = false;
  let discoveredServices: import("../ipc/types").DiscoveredService[] = [];
  let discoveryRequest: Promise<void> | null = null;
  let discoveryAgain = false;
  let discoveryEpoch = 0;
  let lastVisibleMode: "icons" | "full" = "full";
  let placesVisibility: boolean | null = null;
  function sidebarVisible() { return (get().settings.sidebarMode ?? "full") !== "hidden" && (typeof document === "undefined" || document.visibilityState !== "hidden"); }
  function syncPlacesVisibility() {
    const visible = sidebarVisible();
    if (placesVisibility === visible) return;
    placesVisibility = visible;
    void api.placesSetVisible(visible).catch(() => {});
    if (visible) void refreshPlaces();
  }
  function refreshDiscovery(): Promise<void> {
    if (discoveryRequest) { discoveryAgain = true; return discoveryRequest; }
    discoveryRequest = (async () => {
      do {
        discoveryAgain = false;
        const epoch = discoveryEpoch;
        try {
          const services = await api.discoverySnapshot();
          if (disposed) return;
          if (epoch !== discoveryEpoch || discoveryAgain) continue;
          discoveredServices = get().settings.sidebarDiscovery ? services : [];
          const snapshot = get().places;
          if (snapshot) dispatch({ type: "places", snapshot: { ...snapshot, discoveredServices }, announcement: get().placesAnnouncement });
        } catch { /* Retain the last discovery cache until the next event. */ }
      } while (discoveryAgain && !disposed);
    })().finally(() => { discoveryRequest = null; });
    return discoveryRequest;
  }
  function refreshPlaces(): Promise<void> {
    if (placesRequest) { placesAgain = true; return placesRequest; }
    placesRequest = (async () => {
      do {
        placesAgain = false;
        try {
          const snapshot = await api.placesSnapshot();
          if (disposed) return;
          // A slow places response must not overwrite a newer discovery-only update.
          snapshot.discoveredServices = discoveredServices;
          const old = get().places;
          const mounted = (p: import("../ipc/types").PlacesSnapshot) => [...p.drives.filter(d => d.mounted !== false || d.fstab?.automount), ...p.networkMounts.filter(m => m.mountedAt).map(m => ({ path: m.mountedAt!, name: m.name }))];
          const before = old ? mounted(old) : [], after = mounted(snapshot);
          const removed = before.filter(d => !old?.drives.some(previous => previous.path === d.path && previous.fstab?.automount) && !after.some(n => n.path === d.path));
          const added = old ? after.filter(d => !before.some(n => n.path === d.path)) : [];
          const plugged = old ? snapshot.drives.filter(d => d.mounted === false && d.deviceActions && !old.drives.some(p => p.deviceActions?.key === d.deviceActions?.key)) : [];
          const unplugged = old?.drives.filter(d => d.mounted === false && d.deviceActions && !snapshot.drives.some(p => p.deviceActions?.key === d.deviceActions?.key)) ?? [];
          const announcement = [...plugged.map(d => tr("sidebar.deviceAdded", { name: d.name })), ...unplugged.map(d => tr("sidebar.removed", { name: d.name })), ...added.map(d => tr("sidebar.added", { name: d.name })), ...removed.map(d => tr("sidebar.removed", { name: d.name }))].join(". ");
          dispatch({ type: "places", snapshot, announcement: announcement || get().placesAnnouncement });
          let movedTabs = false;
          for (const w of [0, 1] as const) {
            const affected = (path: string) => removed.some(d => d.path !== "/" && ![...unmounting].some(root => pathInPlace(path, root)) && inside(path, d.path));
            const reloadActive = affected(activeTabOf(get(), w).path);
            if (get().windows[w].tabs.some(t => affected(t.path))) {
              movedTabs = true;
              reqSeq[w]++;
              dispatch({ type: "window", w, update: win => ({ ...win, tabs: win.tabs.map(t => affected(t.path) ? tabs.createTab(get().home, t.sort) : t) }) });
              if (reloadActive) void reload(w);
            }
          }
          if (movedTabs) toast(tr("sidebar.removedHome"));
        } catch { /* Keep the last complete snapshot when a filesystem misses its deadline. */ }
      } while (placesAgain && !disposed);
    })().finally(() => { placesRequest = null; });
    return placesRequest;
  }
  function toggleSidebar() {
    const mode = get().settings.sidebarMode ?? "full";
    if (mode !== "hidden") lastVisibleMode = mode;
    updateSettings(s => ({ ...s, sidebarMode: mode === "hidden" ? lastVisibleMode : "hidden" }));
  }
  function toggleSidebarIcons() {
    const mode = get().settings.sidebarMode ?? "full";
    lastVisibleMode = mode === "icons" ? "full" : "icons";
    updateSettings(s => ({ ...s, sidebarMode: lastVisibleMode }));
  }
  function setSidebarWidth(width: number) {
    updateSettings(s => ({ ...s, sidebarWidth: Math.max(160, Math.min(400, Math.round(width))), sidebarMode: "full" }));
  }
  function collapseSidebarSection(id: string, collapse: boolean) {
    updateSettings(s => ({ ...s, sidebarCollapsed: collapse ? [...new Set([...(s.sidebarCollapsed ?? []), id])] : (s.sidebarCollapsed ?? []).filter(v => v !== id) }));
  }
  function hidePlace(key: string, hidden: boolean) {
    if (key.startsWith("bookmark:")) return;
    updateSettings(s => ({ ...s, sidebarHidden: hidden ? [...new Set([...(s.sidebarHidden ?? []), key])].slice(0, 500) : (s.sidebarHidden ?? []).filter(v => v !== key) }));
  }
  async function openPlace(key: string, target: "active" | "other" | "tab" = "active", releasePhone = false) {
    const state = get();
    if (key.startsWith("filter:")) { applySavedFilter(key.slice(7)); return; }
    const place = buildPlaces(state.places, state.connections, state.settings, state.home, true).flatMap(s => s.entries).find(e => e.key === key);
    if (!place || place.disabled || isUnmountBusy()) return;
    if (place.discoveryKey) { await openConnectionEditor(undefined, place.discoveryKey); return; }
    let destination = place.path;
    if (place.state === "unmounted") {
      if (!place.canMount) return;
      dispatch({ type: "dialog", dialog: { kind: "placeConfirm", action: "mount", key, busy: true } });
      try {
        if (key.startsWith("fstab:") && place.path) await api.fstabMount(place.path);
        else if (place.deviceKey) destination = await api.deviceMount(releasePhone ? `release:${place.deviceKey}` : place.deviceKey);
        await refreshPlaces();
      }
      catch (error) {
        // KDE keeps phones to itself: offer to free it instead of only reporting the failure.
        const held = error instanceof CoreError && error.kind === "phoneHeldByKde";
        dispatch({ type: "dialog", dialog: held ? { kind: "placeConfirm", action: "releasePhone", key, target } : null });
        if (!held) placeFailure(error);
        return;
      }
      dispatch({ type: "dialog", dialog: null });
    }
    if (key.startsWith("trash:")) { if (target === "other") showBoth(); openTrash(target === "other" ? otherWindow(state.active) : state.active); return; }
    const w = target === "other" ? otherWindow(state.active) : state.active;
    if (target === "other") showBoth();
    if (target === "tab") {
      newTab(w);
      dispatch({ type: "window", w, update: win => ({ ...win, tabs: win.tabs.map((t, i) => i === win.activeTab ? { ...t, lockRoot: undefined } : t) }) });
    }
    await enterPlace(w, key, place, destination);
  }
  /** Wechselt das Fenster zu einem erreichbaren Ort (Verbindungsfluss, Remote-Pfadabbildung); auch für Spring-Loading. */
  async function enterPlace(w: WinIdx, key: string, place: import("../state/places").Place, destination: string | undefined): Promise<void> {
    if (place.profileId) {
      const entry = get().connections.find(e => e.profile.id === place.profileId);
      if (entry) await chooseConnection(w, entry.profile);
    } else if (place.systemKey) {
      const profile = await saveSystemPlace(key, place.systemKey);
      if (profile) await chooseConnection(w, profile);
    } else if (destination) await navigatePlace(w, destination);
  }
  /**
   * Connecting needs a stored profile (password store, host-key trust, start folder), so
   * opening a desktop bookmark first saves it exactly like "Save as connection" and then
   * connects like any saved connection. The list is fetched directly: the backend's change
   * event may supersede a concurrent refresh, and the new profile must not be missed.
   */
  async function saveSystemPlace(key: string, placeKey: string): Promise<import("../ipc/types").ConnectionProfile | null> {
    const bookmark = get().places?.systemPlaces?.find(p => p.placeKey === placeKey);
    if (!bookmark) return null;
    try {
      await api.placesSaveConnection(key);
      const entries = await api.connectionsList();
      void refreshConnections();
      return entries.find(e => systemPlaceExists(bookmark, [e.profile]))?.profile ?? null;
    } catch (error) { fail(error); return null; }
  }
  function findPlace(key: string) {
    const s = get();
    return buildPlaces(s.places, s.connections, s.settings, s.home, true).flatMap(section => section.entries).find(e => e.key === key);
  }
  const readOnlyPlace = (path: string) => availability.readOnlyPlace(get(), path);
  const unmountedPlace = (path: string) => availability.unmountedPlace(get(), path);
  function placeFailure(error: unknown) {
    const code = error instanceof CoreError ? error.kind : "notPermitted";
    const keys = { busy: "sidebar.errorBusy", notPermitted: "sidebar.errorPermission", permissionDenied: "sidebar.errorPermission", notFound: "sidebar.errorMissing", helperMissing: "sidebar.errorHelper", polkitDismissed: "sidebar.errorDismissed", timeout: "sidebar.errorTimeout", phoneFailed: "sidebar.errorPhone" } as const;
    toast(tr(keys[code as keyof typeof keys] ?? "sidebar.errorPermission"), "error");
  }
  const remoteConnected = (id: string): boolean => get().connections.some(e => e.connected && (e.profile.id === id || e.connectionId === id));
  /** Was das Ablegen auf einem Ort bewirkt: Meldung (abgelehnt), Papierkorb-Rückfrage oder Transfer in den Pfad. */
  function placeDropTarget(key: string, place: import("../state/places").Place, from: WinIdx): { block: TranslationKey } | { trash: true } | { path: string } {
    if (key.startsWith("trash:")) return lockedFolder(from) || parseRemotePath(activeTabOf(get(), from).path) ? { block: "error.readOnly" } : { trash: true };
    if (place.state === "disconnected") return { block: "sidebar.dropConnect" };
    if (place.state === "unmounted" || place.disabled || !place.path) return { block: "sidebar.dropMount" };
    const path = resolvePlace(place.path)?.path;
    if (!path) return { block: "sidebar.dropConnect" };
    if (isArchivePath(path) || place.readOnly || readOnlyPlace(path)) return { block: "error.readOnly" };
    const remote = parseRemotePath(path);
    if (remote && !remoteConnected(remote.id)) return { block: "sidebar.dropConnect" };
    return { path };
  }
  function dropOnPlace(key: string) {
    const drag = get().drag; finishDrop();
    if (!drag || internal?.search || refuseInSearch(drag.from)) return;
    const place = findPlace(key);
    if (!place) return;
    const target = placeDropTarget(key, place, drag.from);
    if ("block" in target) { toast(tr(target.block), "error"); return; }
    if ("trash" in target) {
      const paths = targetPaths(drag.from);
      if (paths.length) openTargetConfirmation({ kind: "trashConfirm", paths }, captureTargets(drag.from, paths));
      return;
    }
    transferDrop(drag, target.path);
  }
  function bookmarkTarget(w: WinIdx): string | null {
    const dir = activeTabOf(get(), w).path;
    if (!dir.startsWith("/") && !parseRemotePath(dir) && !dir.startsWith("plugin:")) return null;
    const names = targetNames(w);
    if (names.length !== 1) return null;
    if (entriesOf(w).find(e => e.name === names[0])?.kind !== "dir") return null;
    const path = joinPath(dir, names[0]!);
    return bookmarkOps.bookmarkPath(path, get()) ?? path;
  }
  function pinDraggedBookmark(index: number) {
    const drag = get().drag; finishDrop();
    if (!drag || internal?.search || refuseInSearch(drag.from)) return;
    const plan = planOperation("copy", snapshot(drag.from), snapshot(otherWindow(drag.from)));
    if (!plan || plan.count !== 1 || plan.folderCount !== 1) { toast(tr("sidebar.pinFolder"), "error"); return; }
    pinBookmarkPath(plan.sources[0]!, undefined, index);
  }
  const pathInPlace = (path: string, root: string) => inside(isArchivePath(path) ? archiveHostFolder(path) ?? path : path, root);
  function isUnmountBusy() { const d = get().dialog; return d?.kind === "placeConfirm" && d.busy === true; }
  async function unmountPlace(key: string, confirmed = false, action: "unmount" | "eject" | "powerOff" = "unmount") {
    const place = findPlace(key);
    if (!place || !(action === "unmount" ? place.canUnmount : place.canRemove) || isUnmountBusy()) return;
    const root = place.path;
    const suppressedRoots: string[] = [];
    dispatch({ type: "dialog", dialog: { kind: "placeConfirm", action, key, busy: true } });
    try {
      // Redacted GVfs paths stay in the backend; only indices into our own tabs return.
      const tabPaths = get().windows.flatMap(w => w.tabs.map(t => t.path));
      const membershipKey = place.deviceKey && (action !== "unmount" || !key.startsWith("fstab:"))
        ? `${action === "unmount" ? "device" : "whole-device"}:${place.deviceKey}`
        : place.mountKey ?? (root ? `path:${root}` : undefined);
      const affectedPaths = membershipKey
        ? (await api.placesMountAffected(membershipKey, tabPaths)).map(i => tabPaths[i]).filter((p): p is string => !!p)
        : [];
      if (!confirmed && affectedPaths.length) {
        dispatch({ type: "dialog", dialog: { kind: "placeConfirm", action, key } }); return;
      }
      // Keep navigation behind a modal while the helper owns the mount. All current tabs
      // were checked above; no new tab can enter the mount during this operation.
      dispatch({ type: "dialog", dialog: { kind: "placeConfirm", action, key, busy: true } });
      // Suppress unplug recovery for every partition while the operation is pending.
      // Tabs move only once the requested helper sequence has succeeded.
      suppressedRoots.push(...(root ? [root] : []), ...affectedPaths);
      for (const point of suppressedRoots) unmounting.add(point);
      if (place.deviceKey && action === "eject") await api.deviceEject(place.deviceKey);
      else if (place.deviceKey && action === "powerOff") await api.devicePowerOff(place.deviceKey);
      else if (place.deviceKey && !key.startsWith("fstab:")) await api.deviceUnmount(place.deviceKey);
      else if (place.mountKey) await api.placesMountUnmount(place.mountKey);
      else if (place.profileId) await api.systemMountUnmount(place.profileId);
      else if (root) await api.fstabUnmount(root);
      const affected = (path: string) => affectedPaths.includes(path) || !!root && pathInPlace(path, root);
      for (const w of [0, 1] as const) {
        if (!get().windows[w].tabs.some(t => affected(t.path))) continue;
        reqSeq[w]++;
        dispatch({ type: "window", w, update: win => ({ ...win, tabs: win.tabs.map(t => affected(t.path) ? tabs.createTab(get().home, t.sort) : t) }) });
        void reload(w);
      }
      await refreshConnections(); await refreshPlaces();
    } catch (error) { placeFailure(error); await refreshPlaces(); }
    finally {
      for (const point of suppressedRoots) unmounting.delete(point);
      const dialog = get().dialog;
      if (dialog?.kind === "placeConfirm" && dialog.busy) dispatch({ type: "dialog", dialog: null });
    }
  }
  async function confirmPlaceAction() {
    const dialog = get().dialog;
    if (dialog?.kind !== "placeConfirm" || dialog.busy) return;
    dispatch({ type: "dialog", dialog: null });
    if (dialog.action === "releasePhone") { if (dialog.key) await openPlace(dialog.key, dialog.target, true); return; }
    if (["unmount", "eject", "powerOff"].includes(dialog.action) && dialog.key) { await unmountPlace(dialog.key, true, dialog.action as "unmount" | "eject" | "powerOff"); return; }
    try {
      if (dialog.action !== "emptyTrash") return;
      const { id, skipped } = await api.trashEmpty();
      dispatch({ type: "jobKind", id, kind: "delete" });
      const modes = (list: typeof skipped) => [...new Set(list.map(s => (s.mode & 0o777).toString(8).padStart(3, "0")))].join(", ");
      const noAccess = skipped.filter(s => s.reason === "noAccess"), loose = skipped.filter(s => s.reason !== "noAccess");
      if (loose.length) toast(tr("sidebar.trashSkipped", { count: loose.length, modes: modes(loose) }), "error");
      if (noAccess.length) toast(tr("sidebar.trashNoAccess", { count: noAccess.length, modes: modes(noAccess) }), "error");
      await refreshPlaces();
    } catch (error) { fail(error); }
  }
  async function savePlaceConnection(key: string) {
    const place = findPlace(key);
    if (!place) return;
    try { await api.placesSaveConnection(place.mountKey ? `mount:${place.mountKey}` : key); await refreshConnections(); }
    // Saving a desktop bookmark mounts nothing, so a mount-permission message would mislead.
    catch (error) { if (place.systemKey) fail(error); else placeFailure(error); }
  }
  function focusFileList() { document.querySelector<HTMLElement>(`[data-pane="${get().active}"] [role="grid"]`)?.focus(); }
  function focusSidebar() {
    if (get().settings.sidebarMode === "hidden") toggleSidebar();
    later(() => document.querySelector<HTMLElement>('.sidebar [role="treeitem"][tabindex="0"]')?.focus(), 0);
  }
  const focusPlaces = () => { void refreshPlaces(); };
  const visibilityPlaces = () => syncPlacesVisibility();
  function pollPlaces() { if (disposed) return; if (sidebarVisible()) void refreshPlaces(); later(pollPlaces, 60000); }

  let connectionRequest = 0;
  async function refreshConnections(): Promise<void> {
    const request = ++connectionRequest;
    try {
      const entries = await api.connectionsList();
      const remote = Object.fromEntries(Object.entries(get().remoteConnections).map(([id, value]) => [id, { ...value, connected: false }]));
      await Promise.all(entries.map(async (entry) => {
        if (!entry.connectionId) return;
        const p = entry.profile;
        let host = p.host, user = p.user, port = p.port || (p.protocol === "smb" ? 445 : p.protocol === "sftp" ? 22 : 21);
        let known = true;
        if (p.transport === "openssh") {
          try {
            const resolved = await api.sshHostResolve(p.host);
            host = resolved.hostname; user ||= resolved.user; port = p.port || resolved.port;
          } catch { known = false; }
        }
        const endpoint = `${user ? `${user}@` : ""}${host.includes(":") ? `[${host}]` : host}:${port}`;
        // Die erste Sicht gilt: der Kern trennt z. B. beim Benutzerwechsel nicht, die Verbindung bleibt die alte.
        const previous = remote[entry.connectionId];
        const identity = previous ? previous.identity : !known ? undefined : JSON.stringify([
          p.id, p.protocol, p.transport ?? "builtin", p.host.toLowerCase(), p.port, p.user,
          p.share, p.domain, p.guest, p.export, p.uid, p.gid, user, host.toLowerCase(), port,
        ]);
        remote[entry.connectionId] = { profile: p, connected: entry.connected, endpoint, identity };
      }));
      if (!disposed && request === connectionRequest) dispatch({ type: "connections", entries, remote });
    } catch (error) { if (!disposed && request === connectionRequest) fail(error); }
  }

  const later = (callback: () => void, ms: number): void => {
    const handle = timers.set(() => {
      timerHandles.delete(handle);
      callback();
    }, ms);
    timerHandles.add(handle);
  };

  // ---------------------------------------------------------------- Meldungen

  function describeError(error: unknown, context: { path?: string; name?: string } = {}): string {
    if (error instanceof CoreError) {
      const key = errorKey(error.kind);
      const text = tr(key, {
        path: context.path ?? context.name ?? error.message,
        name: context.name ?? context.path ?? error.message,
        reason: error.message,
      });
      return key === "error.unknown" ? `${text} ${error.message}` : text;
    }
    return error instanceof Error ? error.message : tr("error.unknown");
  }

  /** Fehlermeldungen der Oberfläche landen auch in der Logdatei; ein Fehler dabei wird verschluckt, damit kein Toast-Kreis entsteht. */
  function logToFile(text: string): void {
    // eslint-disable-next-line no-control-regex
    const message = text.replace(/[\u0000-\u001f\u007f]/g, " ").slice(0, 2000);
    try {
      void Promise.resolve(api.logFrontend("error", message)).catch(() => {});
    } catch {
      /* nichts tun */
    }
  }

  function toast(text: string, kind: "info" | "error" = "info", log = kind === "error"): void {
    const id = get().nextToastId;
    dispatch({ type: "toastAdd", text, kind });
    if (log) logToFile(text);
    later(() => dispatch({ type: "toastRemove", id }), kind === "error" ? Math.max(6000, toastMs * 2) : toastMs);
  }
  const fail = (error: unknown, context?: { path?: string; name?: string }): void =>
    toast(describeError(error, context), "error");

  // ---------------------------------------------------------------- Laden

  async function reload(w: WinIdx, then?: { focusName?: string; clearSizes?: boolean }): Promise<void> {
    const startPath = activeTabOf(get(), w).path;
    if (isSearchPath(startPath)) {
      if (then?.focusName) dispatch({ type: "pendingFocus", w, name: then.focusName });
      reqSeq[w]++; // eine noch laufende Auflistung darf den Such-Tab nicht wegführen
      return dispatch({ type: "listing", w, path: startPath, entries: get().searches[startPath]?.entries ?? [] });
    }
    if (isTrashPath(startPath)) { dispatch({ type: "listing", w, path: startPath, entries: [] }); return; }
    const removing = () => [...unmounting].some(root => pathInPlace(startPath, root));
    if (removing()) return;
    const seq = ++reqSeq[w];
    if (then?.focusName !== undefined) dispatch({ type: "pendingFocus", w, name: then.focusName });
    let path = startPath;
    for (;;) {
      try {
        const listing = await api.list(path);
        if (seq !== reqSeq[w] || disposed || removing()) return;
        if (listing.path !== path) path = listing.path;
        if (path !== activeTabOf(get(), w).path) {
          dispatch({ type: "window", w, update: (win) => tabs.navigate(win, path), listing: { path, entries: listing.entries } });
        } else dispatch({ type: "listing", w, path, entries: listing.entries, clearSizes: then?.clearSizes });
        if (parseRemotePath(path)) await refreshConnections();
        return;
      } catch (error) {
        if (seq !== reqSeq[w] || disposed || removing()) return;
        await refreshConnections();
        if (seq !== reqSeq[w] || disposed || removing()) return;
        // Der Ordner ist verschwunden (außen gelöscht/umbenannt): zur nächsten vorhandenen Ebene.
        if (error instanceof CoreError && error.kind === "notFound" && path !== "/" && parentPath(path) !== path) {
          path = parentPath(path);
          continue;
        }
        const current = activeTabOf(get(), w).path;
        dispatch({ type: "listingError", w, path: current, message: describeError(error, { path: current }) });
        return;
      }
    }
  }

  // Edits below a folder need not change its mtime. A manual refresh must
  // therefore also drop totals that an automatic listing would have kept.
  function refresh(w: WinIdx) {
    return reload(w, { clearSizes: true });
  }

  /** Wechselt in einen Ordner; schlägt das Lesen fehl, bleibt das Fenster unverändert und eine Meldung erscheint. */
  async function navigateTo(
    w: WinIdx,
    path: string,
    focusName?: string | null,
    onError?: (error: unknown) => void,
    history?: "back" | "forward",
  ): Promise<boolean> {
    const seq = ++reqSeq[w];
    try {
      const listing = await api.list(path);
      if (seq !== reqSeq[w] || disposed) return false;
      rememberPlace(w, activeTabOf(get(), w).path);
      rememberPlace(w, listing.path);
      dispatch({
        type: "window",
        w,
        // Aus einem Such-Tab geht es immer in einem neuen Tab weiter; die Trefferliste bleibt.
        update: (win) => history ? tabs.resolveHistory(win, history, listing.path, get().remoteConnections)
          : isSearchPath(tabs.activeTab(win).path) ? tabs.openFolderTab(win, listing.path) : tabs.navigate(win, listing.path, get().remoteConnections),
        listing: { path: listing.path, entries: listing.entries },
        focusName: focusName ?? null,
      });
      if (parseRemotePath(path)) await refreshConnections();
      return true;
    } catch (error) {
      if (parseRemotePath(path)) await refreshConnections();
      if (seq === reqSeq[w]) (onError ?? ((e) => fail(e, { path })))(error);
      return false;
    }
  }

  const reloadMatching = (path: string): void => {
    const norm = normalizePath(path);
    folderSizes.invalidate(norm);
    // Auch Fenster unterhalb des geänderten Ordners laden neu: ein Vorfahre kann sie gelöscht oder umbenannt haben.
    const prefix = norm === "/" ? "/" : `${norm}/`;
    for (const w of [0, 1] as const) {
      const current = activeTabOf(get(), w).path;
      if (current === norm || current.startsWith(prefix)) void reload(w);
      // Archivfenster: ändert sich der Ordner der Archivdatei, kann das Archiv selbst sich geändert haben.
      else if (isArchivePath(current) && archiveHostFolder(current) === norm) void reload(w);
    }
  };

  // ---------------------------------------------------------------- Auswahl

  const entriesOf = (w: WinIdx): readonly Entry[] => visibleEntries(get(), w);
  const selectionOf = (w: WinIdx) => activeTabOf(get(), w).selection;

  function snapshot(w: WinIdx): PaneSnapshot {
    const tab = activeTabOf(get(), w);
    return { path: tab.path, searchRoot: get().searches[tab.path]?.root, entries: entriesOf(w), selected: tab.selection.selected, focus: tab.selection.focus };
  }

  /** Namen der Einträge, auf die eine Operation wirkt: Markierung, sonst Fokus; nie „..“. */
  function targetNames(w: WinIdx): string[] {
    return sel.selectedSources(snapshot(w)).map(e => e.name);
  }
  const targetPaths = (w: WinIdx): string[] => {
    const pane = snapshot(w);
    return sel.selectedSources(pane).map(e => sel.entryPath(pane.path, e));
  };

  /** Einziger Einstieg für eigene Werkzeuge (Menü, Palette, Taste). Rust kennt das Programm, hier entstehen nur die Pfade. */
  async function runExternalTool(id: string): Promise<void> {
    const find = () => get().settings.externalTools?.find(t => t.id === id);
    const tool = find();
    // Nicht ins Log: Programm- und Dateinamen gehen dort niemanden etwas an, Rust vermerkt Kennung und Fehlerart.
    const refuse = (kind: string, side = "c", reason = "") => toast(tr(isToolError(kind) ? `tools.run.${kind}` : "tools.run.toolStart", {
      name: tool?.name ?? "", side: tr(`tools.in.${side === "l" || side === "r" ? side : "c"}`), program: tool?.program ?? "", reason,
    }), "error", false);
    if (!tool) return refuse("toolUnknown");
    if (refuseInSearch(get().active)) return; // ein Werkzeug darf die Treffer ändern
    if (get().outcome.kind === "newerVersion") return refuse("toolUnsaved");
    // Auch die Schnellansicht verdeckt die andere Liste: Niemand soll auf einer Auswahl arbeiten, die er nicht sieht.
    if (usesSide(tool.args, get().active === 0 ? "r" : "l")) { showBoth(); if (get().quickView) dispatch({ type: "quickView", on: false }); }
    // Vor jedem `await` festhalten: Gestartet wird, was beim Auslösen markiert war.
    const pane = (w: WinIdx) => {
      const dir = activeTabOf(get(), w).path, names = new Set(targetNames(w));
      const chosen = entriesOf(w).filter(e => names.has(e.name));
      const paths = (dirs: boolean) => chosen.filter(e => (e.kind === "dir" || e.kind === "symlink" && e.targetKind === "dir") === dirs).map(e => joinPath(dir, e.name));
      return { dir, files: paths(false), dirs: paths(true) };
    };
    const context = trimContext(tool.args, { active: get().active === 0 ? "l" : "r", left: pane(0), right: pane(1) });
    // Rust startet nur gespeicherte Werkzeuge. Einen Speicherfehler meldet `saveNow` selbst.
    try { await saveNow(true); } catch { return; }
    if (JSON.stringify(find()) !== JSON.stringify(tool)) return refuse("toolChanged");
    try { await api.externalToolRun(id, context); }
    catch (error) {
      if (error instanceof CoreError) refuse(error.kind, error.label, error.message);
      else fail(error);
    }
  }

  const inSearch = (w: WinIdx): boolean => isSearchPath(activeTabOf(get(), w).path);
  const lockedFolder = (w: WinIdx) => availability.lockedFolder(activeTabOf(get(), w).path);
  const inArchive = (w: WinIdx) => inSearch(w) ? targetPaths(w).some(isArchivePath) : isArchivePath(activeTabOf(get(), w).path);

  /** Meldet, dass das im Suchergebnis nicht geht, und liefert dann true. */
  function refuseInSearch(w: WinIdx): boolean {
    if (!inSearch(w)) return false;
    toast(tr("search.reasonReadonly"));
    return true;
  }
  const readOnlyTarget = (path: string): TranslationKey | null => availability.readOnlyTarget(get(), path);

  /** Meldet den Grund und liefert true, wenn im Ordner des Fensters nichts geändert werden kann (Archiv, Papierkorb, Suchergebnis, schreibgeschützt, ausgehängt). */
  function refuseTargetWrite(w: WinIdx): boolean {
    if (!inSearch(w)) return refuseWrite(w);
    const reason = hitWriteBlock(get(), w);
    if (reason) toast(tr(reason), "error");
    return !!reason;
  }

  function refuseWrite(w: WinIdx): boolean {
    if (refuseInSearch(w)) return true;
    const block = availability.writeBlock(get(), activeTabOf(get(), w).path);
    if (!block) return false;
    toast(tr(block), "error");
    return true;
  }

  const select = (w: WinIdx, update: (s: sel.SelectionState, entries: readonly Entry[]) => sel.SelectionState): void =>
    dispatch({ type: "selection", w, update });

  function move(w: WinIdx, how: sel.FocusMove, extend = false): void {
    select(w, (s, entries) => sel.moveFocus(s, entries, how, pageSize[w], extend));
  }

  // ---------------------------------------------------------------- Ansicht (Details / Miniaturen, #43)

  /** Spalten des Kachelrasters je Fenster; die Ansicht meldet sie, damit Pfeil auf/ab eine Reihe springt. */
  const gridColumns: [number, number] = [1, 1];
  const thumbsOn = (w: WinIdx): boolean => !inSearch(w) && get().view[w].mode === "thumbs";
  const defaultThumbSize = (): ThumbSize => get().settings.thumbSize ?? "m";
  const thumbSizeOf = (w: WinIdx): ThumbSize => get().view[w].size ?? defaultThumbSize();
  const viewKeys: [string | null, string | null] = [null, null];

  /** Stabiler Speicherschlüssel des Ordners (Fernziele über das Verbindungsprofil, nicht über die flüchtige Verbindungs-ID). */
  const viewKeyOf = (path: string): string => viewKey(path, get().remoteConnections);
  /** Schreibt Modus und Größe des Ordners in den Speicher, solange „je Ordner merken“ gilt. */
  function persistView(w: WinIdx): void {
    const state = get();
    if (state.settings.thumbRememberView === false || state.view[w].forget) return;
    const key = viewKeyOf(activeTabOf(state, w).path);
    const { mode, size } = state.view[w];
    // Details ohne ausdrücklich gewählte Größe sind der Standard und brauchen keinen Eintrag.
    if (mode === "details" && size === null) forgetView(key);
    else rememberView(key, mode, mode === "thumbs" ? thumbSizeOf(w) : size);
  }
  function setViewMode(w: WinIdx, mode: ViewMode): void {
    if (refuseInSearch(w)) return;
    dispatch({ type: "view", w, patch: { mode } });
    persistView(w);
  }
  function setThumbSize(w: WinIdx, size: ThumbSize): void {
    if (refuseInSearch(w)) return;
    dispatch({ type: "view", w, patch: { mode: "thumbs", size } });
    persistView(w);
  }
  function stepThumbSizeBy(w: WinIdx, direction: 1 | -1): void {
    setThumbSize(w, stepSize(thumbSizeOf(w), direction));
  }
  function setViewRemember(w: WinIdx, remember: boolean): void {
    dispatch({ type: "view", w, patch: { forget: !remember } });
    if (remember) persistView(w);
    else forgetView(viewKeyOf(activeTabOf(get(), w).path));
  }
  function reloadThumbnails(w: WinIdx): void {
    dispatch({ type: "view", w, patch: { reload: get().view[w].reload + 1 } });
    void reload(w);
  }
  /** Leert den Cache der Miniaturen (nach Bestätigung) und lädt die sichtbaren Ansichten neu. */
  async function clearThumbnailCache(): Promise<void> {
    dispatch({ type: "dialog", dialog: { kind: "thumbCacheClear", busy: true } });
    try {
      await api.thumbnailCacheClear();
      for (const w of [0, 1] as const) dispatch({ type: "view", w, patch: { reload: get().view[w].reload + 1 } });
      toast(tr("view.cleared"));
    } catch (error) { fail(error); }
    if (get().dialog?.kind === "thumbCacheClear") dispatch({ type: "dialog", dialog: null });
  }
  /** Beim Ordner- oder Tabwechsel: die gemerkte Ansicht des neuen Ordners übernehmen (ohne Eintrag: Details). */
  function applyFolderView(w: WinIdx): void {
    const state = get();
    const current = state.view[w];
    if (state.settings.thumbRememberView === false) {
      if (current.forget) dispatch({ type: "view", w, patch: { forget: false } });
      return;
    }
    const remembered = rememberedView(viewKeyOf(activeTabOf(state, w).path));
    const mode: ViewMode = remembered?.mode ?? "details";
    const size = remembered?.size ?? null;
    if (current.mode === mode && current.size === size && !current.forget) return;
    dispatch({ type: "view", w, patch: { mode, size, forget: false } });
  }
  function trackFolderViews(): void {
    const state = get();
    for (const w of [0, 1] as const) {
      const key = `${state.windows[w].activeTab}\u0000${activeTabOf(state, w).path}`;
      if (viewKeys[w] === key) continue;
      viewKeys[w] = key;
      applyFolderView(w);
    }
  }
  /** Pfeiltasten im Raster: links/rechts ein Eintrag, auf/ab eine Reihe; in der Detailliste ohne Wirkung (links/rechts). */
  function moveGrid(w: WinIdx, direction: "left" | "right" | "up" | "down", extend: boolean): void {
    const horizontal = direction === "left" || direction === "right";
    if (horizontal && !thumbsOn(w)) return;
    const step = horizontal || !thumbsOn(w) ? 1 : gridColumns[w];
    move(w, direction === "left" || direction === "up" ? -step : step, extend);
  }

  // ---------------------------------------------------------------- Öffnen

  async function openEntry(w: WinIdx, entry: Entry | undefined): Promise<void> {
    if (!entry) return;
    const tab = activeTabOf(get(), w); // vor jedem `await`: Hier wurde geöffnet, auch wenn der Tab wechselt.
    const dir = tab.path;
    if (entry.name === "..") return goUp(w);
    const path = sel.entryPath(dir, entry);
    const name = entryLabel(entry);
    if (entry.kind === "dir") {
      await navigateTo(w, path);
      return;
    }
    if (entry.kind === "file" && isArchiveName(name)) {
      await openArchive(w, path, name);
      return;
    }
    if (entry.kind === "symlink") {
      // Ob der Link auf einen Ordner zeigt, weiß erst der Kern: erst als Ordner versuchen, sonst öffnen.
      if (!entry.brokenLink && (await navigateTo(w, path))) return;
      if (entry.brokenLink) return toast(tr("error.openFailed", { name }), "error");
    }
    if (path.startsWith("/") && (await openProgram(w, tab, path))) return;
    // Remote files are copied to a local temp file by the backend before opening; that fetch can
    // take a moment, so say what is happening.
    if (parseRemotePath(path)) toast(tr("info.openingRemote", { name }), "info");
    try {
      await launchExternal(path);
    } catch (error) {
      toast(`${tr("error.openFailed", { name })} ${describeError(error, { path })}`, "error");
    }
  }

  /** Dateien, die gerade geprüft oder gestartet werden: Ein zweites Enter löst nichts Weiteres aus. */
  const starting = new Set<string>();

  /**
   * Startet eine ausführbare lokale Datei, ab Werk erst nach Rückfrage. `false`: ganz normal öffnen.
   * Im Suchergebnis startet nichts, wie bei den eigenen Werkzeugen; Skripte öffnen sich dort als Text.
   */
  async function openProgram(w: WinIdx, tab: ReturnType<typeof activeTabOf>, path: string): Promise<boolean> {
    if (starting.has(path)) return true;
    starting.add(path);
    try {
      const program = await api.programCheck(path).catch((error: unknown) => {
        if (error instanceof CoreError && error.kind === "runFlatpak") throw error;
        return null; // die Ursache nennt das normale Öffnen
      });
      if (!program) return false;
      if (isSearchPath(tab.path)) {
        if (program.kind === "script") return false;
        toast(tr("run.search", { name: baseName(path) }), "error", false);
        return true;
      }
      // Inzwischen woanders oder in einem Dialog: weder eine Frage darüberlegen noch etwas starten.
      const now = activeTabOf(get(), w);
      if (disposed || get().dialog || now.identity !== tab.identity || now.path !== tab.path) return true;
      // Ein fehlendes Ausführen-Recht ergänzt Dualfile nie ungefragt.
      if (get().settings.confirmRun !== false || !program.executable) dispatch({ type: "dialog", dialog: { kind: "runProgram", path, program } });
      else await startProgram(path, program);
    } catch (error) {
      toast(describeError(error, { name: baseName(path) }), "error");
    } finally {
      starting.delete(path);
    }
    return true;
  }

  async function startProgram(path: string, program: Program): Promise<void> {
    await api.programRun(path, program.token, !program.executable);
    toast(tr("run.started", { name: baseName(path) }));
  }

  /** Nach der Rückfrage. */
  async function runProgram(path: string, program: Program): Promise<void> {
    if (starting.has(path)) return;
    starting.add(path);
    try {
      await startProgram(path, program);
    } catch (error) {
      toast(describeError(error, { name: baseName(path) }), "error");
    } finally {
      starting.delete(path);
    }
  }

  /** Öffnet eine Archivdatei als Ordner im Fenster; bei einem Archivfehler erscheint ein Hinweis mit der Option „Extern öffnen“. */
  async function openArchive(w: WinIdx, filePath: string, name: string): Promise<void> {
    await navigateTo(w, archiveRootOf(filePath), null, (error) => {
      if (error instanceof CoreError && error.kind === "archive") {
        dispatch({
          type: "dialog",
          dialog: { kind: "archiveError", path: filePath, missingRar: error.message === "RAR benötigt unrar oder 7z", message: describeError(error, { path: filePath, name }), external: !isArchivePath(filePath) },
        });
      } else fail(error, { path: filePath, name });
    });
  }

  // Remember places independently for each panel, including visits made outside its menu.
  const placePaths: [Map<string, string>, Map<string, string>] = [new Map(), new Map()];
  function rememberPlace(w: WinIdx, path: string) {
    const remote = parseRemotePath(path);
    const id = remote && get().remoteConnections[remote.id]?.profile.id;
    if (id) placePaths[w].set(id, path);
  }

  // A connect dialog for this profile is already open (e.g. double-click): replacing it would orphan the
  // running connect, whose onConnected guard then fails and leaves the pane unrefreshed.
  function connectPending(profileId: string): boolean {
    const dialog = get().dialog;
    return dialog?.kind === "connections" && dialog.entry?.action === "connect" && dialog.entry.profile?.id === profileId;
  }

  // Drops and spring-loading need a live path. Only explicit navigation may start a connection.
  function resolvePlace(saved: string) {
    const state = get();
    if (saved.startsWith("conn:")) {
      const location = bookmarkOps.profileLocation(saved);
      const entry = location && state.connections.find(e => e.profile.id === location.id);
      if (!location || !entry) return null;
      const live = entry.connected && entry.root && parseRemotePath(entry.root);
      return live ? { path: live.root + location.inner } : { profile: entry.profile, inner: location.inner };
    }
    const path = currentRemotePath(saved, state.remoteConnections);
    const remote = parseRemotePath(path);
    const connection = remote && state.remoteConnections[remote.id];
    return remote && connection && !connection.connected ? { profile: connection.profile, inner: remote.inner } : { path };
  }

  async function navigatePlace(w: WinIdx, saved: string, history?: "back" | "forward"): Promise<boolean> {
    const target = resolvePlace(saved);
    if (!target) { toast(tr("bookmarks.missingProfile"), "error"); return false; }
    if (target.profile) {
      if (connectPending(target.profile.id)) return false;
      const sourceIndex = get().windows[w].activeTab;
      const dialog: Dialog = { kind: "connections", entry: {
        action: "connect", profile: target.profile,
        onConnected: async root => {
          if (get().dialog !== dialog || get().windows[w].activeTab !== sourceIndex) return false;
          const live = parseRemotePath(root);
          return navigateTo(w, live ? live.root + target.inner : root, undefined, undefined, history);
        },
      } };
      dispatch({ type: "dialog", dialog });
      return false;
    }
    return navigateTo(w, target.path, undefined, undefined, history);
  }

  async function convertMount(w: WinIdx, path: string, draft: import("../ipc/types").ConnectionProfile) {
    const source = activeTabOf(get(), w);
    const { profile } = await api.connectionSave({ ...draft, id: "", saveSecret: false });
    await refreshConnections();
    const stillHere = () => {
      const current = activeTabOf(get(), w);
      return current.identity === source.identity && current.path === path;
    };
    if (disposed || !stillHere() || get().dialog) return;
    const dialog: Dialog = { kind: "connections", entry: {
      action: "connect", profile,
      onConnected: async root => {
        // The backend already includes startFolder in the live connection root.
        if (get().dialog !== dialog || !stillHere()) return false;
        const opened = await navigateTo(w, root);
        if (opened) toast(tr("mount.created", { name: profile.name }));
        return opened;
      },
    } };
    dispatch({ type: "dialog", dialog });
  }

  async function chooseConnection(w: WinIdx, profile: import("../ipc/types").ConnectionProfile): Promise<boolean> {
    rememberPlace(w, activeTabOf(get(), w).path);
    const saved = placePaths[w].get(profile.id);
    const entry = get().connections.find(e => e.profile.id === profile.id);
    if (entry?.connected && entry.root) return navigatePlace(w, saved ?? entry.root);
    if (connectPending(profile.id)) return false;
    const dialog: Dialog = { kind: "connections", entry: {
      action: "connect", profile,
      onConnected: async root => {
        if (get().dialog !== dialog) return false;
        const live = parseRemotePath(root);
        return navigateTo(w, saved && live ? live.root + (parseRemotePath(saved)?.inner ?? "/") : root);
      },
    } };
    dispatch({ type: "dialog", dialog });
    return false;
  }

  async function goHistory(w: WinIdx, direction: "back" | "forward"): Promise<boolean> {
    const path = tabs.historyTarget(activeTabOf(get(), w), direction);
    return path === undefined ? false : navigatePlace(w, path, direction);
  }
  const goBack = (w: WinIdx) => goHistory(w, "back");
  const goForward = (w: WinIdx) => goHistory(w, "forward");

  async function goUp(w: WinIdx): Promise<void> {
    const path = activeTabOf(get(), w).path;
    if (path === "/" || isTrashPath(path)) return;
    if (isSearchPath(path)) { // „Im Ordner zeigen“
      const hit = focusedEntry(get(), w)?.hit;
      if (!hit || !(await navigateTo(w, hit.dir, hit.label)) || get().showHidden) return;
      // Die Suche findet auch Verstecktes: ohne Einblenden stünde der Fokus auf einer anderen Datei.
      if (!get().listings[w].entries.some(entry => entry.name === hit.label && entry.hidden)) return;
      dispatch({ type: "toggleHidden" });
      dispatch({ type: "window", w, update: win => win, focusName: hit.label });
      toast(tr("status.hiddenShown"));
      return;
    }
    await navigateTo(w, parentPath(path), baseName(path));
  }

  // ---------------------------------------------------------------- Operationen

  /** Meldung, mit der ein Transfer in dieses Ziel abgelehnt wird; null, wenn er geöffnet werden kann. */
  function transferBlock(kind: OperationKind, from: WinIdx, destination: string): TranslationKey | null {
    return (kind === "move" ? hitWriteBlock(get(), from) : null) ?? availability.transferBlock(get(), kind, activeTabOf(get(), from).path, destination) ?? copyBlock(get(), from);
  }
  // Keep the source snapshot independent of the lifetime and selection of its tab.
  type Clipboard = { id: symbol; kind: OperationKind; pane: PaneSnapshot; identities: string[]; leftover?: boolean };
  let clipboard: Clipboard | null = null;
  let pendingCopy: Promise<string[]> | null = null;
  const moving = new Set<symbol>();

  function copyFiles(w: WinIdx, kind: OperationKind) {
    const forget = () => { clipboard = null; pendingCopy = null; };
    const pane = snapshot(w);
    const block = copyBlock(get(), w) ?? (kind === "move"
      ? isSearchPath(pane.path) ? hitWriteBlock(get(), w) : availability.writeBlock(get(), pane.path)
      : null);
    if (block) { forget(); return toast(tr(block), "error"); }
    const entries = sel.selectedSources(pane);
    // Nothing to copy is not a failed copy: keep what is already on the clipboard.
    if (!entries.length || isTrashPath(pane.path)) return;
    forget();
    if (entries.length > PLAN_ROW_LIMIT) return toast(tr("clipboard.limit"), "error");
    const paths = entries.map(e => sel.entryPath(pane.path, e));
    const request = pendingCopy = isSearchPath(pane.path)
      ? Promise.resolve(entries.map(e => e.hit?.identity ?? ""))
      : api.clipboardIdentities(paths);
    void request.then(identities => {
      if (pendingCopy !== request) return;
      pendingCopy = null;
      clipboard = { id: Symbol(), kind, pane: { ...pane, entries, selected: new Set(entries.map(e => e.name)) }, identities };
    }, error => {
      if (pendingCopy !== request) return;
      pendingCopy = null;
      fail(error, { path: paths[0] });
    });
  }

  function retainClipboard(item: Clipboard, keep: boolean[]): Clipboard | null {
    const entries = item.pane.entries.filter((_, i) => keep[i]);
    return entries.length ? { ...item, leftover: true, pane: { ...item.pane, entries },
      identities: item.identities.filter((_, i) => keep[i]) } : null;
  }

  // Nur fehlerhafte Restmengen aufteilen. Die ursprünglichen Kennungen bleiben verbindlich.
  async function checkClipboard(item: Clipboard, paths: string[]): Promise<boolean[]> {
    const keep = paths.map(() => true);
    async function check(start: number, end: number): Promise<void> {
      try {
        await api.checkSearchSources(paths.slice(start, end), {
          root: item.pane.searchRoot ?? item.pane.path, identities: item.identities.slice(start, end),
        });
      } catch (error) {
        if (!item.leftover || !(error instanceof CoreError) || error.kind !== "changedSincePlan") throw error;
        if (end === start + 1) { keep[start] = false; return; }
        const mid = Math.floor((start + end) / 2);
        await check(start, mid);
        await check(mid, end);
      }
    }
    await check(0, paths.length);
    return keep;
  }

  async function pasteFiles(w: WinIdx) {
    const target = activeTabOf(get(), w);
    const destination = snapshot(w);
    const pending = pendingCopy;
    if (pending && (!await pending.catch(() => null) || pendingCopy)) return;
    let item = clipboard;
    if (!item) return toast(tr("clipboard.empty"), "error");
    if (moving.has(item.id)) return;
    const block = availability.transferBlock(get(), item.kind, item.pane.path, target.path);
    if (block) return toast(tr(block), "error");
    const { pane } = item;
    const paths = pane.entries.map(e => sel.entryPath(pane.path, e));
    let keep: boolean[];
    try {
      keep = await checkClipboard(item, paths);
    } catch (error) {
      if (error instanceof CoreError && error.kind === "changedSincePlan") {
        void reconcile(paths);
        toast(tr("plan.conflict.sourceChanged"), "error");
      } else fail(error, { path: target.path });
      return;
    }
    const current = activeTabOf(get(), w);
    if (disposed || clipboard !== item || pendingCopy || moving.has(item.id) || get().dialog || get().active !== w
      || current.identity !== target.identity || current.path !== target.path) return;
    if (keep.includes(false)) {
      toast(tr("plan.conflict.sourceChanged"), "error");
      void reconcile(paths.filter((_, i) => !keep[i]));
      item = clipboard = retainClipboard(item, keep);
      if (!item) return;
    }
    const plan = planOperation(item.kind, item.pane, destination);
    if (!plan) return;
    if (!plan.search && plan.kind === "copy" && plan.sameFolder && !plan.extract) {
      void duplicatePaths(plan.sources);
      return;
    }
    plan.clipboardId = item.id;
    plan.search = { root: item.pane.searchRoot ?? item.pane.path, identities: item.identities };
    showTransfer(plan, w, null, false);
  }

  function openTransfer(kind: OperationKind, from: WinIdx = get().active, target?: string, force = false): void {
    if (target === undefined) showBoth();
    const destination = target ?? activeTabOf(get(), otherWindow(from)).path;
    const block = transferBlock(kind, from, destination);
    if (block) { toast(tr(block), "error"); return; }
    const plan = planOperation(kind, snapshot(from), { ...snapshot(otherWindow(from)), path: destination });
    if (!plan) return;
    const captured = captureTargets(from, plan.sources);
    if (plan.search) {
      void api.checkSearchSources(plan.sources, plan.search).then(() => {
        if (get().dialog || !stillTargets(captured, true)) return;
        showTransfer(plan, from, captured, force);
      }).catch(error => transferError(error, plan));
      return;
    }
    showTransfer(plan, from, captured, force);
  }

  function transferError(error: unknown, plan: OperationPlan) {
    if (plan.search && error instanceof CoreError && error.kind === "changedSincePlan") {
      void reconcile(plan.sources);
      toast(tr("plan.conflict.sourceChanged"), "error");
    } else fail(error, { path: plan.destination });
  }

  function showTransfer(plan: OperationPlan, from: WinIdx, captured: PaneTargets | null, force: boolean) {
    if (!plan.extract && (force || get().settings.transferReview === "always")) {
      const dialog = { kind: "transfer", plan, from } as const;
      openTargetConfirmation(dialog, captured);
      void confirmTransfer(plan, plan.destination, "", true);
      return;
    }
    // Beide Fenster zeigen denselben Ordner: Kopieren legt ohne Rückfrage eine Kopie mit freiem Namen an (#46).
    if (!plan.search && plan.kind === "copy" && plan.sameFolder && !plan.extract) { void duplicatePaths(plan.sources); return; }
    openTargetConfirmation({ kind: "transfer", plan, from }, captured);
  }

  /** Rechtsklick „Entpacken …“ auf eine Archivdatei: Inhalt (oberste Ebene) ins andere Fenster, mit `here` („Hier entpacken“) in den Ordner der Archivdatei; Ziel im Dialog änderbar. */
  async function extractArchiveFile(w: WinIdx = get().active, here = false): Promise<void> {
    if (refuseInSearch(w)) return;
    const snap = snapshot(w);
    const entry = snap.entries[snap.focus];
    if (!entry || entry.kind === "dir" || !isArchiveName(entry.name)) return;
    if (!here) showBoth();
    const destination = here ? snap.path : activeTabOf(get(), otherWindow(w)).path;
    const block = readOnlyTarget(destination);
    if (block) { toast(tr(block), "error"); return; }
    const source = sel.entryPath(snap.path, entry);
    const captured = captureTargets(w, [source], true);
    try {
      const root = archiveRootOf(source);
      const { entries } = await api.list(root);
      const children = entries.filter(e => e.name !== "..");
      const plan = planPaths("copy", children.map(e => joinPath(root, e.name)), destination, children);
      if (!plan) { toast(tr("extract.empty"), "info"); return; }
      openTargetConfirmation({ kind: "transfer", plan: { ...plan, extract: true, archiveName: archiveBaseName(entry.name) }, from: w }, captured);
    } catch (error) {
      fail(error, { path: sel.entryPath(snap.path, entry) });
    }
  }

  /** „Hier duplizieren“: Kopie im selben Ordner unter freiem Namen (`name_copy`, `name_copy2`, …), ohne Rückfrage; Rückgängig wie bei jeder Kopie. */
  async function duplicatePaths(paths: string[]): Promise<void> {
    try {
      const id = await api.duplicate(paths);
      dispatch({ type: "jobKind", id, kind: "copy" });
    } catch (error) {
      fail(error, { path: paths[0] });
    }
  }
  async function duplicate(w: WinIdx = get().active): Promise<void> {
    if (refuseWrite(w)) return;
    const paths = targetPaths(w);
    if (paths.length > 0) await duplicatePaths(paths);
  }

  let latestDrop = 0;
  /** Opens the copy dialog for absolute paths dropped from outside onto `destination`: copy only, the native drop event carries no modifier keys. shortcut: Shift+drop = move is not available here. */
  async function dropPaths(sources: string[], destination: string): Promise<void> {
    const request = ++latestDrop;
    const { dialog, active } = get();
    const block = readOnlyTarget(destination);
    if (block) { toast(tr(block), "error"); return; }
    if (unmountedPlace(destination)) { toast(tr("sidebar.dropMount"), "error"); return; }
    // External paths have no prior identity. Request current metadata in one batch; a hung
    // mount must not hold back the dialog, it then opens without sizes.
    const entries = await Promise.race([
      api.refreshSearchHits(sources.map(path => [path, ""])).catch(() => []),
      new Promise<[]>(resolve => setTimeout(() => resolve([]), 500)),
    ]);
    if (disposed || request !== latestDrop || get().dialog !== dialog) return;
    const plan = planPaths("copy", sources, destination, entries.map(e => e === true ? null : e));
    if (plan) openTargetConfirmation({ kind: "transfer", plan: { ...plan, external: true }, from: active }, null);
  }

  /** Pane and (directory) row under a window position, or null outside both panes. */
  function nativeTarget(x: number, y: number): { w: WinIdx; folder: { name: string; path: string } | null } | null {
    const el = document.elementFromPoint(x, y);
    const pane = el?.closest<HTMLElement>("[data-pane]");
    if (!el || !pane) return null;
    const w: WinIdx = pane.dataset.pane === "1" ? 1 : 0;
    const holder = el.closest<HTMLElement>("[data-entry-index]");
    const index = holder && holder.dataset.entryPane === pane.dataset.pane ? Number(holder.dataset.entryIndex) : NaN;
    const entry = Number.isInteger(index) ? entriesOf(w)[index] : undefined;
    const folder = entry && entry.kind === "dir" && entry.name !== ".." && !entry.hit ? { name: entry.name, path: sel.entryPath(activeTabOf(get(), w).path, entry) } : null;
    return { w, folder };
  }
  /**
   * Der interne Drag trägt text/uri-list, damit andere Programme die Dateien annehmen. Tauri/wry hält Drops mit
   * uri-list im eigenen Fenster dann als „native Drops“ fest, und das HTML5-drop-Ereignis bleibt aus. Es wird
   * deshalb aus dem nativen Drop nachgereicht: auf das Element unter dem Zeiger. Wie beim HTML-Drop wird Umschalt dort neu abgefragt.
   */
  let internal: { handled: boolean; paths: string[]; search?: PaneTargets; ended?: DragState; shift: boolean; pending?: boolean; dragNotice?: TranslationKey } | null = null;
  const resetDrop = () => { internal = null; };
  // Der Backend muss vor dem Drücken wissen, ob es einen Eintrag trifft (siehe press_state in drag_out.rs).
  let overEntry: boolean | undefined;
  const hoverEntry = (event: MouseEvent) => {
    const over = event.target instanceof Element && !!event.target.closest('[data-entry-index][draggable="true"]');
    if (over !== overEntry) void api.dragEntryHover(overEntry = over).catch(() => {});
  };
  // Capture sees both real and replayed drops before React can end the drag.
  const captureDrop = (event: globalThis.DragEvent) => {
    if (!internal) return;
    if (internal.handled) {
      event.preventDefault();
      event.stopImmediatePropagation();
    } else internal.handled = true;
  };
  function replayInternalDrop(x: number, y: number): void {
    const target = document.elementFromPoint(x, y);
    if (target) target.dispatchEvent(new (typeof DragEvent === "function" ? DragEvent : MouseEvent)("drop", { bubbles: true, cancelable: true, clientX: x, clientY: y }));
  }
  function nativeDropEvent(event: NativeDropEvent): void {
    const drag = get().drag;
    if (event.type === "left") {
      // Nothing is under the pointer any more: no spring-loading and no target until the next dragover.
      // The drop itself only needs the drag's source, so this is harmless when it comes just before one.
      if (drag && !drag.external) {
        cancelSpring();
        dispatch({ type: "drag", drag: { ...drag, over: null, folder: null, hover: null, spring: null } });
      }
      return;
    }
    if (drag && !drag.external) { // internal drags use the HTML5 path; wry swallows the final drop, so replay it
      if (event.type === "drop") {
        try { if (!internal?.handled) replayInternalDrop(event.x, event.y); }
        finally {
          // A non-drop target has no handler, and a detached source may never receive dragend.
          if (get().drag === drag) finishDrop();
        }
      }
      return;
    }
    // wry can deliver drop after dragend, without a drag ID or even paths. Keep the
    // finished gesture until the next drag, replay briefly only with unchanged sources.
    if (event.type === "over") resetDrop();
    if (event.type === "drop" && internal) {
      const { ended, paths, handled } = internal;
      const sources = new Set(paths);
      if (event.paths.every(path => sources.has(path))) {
        if (handled || !ended) return;
        const current = targetPaths(ended.from);
        if (current.length !== paths.length || current.some((path, i) => path !== paths[i])) return;
        dispatch({ type: "drag", drag: ended });
        try { replayInternalDrop(event.x, event.y); }
        finally { if (get().drag === ended) dispatch({ type: "drag", drag: null }); }
        return;
      }
      resetDrop(); // A different external selection can arrive without a preceding over.
    }
    if (event.type === "leave") { if (drag) dispatch({ type: "drag", drag: null }); return; }
    const target = nativeTarget(event.x, event.y);
    if (event.type === "over") {
      if (!target) { if (drag) dispatch({ type: "drag", drag: null }); return; }
      const rx = Math.round(event.x / 6) * 6, ry = Math.round(event.y / 6) * 6;
      dispatch({ type: "drag", drag: { from: target.w, over: target.folder ? null : target.w, folder: target.folder ? { w: target.w, ...target.folder } : null, mode: "copy", x: rx, y: ry, external: true } });
      return;
    }
    dispatch({ type: "drag", drag: null });
    if (target) void dropPaths(event.paths, target.folder?.path ?? activeTabOf(get(), target.w).path);
  }
  async function startTransfer(plan: OperationPlan, token: string, indices: number[], overwrite: number[] = []) {
    const id = plan.kind === "move" ? plan.clipboardId : undefined;
    if (id) moving.add(id);
    try {
      const job = await api.runTransfer(token, indices, overwrite);
      trackSources(job, indices.map(i => plan.sources[i]!), id);
      return job;
    } catch (error) {
      if (id) moving.delete(id);
      throw error;
    }
  }

  async function runReviewedTransfer(plan: OperationPlan, token: string, indices: number[], overwrite: number[] = []): Promise<number | null> {
    const dialog = get().dialog;
    if (dialog?.kind !== "transfer" || dialog.plan !== plan || !confirmTargets(dialog)) return null;
    if (unmountedPlace(plan.destination) || readOnlyPlace(plan.destination)) {
      toast(tr("error.readOnly"), "error");
      return null;
    }
    await flushExclusions();
    if (get().dialog !== dialog || !confirmTargets(dialog)) return null;
    const id = await startTransfer(plan, token, indices, overwrite);
    dispatch({ type: "jobKind", id, kind: plan.kind, destination: plan.destination });
    return id;
  }

  async function confirmTransfer(plan: OperationPlan, destination: string, newFolder = "", force = false): Promise<void> {
    const dialog = get().dialog;
    if (dialog?.kind !== "transfer" || dialog.review || dialog.checking || dialog.plan !== plan || !confirmTargets(dialog)) return;
    const final = withDestination(plan, destination);
    if (!final) return;
    // Ziel = Quellordner: Kopieren wird zur Kopie mit freiem Namen (#46), Verschieben bleibt ein No-op.
    if (!force && !final.search && final.sameFolder) {
      if (final.kind === "copy" && !final.extract) { dispatch({ type: "dialog", dialog: null }); await duplicatePaths(final.sources); }
      return;
    }
    if (unmountedPlace(final.destination)) { toast(tr("sidebar.dropMount"), "error"); return; }
    const block = readOnlyTarget(final.destination);
    if (block) { toast(tr(block), "error"); return; } // nie in den eigenen Ordner
    // Suchtreffer laufen auch bei "never" über den Plan (GH #28, S2); sonst bleibt der Konfliktdialog.
    if (!final.extract && !final.external && (final.search || force || get().settings.transferReview !== "never")) {
      const checking = { ...dialog, checking: force ? "review" as const : "confirm" as const };
      const captured = capturedTargets.get(dialog) ?? null;
      openTargetConfirmation(checking, captured);
      try {
        await flushExclusions();
        if (get().dialog !== checking || !confirmTargets(checking)) return;
        const review = final.search
          ? await api.planTransfer(final.sources, final.destination, final.kind === "move", final.search)
          : await api.planTransfer(final.sources, final.destination, final.kind === "move");
        await flushExclusions();
        if (get().dialog !== checking || !confirmTargets(checking)) return;
        if (force || review.rows.length !== final.sources.length || review.rows.some(row => row.conflict) || !transferSpace(review).fits) {
          openTargetConfirmation({ ...dialog, plan: final, review }, captured);
          return;
        }
        dispatch({ type: "dialog", dialog: null });
        const id = await startTransfer(final, review.token, review.rows.map((_, i) => i));
        dispatch({ type: "jobKind", id, kind: final.kind, destination: final.destination });
      } catch (error) {
        if (get().dialog === checking) dispatch({ type: "dialog", dialog: null });
        transferError(error, final);
      }
      return;
    }
    dispatch({ type: "dialog", dialog: null });
    try {
      const id = await (final.search
        ? api.copy(final.sources, final.destination, newFolder || undefined, final.search)
        : final.kind === "move" ? api.move(final.sources, final.destination)
        : newFolder ? api.copy(final.sources, final.destination, newFolder) : api.copy(final.sources, final.destination));
      trackSources(id, final.sources);
      dispatch({ type: "jobKind", id, kind: final.extract ? "extract" : final.kind, destination: final.destination });
    } catch (error) {
      transferError(error, final);
    }
  }

  async function answerConflict(conflict: ConflictInfo, resolution: Resolution, applyToAll: boolean): Promise<void> {
    dispatch({ type: "conflictDone", jobId: conflict.jobId });
    try {
      await api.answerConflict(conflict.jobId, { resolution, applyToAll });
    } catch (error) {
      fail(error, { path: conflict.destinationPath });
    }
  }

  function reconcileJob(paths: string[], job: JobStatus) {
    const done = new Set(job.donePaths);
    const complete = job.state === "done" && !job.failed.length && !job.skipped.length && !job.warnings.some(w => w.message === "sourceChanged");
    if (complete) return reconcile(paths, undefined, "job");
    return Promise.all([reconcile([...done], undefined, "job"), reconcile(paths.filter(p => !done.has(p)))]);
  }

  function trackSources(id: number, sources: string[], clipboardId?: symbol) {
    void waitForJob(id).then(job => {
      if (clipboardId) moving.delete(clipboardId);
      if (!job) return;
      if (clipboard?.kind === "move" && clipboard.id === clipboardId) {
        const { pane } = clipboard;
        const complete = job.state === "done" && !job.failed.length && !job.skipped.length
          && !job.warnings.some(w => ["sourceChanged", "partlyMoved", "sourceRetained"].includes(w.message));
        const done = new Set(complete ? sources : job.donePaths);
        const keep = pane.entries.map(e => !done.has(sel.entryPath(pane.path, e)));
        clipboard = retainClipboard(clipboard, keep);
      }
      void reconcileJob(sources, job);
      if (job.warnings.some(w => w.message === "sourceChanged")) toast(tr("plan.conflict.sourceChanged"), "error");
    });
  }

  async function trashSelection(): Promise<void> {
    const w = get().active;
    if (refuseTargetWrite(w)) return;
    const paths = targetPaths(w);
    if (paths.length === 0) return;
    // Immer nachfragen (nicht abschaltbar); trashPaths läuft erst nach confirmTrash.
    const captured = captureTargets(w, paths);
    if (captured.search && !await checkTargets(captured)) return;
    openTargetConfirmation({ kind: "trashConfirm", paths, ...(captured.search && { search: true }) }, captured);
  }

  type PaneTargets = { search?: import("../ipc/types").SearchSources; w: WinIdx; path: string; tabIdentity: symbol; marked: boolean; focused: boolean; paths: string[] };
  type TargetDialog = Extract<Dialog, { kind: "trashConfirm" | "delete" | "transfer" | "rename" | "multiRename" | "pack" | "sort" }>;
  const capturedTargets = new WeakMap<TargetDialog, PaneTargets | null>();

  function captureTargets(w: WinIdx, paths: string[], focused = false): PaneTargets {
    const tab = activeTabOf(get(), w);
    const marked = focused
      ? paths.some(path => tab.selection.selected.has(isSearchPath(tab.path) ? path : baseName(path)))
      : tab.selection.selected.size > 0;
    const session = get().searches[tab.path];
    const ids = session && new Map(session.entries.map(e => [e.name, e.hit!.identity]));
    const search = session && { root: session.root, identities: paths.map(p => ids!.get(p) ?? "") };
    return { w, path: tab.path, tabIdentity: tab.identity, marked, focused, paths, search };
  }

  async function checkTargets(captured: PaneTargets): Promise<boolean> {
    try {
      if (!captured.search) return false;
      await api.checkSearchSources(captured.paths, captured.search);
      return !get().dialog && stillTargets(captured);
    } catch (error) {
      void reconcile(captured.paths);
      if (error instanceof CoreError && error.kind === "changedSincePlan") toast(tr("plan.conflict.sourceChanged"), "error");
      else fail(error, { path: captured.paths[0] });
      return false;
    }
  }

  function openTargetConfirmation(dialog: TargetDialog, captured: PaneTargets | null): void {
    capturedTargets.set(dialog, captured);
    dispatch({ type: "dialog", dialog });
  }

  function stillTargets(captured: PaneTargets, exact = false): boolean {
    const { w, path, tabIdentity, marked, focused, paths } = captured;
    const tab = activeTabOf(get(), w);
    if (tab.identity !== tabIdentity || tab.path !== path) return false;
    if (captured.search) {
      const current = captureTargets(w, paths).search;
      if (!current || current.root !== captured.search.root || captured.search.identities.some((id, i) => id !== current.identities[i])) return false;
    }
    if (exact) {
      const current = new Set(targetPaths(w));
      return current.size === paths.length && paths.every(target => current.has(target));
    }
    if (!marked && focused) {
      const entry = entriesOf(w)[tab.selection.focus];
      return !!entry && entry.name !== ".." && paths.every(target => target === sel.entryPath(path, entry));
    }
    const visibleTargets = new Set(marked
      ? entriesOf(w).filter(e => e.name !== ".." && tab.selection.selected.has(e.name)).map(e => sel.entryPath(path, e))
      : targetPaths(w));
    return paths.every(target => visibleTargets.has(target));
  }

  function confirmTargets(dialog: TargetDialog): boolean {
    if (dialog.kind === "sort") {
      const captured = capturedTargets.get(dialog);
      if (captured) {
        const tab = activeTabOf(get(), captured.w);
        const marks = tab.selection.selected;
        const names = dialog.names ?? [];
        if (tab.identity === captured.tabIdentity && tab.path === captured.path
          && marks.size === names.length && names.every(name => marks.has(name))) return true;
      }
      dispatch({ type: "dialog", dialog: null });
      toast(tr("filters.selectionChanged"), "error");
      return false;
    }
    const captured = capturedTargets.get(dialog);
    if (captured === null || (captured && stillTargets(captured, dialog.kind === "multiRename"))) return true;
    dispatch({ type: "dialog", dialog: null });
    toast(tr("filters.selectionChanged"), "error");
    return false;
  }

  async function trashPaths(paths: string[], captured: PaneTargets): Promise<void> {
    let id: number;
    try {
      id = await (captured.search ? api.trash(paths, captured.search) : api.trash(paths));
      dispatch({ type: "jobKind", id, kind: "trash" });
    } catch (error) {
      if (error instanceof CoreError && NO_FALLBACK_KINDS.has(error.kind)) {
        void reconcile(paths);
        return fail(error, { path: paths[0] });
      }
      // Papierkorb nicht möglich: nur mit ausdrücklicher Rückfrage endgültig löschen.
      return planPermanentDelete(captured, "trashFailed");
    }
    const job = await waitForJob(id);
    if (!job) return;
    await reconcileJob(paths, job);
    if (job.panicChanges) return toast(tr("jobs.interrupted"), "error");
    if (job.state === "cancelled") return toast(tr("error.cancelled"));
    if (job.warnings.some(w => w.message === "sourceChanged")) return toast(tr("plan.conflict.sourceChanged"), "error");
    if (job.state === "done" && job.failed.length === 0) {
      const undo = job.warnings.some(warning => warning.message === "undoRecorded");
      return toast(tr(undo ? "toast.trashed" : "toast.trashedNoUndo", { count: paths.length, name: baseName(paths[0] ?? "") }));
    }
    const first = job.failed[0];
    toast([tr("toast.trashIncomplete", { name: baseName(first?.path ?? paths[0] ?? ""), failed: job.failed.length || paths.length, total: paths.length }), first ? failureReason(first, tr) : ""].filter(Boolean).join(" "), "error");
  }

  async function planPermanentDelete(captured: PaneTargets, reason: "permanent" | "trashFailed"): Promise<void> {
    const { paths } = captured;
    if (paths.length === 0) return;
    try {
      const plan = await (captured.search ? api.planDelete(paths, captured.search) : api.planDelete(paths));
      if (get().dialog || !stillTargets(captured)) return void toast(tr("filters.selectionChanged"), "error");
      openTargetConfirmation({ kind: "delete", model: deleteDialogModel(plan, captured.search ? paths : undefined), plan, reason }, captured);
    } catch (error) {
      void reconcile(paths);
      fail(error, { path: paths[0] });
    }
  }

  /** Bestätigt das endgültige Löschen; ein falsches oder leeres Token bewirkt nichts (nichts wird gesendet). */
  async function confirmDelete(token: string): Promise<boolean> {
    const dialog = get().dialog;
    if (dialog?.kind !== "delete") return false;
    const valid = confirmDeleteToken(dialog.model, token);
    const captured = capturedTargets.get(dialog);
    if (!captured || valid === null || !confirmTargets(dialog)) return false;
    dispatch({ type: "dialog", dialog: null });
    try {
      const id = await api.deletePermanent(dialog.plan, valid);
      trackSources(id, captured.paths);
      dispatch({ type: "jobKind", id, kind: "delete" });
    } catch (error) {
      void reconcile(captured.paths);
      fail(error);
    }
    return true;
  }

  let historyQueue = Promise.resolve();
  let historyInitialized = false;
  let unsubscribeUndo: (() => void) | null = null;
  let unsubscribeNativeDrop: (() => void) | null = null;
  let unsubscribeLaunch: (() => void) | null = null;
  let launchReady = false;
  function refreshHistory(): Promise<void> {
    historyQueue = historyQueue.then(async () => {
      const entries = await api.undoList();
      if (disposed) return;
      const history = [...entries].sort((a, b) => b.time - a.time || b.id - a.id);
      const known = new Set(get().history.map((entry) => entry.id));
      const fresh = historyInitialized ? history.find((entry) => !known.has(entry.id) && !entry.undone && !entry.blocked) : undefined;
      historyInitialized = true;
      dispatch({ type: "undoState", patch: { history, ...(fresh ? { undoToast: fresh } : {}) } });
    }).catch(() => { if (!disposed) toast(tr("undoError.io"), "error"); });
    return historyQueue;
  }

  async function undo(id?: number): Promise<void> {
    if (get().undoBusy) return;
    const entry = id === undefined ? get().history.find((item) => !item.undone) : get().history.find((item) => item.id === id);
    if (!entry) return toast(tr("toast.nothingToUndo"));
    if (entry.undone) return;
    if (entry.blocked) return toast(tr(`undoError.${entry.blocked}`), "error");
    dispatch({ type: "undoState", patch: { undoBusy: true, undoJob: null } });
    try {
      const result = await api.undoRun(entry.id);
      if (disposed) return;
      dispatch({ type: "undoState", patch: { undoResults: { ...get().undoResults, [entry.id]: result } } });
      const summary = formatJobPresentation({ undo: result }, tr).counter;
      toast([summary, result.cancelled ? tr("undo.cancelled") : "", ...[...new Set(result.errors)].map((error) => tr(`undoError.${error}`)), result.keptCopies > 0 ? tr("undo.keptCopies", { count: result.keptCopies }) : ""].filter(Boolean).join(". "), result.errors.length ? "error" : "info");
      await refreshHistory();
      // A failed or cancelled undo across drives may have copied entries back all the same.
      if (result.done || result.errors.length || result.cancelled) await Promise.all([reload(0), reload(1)]);
    } catch {
      if (!disposed) {
        dispatch({ type: "undoState", patch: { undoResults: { ...get().undoResults, [entry.id]: { jobId: 0, ok: false, done: 0, remaining: 0, cancelled: false, errors: ["io"], items: [], more: 0, removedDirs: 0, keptCopies: 0 } } } });
        toast(tr("undoError.io"), "error");
      }
    } finally {
      if (!disposed) await reconcile(undefined, undefined, "undo");
      if (!disposed) dispatch({ type: "undoState", patch: { undoBusy: false, undoJob: null } });
    }
  }

  function openRename(): void {
    const w = get().active;
    if (refuseTargetWrite(w)) return;
    if (inSearch(w)) {
      const chosen = sel.selectedSources(snapshot(w));
      if (chosen.length !== 1) return toast(tr("menu.reason.single"));
      const entry = chosen[0]!;
      const captured = captureTargets(w, [entry.name]);
      void checkTargets(captured).then(ok => {
        if (ok) openTargetConfirmation({ kind: "rename", w, dir: parentPath(entry.name), name: baseName(entry.name), existing: [] }, captured);
      });
      return;
    }
    const entry = entriesOf(w)[selectionOf(w).focus];
    if (!entry || entry.name === "..") return;
    const raw = get().listings[w].entries;
    const dir = activeTabOf(get(), w).path;
    openTargetConfirmation({ kind: "rename", w, dir, name: entry.name, existing: raw.map(e => e.name) },
      captureTargets(w, [sel.entryPath(dir, entry)], true));
  }

  /** Liefert den Fehlertext zum Anzeigen im Dialog oder null bei Erfolg. */
  async function submitRename(name: string): Promise<string | null> {
    const dialog = get().dialog;
    if (dialog?.kind !== "rename" || !confirmTargets(dialog)) return null;
    const invalid = nameError(name, dialog.existing, dialog.name);
    if (invalid) return tr(invalid);
    if (name === dialog.name) {
      dispatch({ type: "dialog", dialog: null });
      return null;
    }
    const oldPath = joinPath(dialog.dir, dialog.name);
    try {
      const search = capturedTargets.get(dialog)?.search;
      const result = await (search ? api.rename(oldPath, name, search) : api.rename(oldPath, name));
      await reconcile([result.oldPath], result);
      toast(tr("toast.renamed", { oldName: dialog.name, newName: name }));
      dispatch({ type: "dialog", dialog: null });
      void reload(dialog.w, { focusName: search ? result.newPath : name });
      return null;
    } catch (error) {
      void reconcile([oldPath]);
      if (error instanceof CoreError && error.kind === "changedSincePlan") {
        dispatch({ type: "dialog", dialog: null });
        toast(tr("plan.conflict.sourceChanged"), "error");
        return null;
      }
      return describeError(error, { name });
    }
  }

  // ---------------------------------------------------------------- Mehrfach-Umbenennen

  const jobWaiters = new Set<() => void>();
  /** Wartet, bis der Auftrag beendet ist (Ereignis des Kerns); null, wenn die Oberfläche vorher beendet wird. */
  function waitForJob(id: number): Promise<JobStatus | null> {
    if (disposed) return Promise.resolve(null);
    const finished = (): JobStatus | undefined => get().jobs.jobs.find((job) => job.id === id && isFinished(job.state));
    const now = finished();
    if (now) return Promise.resolve(now);
    return new Promise((resolve) => {
      const done = (value: JobStatus | null): void => {
        unsubscribe();
        jobWaiters.delete(cancel);
        resolve(value);
      };
      const unsubscribe = store.subscribe(() => {
        const job = finished();
        if (job) done(job);
      });
      const cancel = (): void => done(null);
      jobWaiters.add(cancel);
    });
  }

  /** Einträge, die ein beendeter Umbenennen-Auftrag umbenannt hat (geplant minus `failed`; die Pfade dort sind alte Pfade). */
  function succeededItems(dir: string, items: readonly RenameItem[], status: JobStatus): RenameItem[] {
    const done = new Set(status.donePaths);
    return items.filter(item => done.has(joinPath(dir, item.newName)));
  }

  /** Strg+M: Ziel sind Markierung oder Fokuseintrag des aktiven Fensters (nie „..“); sonst passiert nichts. */
  function canMultiRename(w: WinIdx = get().active): boolean {
    return targetNames(w).length > 0 && get().listings[w].error === null && !lockedFolder(w);
  }

  function openMultiRename(w: WinIdx = get().active): void {
    if (refuseWrite(w)) return;
    if (!canMultiRename(w)) return;
    const names = new Set(targetNames(w));
    const sources = entriesOf(w)
      .filter((entry) => names.has(entry.name))
      .map((entry) => ({ name: entry.name, kind: entry.kind, modified: entry.modified, size: entry.size, tags: emptyTags }));
    const dir = activeTabOf(get(), w).path;
    openTargetConfirmation({ kind: "multiRename", w, dir, sources, existing: get().listings[w].entries.map(e => e.name) },
      captureTargets(w, sources.map(({ name }) => joinPath(dir, name))));
  }

  type SortDialog = Extract<Dialog, { kind: "sort" }>;
  const sortOtherTarget = new WeakMap<SortDialog, PaneTargets>();

  function canSort(w: WinIdx = get().active): boolean {
    const dir = activeTabOf(get(), w).path;
    return dir.startsWith("/") && dir !== "/" && !isArchivePath(dir) && !isTrashPath(dir)
      && !readOnlyPlace(dir) && !get().listings[w].loading && !get().listings[w].error;
  }

  function openSort(w: WinIdx = get().active): void {
    if (!canSort(w)) { toast(tr("sort.error.unsupportedPlace"), "error"); return; }
    const tab = activeTabOf(get(), w);
    const names = [...tab.selection.selected];
    const other = otherWindow(w);
    const otherCapture = !get().wide && canSort(other) ? captureTargets(other, []) : null;
    const dialog: SortDialog = { kind: "sort", w, dir: tab.path, names: names.length ? names : null, other: otherCapture?.path ?? null };
    if (otherCapture) sortOtherTarget.set(dialog, otherCapture);
    openTargetConfirmation(dialog, captureTargets(w, names.map(name => joinPath(tab.path, name))));
  }

  function confirmSortTargets(dialog: SortDialog, target: string): boolean {
    if (get().dialog !== dialog || !confirmTargets(dialog)) return false;
    if (target === dialog.dir) return canSort(dialog.w);
    const other = sortOtherTarget.get(dialog);
    if (other && target === other.path && stillTargets(other) && canSort(other.w)) return true;
    dispatch({ type: "dialog", dialog: null });
    toast(tr("filters.selectionChanged"), "error");
    return false;
  }

  async function prepareSort(dialog: SortDialog, target: string, rules: NonNullable<Settings["sort"]>, signal: AbortSignal) {
    if (signal.aborted || !confirmSortTargets(dialog, target)) return null;
    await saveNow(true);
    if (signal.aborted || get().settings.sort !== rules || !confirmSortTargets(dialog, target)) return null;
    return api.sortPlan(dialog.dir, target, dialog.names);
  }

  function confirmMultiRenameTargets(dialog: Extract<Dialog, { kind: "multiRename" }>): boolean {
    return get().dialog === dialog && confirmTargets(dialog);
  }

  async function submitMultiRename(items: RenameItem[], dialog = get().dialog): Promise<number | null> {
    if (!items.length || dialog?.kind !== "multiRename" || !confirmMultiRenameTargets(dialog)) return null;
    const captured = new Set(dialog.sources.map(source => source.name));
    if (items.some(item => !captured.has(item.oldName))) return null;
    const { dir } = dialog;
    const id = await api.renameMany(dir, items);
    dispatch({ type: "jobKind", id, kind: "rename" });
    return id;
  }

  async function finishMultiRename(dir: string, items: RenameItem[], id: number): Promise<JobStatus | null> {
    const status = await waitForJob(id);
    if (!status) return null;
    const done = succeededItems(dir, items, status);
    if (status.panicChanges) toast(tr("jobs.interrupted"), "error");
    else if (status.failed.length === 0) toast(tr("toast.multiRenamed", { count: done.length }));
    else if (done.length === 0) toast(tr("toast.multiRenameFailed", { reason: status.failed[0]?.message ?? "" }), "error");
    else toast(tr("toast.multiRenamePartial", { done: done.length, failed: status.failed.length }), "error");
    reloadMatching(dir);
    return status;
  }

  function savePresetNamed(name: string, rules: MultiRenameRules): void {
    dispatch({ type: "renamePresets", presets: savePreset(get().renamePresets, name, rules) });
  }
  function deletePresetNamed(name: string): void {
    dispatch({ type: "renamePresets", presets: deletePreset(get().renamePresets, name) });
  }
  /** Übernimmt Voreinstellungen von außen (z. B. gespeicherte Daten) erst nach der Prüfung. */
  function setRenamePresets(raw: unknown): void {
    dispatch({ type: "renamePresets", presets: sanitizePresets(raw) });
  }

  function openMakeDir(): void {
    const w = get().active;
    if (refuseWrite(w)) return;
    dispatch({
      type: "dialog",
      dialog: { kind: "makeDir", w, parent: activeTabOf(get(), w).path, existing: get().listings[w].entries.map((e) => e.name) },
    });
  }

  async function submitMakeDir(name: string): Promise<string | null> {
    const dialog = get().dialog;
    if (dialog?.kind !== "makeDir") return null;
    const invalid = nameError(name, dialog.existing);
    if (invalid) return tr(invalid);
    try {
      await api.makeDir(dialog.parent, name);
      toast(tr("toast.folderCreated", { name }));
      dispatch({ type: "dialog", dialog: null });
      void reload(dialog.w, { focusName: name });
      return null;
    } catch (error) {
      return describeError(error, { name });
    }
  }

  function openMakeFile(): void {
    const w = get().active;
    if (refuseWrite(w)) return;
    dispatch({
      type: "dialog",
      dialog: { kind: "makeFile", w, parent: activeTabOf(get(), w).path, existing: get().listings[w].entries.map((e) => e.name) },
    });
  }

  async function submitMakeFile(name: string): Promise<string | null> {
    const dialog = get().dialog;
    if (dialog?.kind !== "makeFile") return null;
    const invalid = nameError(name, dialog.existing);
    if (invalid) return tr(invalid);
    try {
      await api.makeFile(dialog.parent, name);
      toast(tr("toast.fileCreated", { name }));
      dispatch({ type: "dialog", dialog: null });
      void reload(dialog.w, { focusName: name });
      return null;
    } catch (error) {
      return describeError(error, { name });
    }
  }

  // ---------------------------------------------------------------- Packen

  /** Packen ist möglich, wenn etwas gewählt ist, das Fenster lesbar ist und das Ziel (Gegenfenster) kein Archiv ist. */
  function canPack(w: WinIdx = get().active): boolean {
    return targetNames(w).length > 0 && get().listings[w].error === null && !inSearch(w) && !lockedFolder(otherWindow(w));
  }

  /** Strg+Umschalt+P / „Packen …“: Ziel ist immer der Ordner des Gegenfensters; ist das ein Archiv, gibt es den Dialog nicht. */
  function openPack(w: WinIdx = get().active): void {
    if (refuseInSearch(w)) return;
    if (targetNames(w).length === 0) return void toast(tr("error.noSelection"));
    showBoth();
    const other = otherWindow(w);
    if (lockedFolder(other)) return void toast(tr(inSearch(other) ? "search.noTarget" : "pack.targetIsArchive"), "error");
    const names = targetNames(w);
    const dir = activeTabOf(get(), w).path;
    const first = entriesOf(w).find((entry) => entry.name === names[0]);
    const destination = activeTabOf(get(), other).path;
    const targetListing = get().listings[other];
    const sources = names.map(name => joinPath(dir, name));
    openTargetConfirmation({
      kind: "pack", w, sources, sourceNames: names, destination, drive: driveKey(destination),
      existing: targetListing.path === destination ? targetListing.entries.map(entry => entry.name) : [],
      suggestion: suggestPackBase(first?.name ?? tr("pack.defaultName"), first?.kind === "dir"),
    }, captureTargets(w, sources));
  }

  /** Laufwerk, auf dem ein Pfad gerade liegt; ändert sich beim Aushängen, auch wenn der Ordner darunter weiter existiert. */
  const driveKey = (path: string): string => { const drive = availability.driveOf(get(), path); return JSON.stringify([drive?.path, drive?.device]); };

  /** Startet den Packauftrag; liefert einen Fehlertext für den Dialog (z. B. der Name ist vergeben) oder null. */
  async function submitPack(format: PackFormat, name: string): Promise<string | null> {
    const dialog = get().dialog;
    if (dialog?.kind !== "pack" || !confirmTargets(dialog)) return null;
    const invalid = nameError(name, dialog.existing);
    if (invalid) return tr(invalid);
    await refreshPlaces();
    if (get().dialog !== dialog || !confirmTargets(dialog)) return null;
    if (unmountedPlace(dialog.destination) || driveKey(dialog.destination) !== dialog.drive) return tr("sidebar.dropMount");
    try {
      const id = await api.packArchive([...dialog.sources], dialog.destination, name, format);
      dispatch({ type: "jobKind", id, kind: "pack" });
      dispatch({ type: "dialog", dialog: null });
      return null;
    } catch (error) {
      return describeError(error, { name });
    }
  }

  function openProperties(w: WinIdx = get().active): void {
    const entry = entriesOf(w)[selectionOf(w).focus];
    if (!entry || entry.name === "..") return;
    dispatch({ type: "dialog", dialog: { kind: "properties", entry, multiple: selectionOf(w).selected.size > 1, path: sel.entryPath(activeTabOf(get(), w).path, entry) } });
  }

  async function editFocused(): Promise<void> {
    const w = get().active;
    const entry = entriesOf(w)[selectionOf(w).focus];
    if (!entry || entry.name === "..") return;
    const path = sel.entryPath(activeTabOf(get(), w).path, entry);
    if (isArchivePath(path)) { // im Such-Tab entscheidet der Treffer, nicht der Tab
      if (entry.hit) toast(tr("error.readOnly"), "error");
      return;
    }
    try {
      await launchExternal(path);
    } catch (error) {
      fail(error, { path, name: entryLabel(entry) });
    }
  }

  async function copyPath(w: WinIdx = get().active, explicitPath?: string): Promise<void> {
    const paths = targetPaths(w);
    const text = explicitPath ?? (paths.length > 0 ? paths.join("\n") : realFolder(get(), activeTabOf(get(), w).path));
    try {
      await navigator.clipboard.writeText(text);
      toast(tr("toast.pathCopied"));
    } catch (error) {
      fail(error);
    }
  }

  // ---------------------------------------------------------------- Tabs, Sortierung, Filter

  function windowCommand(w: WinIdx, update: (win: tabs.WindowState) => tabs.WindowState, reloadAfter: boolean): void {
    dispatch({ type: "window", w, update });
    if (reloadAfter) void reload(w);
  }
  const newTab = (w: WinIdx = get().active): void => windowCommand(w, tabs.newTab, false);
  const closeTab = (w: WinIdx = get().active, index?: number): void =>
    windowCommand(w, (win) => tabs.closeTab(win, index), true);
  function moveTab(from: WinIdx, index: number, to = otherWindow(from), slot = get().windows[to].tabs.length): void {
    if (from !== to) showBoth();
    const before = get();
    dispatch({ type: "moveTab", from, index, to, slot });
    for (const w of [0, 1] as const) {
      if (activeTabOf(before, w).identity !== activeTabOf(get(), w).identity) {
        reqSeq[w]++; // Auch beim Wechsel zum Papierkorb ausstehende Anfragen verwerfen.
        void reload(w);
      }
    }
  }
  const closeOtherTabs = (w: WinIdx, keep: number): void =>
    windowCommand(w, (win) => tabs.closeOthers(win, keep), true);
  const toggleTabLock = (w: WinIdx, index: number): void => {
    if (isSearchPath(get().windows[w].tabs[index]?.path ?? "")) return toast(tr("search.reasonReadonly"));
    windowCommand(w, (win) => tabs.toggleLock(win, index), false);
  };
  const openTabMenu = (w: WinIdx, index: number, x: number, y: number): void => {
    dispatch({ type: "active", w });
    dispatch({ type: "menu", menu: { w, x, y, tab: index } });
  };
  const selectTab = (w: WinIdx, index: number): void => {
    dispatch({ type: "active", w });
    windowCommand(w, (win) => tabs.selectTab(win, index), true);
  };

  function sortBy(w: WinIdx, key: SortKey): void {
    dispatch({
      type: "window",
      w,
      update: (win) => tabs.setSort(win, formatSort(toggleSort(visibleSort(tabs.activeTab(win).sort, get().settings), key))),
    });
  }
  const setChips = (w: WinIdx, chips: import("../ipc/types").FilterChips): void => dispatch({ type: "window", w, update: win => tabs.setChips(win, chips) });
  const clearFilter = (w: WinIdx): void => dispatch({ type: "window", w, update: tabs.clearFilter });
  function applySavedFilter(id: string): void {
    const state = get(), filter = state.settings.savedFilters?.find(f => f.id === id);
    if (filter) dispatch({ type: "window", w: state.active, update: win => tabs.setChips(tabs.setFilter(win, filter.text), structuredClone(filter.chips)) });
  }
  const setFilter = (w: WinIdx, text: string): void => dispatch({ type: "window", w, update: (win) => tabs.setFilter(win, text) });

  // ---------------------------------------------------------------- Lesezeichen und Einstellungen

  function updateSettings(update: (settings: Settings) => Settings): void {
    const before = get().settings.sidebarDiscovery ?? false;
    dispatch({ type: "settings", update });
    if (before !== (get().settings.sidebarDiscovery ?? false)) {
      discoveryEpoch++;
      discoveredServices = [];
      const snapshot = get().places;
      if (snapshot) dispatch({ type: "places", snapshot: { ...snapshot, discoveredServices }, announcement: "" });
      // Discovery changes bypass the ordinary autosave debounce, including in the settings window.
      void saveNow().then(() => refreshDiscovery());
    }
  }

  const { pinBookmarkPath, togglePin: pinFolder, openBookmark, openBookmarkNumber, editBookmark, unpinBookmark, moveBookmark } = createBookmarksFeature({ get, updateSettings, navigatePlace, report: key => toast(tr(key), "error") });
  const togglePin = (w: WinIdx = get().active): void => { if (!refuseInSearch(w)) pinFolder(w); };

  // ---------------------------------------------------------------- Papierkorb-Ansicht

  const { trashChanged, openTrash, openSystemTrash, trashRestore, askTrashPurge, confirmTrashPurge, openTrashOriginal } = createTrashFeature({
    api, get, dispatch, tr, toast, fail, selectTab: (w, index) => selectTab(w, index), refreshPlaces, navigateTo,
  });

  const { startSearch, searchAgain, cancelSearch, openSearch, dropClosedSearches, reconcile } = createSearchFeature({
    api, get, dispatch, waitForJob, describeError, tr, toast, reload,
  });

  // ---------------------------------------------------------------- Lister und Schnellansicht

  /** F3: öffnet die fokussierte Datei des aktiven Fensters im Lister; Ordner bekommen einen Hinweis, „..“ nichts. */
  function openLister(): void {
    const w = get().active;
    const entry = focusedEntry(get(), w);
    if (!entry || entry.name === "..") return;
    if (entry.kind === "dir") return toast(tr("toast.viewFolder"));
    if (entry.kind === "symlink" && entry.brokenLink) return toast(tr("error.openFailed", { name: entryLabel(entry) }), "error");
    dispatch({ type: "lister", lister: { w } });
  }

  const closeLister = (): void => dispatch({ type: "lister", lister: null });

  /** Pfeil links/rechts im Lister: nächste Datei der Liste (Ordner und „..“ werden übersprungen), der Fokus der Liste folgt. */
  function listerStep(delta: 1 | -1): void {
    const lister = get().lister;
    if (!lister) return;
    const entries = entriesOf(lister.w);
    const focus = selectionOf(lister.w).focus;
    for (let index = focus + delta; index >= 0 && index < entries.length; index += delta) {
      const entry = entries[index]!;
      if (entry.kind !== "dir" && entry.name !== "..") {
        select(lister.w, (s, list) => sel.moveFocus(s, list, index - s.focus));
        return;
      }
    }
  }

  const toggleTerminal = (): void => dispatch({ type: "terminal", on: !get().terminal });
  /** Braucht ein Befehl das andere Fenster, wird es wieder gezeigt: kein Ziel, das man nicht sieht. */
  const showBoth = (): void => dispatch({ type: "wide", on: false });
  const toggleQuickView = (): void => dispatch({ type: "quickView", on: !get().quickView });

  async function launchExternal(path: string): Promise<void> {
    try {
      await api.openExternal(path);
    } catch (error) {
      if (!(error instanceof CoreError && error.kind === "xdgMissing")) throw error;
      dispatch({ type: "dialog", dialog: { kind: "xdgMissing", path } });
    }
  }

  async function openExternalPath(path: string): Promise<void> {
    try {
      await launchExternal(path);
    } catch (error) {
      toast(`${tr("error.openFailed", { name: baseName(path) })} ${describeError(error, { path })}`, "error");
    }
  }

  // ---------------------------------------------------------------- Befehle

  function command(cmd: Command, key?: string): void {
    const state = get();
    const w = state.active;
    typeaheadState = createTypeahead();
    if (!SEARCH_COMMANDS.has(cmd) && refuseInSearch(w)) return;
    switch (cmd) {
      case "clipboardCopy": return copyFiles(w, "copy");
      case "clipboardCut": return copyFiles(w, "move");
      case "clipboardPaste": void pasteFiles(w); return;
      case "toggleSidebar": return toggleSidebar();
      case "toggleSidebarIcons": return toggleSidebarIcons();
      case "focusSidebar": return focusSidebar();
      case "switchPane":
        return dispatch({ type: "active", w: otherWindow(w) });
      case "moveUp":
        return moveGrid(w, "up", false);
      case "moveDown":
        return moveGrid(w, "down", false);
      case "moveLeft":
        return moveGrid(w, "left", false);
      case "moveRight":
        return moveGrid(w, "right", false);
      case "extendLeft":
        return moveGrid(w, "left", true);
      case "extendRight":
        return moveGrid(w, "right", true);
      case "home":
        return move(w, "home");
      case "end":
        return move(w, "end");
      case "pageUp":
        return move(w, "pageUp");
      case "pageDown":
        return move(w, "pageDown");
      case "extendUp":
        return moveGrid(w, "up", true);
      case "extendDown":
        return moveGrid(w, "down", true);
      case "extendHome":
        return move(w, "home", true);
      case "extendEnd":
        return move(w, "end", true);
      case "extendPageUp":
        return move(w, "pageUp", true);
      case "extendPageDown":
        return move(w, "pageDown", true);
      case "open":
        return void openEntry(w, entriesOf(w)[selectionOf(w).focus]);
      case "goBack": return void goBack(w);
      case "goForward": return void goForward(w);
      case "goUp":
        return void goUp(w);
      case "rename":
        return openRename();
      case "sortRules":
        return openSort(w);
      case "multiRename":
        return openMultiRename();
      case "pack":
        return openPack();
      case "compareDirs":
        return compareFeature.openCompare();
      case "compareFiles":
        return compareFeature.openDiffFromPanes();
      case "search":
        return openSearch();
      case "view":
        return openLister();
      case "terminal":
        return toggleTerminal();
      case "quickView":
        return toggleQuickView();
      case "widePane":
        return dispatch({ type: "wide", on: !state.wide });
      case "edit":
        return void editFocused();
      case "reviewCopy":
      case "reviewMove":
        return openTransfer(cmd === "reviewCopy" ? "copy" : "move", get().active, undefined, true);
      case "copy":
        return openTransfer("copy");
      case "move":
        return openTransfer("move");
      case "makeDir":
        return openMakeDir();
      case "makeFile":
        return openMakeFile();
      case "trash":
        return void trashSelection();
      case "deletePermanent": {
        if (refuseTargetWrite(w)) return;
        const paths = targetPaths(w);
        if (paths.length === 0) return toast(tr("ui.dialog.delete.nothing"));
        return void planPermanentDelete(captureTargets(w, paths), "permanent");
      }
      case "toggleSelection":
        if (key === " ") folderSizes.mark(w);
        return select(w, sel.toggleAndAdvance);
      case "selectByPattern":
        return dispatch({ type: "dialog", dialog: { kind: "pattern", mode: "select", w } });
      case "deselectByPattern":
        return dispatch({ type: "dialog", dialog: { kind: "pattern", mode: "deselect", w } });
      case "invertSelection":
        return select(w, sel.invert);
      case "selectAll":
        return select(w, sel.selectAll);
      case "pathInput":
        return dispatch({ type: "pathEdit", w });
      case "refresh":
        return inSearch(w) ? searchAgain(activeTabOf(state, w).path) : void refresh(w);
      case "toggleHidden":
        return dispatch({ type: "toggleHidden" });
      case "swapPanes":
        showBoth();
        dispatch({ type: "swap" });
        // Eine laufende Auflistung gehört zum bisherigen Fenster und träfe sonst den falschen Tab.
        for (const pane of [0, 1] as const) { reqSeq[pane]++; void reload(pane); }
        return;
      case "newTab":
        return newTab(w);
      case "closeTab":
        return closeTab(w);
      case "nextTab":
        return windowCommand(w, tabs.nextTab, true);
      case "prevTab":
        return windowCommand(w, tabs.prevTab, true);
      case "undo":
        return void undo();
      case "escape": {
        if (state.pathEditing !== null) return dispatch({ type: "pathEdit", w: null });
        if (activeTabOf(state, w).filter !== "" || hasChips(activeTabOf(state, w).chips)) return clearFilter(w);
        return select(w, sel.clear);
      }
      default:
        return openBookmarkNumber(bookmarkNumber(cmd));
    }
  }

  /** Tippen zum Suchen: springt zum Eintrag, dessen Name so beginnt. */
  function typeahead(char: string): void {
    const w = get().active;
    const entries = entriesOf(w);
    const result = typeaheadStep(typeaheadState, char, clock(), entries, selectionOf(w).focus);
    typeaheadState = result.state;
    if (result.matched) select(w, (s, e) => sel.moveFocus(s, e, result.focus - s.focus));
  }

  function applyPattern(mode: "select" | "deselect", w: WinIdx, pattern: string): void {
    select(w, (s, entries) => (mode === "select" ? sel.selectByPattern(s, entries, pattern) : sel.deselectByPattern(s, entries, pattern)));
    dispatch({ type: "dialog", dialog: null });
  }

  // ---------------------------------------------------------------- Zeilen (Maus)

  function clickRow(w: WinIdx, index: number, mods: { ctrl: boolean; shift: boolean }): void {
    dispatch({ type: "active", w });
    typeaheadState = createTypeahead();
    select(w, (s, entries) => (mods.shift ? sel.shiftClick(s, entries, index) : mods.ctrl ? sel.ctrlClick(s, entries, index) : sel.click(s, entries, index)));
  }
  function markRange(w: WinIdx, from: number, to: number, mark: boolean): void {
    typeaheadState = createTypeahead();
    select(w, (s, entries) => sel.markRange(s, entries, from, to, mark));
  }
  function activateRow(w: WinIdx, index: number): void {
    dispatch({ type: "active", w });
    select(w, (s, entries) => sel.click(s, entries, index));
    void openEntry(w, entriesOf(w)[index]);
  }
  function openContextMenu(w: WinIdx, index: number | null, x: number, y: number): void {
    dispatch({ type: "active", w });
    if (index !== null) {
      const entry = entriesOf(w)[index];
      const already = entry !== undefined && selectionOf(w).selected.has(entry.name);
      // Rechtsklick auf eine markierte Zeile behält die Markierung, sonst wird nur diese Zeile markiert.
      if (already) select(w, (s, entries) => ({ ...s, focus: index, focusedName: entries[index]?.name ?? null }));
      else select(w, (s, entries) => sel.click(s, entries, index));
    }
    dispatch({ type: "menu", menu: { w, x, y, background: index === null } });
  }

  // ---------------------------------------------------------------- Ziehen

  type DragAccept = boolean | "hover";
  interface HoverSpec {
    key: string;
    label: string;
    drop: "yes" | "explain" | "no";
    note?: TranslationKey;
    folder: { w: WinIdx; name: string; path: string } | null;
    /** Fenster, das beim Spring-Loading wechselt, und der Wechsel selbst; null = kein Spring-Loading für dieses Ziel. */
    spring: { target: WinIdx; navigate: () => Promise<unknown> } | null;
  }
  const round6 = (value: number): number => Math.round(value / 6) * 6;
  const dragMode = (shift: boolean): "copy" | "move" => (shift ? "move" : "copy");
  // Eine verspätete Antwort könnte bereits eine Taste nach dem Ablegen sehen.
  function readDragShift(): boolean | Promise<boolean> {
    const shift = api.dragShift();
    if (typeof shift === "boolean") return shift;
    return new Promise(resolve => {
      const timeout = timers.set(() => resolve(false), 250);
      void shift.catch(() => false).then(value => {
        timers.clear(timeout);
        resolve(value === true);
      });
    });
  }

  // dropEffect muss synchron gesetzt werden. Pro Zug höchstens eine laufende
  // Vorschau-Abfrage, deren Ergebnis beim nächsten dragover zur Verfügung steht.
  function dragShift(): boolean {
    const session = internal;
    if (!session || session.handled || session.ended) return false;
    if (!session.pending) {
      const shift = readDragShift();
      if (typeof shift === "boolean") session.shift = shift;
      else {
        session.pending = true;
        void shift.then(value => {
          session.pending = false;
          const drag = get().drag;
          if (disposed || internal !== session || session.handled || session.ended || !drag || drag.external) return;
          session.shift = value;
          const mode = dragMode(value);
          if (drag.mode !== mode) dispatch({ type: "drag", drag: { ...drag, mode } });
        });
      }
    }
    return session.shift;
  }

  // Die Vorschau darf nie einen Move autorisieren. Beim Ablegen neu prüfen
  // und nach dem IPC nur für dieselben Quellen und dasselbe Ziel fortfahren.
  function transferDrop(drag: DragState, target?: string, crumb = false): void {
    const session = internal;
    const from = drag.from;
    const destination = activeTabOf(get(), otherWindow(from));
    const apply = (shift: boolean) => {
      const kind = dragMode(shift);
      const block = crumb && target !== undefined && crumbBlock(kind, from, target);
      if (block) toast(tr(block), "error");
      else openTransfer(kind, from, target);
    };
    const shift = !drag.external && session ? readDragShift() : false;
    if (typeof shift === "boolean") return apply(shift);
    const sources = captureTargets(from, targetPaths(from));
    void shift.then(value => {
      if (disposed || internal !== session || get().dialog || !stillTargets(sources, true)) return;
      const current = activeTabOf(get(), otherWindow(from));
      if (target === undefined && (current.identity !== destination.identity || current.path !== destination.path)) return;
      apply(value);
    });
  }

  /** Kurzer Overlay-Text zu einer Ablehnungsmeldung (die Meldung selbst erscheint beim Ablegen). */
  const overlayNote = (block: TranslationKey): TranslationKey => (block === "error.readOnly" ? "ui.drag.readOnly" : block);

  function clearLeave(): void {
    if (leave) timers.clear(leave.timer);
    leave = null;
  }
  function cancelSpring(): void {
    if (spring && spring.timer !== null) timers.clear(spring.timer);
    spring = null;
    clearLeave();
  }
  /** Ist der Pfad ohne Weiteres betretbar? Entscheidet allein über Spring-Loading, nie über das Ablegen. */
  function reachablePath(path: string): boolean {
    if (isTrashPath(path) || isSearchPath(path) || unmountedPlace(path)) return false;
    const remote = parseRemotePath(path);
    return !remote || remoteConnected(remote.id);
  }
  const samePath = (a: string, b: string): boolean => normalizePath(a) === normalizePath(b);
  /** Liegt das Ziel in einem der gezogenen Ordner (oder ist es einer davon)? Dann wäre das Ablegen sinnlos. */
  function insideDragged(drag: DragState, path: string): boolean {
    const source = activeTabOf(get(), drag.from).path;
    const entries = entriesOf(drag.from);
    const target = normalizePath(path);
    return (drag.names ?? []).some(name => entries.some(e => e.name === name && e.kind === "dir") && inside(target, joinPath(source, name)));
  }
  function armSpring(key: string, plan: NonNullable<HoverSpec["spring"]>): void {
    const configured = get().settings.springLoadDelayMs;
    const delay = typeof configured === "number" && Number.isFinite(configured) ? Math.min(3000, Math.max(500, configured)) : 1250;
    const armed = { key, fired: false, timer: null as unknown };
    armed.timer = timers.set(() => {
      armed.timer = null;
      if (spring !== armed) return;
      const drag = get().drag;
      // Ein noch offenes Verlassen gilt als verlassen; ebenso ein inzwischen anderes Ziel oder der Aus-Schalter.
      if (disposed || !drag || drag.external || drag.hover?.key !== key || leave?.key === key || get().settings.springLoad === false) {
        cancelSpring();
        if (drag && !drag.external && (drag.spring || drag.hover?.key === key)) dispatch({ type: "drag", drag: { ...drag, folder: null, hover: null, spring: null, over: null } });
        return;
      }
      armed.fired = true;
      const before = activeTabOf(get(), plan.target).path;
      // Das alte Ziel gilt nicht mehr: Overlay und Ablegeziel werden erst vom nächsten dragover neu bestimmt.
      dispatch({ type: "drag", drag: { ...drag, folder: null, hover: null, spring: null, over: null } });
      void plan.navigate().catch(() => undefined).then(() => {
        // Neu scharf stellen nur, wenn das Fenster wirklich gewechselt hat; sonst bis zum Verlassen nicht erneut versuchen.
        if (spring === armed && activeTabOf(get(), plan.target).path !== before) spring = null;
      });
    }, delay);
    spring = armed;
  }
  /** Setzt das Ziel unter dem Zeiger und verwaltet den einen Spring-Loading-Timer. */
  function hoverTarget(spec: HoverSpec, shift: boolean, x: number, y: number): void {
    const drag = get().drag;
    if (!drag || drag.external) return;
    clearLeave();
    if (spring && spring.key !== spec.key) cancelSpring();
    if (!spec.spring || get().settings.springLoad === false) cancelSpring();
    else if (!spring) armSpring(spec.key, spec.spring);
    const pulsing = spring && !spring.fired ? spec.key : null;
    const mode = dragMode(shift);
    const rx = round6(x), ry = round6(y);
    const h = drag.hover;
    if (h && h.key === spec.key && h.label === spec.label && h.drop === spec.drop && h.note === spec.note
      && (drag.folder?.path ?? null) === (spec.folder?.path ?? null) && (drag.folder?.w ?? null) === (spec.folder?.w ?? null)
      && drag.over === null && (drag.spring ?? null) === pulsing && drag.mode === mode && drag.x === rx && drag.y === ry) return;
    dispatch({ type: "drag", drag: { ...drag, over: null, folder: spec.folder, hover: { key: spec.key, label: spec.label, drop: spec.drop, note: spec.note }, spring: pulsing, mode, x: rx, y: ry } });
  }
  function leaveNow(key: string): void {
    const drag = get().drag;
    if (!drag || drag.external || drag.hover?.key !== key) return;
    cancelSpring();
    dispatch({ type: "drag", drag: { ...drag, folder: null, hover: null, spring: null, over: null } });
  }
  /**
   * Der Zeiger hat ein Ziel verlassen. `deferred`: das Ereignis war nicht eindeutig (kein relatedTarget);
   * dann gilt es erst, wenn kurz darauf kein dragenter/dragover auf demselben Ziel folgt.
   */
  function dragLeave(key: string, deferred = false): void {
    if (get().drag?.hover?.key !== key) return;
    clearLeave();
    if (!deferred) { leaveNow(key); return; }
    const pending = { key, timer: null as unknown };
    pending.timer = timers.set(() => {
      if (leave !== pending) return;
      leave = null;
      leaveNow(key);
    }, 80);
    leave = pending;
  }
  /** Escape bricht einen internen Drag ab (und damit die Wartezeit). */
  function dragKey(event: KeyboardEvent): void {
    const drag = get().drag;
    if (event.key === "Escape" && drag && !drag.external) finishDrop();
  }

  /**
   * Startet den internen Drag; liefert die Pfade der gezogenen Einträge für den Drag in andere Programme
   * (text/uri-list). Nur echte lokale Pfade: Archiv, Papierkorb und Remote-Ordner liefern nichts.
   */
  function dragStart(w: WinIdx, index: number): string[] {
    cancelSpring();
    const entry = entriesOf(w)[index];
    if (!entry || entry.name === "..") return [];
    dispatch({ type: "active", w });
    if (!selectionOf(w).selected.has(entry.name)) select(w, (s, entries) => sel.click(s, entries, index));
    dispatch({ type: "drag", drag: { from: w, over: null, mode: "copy", x: 0, y: 0, names: targetNames(w) } });
    const dir = activeTabOf(get(), w).path;
    const paths = inSearch(w) ? (inArchive(w) ? [] : targetPaths(w)) : lockedFolder(w) || parseRemotePath(dir) ? [] : targetPaths(w);
    internal = { handled: false, shift: false, paths, search: inSearch(w) ? captureTargets(w, targetPaths(w)) : undefined };
    dragShift();
    // Rust liefert die vollständige uri-list und den Portal-Schlüssel.
    if (paths.length && internal.search?.search) {
      const session = internal;
      const search = internal.search.search;
      const prepare = async () => {
        if (persistedExclusions !== get().settings.exclusions) {
          await api.dragOutSet([]);
          await flushExclusions();
          if (internal !== session || session.ended || session.handled) return;
        }
        await api.dragOutSet(paths, search);
      };
      session.dragNotice = "search.dragChecking";
      void prepare().then(() => { session.dragNotice = undefined; }, error => {
        if (internal !== session || session.handled || session.ended) return;
        const kind = error instanceof CoreError ? error.kind : undefined;
        session.dragNotice = kind === "changedSincePlan" ? "plan.conflict.sourceChanged"
          : kind === "excluded" ? "plan.conflict.excluded" : "search.dragCheckFailed";
      });
    } else if (paths.length > 0 && !internal.search) void api.dragOutSet(paths).catch(() => {});
    return paths;
  }
  function dragOver(w: WinIdx, shift: boolean, x: number, y: number): void {
    const drag = get().drag;
    if (!drag) return;
    cancelSpring();
    const over = w === drag.from ? null : w;
    const mode = dragMode(shift);
    const rx = round6(x);
    const ry = round6(y);
    if (drag.over === over && !drag.folder && !drag.hover && !drag.spring && drag.mode === mode && drag.x === rx && drag.y === ry) return;
    dispatch({ type: "drag", drag: { ...drag, over, folder: null, hover: null, spring: null, mode, x: rx, y: ry } });
  }
  const dragEnd = (): void => {
    cancelSpring();
    const drag = get().drag;
    if (drag && !drag.external) {
      if (!internal?.ended) void api.dragOutSet([]).catch(() => {});
      if (internal && !internal.handled) {
        const session = internal;
        session.ended = drag;
        // Snapshot readiness at drop time, then allow a late native pane drop to claim it.
        const notice = session.dragNotice;
        later(() => {
          if (internal !== session || session.handled) return;
          resetDrop();
          if (notice === "plan.conflict.sourceChanged") void reconcile(session.paths);
          if (notice) toast(tr(notice), "error");
        }, 500);
      }
    }
    if (get().drag) dispatch({ type: "drag", drag: null });
  };
  function finishDrop(): boolean {
    if (internal) internal.handled = true;
    dragEnd();
    return !internal?.search || stillTargets(internal.search, true);
  }
  function drop(w: WinIdx): void {
    const drag = get().drag;
    if (!finishDrop() || !drag || w === drag.from) return;
    transferDrop(drag);
  }
  /** Zielordner für das Ablegen auf einer Ordnerzeile; null, wenn die Zeile kein gültiges Ziel ist. */
  function folderTarget(w: WinIdx, index: number): { w: WinIdx; name: string; path: string } | null {
    const drag = get().drag;
    const entry = entriesOf(w)[index];
    if (!drag || !entry || entry.kind !== "dir" || entry.name === ".." || entry.hit) return null;
    // Ein gezogener Ordner kann nicht in sich selbst abgelegt werden.
    if (w === drag.from && selectionOf(w).selected.has(entry.name)) return null;
    return { w, name: entry.name, path: sel.entryPath(activeTabOf(get(), w).path, entry) };
  }
  /**
   * Ziehen über einer Ordnerzeile/-kachel: true = dort darf abgelegt werden (bzw. das Ablegen zeigt die bisherige
   * Meldung), "hover" = nur Ziel für Hinweis/Spring-Loading, es entsteht kein Drop; false = die Zeile ist kein Ziel.
   */
  function dragOverFolder(w: WinIdx, index: number, shift: boolean, x: number, y: number): DragAccept {
    const drag = get().drag;
    const folder = folderTarget(w, index);
    if (!drag || !folder) return false;
    const mode = dragMode(shift);
    if (drag.external) {
      const rx = round6(x), ry = round6(y);
      if (drag.folder?.w === folder.w && drag.folder.name === folder.name && drag.mode === mode && drag.x === rx && drag.y === ry) return true;
      dispatch({ type: "drag", drag: { ...drag, over: null, folder, mode, x: rx, y: ry } });
      return true;
    }
    const blocked = insideDragged(drag, folder.path);
    const block = blocked ? null : transferBlock(mode, drag.from, folder.path);
    // Spring-Loading hängt nur an Gegenüber-Fenster und Erreichbarkeit, nicht an der Ablegbarkeit.
    const canSpring = w !== drag.from && !entriesOf(w)[index]?.error && reachablePath(folder.path);
    hoverTarget({
      key: `folder:${w}:${folder.path}`, label: folder.path,
      drop: blocked ? "no" : block ? "explain" : "yes", note: block ? overlayNote(block) : undefined,
      folder: blocked || block ? null : folder,
      spring: canSpring ? { target: w, navigate: async () => { if (reachablePath(folder.path)) await navigateTo(w, folder.path); } } : null,
    }, shift, x, y);
    return blocked ? "hover" : true;
  }
  function dragLeaveFolder(w: WinIdx, index: number, deferred: boolean): void {
    const entry = entriesOf(w)[index];
    if (entry) dragLeave(`folder:${w}:${sel.entryPath(activeTabOf(get(), w).path, entry)}`, deferred);
  }
  /** Ablegen auf einer Ordnerzeile (auch im selben Fenster); true, wenn die Zeile das Ablegen übernommen hat. */
  function dropOnFolder(w: WinIdx, index: number): boolean {
    const folder = folderTarget(w, index);
    const drag = get().drag;
    // Kein Ziel: der Drag bleibt unberührt, das Fenster übernimmt wie bisher.
    if (!drag || !folder) return false;
    if (!finishDrop()) return true;
    // In einen der gezogenen Ordner selbst: kein Transfer (das Overlay sagte „nicht ablegbar“), auch nicht ins Fenster.
    if (!drag.external && insideDragged(drag, folder.path)) return true;
    transferDrop(drag, folder.path);
    return true;
  }
  /** Ablehnungsmeldung für das Ablegen auf einem Pfadabschnitt; null, wenn der Transfer geöffnet werden kann. */
  function crumbBlock(kind: OperationKind, from: WinIdx, path: string): TranslationKey | null {
    const block = transferBlock(kind, from, path);
    if (block) return block;
    const remote = parseRemotePath(path);
    return remote && !remoteConnected(remote.id) ? "sidebar.dropConnect" : null;
  }
  /** Ist der Pfadabschnitt überhaupt ein eigenes Ziel? Der eigene Quellordner im Quellfenster ist es nicht (No-op, wie bisher). */
  function crumbTarget(w: WinIdx, path: string): DragState | null {
    const drag = get().drag;
    if (!drag || drag.external || (w === drag.from && inSearch(w))) return null;
    if (w === drag.from && samePath(path, activeTabOf(get(), w).path)) return null;
    return drag;
  }
  /** Ziehen über einem Pfadabschnitt (Brotkrume); Rückgabe wie bei `dragOverFolder`. */
  function dragOverPath(w: WinIdx, path: string, shift: boolean, x: number, y: number): DragAccept {
    const drag = crumbTarget(w, path);
    if (!drag) return false;
    const blocked = insideDragged(drag, path);
    const block = blocked ? null : crumbBlock(dragMode(shift), drag.from, path);
    const canSpring = w !== drag.from && reachablePath(path) && !samePath(path, activeTabOf(get(), w).path);
    hoverTarget({
      key: `crumb:${w}:${path}`, label: displayPath(path, get().remoteConnections),
      drop: blocked ? "no" : block ? "explain" : "yes", note: block ? overlayNote(block) : undefined,
      folder: blocked || block ? null : { w, name: baseName(path), path },
      spring: canSpring ? { target: w, navigate: async () => { if (reachablePath(path)) await navigateTo(w, path); } } : null,
    }, shift, x, y);
    return blocked ? "hover" : true;
  }
  /** Ablegen auf einem Pfadabschnitt; true, wenn der Abschnitt das Ablegen übernommen hat. */
  function dropOnPath(w: WinIdx, path: string): boolean {
    const drag = crumbTarget(w, path);
    if (!drag) return false;
    if (!finishDrop()) return true;
    if (insideDragged(drag, path)) return true;
    transferDrop(drag, path, true);
    return true;
  }
  /** Darf das Gegenüber-Fenster per Spring-Loading zu diesem Ort wechseln? Nur erreichbare Orte, nie Papierkorb/Filter. */
  function placeSpringable(key: string, place: import("../state/places").Place, target: WinIdx): boolean {
    if (!place.path || place.disabled || place.discoveryKey || place.systemKey || key.startsWith("trash:") || isUnmountBusy()) return false;
    if (place.state === "unmounted" || place.state === "disconnected" || place.state === "connecting") return false;
    const path = resolvePlace(place.path)?.path;
    return !!path && reachablePath(path) && !samePath(path, activeTabOf(get(), target).path);
  }
  /** Ziehen über einem Seitenleisten-Ort. Das Ablegen selbst bleibt bei `dropOnPlace` (jeder Ort erhält weiter sein drop). */
  function dragOverPlace(key: string, shift: boolean, x: number, y: number): void {
    const drag = get().drag;
    if (!drag || drag.external) return;
    const place = findPlace(key);
    const hoverKey = `place:${key}`;
    if (internal?.search) return hoverTarget({ key: hoverKey, label: "", drop: "no", note: "search.reasonReadonly", folder: null, spring: null }, shift, x, y);
    if (!place) { hoverTarget({ key: hoverKey, label: "", drop: "explain", folder: null, spring: null }, shift, x, y); return; }
    const kind = dragMode(shift);
    const target = placeDropTarget(key, place, drag.from);
    const block = "block" in target ? target.block : "path" in target ? transferBlock(kind, drag.from, target.path) : null;
    const other = otherWindow(drag.from);
    hoverTarget({
      key: hoverKey, label: place.label ? tr(place.label) : place.name,
      drop: block || "trash" in target ? "explain" : "yes",
      note: block ? overlayNote(block) : "trash" in target ? "action.trash" : undefined,
      folder: null,
      // In voller Breite sähe man nicht, dass das andere Fenster wechselt.
      spring: !get().wide && placeSpringable(key, place, other) ? { target: other, navigate: async () => {
        const current = findPlace(key);
        if (current && placeSpringable(key, current, other)) await enterPlace(other, key, current, current.path);
      } } : null,
    }, shift, x, y);
  }

  // ---------------------------------------------------------------- Aufträge und Ereignisse

  function handleEvent(event: CoreEvent): void {
    if (disposed) return;
    switch (event.type) {
      case "discoveryChanged": void refreshDiscovery(); return;
      case "placesChanged": void refreshPlaces(); trashChanged(); return;
      case "job": {
        // 9b exposes the job ID through events before undoRun resolves.
        if (event.status.name === "Rückgängig") {
          dispatch({ type: "jobKind", id: event.status.id, kind: "undo" });
          if (get().undoBusy) dispatch({ type: "undoState", patch: { undoJob: event.status.id } });
        }
        dispatch({ type: "job", event });
        compareFeature.onJobEvent(event.status);
        const status = event.status;
        if (["done", "failed", "cancelled"].includes(status.state)) rememberedErrors.delete(status.id);
        if (status.state === "done") { void refreshPlaces(); trashChanged(); }
        // These jobs can also originate in a tool dialog without a pane selection.
        if (isFinished(status.state)) {
          const kind = status.title?.kind;
          if (kind === "sort" || kind === "sync" || kind === "rename") void reconcile(undefined, undefined, "job");
          if (kind === "trash" || kind === "dupesTrash") {
            const paths = [...(status.donePaths ?? []), ...status.skipped, ...status.failed.map(e => e.path), ...(status.panicChanges ?? [])];
            if (paths.length) void reconcileJob(paths, status);
          }
        }
        if (isFinished(status.state) && status.warnings.some(w => w.message === "webdavFoldersKept")) toast(tr("toast.webdavFoldersKept"));
        // What lies in both places has to stay readable until the user closes the job.
        if (status.state === "done" && status.failed.length === 0 && !status.warnings.some(w => w.message === "partlyMoved")) {
          later(() => dispatch({ type: "closeJob", id: status.id }), jobDismissMs);
        }
        return;
      }
      case "closeSaveRequested": void flushForClose(); return;
      case "closeRequested": return dispatch({ type: "closeRequested", count: event.count });
      case "itemError":
        dispatch({ type: "itemErrorAdd", error: event.error });
        if (rememberedErrors.has(event.error.jobId)) void answerItemError(event.error.jobId, "skip");
        return;
      case "conflict":
        return dispatch({ type: "conflictAdd", conflict: event.conflict });
      case "dirChanged":
        return reloadMatching(event.path);
      // A profile was saved, deleted or imported, possibly in the editor window.
      case "secretSessionOnly": return toast(tr("ssh.secretSessionOnly"), "error");
      case "connectionsChanged":
        void refreshHistory();
        return void refreshConnections();
    }
  }

  /** Opens the profile editor in its own window; `profile` undefined = new connection. */
  async function openSettings(tab?: import("../ipc/types").SettingsTab): Promise<void> {
    const { theme, accent, accentAutomatic, density, fontSize, fontWeight, settingsWindowSizeMode, settingsWindowSize } = get().settings;
    // "never" always opens at the standard size; a size of 0 x 0 means nothing is remembered.
    const size = settingsWindowSizeMode !== "never" && settingsWindowSize && settingsWindowSize.width > 0 && settingsWindowSize.height > 0 ? settingsWindowSize : null;
    try {
      const result = await api.settingsWindowOpen(tab ?? null, tr("settings.title"), { theme, accent, accentAutomatic: accentAutomatic ?? false, density, fontSize, fontWeight, lang: language() }, size);
      if (result === "inline") dispatch({ type: "dialog", dialog: { kind: "settings", ...(tab === "info" || tab === "dateiliste" || tab === "ausschluss" || tab === "werkzeuge" ? { tab } : {}) } });
    } catch (error) { fail(error); }
  }

  async function openConnectionEditor(profile?: import("../ipc/types").ConnectionProfile, discoveryKey?: string): Promise<void> {
    const { theme, accent, accentAutomatic, density, fontSize, fontWeight } = get().settings;
    try {
      const opened = await api.connectionEditorOpen(profile?.id ?? null, tr("ssh.profile"), { theme, accent, accentAutomatic: accentAutomatic ?? false, density, fontSize, fontWeight, lang: language() }, ...(discoveryKey ? [discoveryKey] as const : []));
      // A second editor is never opened: the first one is brought forward, and the user is told why.
      if (!opened) toast(tr("ssh.editorOpen"));
    } catch (error) { fail(error); }
  }

  const rememberedErrors = new Set<number>();
  async function answerItemError(jobId: number, decision: import("../ipc/types").ItemErrorDecision, remember = false): Promise<void> {
    const question = get().itemErrors.find(error => error.jobId === jobId);
    if (decision === "skip" && remember) rememberedErrors.add(jobId);
    // Remove before sending: the next question can arrive before the command resolves.
    dispatch({ type: "itemErrorDone", jobId });
    try { await api.answerItemError(jobId, decision); } catch (error) {
      rememberedErrors.delete(jobId);
      const job = get().jobs.jobs.find(job => job.id === jobId);
      if (question && (!job || !["done", "failed", "cancelled"].includes(job.state)) && !get().itemErrors.some(error => error.jobId === jobId)) {
        dispatch({ type: "itemErrorAdd", error: question });
      }
      fail(error);
    }
  }
  async function flushForClose(): Promise<void> {
    await saveNow();
    try { await api.appCloseNow(); } catch (error) { fail(error); }
  }
  async function appConfirmClose(): Promise<void> {
    try { await api.appConfirmClose(); dispatch({ type: "closeRequested", count: null }); } catch (error) { fail(error); }
  }
  async function pauseJob(id: number, paused: boolean): Promise<void> {
    try { await (paused ? api.jobPause(id) : api.jobResume(id)); } catch (error) { fail(error); }
  }
  async function pauseAllJobs(paused: boolean): Promise<void> {
    await Promise.all(get().jobs.jobs.filter(j => paused ? j.state === "running" || j.state === "queued" : j.state === "paused").map(j => pauseJob(j.id, paused)));
  }
  async function cancelJob(id: number): Promise<void> {
    try {
      await api.cancelJob(id);
    } catch (error) {
      if (get().jobKinds[id] === "undo") toast(tr("undoError.io"), "error");
      else fail(error);
    }
  }

  // ---------------------------------------------------------------- Speichern (entprellt)

  let saveTimer: unknown = null;
  let lastSaved = "";
  let scheduledSnapshot = "";
  let lastSettingsRef: Settings | null = null;
  let lastWindows: AppState["windows"] | null = null;
  let lastActive: WinIdx | null = null;

  const toSession = (win: tabs.WindowState) => tabs.toSession(win);
  const currentSnapshot = (): string => JSON.stringify(settingsToPersist(get(), toSession));

  let persistedExclusions: Settings["exclusions"] | undefined;
  async function flushExclusions(): Promise<void> {
    while (persistedExclusions !== get().settings.exclusions) {
      await saveNow(true);
    }
  }

  let saving: Promise<void> = Promise.resolve();
  function saveNow(strict = false): Promise<void> {
    if (saveTimer !== null) timers.clear(saveTimer);
    saveTimer = null;
    // Serialize writes, and let close await writes already in progress as well.
    saving = saving.catch(() => undefined).then(async () => {
      const state = get();
      if (state.phase !== "ready" || state.outcome.kind === "newerVersion") {
        if (strict) throw new Error(tr("system.saveUnavailable"));
        return;
      }
      const settings = settingsToPersist(state, toSession);
      const text = JSON.stringify(settings);
      if (text === lastSaved) { persistedExclusions = state.settings.exclusions; return; }
      try {
        await api.saveSettings(settings);
        lastSaved = text;
        persistedExclusions = state.settings.exclusions;
        dispatch({ type: "saveError", error: "" });
        // A change made while this write ran was compared against the old lastSaved and may have
        // been skipped (e.g. switching back to it): catch up instead of keeping the stale file.
        const now = currentSnapshot();
        if (!disposed && saveTimer === null && now !== text) scheduleSave(now);
      } catch (error) {
        lastSaved = "";
        dispatch({ type: "saveError", error: error instanceof Error ? error.message : String(error) });
        if (!disposed) fail(error);
        if (strict) throw error;
      }
    });
    return saving;
  }

  // ---------------------------------------------------------------- Ordnerbeobachtung

  let watchedKey = "";

  /** Meldet dem Kern die Ordner der aktiven Reiter beider Fenster, sobald sie sich ändern. */
  function syncWatch(): void {
    const state = get();
    if (state.phase !== "ready") return;
    const paths = [...new Set(([0, 1] as const).map((w) => activeTabOf(state, w).path))].filter((p) => p !== "" && !isTrashPath(p) && !isSearchPath(p)).sort();
    const key = JSON.stringify(paths);
    if (key === watchedKey) return;
    watchedKey = key;
    // Die Beobachtung ist nur Komfort (Strg+R lädt von Hand neu): ein Fehler ist keine Meldung wert.
    api.watch(paths).catch(() => undefined);
  }

  function onStoreChange(): void {
    folderSizes.prune();
    syncPlacesVisibility();
    const state = get();
    if (state.phase !== "ready") return;
    syncWatch();
    trackFolderViews();
    if (state.settings === lastSettingsRef && state.windows === lastWindows && state.active === lastActive) return;
    lastSettingsRef = state.settings;
    lastWindows = state.windows;
    lastActive = state.active;
    dropClosedSearches();
    const snapshot = currentSnapshot();
    if (snapshot === lastSaved) return;
    // Only new content restarts the delay: a folder reloading over and over (new listing, same
    // session) would otherwise keep pushing the save away and it would never be written.
    if (saveTimer !== null && snapshot === scheduledSnapshot) return;
    scheduleSave(snapshot);
  }

  function scheduleSave(snapshot: string): void {
    scheduledSnapshot = snapshot;
    if (saveTimer !== null) timers.clear(saveTimer);
    saveTimer = timers.set(() => {
      saveTimer = null;
      void saveNow();
    }, saveDelay);
  }

  // ---------------------------------------------------------------- Übergebene Ordner und Dateien

  /** Ordner aus der Kommandozeile (xdg-open, „Im Ordner anzeigen“): je ein Tab im aktiven Fenster; eine Datei markiert sich im Elternordner. */
  let launchQueue = Promise.resolve();
  function openLaunchTargets(): Promise<void> {
    launchQueue = launchQueue.then(runLaunchTargets).catch(error => { if (!disposed) fail(error); });
    return launchQueue;
  }

  async function runLaunchTargets(): Promise<void> {
    if (disposed) return;
    let batch;
    try {
      batch = await api.takeLaunchTargets();
    } catch {
      return; // ohne Backend-Warteschlange (Vorschau, Test) gibt es nichts zu öffnen
    }
    if (disposed) return;
    const w = get().active;
    for (const target of batch.targets) {
      if (disposed) return;
      const existing = tabs.findTab(get().windows[w], target.dir);
      if (existing >= 0) {
        selectTab(w, existing);
        if (target.select !== null) await navigateTo(w, target.dir, target.select);
        continue;
      }
      dispatch({ type: "window", w, update: (win) => tabs.openFolderTab(win, target.dir) });
      const opened = tabs.activeTab(get().windows[w]);
      // Kann der Ordner nicht gelesen werden, bleibt kein leerer Tab zurück.
      await navigateTo(w, target.dir, target.select, (error) => {
        fail(error, { path: target.dir });
        windowCommand(w, (win) => tabs.closeTab(win, win.tabs.indexOf(opened)), true);
      });
    }
    if (batch.skipped > 0) toast(tr("toast.launchSkipped", { count: batch.skipped }), "error");
  }

  // ---------------------------------------------------------------- Start und Ende

  async function start(): Promise<void> {
    unsubscribeEvents = api.onEvent(handleEvent);
    unsubscribeUndo = api.onUndoChanged(() => void refreshHistory());
    unsubscribeNativeDrop = api.onNativeDrop(nativeDropEvent);
    // Only a signal: the targets sit in the backend queue, so an event before the UI is ready is not lost.
    unsubscribeLaunch = api.onLaunchTargets(() => { if (launchReady) void openLaunchTargets(); });
    await refreshHistory();
    await refreshConnections();
    try {
      const [{ settings, outcome, interruptedMoves }, home] = await Promise.all([api.loadSettings(), api.homeDir()]);
      if (disposed) return;
      dispatch({ type: "init", settings, outcome, home });
      for (const { id, both, ...paths } of interruptedMoves ?? []) {
        dispatch({ type: "toastAdd", kind: "error", interruptedMoveId: id, text: tr(both ? "sort.interruptedBoth" : "sort.interrupted", paths) });
      }
      lastVisibleMode = settings.sidebarMode === "icons" ? "icons" : "full";
      syncPlacesVisibility();
      window.addEventListener("focus", focusPlaces);
      document.addEventListener("visibilitychange", visibilityPlaces);
      document.addEventListener("keydown", dragKey, true);
      window.addEventListener("dragstart", resetDrop, true);
      window.addEventListener("drop", captureDrop, true);
      window.addEventListener("mouseover", hoverEntry, true);
      later(pollPlaces, 60000);
      await Promise.all([refreshPlaces(), refreshDiscovery()]);
      lastSaved = currentSnapshot();
      persistedExclusions = get().settings.exclusions;
      lastSettingsRef = get().settings;
      lastWindows = get().windows;
      lastActive = get().active;
      syncWatch();
      unsubscribeStore = store.subscribe(onStoreChange);
      kindSniffer = new KindSniffer(api, store);
      trackFolderViews();
      if (outcome.kind === "fresh") {
        dispatch({ type: "settings", update: s => ({ ...s, lastSeenVersion: currentVersion }) });
      } else {
        const versions = selectReleaseVersions(Object.keys(releaseNotes), currentVersion, settings.lastSeenVersion, outcome);
        if (versions.length) dispatch({ type: "dialog", dialog: { kind: "whatsNew", versions } });
      }
      await Promise.all([reload(0), reload(1)]);
      for (const status of await api.jobs()) handleEvent({ type: "job", status });
      launchReady = true;
      await openLaunchTargets();
    } catch (error) {
      if (!disposed) fail(error);
    }
  }

  function dispose(): void {
    if (saveTimer !== null) void saveNow();
    folderSizes.dispose();
    disposed = true;
    cancelSpring();
    document.removeEventListener("keydown", dragKey, true);
    window.removeEventListener("dragstart", resetDrop, true);
    window.removeEventListener("drop", captureDrop, true);
    window.removeEventListener("mouseover", hoverEntry, true);
    window.removeEventListener("focus", focusPlaces);
    document.removeEventListener("visibilitychange", visibilityPlaces);
    void api.placesSetVisible(false).catch(() => {});
    [...jobWaiters].forEach((cancel) => cancel());
    unsubscribeEvents?.();
    unsubscribeUndo?.();
    unsubscribeNativeDrop?.();
    unsubscribeLaunch?.();
    unsubscribeStore?.();
    kindSniffer?.dispose();
    if (watchedKey !== "") api.watch([]).catch(() => undefined);
    timerHandles.forEach((handle) => timers.clear(handle));
    timerHandles.clear();
  }

  return {
    ...compareFeature,
    api,
    refreshConnections,
    refreshPlaces, openPlace, dropOnPlace, pinDraggedBookmark, pinBookmarkPath, bookmarkTarget, unmountPlace, confirmPlaceAction, savePlaceConnection, toggleSidebar, toggleSidebarIcons, setSidebarWidth, collapseSidebarSection, hidePlace, focusSidebar, focusFileList,
    setSidebarFocus: (key: string | null) => dispatch({ type: "sidebarFocus", key }),
    openConnectionEditor,
    openSettings,
    flushExclusions,
    disconnectConnection: async (profileId: string): Promise<void> => {
      try {
        const entry = get().connections.find(e => e.profile.id === profileId);
        if (entry?.profile.protocol === "system") return;
        await api.connectionDisconnect(profileId);
        await refreshConnections();
      } catch (error) { if (!disposed) fail(error); }
    },
    start,
    dispose,
    command,
    closeLister,
    listerStep,
    openExternalPath,
    runProgram,
    describeError,
    typeahead,
    isTypeaheadKey,
    tr,
    language,
    toast,
    reload: refresh,
    navigateTo,
    goUp,
    goBack,
    goForward,
    navigatePlace,
    chooseConnection,
    convertMount,
    setPageSize: (w: WinIdx, size: number): void => {
      pageSize[w] = Math.max(1, size);
    },
    setGridColumns: (w: WinIdx, columns: number): void => {
      gridColumns[w] = Math.max(1, Math.floor(columns));
    },
    setViewMode,
    setThumbSize,
    stepThumbSize: stepThumbSizeBy,
    setViewRemember,
    reloadThumbnails,
    clearThumbnailCache,
    thumbSizeOf,
    setActive: (w: WinIdx): void => dispatch({ type: "active", w }),
    clickRow,
    markRange,
    activateRow,
    openContextMenu,
    closeMenu: (): void => dispatch({ type: "menu", menu: null }),
    openWhatsNew: (): void => {
      if (get().outcome.kind !== "newerVersion") dispatch({ type: "dialog", dialog: { kind: "whatsNew", versions: [currentVersion] } });
    },
    closeDialog: (): void => {
      if (isUnmountBusy()) return;
      if (get().dialog?.kind === "whatsNew" && get().outcome.kind !== "newerVersion") {
        dispatch({ type: "settings", update: s => ({ ...s, lastSeenVersion: seenVersionOnClose(currentVersion, s.lastSeenVersion) }) });
        void saveNow();
      }
      dispatch({ type: "dialog", dialog: null });
    },
    openDialog: (dialog: NonNullable<AppState["dialog"]>): void => {
      if (dialog.kind === "history") void refreshHistory();
      dispatch({ type: "dialog", dialog });
    },
    sortBy,
    setFilter, setChips, clearFilter, applySavedFilter,
    newTab,
    closeTab,
    moveTab,
    closeOtherTabs,
    toggleTabLock,
    openTabMenu,
    selectTab,
    setPathEditing: (w: WinIdx | null): void => dispatch({ type: "pathEdit", w }),
    hasClipboard: () => clipboard !== null || pendingCopy !== null,
    openTransfer,
    duplicate,
    confirmTransfer,
    runReviewedTransfer,
    answerConflict,
    confirmDelete,
    submitRename,
    submitMakeDir,
    submitMakeFile,
    openProperties,
    openRename,
    openMultiRename,
    canMultiRename,
    canPack,
    openPack,
    extractArchiveFile,
    submitPack,
    inArchive,
    canSort,
    openSort,
    prepareSort,
    confirmSortTargets,
    waitForJob,
    reloadMatching,
    confirmMultiRenameTargets,
    submitMultiRename,
    finishMultiRename,
    savePresetNamed,
    deletePresetNamed,
    setRenamePresets,
    trashSelection,
    dropPaths,
    nativeDropEvent,
    confirmTrash: async () => {
      const dialog = get().dialog;
      if (dialog?.kind !== "trashConfirm" || !confirmTargets(dialog)) return;
      const captured = capturedTargets.get(dialog)!;
      dispatch({ type: "dialog", dialog: null });
      await trashPaths(dialog.paths, captured);
    },
    copyPath,
    openTool(kind: "usage" | "dupes" | "similar", root = activeTabOf(get(), get().active).path) {
      if (isSearchPath(root)) return toast(tr("search.reasonReadonly"));
      document.dispatchEvent(new CustomEvent("dualfile:tool", { detail: { kind, root } }));
    },
    runExternalTool,
    applyPattern,
    undo,
    dismissUndoToast: (): void => dispatch({ type: "undoState", patch: { undoToast: null } }),
    updateSettings,
    togglePin,
    openBookmark,
    editBookmark,
    unpinBookmark,
    moveBookmark,
    openTrash,
    openSystemTrash,
    trashRestore,
    askTrashPurge,
    confirmTrashPurge,
    openTrashOriginal,
    dragStart,
    dragShift,
    dragOver,
    dragEnd,
    dragLeave,
    dragLeaveFolder,
    dragOverPath,
    dropOnPath,
    dragOverPlace,
    drop,
    dragOverFolder,
    dropOnFolder,
    startSearch, searchAgain, cancelSearch, openSearch,
    cancelJob, pauseJob, pauseAllJobs, answerItemError, appConfirmClose,
    dismissCloseRequest: () => dispatch({ type: "closeRequested", count: null }),
    setJobsExpanded: (expanded: boolean) => dispatch({ type: "jobsExpanded", expanded }),
    closeJob: (id: number): void => dispatch({ type: "closeJob", id }),
    dismissNotice: (): void => dispatch({ type: "dismissNotice" }),
    async discardInterruptedMove(id: string, toastId: number) {
      try {
        const kept = await api.discardInterruptedMove(id);
        dispatch({ type: "toastRemove", id: toastId });
        if (kept) toast(tr("sort.discardKept", { path: kept }));
      } catch {
        toast(tr("sort.discardFailed"), "error");
      }
    },
    removeToast: (id: number): void => dispatch({ type: "toastRemove", id }),
    saveNow,
    jobKindOf: (id: number): JobKind | undefined => get().jobKinds[id],
  };
}

export type Controller = ReturnType<typeof createController>;
