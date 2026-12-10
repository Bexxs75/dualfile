import { extension, groupsByExtension } from "../state/fileGroup";
import type { FileKindId } from "./types";

export function decodeHead(hex: string): Uint8Array {
  return Uint8Array.from(hex.match(/../g) ?? [], byte => Number.parseInt(byte, 16));
}

function at(head: Uint8Array, offset: number, bytes: string): boolean {
  const pattern = decodeHead(bytes);
  return offset + pattern.length <= head.length && pattern.every((byte, i) => byte === head[offset + i]);
}
function transport(head: Uint8Array, start: number, stride: number): boolean {
  return [start, start + stride, start + 2 * stride].every(i =>
    i + 4 <= head.length && head[i] === 0x47 && (head[i + 1] & 0x80) === 0 &&
    (head[i + 3] & 0x30) !== 0 && (head[i + 3] & 0xc0) !== 0x40);
}

const signatures: readonly {
  kind: FileKindId;
  keep: readonly FileKindId[];
  scope: readonly string[] | null;
  matches: (head: Uint8Array) => boolean;
}[] = [
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "89504e470d0a1a0a") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "ffd8ff") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "474946383761") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "474946383961") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "49492a00") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "4d4d002a") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "38425053") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "52494646") && at(h, 8, "57454250") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "424d") && at(h, 6, "00000000") && [12, 40, 52, 56, 64, 108, 124].some(n => h.length >= 18 && new DataView(h.buffer, h.byteOffset).getUint32(14, true) === n) },
  { kind: "image", keep: [], scope: ["ico", "cur"], matches: h => at(h, 0, "00000100") },
  { kind: "image", keep: [], scope: ["ico", "cur"], matches: h => at(h, 0, "00000200") },
  { kind: "image", keep: [], scope: ["jxl"], matches: h => at(h, 0, "ff0a") },
  { kind: "image", keep: [], scope: null, matches: h => at(h, 0, "0000000c4a584c200d0a870a") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "68656963") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "68656978") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "68657663") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "68657678") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "6d696631") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "6d736631") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "61766966") },
  { kind: "image", keep: ["image"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "61766973") },
  { kind: "audio", keep: ["audio", "video"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "4d344120") },
  { kind: "audio", keep: ["audio", "video"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "4d344220") },
  { kind: "audio", keep: ["audio", "video"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "4d345020") },
  { kind: "audio", keep: ["audio", "video"], scope: null, matches: h => at(h, 4, "66747970") && at(h, 8, "46344120") },
  { kind: "video", keep: ["audio", "image"], scope: null, matches: h => at(h, 4, "66747970") && h.length >= 12 },
  { kind: "video", keep: ["audio"], scope: null, matches: h => at(h, 0, "1a45dfa3") },
  { kind: "video", keep: [], scope: null, matches: h => at(h, 0, "52494646") && at(h, 8, "41564920") },
  { kind: "video", keep: [], scope: null, matches: h => at(h, 0, "000001ba") },
  { kind: "video", keep: [], scope: null, matches: h => at(h, 0, "464c5601") },
  { kind: "video", keep: ["audio"], scope: null, matches: h => at(h, 0, "3026b2758e66cf11") },
  { kind: "audio", keep: ["video", "audio"], scope: null, matches: h => at(h, 0, "4f676753") },
  { kind: "video", keep: [], scope: ["ts", "m2ts", "mts", "tp", "trp", "m2t"], matches: h => transport(h, 0, 188) },
  { kind: "video", keep: [], scope: ["ts", "m2ts", "mts", "tp", "trp", "m2t"], matches: h => transport(h, 4, 192) },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "494433") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "664c6143") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "4d546864") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "4d414320") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "7776706b") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "52494646") && at(h, 8, "57415645") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "464f524d") && at(h, 8, "41494646") },
  { kind: "audio", keep: [], scope: null, matches: h => at(h, 0, "464f524d") && at(h, 8, "41494643") },
  { kind: "archive", keep: ["document", "program", "model3d", "data", "image"], scope: null, matches: h => at(h, 0, "504b0304") },
  { kind: "archive", keep: ["document", "program", "model3d", "data", "image"], scope: null, matches: h => at(h, 0, "504b0506") },
  { kind: "archive", keep: ["document", "program", "model3d", "data", "image"], scope: null, matches: h => at(h, 0, "504b0708") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "377abcaf271c") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "526172211a07") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "425a68") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "fd377a585a00") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "28b52ffd") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "04224d18") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 0, "4d534346") },
  { kind: "archive", keep: ["image"], scope: null, matches: h => at(h, 0, "1f8b") },
  { kind: "archive", keep: [], scope: null, matches: h => at(h, 257, "7573746172") },
  { kind: "archive", keep: ["program"], scope: null, matches: h => at(h, 0, "213c617263683e0a") },
  { kind: "document", keep: [], scope: null, matches: h => at(h, 0, "255044462d") },
  { kind: "document", keep: [], scope: null, matches: h => at(h, 0, "7b5c727466") },
  { kind: "document", keep: [], scope: null, matches: h => at(h, 0, "25215053") },
  { kind: "document", keep: [], scope: null, matches: h => at(h, 0, "41542654464f524d") },
  { kind: "document", keep: ["program", "data"], scope: null, matches: h => at(h, 0, "d0cf11e0a1b11ae1") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "000100005374616e64617264204a6574204442") },
  { kind: "font", keep: [], scope: null, matches: h => at(h, 0, "00010000") && h.length >= 6 && h[4] === 0 && h[5] >= 1 && h[5] <= 64 },
  { kind: "font", keep: [], scope: null, matches: h => at(h, 0, "74727565") },
  { kind: "font", keep: [], scope: null, matches: h => at(h, 0, "4f54544f") },
  { kind: "font", keep: [], scope: null, matches: h => at(h, 0, "74746366") },
  { kind: "font", keep: [], scope: null, matches: h => at(h, 0, "774f4646") },
  { kind: "font", keep: [], scope: null, matches: h => at(h, 0, "774f4632") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "53514c69746520666f726d6174203300") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "50415231") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "894844460d0a1a0a") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "934e554d5059") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "4f626a01") },
  { kind: "data", keep: [], scope: null, matches: h => at(h, 0, "4152524f5731") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "49534f2d31303330332d32313b") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "676c5446") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "4b617964617261204642582042696e617279202000") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "706c790a") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "706c790d0a") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "424c454e444552") },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "736f6c6964") && h.some((_, i) => at(h, i, "6661636574")) },
  { kind: "model3d", keep: [], scope: null, matches: h => at(h, 0, "41433130") && h.length >= 6 && [h[4], h[5]].every(b => b >= 48 && b <= 57) },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "7f454c46") },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "edabeedb") },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "feedface") },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "feedfacf") },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "cefaedfe") },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "cffaedfe") },
  { kind: "program", keep: [], scope: null, matches: h => at(h, 0, "4d5a") && h.length >= 64 && ((n: number) => n >= 64 && n <= 4096)(new DataView(h.buffer, h.byteOffset).getUint32(60, true)) },
  { kind: "code", keep: [], scope: [], matches: h => at(h, 0, "2321") },
  { kind: "code", keep: [], scope: [], matches: h => at(h, 0, "3c3f706870") },
];

export function classify(name: string, head?: Uint8Array): { kind: FileKindId; byContent: boolean } {
  const suffix = extension(name);
  const ext = groupsByExtension.get(suffix);
  const bytes = head?.subarray(0, 512);
  const sig = bytes && signatures.find(signature => signature.matches(bytes));
  if (!sig || (sig.scope && ext && !sig.scope.includes(suffix)) ||
      (ext && ext !== sig.kind && sig.keep.includes(ext))) {
    return { kind: ext ?? "other", byContent: false };
  }
  return { kind: sig.kind, byContent: true };
}
