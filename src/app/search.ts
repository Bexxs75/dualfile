// Dateisuche: ein Lauf des Kerns von Start bis Freigabe. Der Kern hält höchstens vier Ergebnisse;
// deshalb werden alle Seiten sofort geladen und der Platz in jedem Fall wieder freigegeben.
import { CoreError, type DualfileApi } from "../ipc/api";
import { MAX_SEARCH_PAGE, type JobStatus, type SearchHit, type SearchOptions, type SearchSummary } from "../ipc/types";
import type { TranslationKey } from "../i18n";
import { isTrashPath, parseRemotePath } from "../state/paths";

export interface SearchResult {
  hits: SearchHit[];
  /** `null`: schon vor dem Start abgebrochen, der Kern hat kein Ergebnis angelegt. */
  summary: SearchSummary | null;
}
export interface SearchRun {
  result: Promise<SearchResult>;
  /** Bricht ab; `result` liefert dann, was bis dahin gefunden wurde. */
  cancel: () => void;
}

/** Warum an diesem Ort nicht gesucht werden kann; `null`, wenn es geht. */
export function searchBlock(path: string): TranslationKey | null {
  return isTrashPath(path) ? "search.noTrash" : parseRemotePath(path) ? "search.noServer" : null;
}

/** Hinweis zu einem unvollständigen Ergebnis. */
export function searchNote(summary: SearchSummary | null): TranslationKey | null {
  if (!summary) return "search.stop.cancelled";
  if (!summary.incomplete) return null;
  return summary.stopped ? `search.stop.${summary.stopped}` : "search.stop.some";
}

export interface SearchDeps {
  api: DualfileApi;
  waitForJob: (id: number) => Promise<JobStatus | null>;
}

export function createSearchFeature({ api, waitForJob }: SearchDeps) {
  function runSearch(root: string, options: SearchOptions): SearchRun {
    let job: number | null = null;
    let cancelled = false;
    // Ein schon beendeter Auftrag lässt sich nicht mehr abbrechen; sein Ergebnis kommt dann ganz.
    const stop = (id: number): void => void api.cancelJob(id).catch(() => {});
    const run = async (): Promise<SearchResult> => {
      const id = job = await api.searchStart(root, { ...options, firstMatchOnly: true });
      if (cancelled) stop(id);
      const status = await waitForJob(id);
      if (status?.state === "failed") throw new Error(status.failed[0]?.message ?? status.name);
      const hits: SearchHit[] = [];
      try {
        for (;;) {
          const page = await api.searchPage(id, hits.length, MAX_SEARCH_PAGE);
          hits.push(...page.hits);
          if (page.hits.length === 0 || hits.length >= page.total) return { hits, summary: page.summary };
        }
      } catch (error) {
        if (cancelled && error instanceof CoreError && error.kind === "notFound") return { hits, summary: null };
        throw error;
      } finally {
        await api.searchClose(id).catch(() => {});
      }
    };
    return { result: run(), cancel: () => { if (cancelled) return; cancelled = true; if (job !== null) stop(job); } };
  }

  return { runSearch };
}
