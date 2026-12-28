import { MissingHelper } from "./SystemCheck";
import { dropFolderName, springFolderName } from "./dragInteraction";
// Miniaturansicht eines Fensters (#43): Kachelraster mit Vorschau, Name und Endung. Virtualisiert
// wie die Liste: nur die sichtbaren Reihen (plus ein Puffer) stehen im DOM, auch bei 50 000 Dateien.
import { memo, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState, type CSSProperties } from "react";
import { useAppState, useController, useLanguage, useRuntime, useT } from "../app/context";
import { activeTabOf, visibleEntries, type WinIdx } from "../app/state";
import { ThumbLoader, type ThumbCandidate } from "../app/thumbLoader";
import { formatBytes, formatFolderSize, formatDate, type Language } from "../i18n";
import type { Entry } from "../ipc/types";
import { isArchivePath, joinPath, parseRemotePath, oneLine } from "../state/paths";
import { setThumbProgress } from "../state/thumbProgress";
import { isThumbEntry, previewFor, THUMB_GAP, THUMB_PAD, thumbColumns, tileKind, tileLabel, type ThumbState, type TileKind } from "../state/thumbs";
import { THUMB_METRICS } from "../state/viewModes";
import { useRightButton } from "./useRightButton";
import { useEntryInteraction } from "./entryInteraction";
import { EntryIcon, Icon, type IconName } from "./Icon";
import { ListBody } from "./ListBody";

export const tileId = (w: WinIdx, index: number): string => `pane${w}-tile-${index}`;

/** Reihen über und unter dem sichtbaren Bereich, die im DOM bleiben. */
const OVERSCAN_ROWS = 2;
/** Größe, solange der Bereich noch kein Layout hat (erste Zeichnung, jsdom). */
const FALLBACK_WIDTH = 900;
const FALLBACK_HEIGHT = 700;

/** Reihen [first, last) der Gesamtzahl `rows`, die bei `topRow` und `viewRows` sichtbaren Reihen im DOM stehen. */
export function gridRows(rows: number, topRow: number, viewRows: number, overscan = OVERSCAN_ROWS): { first: number; last: number } {
  const top = Math.max(0, Math.min(topRow, rows - viewRows));
  return { first: Math.max(0, top - overscan), last: Math.min(rows, top + viewRows + overscan) };
}

interface TileProps {
  w: WinIdx;
  index: number;
  folderSize?: import("../state/tabs").FolderSize;
  entry: Entry;
  kind: TileKind;
  preview: ThumbState | "loading" | null;
  selected: boolean;
  current: boolean;
  dropInto: boolean;
  springLoading: boolean;
  language: Language;
  /** Nur für die Fokus-Kachel außerhalb des gezeichneten Bereichs. */
  style?: CSSProperties;
}

const SYMBOLS: Partial<Record<TileKind, IconName>> = { up: "up", dir: "dir", imageOther: "image", video: "film" };

