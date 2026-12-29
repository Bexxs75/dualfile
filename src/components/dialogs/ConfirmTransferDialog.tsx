import { useState, type FormEvent } from "react";
import { useController, useLanguage, useT } from "../../app/context";
import type { OperationPlan } from "../../state/operations";
import { formatBytes } from "../../i18n";
import { isArchivePath, parentPath } from "../../state/paths";
import { withDestination } from "../../state/operations";
import { useNameCheck } from "../../state/useNameCheck";
import { nameIssueKey } from "../../state/names";
import { Modal } from "../Modal";

/** F5/F6: Quelle, Ziel (vorbelegt mit dem anderen Fenster, änderbar), Anzahl und Größe; Standardknopf bestätigt. */
export function ConfirmTransferDialog({ plan, checking }: { plan: OperationPlan; checking?: boolean }) {
  const controller = useController();
  const tr = useT();
  const language = useLanguage();
  const [destination, setDestination] = useState(plan.destination);
  const [subfolder, setSubfolder] = useState(plan.archiveName ?? "");
  // Leer lassen: beim Entpacken eines ganzen Archivs gilt der Archivname, sonst direkt in den Zielordner.
  const folderName = subfolder === "" ? plan.archiveName ?? "" : subfolder;
  const { profile, issues, pending } = useNameCheck(destination, plan.extract && folderName !== "" ? [folderName] : []);
  const issue = issues?.[0];
  const sourceFolder = plan.search?.root ?? parentPath(plan.sources[0] ?? "/");
  const current = withDestination(plan, destination);
  // Ins Archiv zu schreiben geht nie (der Kern lehnt es ebenfalls ab).
  const intoArchive = isArchivePath(destination);
  const copy = plan.kind === "copy";
  // Kopieren in den eigenen Ordner legt eine Kopie mit freiem Namen an (#46); Verschieben dorthin ist sinnlos.
  const duplicates = copy && !plan.search && !plan.extract && current?.sameFolder === true;
  const blocked = checking || current === null || (current.sameFolder && !plan.search && !duplicates) || intoArchive || pending || Boolean(issue);
  const preview = plan.search ? plan.sources : plan.sources.slice(0, 100);

  function submit(event: FormEvent): void {
    event.preventDefault();
    if (!blocked) void controller.confirmTransfer(plan, destination, plan.extract ? folderName : "");
  }

  return (
    <Modal
      title={tr(plan.extract ? "dialog.extract.title" : copy ? "dialog.copy.title" : "dialog.move.title")}
      onClose={() => controller.closeDialog()}
      footer={
        <>
          <button type="button" className="tb" onClick={() => controller.closeDialog()}>
            {tr("action.cancel")}
          </button>
          <button type="submit" form="transfer-form" className="tb primary" disabled={blocked}>
            {tr(plan.extract ? "dialog.transfer.extractConfirm" : copy ? "dialog.transfer.copyConfirm" : "dialog.transfer.moveConfirm")}
          </button>
        </>
      }
    >
      <form id="transfer-form" onSubmit={submit} className="form">
        {/* Mit zwei Textfeldern löst Enter nur aus, wenn das Formular selbst einen Absenden-Knopf hat. */}
        <button type="submit" hidden tabIndex={-1} aria-hidden="true" disabled={blocked} />
        <p>{tr("dialog.transfer.summary", { count: plan.count, source: sourceFolder })}</p>
        <ul className="names">
          {preview.map((path) => (
            <li key={path}>{path}</li>
          ))}
          {plan.count > preview.length ? <li>{tr("dialog.delete.more", { count: plan.count - preview.length })}</li> : null}
        </ul>
        <p className="muted">
          {plan.bytesIncomplete
            ? tr("ui.dialog.transfer.sizeIncomplete", { size: formatBytes(plan.bytes, language) })
            : tr("dialog.transfer.size", { size: formatBytes(plan.bytes, language) })}
        </p>
        <label className="fld">
          <span>{tr("dialog.transfer.destination")}</span>
          <input readOnly={checking} data-autofocus onFocus={event => event.currentTarget.select()} value={destination} onChange={(event) => setDestination(event.target.value)} spellCheck={false} />
        </label>
        {plan.extract ? (
          <>
            <label className="fld">
              <span>{tr("dialog.extract.subfolder")}</span>
              <input placeholder={plan.archiveName} value={subfolder} onChange={(event) => setSubfolder(event.target.value)} spellCheck={false} aria-invalid={Boolean(issue)} aria-describedby={issue ? "extract-subfolder-error" : "extract-subfolder-hint"} />
            </label>
            {issue ? <p id="extract-subfolder-error" className="field-error" role="alert">{tr(nameIssueKey(issue))}</p> :
              <p id="extract-subfolder-hint" className="muted">{tr(profile === "compatible" && !pending ? "dialog.name.compatible" : "dialog.extract.subfolderHint")}</p>}
          </>
        ) : null}
        {checking && <p role="status">{tr("plan.conflict.pending")}</p>}
        {intoArchive ? (
          <p className="field-error" role="alert">
            {tr("error.readOnly")}
          </p>
        ) : null}
        {duplicates ? (
          <p className="muted">{tr("ui.dialog.transfer.duplicateHint")}</p>
        ) : current?.sameFolder && !plan.search ? (
          <p className="field-error" role="alert">
            {tr("ui.dialog.transfer.sameFolder")}
          </p>
        ) : null}
      </form>
    </Modal>
  );
}
