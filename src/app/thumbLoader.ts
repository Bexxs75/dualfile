// Lädt Miniaturen für eine Ordneransicht (#43): sichtbare Kacheln zuerst, dann der Rest in
// Reihenfolge; wenige Anfragen gleichzeitig; Wechsel des sichtbaren Bereichs, Ordnerwechsel und
// Moduswechsel brechen den Stapel ab (`thumbnailCancelBatch`). Die Bilder liegen als Blob-URL vor
// und werden beim Verdrängen und Beenden freigegeben.
import type { DualfileApi } from "../ipc/api";
import { fileType } from "../state/sort";
import { VIDEO_PREVIEWS, MB, REMOTE_MAX_BYTES, REMOTE_MAX_FILES, THUMB_CONCURRENCY, THUMB_PREFETCH_LIMIT, THUMB_URL_LIMIT, type ThumbState } from "../state/thumbs";

/** Fortlaufende Stapelnummern; jede Ordneransicht und jeder Neustart bekommt eine neue. */
let nextBatch = Date.now() * 1000;
export const newBatchId = (): number => nextBatch++;

export interface ThumbCandidate {
  /** Schlüssel der Vorschau: Pfad samt Änderungszeit und Größe, damit eine geänderte Datei neu geladen wird. */
  key: string;
  path: string;
  size: number;
}

export interface ThumbLoaderOptions {
  /** Der Ordner liegt auf einem Fernziel. */
  remote: boolean;
  /** Der Nutzer erlaubt Vorschauen auf diesem Fernziel (Fragen/Immer); lokal ohne Bedeutung. */
  allowRemote: boolean;
  /** Größtes Bild, das gelesen wird (MB). */
  maxMb: number;
  concurrency?: number;
  sharedLocation?: boolean;
  onNetworkLocation?: () => void;
}

function toUrl(bytes: number[], mime: string): string {
  const data = Uint8Array.from(bytes);
  if (typeof URL !== "undefined" && typeof URL.createObjectURL === "function") return URL.createObjectURL(new Blob([data], { type: mime }));
  let binary = "";
  for (const b of data) binary += String.fromCharCode(b);
  return `data:${mime};base64,${btoa(binary)}`;
}
const release = (state: ThumbState): void => {
  if (state.kind === "ok" && state.url.startsWith("blob:") && typeof URL.revokeObjectURL === "function") URL.revokeObjectURL(state.url);
};

export class ThumbLoader {
  private batch = newBatchId();
  /** Ergebnisse nach Schlüssel; die Einfügereihenfolge dient als „zuletzt benutzt“. */
  private results = new Map<string, ThumbState>();
  private finished = new Set<string>();
  private retried = new Set<string>();
  private inflight = new Map<string, { batch: number; candidate: ThumbCandidate }>();
  private queue: ThumbCandidate[] = [];
  private rest: Iterator<ThumbCandidate> | null = null;
  private wanted = new Set<string>();
  private remoteRequested = new Set<string>();
  private urls = 0;
  private disposed = false;
  private listeners = new Set<() => void>();
  private notifying = false;
  private networkDetected = false;

  constructor(private readonly api: Pick<DualfileApi, "thumbnailGet" | "thumbnailCancelBatch">, private readonly options: ThumbLoaderOptions) {}

  get batchId(): number { return this.batch; }
  get done(): number { return this.finished.size; }
  get(key: string): ThumbState | undefined { return this.results.get(key); }
  subscribe(listener: () => void): () => void { this.listeners.add(listener); return () => { this.listeners.delete(listener); }; }

  /**
   * Meldet, was jetzt gebraucht wird: `window` zuerst (sichtbar, in Anzeigereihenfolge), danach liefert
   * `rest` die übrigen Kandidaten, solange noch Platz im Speicher ist.
   */
  update(window: readonly ThumbCandidate[], rest?: () => Iterator<ThumbCandidate>): void {
    if (this.disposed) return;
    this.wanted = new Set(window.map(c => c.key));
    // Etwas Laufendes wird nicht mehr gebraucht: der Stapel wird abgebrochen, Gewünschtes kommt neu in die Warteschlange.
    const stale = [...this.inflight.values()].some(item => !this.wanted.has(item.candidate.key));
    const carried = stale ? [...this.inflight.values()].map(item => item.candidate).filter(c => this.wanted.has(c.key)) : [];
    if (stale) this.restart();
    this.queue = [...carried, ...window.filter(c => !this.inflight.has(c.key))];
    this.rest = rest ? rest() : null;
    this.pump();
  }

  private restart(): void {
    const old = this.batch;
    this.batch = newBatchId();
    this.inflight.clear();
    void this.api.thumbnailCancelBatch(old).catch(() => {});
  }

