import type { DualfileApi } from "../ipc/api";
import type { Entry, FileKindsAnswer } from "../ipc/types";
import { extension, fileGroup, kindStamp, type KindOverrides } from "../state/fileGroup";
import { extensionOnlyReason } from "../state/paths";
import type { AppStore } from "./controller";
import { activeTabOf, holdsContentKinds, type WinIdx } from "./state";

export interface ContentKinds {
  path: string;
  generation: number;
  mode: "idle" | "checking" | "content" | "extensionOnly";
  reason?: FileKindsAnswer["reason"];
  checked: number;
  total: number;
  partial: boolean;
  kinds: KindOverrides;
  version: number;
}

export const emptyContentKinds = (generation = 0): ContentKinds => ({
  path: "", generation, mode: "idle", checked: 0, total: 0, partial: false, kinds: new Map(), version: 0,
});

export const SNIFF_LIMIT = 2000;
const BATCH_SIZE = 100;
const UPDATE_INTERVAL = 100;

export class KindSniffer {
  private unsubscribe: () => void;
  private disposed = false;
  private windows = [0, 1].map(() => ({
    running: false, generation: -1, lastUpdate: -Infinity,
    timer: undefined as ReturnType<typeof setTimeout> | undefined,
    pending: undefined as ContentKinds | undefined,
  }));

  constructor(private api: DualfileApi, private store: AppStore) {
    this.unsubscribe = store.subscribe(() => this.update());
    this.update();
  }

  dispose() {
    this.disposed = true;
    this.unsubscribe();
    for (const window of this.windows) clearTimeout(window.timer);
  }

  private update() {
    if (this.disposed) return;
    this.updateWindow(0);
    this.updateWindow(1);
  }

  private updateWindow(w: WinIdx) {
    const state = this.store.getState();
    const window = this.windows[w];
    const current = state.contentKinds[w];
    if (window.pending?.generation !== current.generation) window.pending = undefined;
    if (window.pending && !holdsContentKinds(state.dialog)) {
      const remaining = window.lastUpdate + UPDATE_INTERVAL - performance.now();
      if (remaining > 0) {
        window.timer ??= setTimeout(() => {
          window.timer = undefined;
          this.update();
        }, remaining);
      } else {
        const value = window.pending;
        window.pending = undefined;
        window.lastUpdate = performance.now();
        this.store.dispatch({ type: "contentKinds", w, value });
      }
    }
    const tab = activeTabOf(state, w);
    const listing = state.listings[w];
    if (window.running || window.generation === current.generation || !tab.chips?.groups?.length ||
        listing.loading || listing.error || listing.path !== tab.path) return;
    window.generation = current.generation;
    window.running = true;
    const publish = (value: ContentKinds) => {
      if (this.disposed || this.store.getState().contentKinds[w].generation !== current.generation) return;
      window.pending = value;
      this.updateWindow(w);
    };
    void this.scan(tab.path, listing.entries, current, publish,
      () => !this.disposed && this.store.getState().contentKinds[w].generation === current.generation)
      .finally(() => {
        window.running = false;
        this.update();
      });
  }

  private async scan(path: string, entries: readonly Entry[], current: ContentKinds,
    publish: (result: ContentKinds) => void, isCurrent: () => boolean) {
    const value = { ...current, path };
    const reason = extensionOnlyReason(path);
    if (reason) {
      publish({ ...value, mode: "extensionOnly", reason });
      return;
    }
    const first: Entry[] = [], rest: Entry[] = [];
    for (const entry of entries) {
      if (entry.kind !== "file") continue;
      const prioritized = fileGroup(entry) === "other" || extension(entry.name) === "ts";
      (prioritized ? first : rest).push(entry);
    }
    const total = first.length + rest.length;
    const candidates = first.concat(rest).slice(0, SNIFF_LIMIT);
    const kinds = new Map<string, { stamp: string; kind: ReturnType<typeof fileGroup> }>();
    let checked = 0, version = current.version;
    let unreadableBatch = false;
    publish({ ...value, mode: "checking", total });
    for (let offset = 0; offset < candidates.length && isCurrent(); offset += BATCH_SIZE) {
      const batch = candidates.slice(offset, offset + BATCH_SIZE);
      let answer: FileKindsAnswer;
      try {
        answer = await this.api.detectFileKinds(path, batch.map(entry => entry.name));
      } catch {
        break;
      }
      if (!isCurrent()) return;
      if (answer.mode === "extensionOnly") {
        publish({ ...value, mode: "extensionOnly", reason: answer.reason ?? "unknown" });
        return;
      }
      unreadableBatch ||= batch.every((_, i) => answer.kinds[i] === null);
      batch.forEach((entry, i) => {
        const result = answer.kinds[i];
        if (result?.source !== "content") return;
        checked++;
        kinds.set(entry.name, { stamp: kindStamp(entry), kind: result.kind });
        if (result.kind !== fileGroup(entry)) version++;
      });
      if (answer.budgetExceeded) break;
      if (offset + BATCH_SIZE < candidates.length) {
        publish({ ...value, mode: "checking", checked, total, kinds: new Map(kinds), version });
      }
    }
    if (!checked && unreadableBatch) {
      publish({ ...value, mode: "extensionOnly", reason: "unknown", total });
      return;
    }
    publish({ ...value, mode: "content", checked, total, partial: checked < total, kinds, version });
  }
}
