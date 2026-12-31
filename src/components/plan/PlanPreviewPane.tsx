import { useEffect, useMemo, useRef, useState } from "react";
import { useAppState, useController, useLanguage, useT } from "../../app/context";
import { ThumbLoader } from "../../app/thumbLoader";
import { formatBytes, formatDate } from "../../i18n";
import { extension, groupsByExtension } from "../../state/fileGroup";
import { baseName, displayPath, isArchivePath, isTrashPath, parentPath, parseRemotePath } from "../../state/paths";
import type { PlanRow } from "../../state/planReview";
import { THUMB_EXTENSIONS, VIDEO_PREVIEWS, type ThumbState } from "../../state/thumbs";

const local = (path: string) => path.startsWith("/") && !parseRemotePath(path) && !isArchivePath(path) && !isTrashPath(path);
const supported = (path: string) => THUMB_EXTENSIONS.has(extension(path)) || VIDEO_PREVIEWS.has(extension(path));

export function PlanPreviewPane({ row }: { row: PlanRow | undefined }) {
  const tr = useT();
  const language = useLanguage();
  const connections = useAppState(state => state.remoteConnections);
  const shown = (path: string | undefined) => path === undefined ? "" : displayPath(path, connections);
  const { api } = useController();
  const maxMb = useAppState(state => state.settings.thumbMaxFileMb ?? 256);
  const { action, sourcePath, targetPath, size, modified, targetSize, targetModified } = row ?? {};
  const items = useMemo(() => {
    const source = sourcePath ? [{ path: sourcePath, side: "source" as const, size, modified }] : [];
    if (!targetPath || (source.length && action !== "replace")) return source;
    return [...source, { path: targetPath, side: "target" as const,
      size: action === "replace" ? targetSize : size, modified: action === "replace" ? targetModified : modified }];
  }, [action, sourcePath, targetPath, size, modified, targetSize, targetModified]);
  const serial = useRef(Promise.resolve());
  const [results, setResults] = useState<{ items: typeof items; values: Map<string, ThumbState> }>();

  useEffect(() => {
    const candidates = items.filter(item => row?.previewAllowed !== false && row?.kind === "file" && local(item.path) && supported(item.path))
      .map(item => ({ key: item.side, path: item.path, size: item.size ?? 0 }));
    if (!candidates.length) return;
    let closed = false;
    const loader = new ThumbLoader({
      thumbnailGet: (batch, path) => {
        const request = serial.current.then(() => closed ? { status: "cancelled" as const } : api.thumbnailGet(batch, path, false));
        serial.current = request.then(() => {}, () => {});
        return request;
      },
      thumbnailCancelBatch: batch => api.thumbnailCancelBatch(batch),
    }, { remote: false, allowRemote: false, maxMb, concurrency: 1, sharedLocation: false });
    const unsubscribe = loader.subscribe(() => {
      const values = new Map<string, ThumbState>();
      for (const candidate of candidates) {
        const result = loader.get(candidate.key);
        if (result) values.set(candidate.key, result);
      }
      setResults({ items, values });
    });
    const timer = setTimeout(() => loader.update(candidates), 150);
    return () => {
      closed = true;
      clearTimeout(timer);
      unsubscribe();
      loader.dispose();
    };
  }, [api, items, maxMb, row?.kind, row?.previewAllowed]);

  return (
    <aside className="plan-preview" aria-label={tr("plan.preview.title")}>
      <strong>{tr("plan.preview.title")}</strong>
      {row?.note ? <p>{row.note}</p> : null}
      {(row?.action === "rename" || row?.action === "move") && row.target ? <p>{shown(row.source)} → {shown(row.target)}</p> : null}
      {items.map(item => {
        const result = results?.items === items ? results.values.get(item.side) : undefined;
        const status = row?.previewAllowed === false || !local(item.path) ? "remote_off" : !supported(item.path) || row?.kind !== "file" ? "unsupported" : result?.kind ?? "loading";
        const group = row?.kind === "dir" ? "folder" : groupsByExtension.get(extension(item.path));
        return (
          <section key={item.side}>
            <p><strong>{tr(`plan.preview.${item.side}`)}</strong> {baseName(item.path)}</p>
            <p>{shown(parentPath(item.path))}</p>
            <p>{[item.size === undefined ? tr("plan.preview.unknown") : formatBytes(item.size, language),
              item.modified == null ? tr("plan.preview.unknown") : formatDate(item.modified, language),
              tr(`plan.type.${group === "other" || !group ? "file" : group}`)].join(" · ")}</p>
            {result?.kind === "ok" ? <img src={result.url} alt="" /> : <p className="muted">{tr(`plan.preview.${status === "ok" ? "loading" : status}`)}</p>}
          </section>
        );
      })}
    </aside>
  );
}