  /** Entscheidet ohne Anfrage: zu groß, Fernziel aus oder Stapelgrenze erreicht. true = erledigt. */
  private settle(c: ThumbCandidate): boolean {
    const { allowRemote, maxMb } = this.options;
    const remote = this.options.remote || this.networkDetected;
    if (remote && !allowRemote) return this.put(c.key, { kind: "remote_off" }, false);
    if (!VIDEO_PREVIEWS.has(fileType(c.path)) && c.size > maxMb * MB) return this.put(c.key, { kind: "too_large", mb: maxMb }, true);
    if (remote) {
      if (c.size > REMOTE_MAX_BYTES) return this.put(c.key, { kind: "too_large", mb: 5 }, true);
      if (!this.remoteRequested.has(c.key)) {
        if (this.remoteRequested.size >= REMOTE_MAX_FILES) return this.put(c.key, { kind: "remote_off" }, false);
        this.remoteRequested.add(c.key);
      }
    }
    return false;
  }

  private put(key: string, state: ThumbState, final: boolean): true {
    const previous = this.results.get(key);
    if (previous) { release(previous); if (previous.kind === "ok") this.urls--; this.results.delete(key); }
    this.results.set(key, state);
    if (state.kind === "ok") this.urls++;
    if (final) this.finished.add(key);
    this.evict();
    this.notify();
    return true;
  }

  private evict(): void {
    if (this.urls <= THUMB_URL_LIMIT) return;
    for (const [key, state] of this.results) {
      if (this.urls <= THUMB_URL_LIMIT) break;
      if (state.kind !== "ok" || this.wanted.has(key)) continue;
      release(state);
      this.results.delete(key);
      this.urls--;
    }
  }

  private next(): ThumbCandidate | null {
    const open = (c: ThumbCandidate) => !this.results.has(c.key) && !this.inflight.has(c.key);
    while (this.queue.length) {
      const c = this.queue.shift()!;
      if (open(c) && !this.settle(c)) return c;
    }
    while (this.rest && this.urls < THUMB_PREFETCH_LIMIT) {
      const step = this.rest.next();
      if (step.done) { this.rest = null; break; }
      if (open(step.value) && !this.settle(step.value)) return step.value;
    }
    return null;
  }

  private pump(): void {
    while (!this.disposed && !this.networkDetected && this.inflight.size < (this.options.concurrency ?? THUMB_CONCURRENCY)) {
      const c = this.next();
      if (!c) return;
      const batch = this.batch;
      this.inflight.set(c.key, { batch, candidate: c });
      this.api.thumbnailGet(batch, c.path, this.options.remote && this.options.allowRemote).then(
        result => this.arrived(c, batch, result),
        () => this.arrived(c, batch, { status: "unreadable" }),
      );
    }
  }

  private arrived(c: ThumbCandidate, batch: number, result: Awaited<ReturnType<DualfileApi["thumbnailGet"]>>): void {
    // Antworten eines abgebrochenen oder ersetzten Stapels zählen nicht: weder Ergebnis noch Fortschritt ändern sich.
    if (this.disposed || this.inflight.get(c.key)?.batch !== batch) return;
    this.inflight.delete(c.key);
    switch (result.status) {
      case "ok":
        if (result.bytes && result.mime) this.put(c.key, { kind: "ok", url: toUrl(result.bytes, result.mime), width: result.width ?? 0, height: result.height ?? 0 }, true);
        else this.put(c.key, { kind: "unreadable" }, true);
        break;
      case "unreadable": this.put(c.key, { kind: "unreadable" }, true); break;
      case "too_large": this.put(c.key, { kind: "too_large", mb: this.options.remote ? 5 : this.options.maxMb }, true); break;
      case "unsupported": this.put(c.key, { kind: "unsupported" }, true); break;
      case "unavailable": this.put(c.key, { kind: "unavailable" }, true); break;
      case "remote_off":
        if (this.options.sharedLocation !== false && !this.options.remote && !this.networkDetected) {
          this.networkDetected = true;
          this.options.onNetworkLocation?.();
        }
        this.put(c.key, { kind: "remote_off" }, false);
        break;
      case "cancelled": {
        if (this.retried.has(c.key)) { this.put(c.key, { kind: "unreadable" }, true); break; }
        this.retried.add(c.key);
        const retry = [c, ...[...this.inflight.values()].map(item => item.candidate)];
        this.restart();
        this.queue.unshift(...retry);
        break;
      }
    }
    this.pump();
  }

  private notify(): void {
    if (this.notifying) return;
    this.notifying = true;
    queueMicrotask(() => { this.notifying = false; if (!this.disposed) this.listeners.forEach(listener => listener()); });
  }

  /** Beendet den Stapel (Ordner- oder Moduswechsel) und gibt alle Bilder frei. */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    void this.api.thumbnailCancelBatch(this.batch).catch(() => {});
    for (const state of this.results.values()) release(state);
    this.results.clear();
    this.inflight.clear();
    this.queue = [];
    this.rest = null;
    this.listeners.clear();
  }
}