const Tile = memo(function Tile({ w, index, entry, folderSize, kind, preview, selected, current, dropInto, springLoading, language, style }: TileProps) {
  const tr = useT();
  const interaction = useEntryInteraction(w, index, entry);
  const { name, ext } = tileLabel(entry);
  const classes = ["tile", kind === "dir" || kind === "up" ? "d" : "", kind === "up" ? "parent-entry" : "", entry.hidden ? "hid" : "", entry.error ? "err" : "", selected ? "sel" : "", current ? "cur" : "", dropInto ? "drop-into" : "", springLoading ? "spring-loading" : ""].filter(Boolean).join(" ");
  let face;
  if (kind === "up" || kind === "dir") face = <div className="tp plain dir"><Icon name={SYMBOLS[kind]!} size={64} className="big" /></div>;
  else if ((kind === "image" || kind === "video") && preview === "loading") face = <div className="tp sk" aria-busy="true"><span className="sr-only">{tr("thumb.loading")}</span></div>;
  else if ((kind === "image" || kind === "video") && preview && preview !== "loading" && preview.kind === "ok") face = <div className="tp"><img src={preview.url} alt="" draggable={false} decoding="async" /></div>;
  else if ((kind === "image" || kind === "video") && preview && preview !== "loading" && preview.kind === "unavailable") face = <div className="tp plain"><Icon name="imageOff" size={40} className="big" /><span className="cap">{tr("plan.preview.unavailable")}</span></div>;
  else if ((kind === "image" || kind === "video") && preview && preview !== "loading" && preview.kind === "unreadable") face = <div className="tp plain err"><Icon name="imageOff" size={40} className="big" /><span className="cap">{tr("thumb.unreadable")}</span></div>;
  else if ((kind === "image" || kind === "video") && preview && preview !== "loading" && preview.kind === "too_large") face = <div className="tp plain"><Icon name="image" size={40} className="big" /><span className="cap">{tr("thumb.tooLarge", { mb: preview.mb })}</span></div>;
  else if (kind === "image") face = <div className="tp plain"><Icon name="image" size={40} className="big" />{preview && preview !== "loading" && preview.kind === "unsupported" ? <span className="cap">{tr("thumb.noPreview")}</span> : null}</div>;
  else if (kind === "imageOther" || kind === "video") face = <div className="tp plain"><Icon name={SYMBOLS[kind]!} size={40} className="big" /><span className="cap">{tr("thumb.noPreview")}</span></div>;
  else face = <div className="tp plain"><EntryIcon entry={entry} size={40} /></div>;
  const folderTip = folderSize ? `${entry.name} — ${formatFolderSize(folderSize, language)}` : entry.name;
  const tip = entry.error ?? (entry.name === ".." ? tr("thumb.up") : entry.kind === "dir" ? folderTip : `${entry.name} — ${formatBytes(entry.size, language)} · ${formatDate(entry.modified, language)}`);
  return (
    <div id={tileId(w, index)} role="gridcell" aria-selected={selected} aria-label={entry.name} className={classes} style={style} title={tip} {...interaction}>
      {face}
      <div className="tn">{oneLine(name)}</div>
      <div className="te">{kind === "up" ? tr("thumb.up") : kind === "dir" ? tr("type.folder") : ext}</div>
    </div>
  );
});

function RemoteNote({ onLoad, onAlways }: { onLoad: () => void; onAlways: () => void }) {
  const tr = useT();
  return (
    <div className="remote-note" role="note">
      <Icon name="cloud" size={20} />
      <div><strong>{tr("thumb.remoteOff")}</strong><span>{tr("thumb.remoteHint")}</span></div>
      <div className="actions">
        <button type="button" className="tb primary" onClick={onLoad}>{tr("thumb.loadFolder")}</button>
        <button type="button" className="tb" onClick={onAlways}>{tr("thumb.always")}</button>
      </div>
    </div>
  );
}

