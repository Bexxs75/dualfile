import { useState, type FormEvent } from "react";
import { useController, useT } from "../../app/context";
import type { PackFormat } from "../../ipc/types";
import { PACK_FORMATS } from "../../ipc/types";
import { useNameCheck } from "../../state/useNameCheck";
import { nameError, nameIssueKey } from "../../state/names";
import { PACK_EXTENSIONS, withPackExtension } from "../../state/pack";
import { displayPath } from "../../state/paths";
import { Modal } from "../Modal";

const FORMAT_LABEL: Record<PackFormat, string> = { zip: "ZIP", tarGz: "TAR.GZ", tarBz2: "TAR.BZ2", tarXz: "TAR.XZ", sevenZ: "7Z" };

interface PackDialogProps {
  sourceNames: readonly string[];
  destination: string;
  existing: readonly string[];
  suggestion: string;
}

/**
 * Strg+Umschalt+P: Format, Name (Vorschlag aus dem ersten Namen plus Endung) und Ziel (Ordner des
 * Gegenfensters, fest). Ein vorhandener Name wird nie überschrieben: der Fehler steht am Feld, der Name ist änderbar.
 * Fortschritt und Abbruch zeigt danach das Auftragspanel.
 */
export function PackDialog({ sourceNames, destination, existing, suggestion }: PackDialogProps) {
  const controller = useController();
  const tr = useT();
  const [format, setFormat] = useState<PackFormat>("zip");
  const [name, setName] = useState(withPackExtension(suggestion, "zip"));
  const [serverError, setServerError] = useState<string | null>(null);
  const { profile, issues, pending } = useNameCheck(destination, [name]);
  const issue = issues?.[0];
  const check = issue ? nameIssueKey(issue) : nameError(name, existing);
  const blocked = pending || name === "" || check !== null;
  const shown = check ? tr(check) : serverError;
  const showCompatible = !shown && profile === "compatible" && !blocked;
  const preview = sourceNames.slice(0, 5);

  function changeFormat(next: PackFormat): void {
    setFormat(next);
    // Die Endung folgt dem Format; ein selbst getippter Name bleibt ansonsten unangetastet.
    setName((current) => withPackExtension(current, next));
    setServerError(null);
  }

  async function onSubmit(event: FormEvent): Promise<void> {
    event.preventDefault();
    if (blocked) return;
    setServerError(await controller.submitPack(format, name));
  }

  return (
    <Modal
      title={tr("dialog.pack.title")}
      onClose={() => controller.closeDialog()}
      footer={
        <>
          <button type="button" className="tb" onClick={() => controller.closeDialog()}>
            {tr("action.cancel")}
          </button>
          <button type="submit" form="pack-form" className="tb primary" disabled={blocked}>
            {tr("dialog.pack.confirm")}
          </button>
        </>
      }
    >
      <form id="pack-form" className="form" onSubmit={(event) => void onSubmit(event)}>
        <p>{tr("dialog.pack.summary", { count: sourceNames.length })}</p>
        <ul className="names">
          {preview.map((entry) => (
            <li key={entry}>{entry}</li>
          ))}
          {sourceNames.length > preview.length ? <li>{tr("dialog.delete.more", { count: sourceNames.length - preview.length })}</li> : null}
        </ul>
        <label className="fld">
          <span>{tr("dialog.pack.format")}</span>
          <select value={format} onChange={(event) => changeFormat(event.target.value as PackFormat)}>
            {PACK_FORMATS.map((entry) => (
              <option key={entry} value={entry}>
                {FORMAT_LABEL[entry]} ({PACK_EXTENSIONS[entry]})
              </option>
            ))}
          </select>
        </label>
        <label className="fld">
          <span>{tr("dialog.pack.name")}</span>
          <input
            data-autofocus
            value={name}
            spellCheck={false}
            aria-invalid={shown !== null}
            aria-describedby={shown ? "pack-error" : showCompatible ? "pack-compatible" : undefined}
            onChange={(event) => {
              setName(event.target.value);
              setServerError(null);
            }}
          />
        </label>
        {shown ? (
          <p id="pack-error" className="field-error" role="alert">
            {shown}
          </p>
        ) : showCompatible ? <p id="pack-compatible" className="muted">{tr("dialog.name.compatible")}</p> : null}
        <p className="muted">{tr("dialog.pack.destination", { path: displayPath(destination) })}</p>
      </form>
    </Modal>
  );
}
