import type { AppState } from "../app/state";
import type { TranslationKey } from "../i18n";
import { isArchivePath, isTrashPath, parseRemotePath } from "./paths";
import { inside } from "./places";

type Places = Pick<AppState, "places">;
const driveOf = (s: Places, path: string) => s.places?.drives.filter(d => inside(path, d.path)).sort((a, b) => b.path.length - a.path.length)[0];
/** Archive or trash: nothing can be created, renamed or deleted there. Shared by controller and command catalog. */
export const lockedFolder = (path: string): boolean => isArchivePath(path) || isTrashPath(path);
export const readOnlyPlace = (s: Places, path: string): boolean => isTrashPath(path) || driveOf(s, path)?.readOnly === true;
export function unmountedPlace(s: Places, path: string): boolean {
  if (parseRemotePath(path) || isArchivePath(path)) return false;
  const drive = driveOf(s, path);
  return drive?.mounted === false && !drive.fstab?.automount;
}
/** Why a transfer to this destination is refused; null when it can be opened. */
export function transferBlock(s: Places, kind: "copy" | "move", source: string, destination: string): TranslationKey | null {
  if (isArchivePath(destination) || readOnlyPlace(s, destination) || (kind === "move" && lockedFolder(source))) return "error.readOnly";
  return unmountedPlace(s, destination) ? "sidebar.dropMount" : null;
}
