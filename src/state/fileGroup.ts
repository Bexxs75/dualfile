import type { Entry } from "../ipc/types";

export const FILE_GROUPS = ["folder", "image", "audio", "video", "document", "archive", "code", "other"] as const;
export type FileGroup = typeof FILE_GROUPS[number];
export const GROUP_EXTENSIONS = {
  image: "jpg jpeg png gif webp svg heic heif avif bmp tif tiff ico raw cr2 cr3 nef arw dng orf rw2",
  audio: "mp3 flac ogg opus wav aac m4a wma aiff",
  video: "mp4 mkv webm mov avi m4v mpeg mpg wmv",
  document: "pdf doc docx odt txt md xls xlsx ods ppt pptx odp rtf csv epub",
  archive: "zip 7z tar gz bz2 xz rar zst tgz",
  code: "rs ts tsx js jsx py c h cpp hpp cs go java rb php json toml yaml yml html htm css scss sh bash sql xml vue svelte",
} as const;
export function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}
const groupsByExtension = new Map(Object.entries(GROUP_EXTENSIONS).flatMap(([group, list]) => list.split(" ").map(ext => [ext, group as FileGroup] as const)));
// Backends without target-kind metadata fall back to the link's extension.
export function fileGroup(entry: Entry): FileGroup {
  if (entry.kind === "dir" || (entry.kind === "symlink" && entry.targetKind === "dir")) return "folder";
  return groupsByExtension.get(extension(entry.name)) ?? "other";
}