export function ThumbGrid({ w }: { w: WinIdx }) {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const { api } = useRuntime();
  const entries = useAppState(state => visibleEntries(state, w));
  const sizes = useAppState(state => activeTabOf(state, w).folderSizes);
  const selection = useAppState(state => activeTabOf(state, w).selection);
  const listing = useAppState(state => state.listings[w]);
  const filter = useAppState(state => activeTabOf(state, w).filter);
  const path = useAppState(state => activeTabOf(state, w).path);
  const active = useAppState(state => state.active === w);
  const settings = useAppState(state => state.settings);
  const rightButton = useRightButton(w, settings.rightButton === "mark", entries, selection.selected);
  const view = useAppState(state => state.view[w]);
  const dropFolder = useAppState((state) => dropFolderName(state, w));
  const springFolder = useAppState((state) => springFolderName(state, w));
  const size = view.size ?? settings.thumbSize ?? "m";
  const metrics = THUMB_METRICS[size];
  const archive = isArchivePath(path);
  const [networkPath, setNetworkPath] = useState<string | null>(null);
  const remote = parseRemotePath(path) !== null || networkPath === path;
  const remoteMode = settings.thumbRemote ?? "ask";
  const maxMb = settings.thumbMaxFileMb ?? 256;
  const cacheMb = settings.thumbCacheLimitMb ?? 512;
  const [loadedRemote, setLoadedRemote] = useState<string | null>(null);
  useEffect(() => { setNetworkPath(null); setLoadedRemote(null); }, [path]);
  const newerVersion = useAppState(state => state.outcome.kind === "newerVersion");
  const allowRemote = !remote || remoteMode === "always" || (remoteMode === "ask" && loadedRemote === path);
  const ref = useRef<HTMLDivElement>(null);
  const focusIndex = Math.min(selection.focus, Math.max(0, entries.length - 1));

  // Fokus der Seite folgt dem aktiven Fenster (außer in einem Eingabefeld oder Dialog).
  useEffect(() => {
    if (!active) return;
    const current = document.activeElement;
    const typing = current instanceof HTMLInputElement || current instanceof HTMLTextAreaElement;
    const inDialog = current instanceof HTMLElement && current.closest('[role="dialog"], [role="alertdialog"], [role="menu"]');
    if (!typing && !inDialog && !ref.current?.contains(current)) ref.current?.focus({ preventScroll: true });
  }, [active]);

  // Maße: Breite bestimmt die Spaltenzahl, die Höhe einer Reihe wird an der ersten Kachel gemessen.
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [measured, setMeasured] = useState(0);
  const [topRow, setTopRow] = useState(0);
  const width = box.width > 0 ? box.width : FALLBACK_WIDTH;
  const height = box.height > 0 ? box.height : FALLBACK_HEIGHT;
  const cols = thumbColumns(width, metrics.tile);
  const stride = measured > 0 ? measured : metrics.preview + 66 + THUMB_GAP;
  const rows = Math.ceil(entries.length / cols);
  const viewRows = Math.max(1, Math.ceil(height / stride) + 1);
  const syncScroll = () => {
    const el = ref.current;
    if (!el) return;
    setTopRow(Math.max(0, Math.floor(Math.max(0, el.scrollTop - THUMB_PAD) / stride)));
    setBox(old => (old.width === el.clientWidth && old.height === el.clientHeight ? old : { width: el.clientWidth, height: el.clientHeight }));
  };
  const syncRef = useRef(syncScroll);
  syncRef.current = syncScroll;
  useLayoutEffect(syncScroll, [entries, stride, size]);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => syncRef.current());
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  useLayoutEffect(() => {
    const tile = ref.current?.querySelector<HTMLElement>(".thumb-row .tile");
    const next = tile ? tile.offsetHeight + THUMB_GAP : 0;
    if (next > THUMB_GAP && next !== measured) setMeasured(next);
  });

  // Seitengröße und Spalten für die Tastatur; Fokus-Kachel sichtbar halten (nur wenn sich der Fokus bewegt hat).
  const prevFocus = useRef(focusIndex);
  const prevPath = useRef(listing.path);
  useEffect(() => {
    controller.setGridColumns(w, cols);
    controller.setPageSize(w, Math.max(1, Math.floor(height / stride) - 1) * cols);
  }, [controller, w, cols, height, stride]);
  // Cursor sichtbar machen: beim Einhängen des Rasters (Wechsel von Details), bei Fokus- und Ordnerwechsel und nach
  // Navigationstasten (auch Home/End bei unverändertem Fokus). Beim normalen Scrollen springt nichts zurück.
  const mounting = useRef(true);
  const reveal = () => {
    const el = ref.current;
    if (!el || el.clientHeight <= 0) return;
    const top = THUMB_PAD + Math.floor(focusIndex / cols) * stride;
    if (top - THUMB_PAD < el.scrollTop) el.scrollTop = Math.max(0, top - THUMB_PAD);
    else if (top + stride - THUMB_GAP + THUMB_PAD > el.scrollTop + el.clientHeight) el.scrollTop = top + stride - THUMB_GAP + THUMB_PAD - el.clientHeight;
    syncScroll();
  };
  const revealRef = useRef(reveal);
  revealRef.current = reveal;
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || entries.length === 0) return;
    if (mounting.current || prevFocus.current !== focusIndex || prevPath.current !== listing.path) {
      prevFocus.current = focusIndex;
      prevPath.current = listing.path;
      reveal();
      // Beim Einhängen erst abschließen, wenn Layout und Reihenhöhe gemessen sind.
      if (mounting.current && el.clientHeight > 0 && measured > 0) mounting.current = false;
    }
  }, [entries, focusIndex, cols, stride, measured, listing.path]);
  const NAV_KEYS = new Set(["Home", "End", "PageUp", "PageDown", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);

  // Laden: ein Lader je Ordner, Neuladen und Erlaubnis; beim Verlassen wird sein Stapel abgebrochen.
  // Best effort: neuere Einstellungsformate nicht überschreiben; bei Speicherfehlern
  // mit den zuletzt gespeicherten Grenzen laden und beim nächsten Versuch erneut speichern.
  const limitKey = `${maxMb}/${cacheMb}/${remote}`;
  const syncedKey = useRef<string | null>(null);
  const [loader, setLoader] = useState<ThumbLoader | null>(null);
  const [, repaint] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    let live = true;
    let next: ThumbLoader | null = null;
    setLoader(null);
    const start = async () => {
      if (!newerVersion && syncedKey.current !== limitKey) {
        try {
          await controller.saveNow(true);
          if (live) syncedKey.current = limitKey;
        } catch { /* saveNow reports the error through the existing toast. */ }
      }
      if (!live) return;
      next = new ThumbLoader(api, { remote, allowRemote, maxMb, onNetworkLocation: () => setNetworkPath(path) });
      setLoader(next);
    };
    void start();
    return () => { live = false; next?.dispose(); };
  }, [controller, api, path, archive, remote, allowRemote, maxMb, limitKey, newerVersion, view.reload]);
  useEffect(() => loader?.subscribe(repaint), [loader]);

  const dir = listing.path ?? path;
  const candidateAt = (index: number): ThumbCandidate => {
    const entry = entries[index]!;
    return { key: `${dir}/${entry.name}\u0000${entry.modified ?? ""}\u0000${entry.size}`, path: joinPath(dir, entry.name), size: entry.size };
  };
  const images = useMemo(() => {
    const found: number[] = [];
    entries.forEach((entry, index) => { if (isThumbEntry(entry) && (tileKind(entry) !== "video" || (!remote && !archive))) found.push(index); });
    return found;
  }, [entries, remote, archive]);
  const hasVideo = useMemo(() => images.some(index => tileKind(entries[index]!) === "video"), [images, entries]);
  const { first, last } = gridRows(rows, topRow, viewRows);
  useEffect(() => {
    if (!loader) return;
    const inRows = (from: number, to: number) => images.filter(index => index >= Math.max(0, from) * cols && index < Math.max(0, to) * cols);
    // Sichtbar zuerst, dann die Reihen darunter, dann die darüber; der Lader holt den Rest der Reihe nach nach.
    const wanted = [...inRows(topRow, topRow + viewRows), ...inRows(topRow + viewRows, topRow + viewRows * 3), ...inRows(topRow - viewRows, topRow)];
    loader.update(wanted.map(candidateAt), () => images.map(candidateAt)[Symbol.iterator]());
  }, [loader, images, cols, topRow, viewRows, entries, archive]);

  const kinds = useMemo(() => entries.map(tileKind), [entries]);
  const context = { archive, remote, allowRemote, maxMb };
  const previewOf = (index: number): ThumbState | "loading" | null => {
    if (!isThumbEntry(entries[index]!)) return null;
    const candidate = candidateAt(index);
    return previewFor(entries[index]!, context, loader?.get(candidate.key));
  };

  // Fußzeile „Miniaturen x von y“.
  const done = loader?.done ?? 0;
  useEffect(() => {
    setThumbProgress(w, images.length > 0 ? { done: Math.min(done, images.length), total: images.length, off: remote && !allowRemote } : null);
    return () => setThumbProgress(w, null);
  }, [w, done, images.length, remote, allowRemote]);

  const renderTile = (index: number, style?: CSSProperties) => {
    const entry = entries[index]!;
    return <Tile key={entry.name} w={w} index={index} entry={entry} folderSize={sizes?.get(entry.name)} kind={kinds[index]!} preview={previewOf(index)} selected={selection.selected.has(entry.name)} current={index === focusIndex} dropInto={dropFolder === entry.name} springLoading={springFolder === entry.name} language={language} style={style} />;
  };
  const renderRow = (row: number, style?: CSSProperties) => {
    const tiles = [];
    for (let index = row * cols; index < Math.min(entries.length, (row + 1) * cols); index++) tiles.push(renderTile(index));
    return <div key={`row${row}`} role="row" aria-rowindex={row + 1} className="thumb-row" style={style}>{tiles}</div>;
  };
  const renderRows = () => {
    if (entries.length === 0) return null;
    const out = [<div key={"\u0000top"} className="row-spacer" aria-hidden="true" style={{ height: THUMB_PAD + first * stride }} />];
    for (let row = first; row < last; row++) out.push(renderRow(row));
    out.push(<div key={"\u0000bottom"} className="row-spacer" aria-hidden="true" style={{ height: THUMB_PAD + (rows - last) * stride }} />);
    // Die Fokus-Kachel bleibt im DOM (aria-activedescendant), auch wenn ihre Reihe außerhalb liegt.
    const focusRow = Math.floor(focusIndex / cols);
    if (focusRow < first || focusRow >= last) out.push(<div key="focus" role="row" aria-rowindex={focusRow + 1} className="thumb-row" style={{ position: "absolute", top: THUMB_PAD + focusRow * stride, left: 0, right: 0 }}>{renderTile(focusIndex, { gridColumn: (focusIndex % cols) + 1 })}</div>);
    return out;
  };

  const realCount = entries.filter(e => e.name !== "..").length;
  const message = listing.error ? null : listing.loading || (listing.path === null && entries.length === 0) ? tr("pane.loading") : realCount === 0 ? (filter !== "" ? tr("pane.noMatches") : tr("pane.empty")) : null;
  const showNote = remote && remoteMode === "ask" && !allowRemote && images.length > 0;
  const label = `${tr("pane.listLabel")} – ${tr(w === 0 ? "pane.left" : "pane.right")} (${tr("thumb.listLabel")})`;

  return (
    <div className="thumbs-pane">
      {hasVideo && <MissingHelper key={JSON.stringify([path, view.reload])} program="ffmpeg" verify />}
      {showNote ? <RemoteNote onLoad={() => setLoadedRemote(path)} onAlways={() => void controller.openSettings("dateiliste")} /> : null}
      <div
        ref={ref}
        className="list thumbs"
        role="grid"
        tabIndex={0}
        aria-label={label}
        aria-multiselectable="true"
        aria-rowcount={rows}
        aria-colcount={cols}
        aria-activedescendant={entries.length > 0 ? tileId(w, focusIndex) : undefined}
        style={{ "--tc": cols, "--th": `${metrics.preview}px`, "--thumb-gap": `${THUMB_GAP}px`, "--thumb-pad": `${THUMB_PAD}px`, "--stride": `${stride}px` } as CSSProperties}
        onFocus={() => controller.setActive(w)}
        onScroll={syncScroll}
        {...rightButton}
        onKeyDown={event => { if (NAV_KEYS.has(event.key)) setTimeout(() => revealRef.current(), 0); }}
        onContextMenu={event => {
          event.preventDefault();
          controller.openContextMenu(w, null, event.clientX, event.clientY);
        }}
      >
        <ListBody w={w}>
          {renderRows()}
          {listing.error ? (
            <div className="pane-msg error" role="alert">
              {listing.error}
              {isArchivePath(listing.path ?? "") ? <button type="button" className="tb small" onMouseDown={event => event.preventDefault()} onClick={() => void controller.goUp(w)}>{tr("archive.leave")}</button> : null}
            </div>
          ) : message ? <div className="pane-msg">{message}</div> : null}
        </ListBody>
      </div>
    </div>
  );
}
