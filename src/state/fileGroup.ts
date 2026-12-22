import type { Entry } from "../ipc/types";

export const FILE_GROUPS = ["folder", "image", "audio", "video", "document", "archive", "code", "model3d", "font", "data", "program", "other"] as const;
export type FileGroup = typeof FILE_GROUPS[number];
export const GROUP_EXTENSIONS = {
  image: "jpg jpeg png gif webp svg heic heif avif bmp tif tiff ico raw cr2 cr3 nef arw dng orf rw2 jxl svgz crw nrw raf pef psd xcf jfif",
  video: "mp4 mkv webm mov avi m4v mpeg mpg wmv flv ogv 3gp 3g2 mts m2ts vob divx",
  audio: "mp3 flac ogg opus wav aac m4a wma aiff wv ape mid midi mka oga amr",
  document: "pdf doc docx odt txt md xls xlsx ods ppt pptx odp rtf csv epub docm xlsm pptm odg mobi azw3 fb2 djvu ps xps pages numbers key",
  archive: "zip 7z tar gz bz2 xz rar zst tgz lz lzma lz4 cab iso cpio",
  code: "rs ts tsx js jsx py c h cpp hpp cs go java rb php json toml yaml yml html htm css scss sh bash sql xml vue svelte kt swift lua pl dart scala ex exs erl hs clj zig asm bat cmd ps1 fish zsh ini cfg conf mjs cjs jsonc less sass proto graphql tf ipynb",
  font: "ttf otf woff woff2 ttc eot pfb",
  model3d: "stl 3mf step stp iges igs obj fbx gltf glb ply dae blend 3ds x3d amf scad dwg dxf skp f3d sldprt sldasm ifc 3dm usdz",
  data: "db sqlite sqlite3 db3 mdb accdb parquet avro feather arrow h5 hdf5 npy npz pkl pickle dat bin",
  program: "exe msi dll so dylib apk aab ipa deb rpm appimage dmg pkg jar war snap",
} as const;
/** Dateiname eines Eintrags; im Suchergebnis ist `name` der volle Pfad. */
export const entryLabel = (entry: Entry): string => entry.hit?.label ?? entry.name;
export function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}
export const groupsByExtension = new Map(Object.entries(GROUP_EXTENSIONS).flatMap(([group, list]) => list.split(" ").map(ext => [ext, group as Exclude<FileGroup, "folder">] as const)));
export type KindOverrides = ReadonlyMap<string, { stamp: string; kind: FileGroup }>;
export const kindStamp = (entry: Entry): string => `${entry.size}:${entry.modified}`;
// Backends without target-kind metadata fall back to the link's extension.
export function fileGroup(entry: Entry, kinds?: KindOverrides): FileGroup {
  if (entry.kind === "dir" || (entry.kind === "symlink" && entry.targetKind === "dir")) return "folder";
  const detected = entry.kind === "file" ? kinds?.get(entry.name) : undefined;
  return detected?.stamp === kindStamp(entry) ? detected.kind : groupsByExtension.get(extension(entryLabel(entry))) ?? "other";
}
