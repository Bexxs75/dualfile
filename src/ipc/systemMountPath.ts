import type { ConnectionProfile } from "./types";

export interface SystemMount {
  source: "GVfs" | "KIO-FUSE";
  placeKey: string;
  profile: ConnectionProfile;
  server: string;
}

function endpoint(value: string) {
  // A GVfs host can be an unbracketed IPv6 address. A port on IPv6 requires brackets.
  const parts = /^(\[[^\]]+\]|[^:]+)(?::(\d+))?$/.exec(value);
  let host = parts?.[1] ?? value;
  if (host.includes(":") || host.startsWith("[")) {
    if (!host.startsWith("[")) host = `[${host}]`;
    if (!/^\[[a-fA-F0-9:.]+\]$/.test(host)) return null;
    new URL(`http://${host}/`); // validate the IPv6 literal without rewriting the host
  } else if (!/^[a-zA-Z0-9_][a-zA-Z0-9._-]*$/.test(host)) return null;
  return { host, port: parts?.[2] };
}

/** Decode mount metadata once. Below the mount, filesystem names (including %) are literal. */
export function parseSystemMountPath(path: string): SystemMount | null {
  const match = /^\/run\/user\/\d+\/(gvfs|kio-fuse-[^/]+)\/(.+)$/u.exec(path);
  if (!match || /[\x00-\x1f\x7f]/.test(path)) return null;
  const source = match[1] === "gvfs" ? "GVfs" : "KIO-FUSE";
  const segments = match[2]!.split("/");
  if (segments.at(-1) === "") segments.pop();
  if (segments.some(s => !s || s === "." || s === "..")) return null;
  let scheme = segments.shift() ?? "";
  let server = "", user = "", domain = "", share = "", prefix = "", port = "";
  try {
    if (source === "GVfs") {
      const split = scheme.indexOf(":");
      if (split < 1) return null;
      const fields = new Map<string, string>();
      for (const pair of scheme.slice(split + 1).split(",")) {
        const i = pair.indexOf("=");
        const key = pair.slice(0, i);
        if (i < 1 || fields.has(key) || !["host", "server", "port", "user", "domain", "share", "prefix", "ssl"].includes(key)) return null;
        fields.set(key, decodeURIComponent(pair.slice(i + 1)));
      }
      scheme = scheme.slice(0, split);
      if (scheme === "smb-share") scheme = "smb";
      if (fields.has("host") && fields.has("server")) return null;
      server = fields.get("host") ?? fields.get("server") ?? "";
      if (fields.get("port") === "") return null;
      port = fields.get("port") ?? "";
      user = fields.get("user") ?? "";
      domain = fields.get("domain") ?? "";
      share = fields.get("share") ?? "";
      prefix = fields.get("prefix") ?? "";
      if (fields.has("ssl")) {
        if (!/^(web)?davs?$/.test(scheme) || !["true", "false"].includes(fields.get("ssl")!)) return null;
        if (fields.get("ssl") === "true") scheme = "davs";
        else if (scheme.endsWith("s")) return null;
      }
    } else {
      const authority = segments.shift() ?? "";
      const at = authority.lastIndexOf("@");
      if (at >= 0) user = decodeURIComponent(authority.slice(0, at));
      server = decodeURIComponent(authority.slice(at + 1));
      if (scheme === "smb") share = decodeURIComponent(segments.shift() ?? "");
    }
    const address = endpoint(server);
    if (!address || (address.port && port)) return null;
    port ||= address.port ?? "";
    if (port && (!/^\d+$/.test(port) || +port < 1 || +port > 65535)) return null;
    const secure = scheme === "davs" || scheme === "webdavs";
    const protocol = secure || scheme === "dav" || scheme === "webdav" ? "webdav" : scheme;
    if (protocol !== "webdav" && protocol !== "sftp" && protocol !== "ftp" && protocol !== "smb") return null;
    if (/[\x00-\x1f\x7f:]/.test(user + domain) || /[\x00-\x1f\x7f]/.test(share + prefix)) return null;
    if (protocol === "smb") {
      const account = /^([^;\\]+)[;\\](.+)$/.exec(user);
      if (account) {
        if (domain) return null;
        domain = account[1]!;
        user = account[2]!;
      }
      if (!share || /[/\\]/.test(share) || share === "." || share === "..") return null;
    } else if (domain || share) return null;
    if (protocol === "webdav") {
      if (prefix.split("/").some(part => part === "." || part === "..")) return null;
      share = "/" + prefix.replace(/^\/+|\/+$/g, "");
    } else if (prefix) return null;
    const host = protocol === "webdav" ? address.host : address.host.replace(/^\[|\]$/g, "");
    const openssh = protocol === "sftp" && (!user || /^[a-zA-Z0-9._@%][a-zA-Z0-9._@%-]*$/.test(user));
    const defaultPort = { sftp: 22, ftp: 21, smb: 445, webdav: secure ? 443 : 80 }[protocol];
    const profile: ConnectionProfile = {
      id: "", name: host, protocol, transport: openssh ? "openssh" : "builtin",
      host, port: Number(port) || defaultPort,
      user: user || (protocol === "ftp" ? "anonymous" : ""), domain, share,
      guest: protocol === "smb" && user.toLowerCase() === "guest",
      startFolder: "/" + segments.join("/"), tls: secure ? "explicit" : "none",
      allowPlaintext: false, auth: { kind: "password" }, saveSecret: false,
    };
    // Stable across KIO remounts and visits to subfolders, separate for each share/account.
    const placeKey = JSON.stringify([protocol, host.toLowerCase(), profile.port, profile.tls, profile.user, domain, share]);
    return { source, profile, placeKey, server: port ? `${address.host}:${port}` : address.host };
  } catch {
    return null; // malformed percent encoding or IPv6
  }
}
