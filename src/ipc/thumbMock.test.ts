import { describe, expect, test } from "vitest";
import { createMockApi } from "./mock";
import { encodePng } from "./thumbMock";

const HOME = "/home/demo";
const api = () => createMockApi({ home: HOME, samples: true });

describe("mock thumbnails (#43)", () => {
  test("pictures in supported formats are PNGs, the rest has a state", async () => {
    const a = api();
    const ok = await a.thumbnailGet(1, `${HOME}/Fotos/familie.png`, false);
    expect(ok).toMatchObject({ status: "ok", mime: "image/png" });
    expect(ok.bytes!.slice(0, 4)).toEqual([137, 80, 78, 71]);
    expect(ok.width! > 0 && ok.height! > 0 && Math.max(ok.width!, ok.height!) <= 320).toBe(true);
    expect((await a.thumbnailGet(1, `${HOME}/Fotos/logo.svg`, false)).status).toBe("unsupported");
    expect((await a.thumbnailGet(1, `${HOME}/Fotos/kaputt.jpg`, false)).status).toBe("unreadable");
    expect((await a.thumbnailGet(1, `${HOME}/Fotos/Riesig-Scan.bmp`, false)).status).toBe("too_large");
  });
  test("cancelling a batch answers with cancelled", async () => {
    const a = api();
    const pending = a.thumbnailGet(5, `${HOME}/Fotos/familie.png`, false);
    await a.thumbnailCancelBatch(5);
    expect((await pending).status).toBe("cancelled");
    expect((await a.thumbnailGet(6, `${HOME}/Fotos/familie.png`, false)).status).toBe("ok");
  });
  test("cache info counts and clears", async () => {
    const a = api();
    await a.thumbnailGet(1, `${HOME}/Fotos/familie.png`, false);
    expect((await a.thumbnailCacheInfo()).files).toBe(1);
    await a.thumbnailCacheClear();
    expect(await a.thumbnailCacheInfo()).toEqual({ bytes: 0, files: 0 });
  });
  test("encodePng writes a valid signature and header", () => {
    const png = encodePng(2, 1, new Uint8Array(6));
    expect(Array.from(png.slice(0, 8))).toEqual([137, 80, 78, 71, 13, 10, 26, 10]);
    expect(new DataView(png.buffer).getUint32(16)).toBe(2);
  });
});
