import { useEffect, useRef, useState } from "react";
import { useLanguage, useRuntime, useT } from "../../app/context";
import { CoreError } from "../../ipc/api";
import { entryLabel, extension, groupsByExtension } from "../../state/fileGroup";
import type { Entry, FileKindId } from "../../ipc/types";
import { createTranslator, formatBytes, formatDate } from "../../i18n";
import { fileType } from "../../state/sort";
import { Modal } from "../Modal";
import { selectText } from "./selectText";

let nextRequest = 0;

export function PropertiesDialog({ entry, path, multiple }: { entry: Entry; path: string; multiple?: boolean }) {
  const { controller, api } = useRuntime();
  const name = entryLabel(entry);
  const canCheck = !multiple && (entry.kind === "file" ||
    (entry.kind === "symlink" && !entry.brokenLink && entry.targetKind === "file"));
  const byExtension = groupsByExtension.get(extension(name));
  const pending = useRef<{ request: number; timer: number } | null>(null);
  const [result, setResult] = useState<string>();
  const cancel = () => {
    if (!pending.current) return;
    const { request, timer } = pending.current;
    pending.current = null;
    window.clearTimeout(timer);
    void api.cancelFileContent(request).catch(() => {});
  };
  useEffect(() => cancel, [api]);
  const details = useRef<HTMLDListElement>(null);
  const tr = useT();
  const language = useLanguage();
  const label = (id: FileKindId) => tr(id === "other" ? "filters.group.otherFiles" : `filters.group.${id}`);
  async function check() {
    if (pending.current !== null) {
      cancel();
      setResult(undefined);
      return;
    }
    const request = ++nextRequest;
    // Also cover an IPC call that never completes, beyond the backend's five-second limit.
    const timer = window.setTimeout(() => {
      if (pending.current?.request !== request) return;
      cancel();
      setResult(tr("dialog.properties.timeout"));
    }, 6000);
    pending.current = { request, timer };
    setResult(tr("dialog.properties.checking"));
    try {
      const detected = await api.checkFileContent(path, request);
      if (pending.current?.request !== request) return;
      const mismatch = detected && byExtension && detected !== byExtension;
      setResult(detected ? label(detected) + (mismatch ? " — " + tr("dialog.properties.mismatch") : "")
        : tr("dialog.properties.unknown"));
    } catch (error) {
      if (pending.current?.request !== request) return;
      const code = error instanceof CoreError ? error.kind : "";
      setResult(code === "timeout" ? tr("dialog.properties.timeout")
        : code === "permission" || code === "disconnected" ? controller.describeError(error, { path })
        : tr("dialog.properties.failed"));
    } finally {
      window.clearTimeout(timer);
      if (pending.current?.request === request) pending.current = null;
    }
  }
  const kind =
    entry.kind === "dir"
      ? tr("type.folder")
      : entry.kind === "symlink"
        ? tr(entry.brokenLink ? "type.brokenLink" : "type.link")
        : fileType(name) === ""
          ? tr("type.file")
          : createTranslator(language)("type.fileWithExtension", { extension: fileType(name).toUpperCase() });
  return (
    <Modal
      title={tr("dialog.properties.title")}
      onKeyDown={event => selectText(event, details.current)}
      onClose={() => controller.closeDialog()}
      footer={
        <>
          {canCheck && <button type="button" className="tb" onClick={check}>
            {tr(pending.current === null ? "dialog.properties.check" : "action.cancel")}
          </button>}
          <button type="button" className="tb primary" data-autofocus onClick={() => controller.closeDialog()}>
            {tr("action.close")}
          </button>
        </>
      }
    >
      <dl className="props" tabIndex={-1} ref={details}>
        <dt>{tr("dialog.properties.name")}</dt>
        <dd>{name}</dd>
        <dt>{tr("dialog.properties.kind")}</dt>
        <dd>{kind}</dd>
        {(entry.kind === "file" || canCheck) && <>
          <dt>{tr("dialog.properties.extension")}</dt>
          <dd>{byExtension ? label(byExtension) : tr("dialog.properties.unknown")}</dd>
        </>}
        {canCheck && result && <>
          <dt>{tr("dialog.properties.content")}</dt>
          <dd role="status">{result}</dd>
        </>}
        <dt>{tr("dialog.properties.path")}</dt>
        <dd>
          <code>{path}</code>
        </dd>
        {entry.kind === "file" ? (
          <>
            <dt>{tr("dialog.properties.size")}</dt>
            <dd>{formatBytes(entry.size, language)}</dd>
          </>
        ) : null}
        <dt>{tr("dialog.properties.modified")}</dt>
        <dd>{formatDate(entry.modified, language)}</dd>
        {entry.mode !== null ? (
          <>
            <dt>{tr("dialog.properties.permissions")}</dt>
            <dd>
              <code>{(entry.mode & 0o7777).toString(8).padStart(3, "0")}</code>
            </dd>
          </>
        ) : null}
        {entry.linkTarget ? (
          <>
            <dt>{tr("dialog.properties.linkTarget")}</dt>
            <dd>
              <code>{entry.linkTarget}</code>
            </dd>
          </>
        ) : null}
      </dl>
    </Modal>
  );
}
