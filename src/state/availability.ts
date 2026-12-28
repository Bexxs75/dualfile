import type { AppState } from "../app/state";
import type { Drive } from "../ipc/types";
import type { TranslationKey } from "../i18n";
import { isArchivePath, isSearchPath, isTrashPath, parseRemotePath } from "./paths";
import { inside } from "./places";

type Places = Pick<AppState, "places">;
export function driveOf(s: Places, path: string) {
  const { drives, mountAliases } = s.places ?? {};
  const alias = Object.entries(mountAliases ?? {}).filter(([root]) => inside(path, root))
    .sort(([a], [b]) => b.length - a.length)[0];
  const resolved = alias ? alias[1].replace(/\/$/, "") + path.slice(alias[0].replace(/\/$/, "").length) || "/" : path;
  // Mounted rows use mountinfo paths. Unmounted rows keep their literal fstab action path.
  const point = (drive: Drive) => mountAliases?.[drive.path] ?? drive.path;
  return drives?.filter(d => inside(resolved, point(d))).sort((a, b) => point(b).length - point(a).length)[0];
}
/** Archive, trash or search result: nothing can be created, renamed or deleted there. Shared by controller and command catalog. */
export const lockedFolder = (path: string): boolean => isArchivePath(path) || isTrashPath(path) || isSearchPath(path);
export function readOnlyPlace(s: Places, path: string): boolean {
  const drive = driveOf(s, path);
  return isTrashPath(path) || isSearchPath(path) || (drive?.readOnly === true && (drive.path !== "/" || path === "/"));
}
export function unmountedPlace(s: Places, path: string): boolean {
  if (parseRemotePath(path) || isArchivePath(path)) return false;
  const drive = driveOf(s, path);
  return drive?.mounted === false && !drive.fstab?.automount;
}
/**
 * Why nothing can be created, renamed or deleted in this folder. A read-only "/" does not count: system mounts are
 * missing from the drive list, so on immutable systems a writable folder below "/" would look read-only.
 */
export function writeBlock(s: Places, path: string): TranslationKey | null {
  if (isSearchPath(path)) return "search.reasonReadonly";
  if (lockedFolder(path) || (driveOf(s, path)?.path !== "/" && readOnlyPlace(s, path))) return "error.readOnly";
  return unmountedPlace(s, path) ? "sidebar.dropMount" : null;
}
/** An archive, the trash and a search result are never a destination. */
export const readOnlyTarget = (s: Places, path: string): TranslationKey | null =>
  isSearchPath(path) ? "search.noTarget" : isArchivePath(path) || readOnlyPlace(s, path) ? "error.readOnly" : null;
/** Why a transfer to this destination is refused; null when it can be opened. */
export function transferBlock(s: Places, kind: "copy" | "move", source: string, destination: string): TranslationKey | null {
  if (kind === "move" && isSearchPath(source)) return "search.reasonReadonly";
  const target = readOnlyTarget(s, destination);
  if (target) return target;
  return unmountedPlace(s, destination) ? "sidebar.dropMount" : kind === "move" ? writeBlock(s, source) : null;
}
