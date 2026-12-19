import { expect, test } from "vitest";
import { parseSystemMountPath } from "./systemMountPath";

const parse = (path: string) => parseSystemMountPath("/run/user/1000/" + path);

test.each([
  ["gvfs/sftp:host=2001%3Adb8%3A%3A1,user=a%40b,port=2222/Daten/%40", { protocol: "sftp", host: "2001:db8::1", user: "a@b", port: 2222, startFolder: "/Daten/%40" }],
  ["kio-fuse-X/sftp/a%40b@[2001:db8::1]:2200/Übung 1", { protocol: "sftp", host: "2001:db8::1", user: "a@b", port: 2200, startFolder: "/Übung 1" }],
  ["gvfs/sftp:host=nas", { user: "", transport: "openssh", startFolder: "/" }],
  ["gvfs/ftp:host=ftp.example,port=2121/pub", { protocol: "ftp", user: "anonymous", port: 2121, startFolder: "/pub" }],
  ["kio-fuse-X/ftp/user@files/pub", { protocol: "ftp", user: "user", port: 21, startFolder: "/pub" }],
  ["gvfs/smb-share:server=nas,share=A%2CB,domain=LAN,user=me/folder", { protocol: "smb", share: "A,B", domain: "LAN", user: "me", startFolder: "/folder" }],
  ["kio-fuse-X/smb/LAN%5Cme@nas:1445/Team%20A/docs", { protocol: "smb", share: "Team A", domain: "LAN", user: "me", port: 1445, startFolder: "/docs" }],
  ["gvfs/dav:host=cloud,ssl=true,prefix=%2Fdav%2FTeam%20A/docs", { protocol: "webdav", tls: "explicit", port: 443, share: "/dav/Team A", startFolder: "/docs" }],
  ["gvfs/davs:host=cloud", { protocol: "webdav", tls: "explicit", share: "/" }],
  ["kio-fuse-X/webdav/u@[::1]:8080/docs", { protocol: "webdav", host: "[::1]", port: 8080, tls: "none", startFolder: "/docs" }],
] as const)("maps %s to a fresh native profile", (path, expected) => {
  const profile = parse(path)?.profile;
  expect(profile).toMatchObject({ ...expected, id: "", saveSecret: false, auth: { kind: "password" }, allowPlaintext: false });
  expect(profile).not.toHaveProperty("systemUrl");
  expect(profile).not.toHaveProperty("password");
});

test.each(["mtp", "gphoto2", "afc", "google-drive", "onedrive", "unknown"])("ignores %s", scheme => {
  expect(parse("gvfs/" + scheme + ":host=nas")).toBeNull();
  expect(parse("kio-fuse-X/" + scheme + "/nas")).toBeNull();
});

test.each(["gvfs/sftp:host=nas,password=secret", "gvfs/sftp:host=nas,user=u%3Asecret", "gvfs/ftp:host=nas,port=0",
  "gvfs/sftp:host=nas,host=other", "gvfs/sftp:host=%GG", "gvfs/smb-share:server=nas,share=..",
  "kio-fuse-X/smb/nas", "kio-fuse-X/ftp/u:secret@nas", "kio-fuse-X/dav/nas:99999", "kio-fuse-X/sftp/[:::]",
  "gvfs/dav:host=cloud,prefix=%2F..", "gvfs/sftp:host=nas/../other", "other/gvfs/sftp:host=nas",
])("rejects ambiguous or unsafe mount %s", path => expect(parse(path)).toBeNull());
