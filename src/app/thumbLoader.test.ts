import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { ThumbResult } from "../ipc/types";
import { MB, THUMB_CONCURRENCY, THUMB_URL_LIMIT } from "../state/thumbs";
import { ThumbLoader, type ThumbCandidate } from "./thumbLoader";

interface Call { batch: number; path: string; allowRemote: boolean; resolve(result: ThumbResult): void }
function fakeApi() {
  const calls: Call[] = [];
  const cancelled: number[] = [];
  return {
    calls, cancelled,
    thumbnailGet: (batch: number, path: string, allowRemote: boolean) => new Promise<ThumbResult>(resolve => calls.push({ batch, path, allowRemote, resolve })),
    thumbnailCancelBatch: async (batch: number) => { cancelled.push(batch); },
  };
}
const cand = (n: number, size = 1000): ThumbCandidate => ({ key: `k${n}`, path: `/d/${n}.jpg`, size });
const range = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => cand(from + i));
const ok = (): ThumbResult => ({ status: "ok", mime: "image/png", bytes: [1, 2, 3], width: 3, height: 2 });
const local = { remote: false, allowRemote: false, maxMb: 256 };
const settle = () => new Promise(resolve => setTimeout(resolve, 0));

let created: string[] = [], revoked: string[] = [];
beforeEach(() => {
  created = []; revoked = [];
  let n = 0;
  URL.createObjectURL = (() => { const url = `blob:t${n++}`; created.push(url); return url; }) as typeof URL.createObjectURL;
  URL.revokeObjectURL = ((url: string) => { revoked.push(url); }) as typeof URL.revokeObjectURL;
});
afterEach(() => { delete (URL as { createObjectURL?: unknown }).createObjectURL; delete (URL as { revokeObjectURL?: unknown }).revokeObjectURL; });

describe("ThumbLoader (#43)", () => {
  test("asks for the visible pictures first and only a few at a time", () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 10));
    expect(api.calls.map(c => c.path)).toEqual(range(0, THUMB_CONCURRENCY).map(c => c.path));
    expect(new Set(api.calls.map(c => c.batch)).size).toBe(1);
    expect(api.calls.every(c => !c.allowRemote)).toBe(true);
  });
  test("a result frees a slot, the next candidate follows in order, results become blob URLs", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 6));
    api.calls[0]!.resolve(ok());
    await settle();
    expect(api.calls).toHaveLength(THUMB_CONCURRENCY + 1);
    expect(api.calls[THUMB_CONCURRENCY]!.path).toBe("/d/4.jpg");
    expect(loader.get("k0")).toEqual({ kind: "ok", url: "blob:t0", width: 3, height: 2 });
    expect(loader.done).toBe(1);
  });
  test("failed requests and refused files become states, not retries", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 4));
    api.calls[0]!.resolve({ status: "unreadable" });
    api.calls[1]!.resolve({ status: "unsupported" });
    api.calls[2]!.resolve({ status: "too_large" });
    api.calls[3]!.resolve(ok());
    await settle();
    expect([0, 1, 2, 3].map(i => loader.get(`k${i}`)?.kind)).toEqual(["unreadable", "unsupported", "too_large", "ok"]);
    expect(loader.done).toBe(4);
    loader.update(range(0, 4));
    expect(api.calls).toHaveLength(4);
  });
  test("large local videos are requested despite the image limit", () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, { ...local, maxMb: 64 });
    loader.update([{ key: "video", path: "/large.mp4", size: 2 * 1024 * MB }]);
    expect(api.calls).toHaveLength(1);
    loader.dispose();
  });

  test("too large files are not requested at all", () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, { ...local, maxMb: 64 });
    loader.update([cand(0, 65 * MB), cand(1)]);
    expect(api.calls.map(c => c.path)).toEqual(["/d/1.jpg"]);
    expect(loader.get("k0")).toEqual({ kind: "too_large", mb: 64 });
  });
  test("scrolling away cancels the batch and asks again under a new one for what is still wanted", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 4));
    const first = api.calls[0]!.batch;
    loader.update([...range(2, 4), ...range(100, 102)]);
    expect(api.cancelled).toEqual([first]);
    const second = api.calls[THUMB_CONCURRENCY]!.batch;
    expect(second).not.toBe(first);
    expect(api.calls.slice(THUMB_CONCURRENCY).map(c => c.path)).toEqual(["/d/2.jpg", "/d/3.jpg", "/d/100.jpg", "/d/101.jpg"]);
    // answers of the cancelled batch are ignored and do not count
    api.calls[0]!.resolve({ status: "cancelled" });
    api.calls[1]!.resolve({ status: "cancelled" });
    await settle();
    expect(loader.get("k0")).toBeUndefined();
    expect(loader.done).toBe(0);
  });
  test("a late answer of a replaced batch neither overwrites a finished picture nor counts (THUMB-004)", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 4));
    const old = api.calls.slice(0, THUMB_CONCURRENCY);
    loader.update(range(2, 4));
    const fresh = api.calls.slice(THUMB_CONCURRENCY);
    expect(fresh.map(c => c.path)).toEqual(["/d/2.jpg", "/d/3.jpg"]);
    fresh[0]!.resolve(ok());
    await settle();
    expect(loader.get("k2")).toMatchObject({ kind: "ok" });
    expect(loader.done).toBe(1);
    // the cancelled batch answers late: unreadable must not replace the preview, nothing is counted
    old[2]!.resolve({ status: "unreadable" });
    old[0]!.resolve({ status: "unreadable" });
    await settle();
    expect(loader.get("k2")).toMatchObject({ kind: "ok" });
    expect(loader.get("k0")).toBeUndefined();
    expect(loader.done).toBe(1);
    // and the still running request of the new batch is not mistaken for the old one
    fresh[1]!.resolve(ok());
    await settle();
    expect(loader.get("k3")).toMatchObject({ kind: "ok" });
  });
  test("staying within the wanted pictures keeps the batch", () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 4));
    loader.update(range(0, 8));
    expect(api.cancelled).toEqual([]);
    expect(new Set(api.calls.map(c => c.batch)).size).toBe(1);
  });
  test("dispose cancels the batch, frees every picture and ignores late answers", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 2));
    api.calls[0]!.resolve(ok());
    await settle();
    const batch = api.calls[0]!.batch;
    loader.dispose();
    expect(api.cancelled).toEqual([batch]);
    expect(revoked).toEqual(["blob:t0"]);
    api.calls[1]!.resolve(ok());
    await settle();
    expect(created).toEqual(["blob:t0"]);
    expect(loader.get("k1")).toBeUndefined();
  });
  test("batches are numbered anew for every loader", () => {
    const a = fakeApi(), b = fakeApi();
    new ThumbLoader(a, local).update(range(0, 1));
    new ThumbLoader(b, local).update(range(0, 1));
    expect(a.calls[0]!.batch).not.toBe(b.calls[0]!.batch);
  });
  test("the rest is fetched in order after the wanted ones, but not beyond the prefetch budget", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    loader.update(range(0, 2), () => range(0, 5000)[Symbol.iterator]());
    expect(api.calls.map(c => c.path)).toEqual(["/d/0.jpg", "/d/1.jpg", "/d/2.jpg", "/d/3.jpg"]);
    for (let round = 0; round < 450; round++) {
      const pending = api.calls.filter(c => (c as Call & { done?: boolean }).done !== true);
      pending.forEach(c => { (c as Call & { done?: boolean }).done = true; c.resolve(ok()); });
      await settle();
    }
    expect(api.calls.length).toBeLessThan(500);
    expect(api.calls.length).toBeGreaterThanOrEqual(400);
  });
  test("pictures that are not wanted any more are released when memory runs full, wanted ones stay", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, local);
    const drain = async () => {
      for (let round = 0; round < THUMB_URL_LIMIT + 20; round++) {
        const open = api.calls.filter(c => !(c as Call & { done?: boolean }).done);
        if (!open.length) break;
        open.forEach(c => { (c as Call & { done?: boolean }).done = true; c.resolve(ok()); });
        await settle();
      }
    };
    loader.update(range(0, THUMB_URL_LIMIT));
    await drain();
    expect(revoked).toHaveLength(0);
    loader.update(range(THUMB_URL_LIMIT, THUMB_URL_LIMIT + 10));
    await drain();
    expect(revoked).toHaveLength(10);
    expect(loader.get("k0")).toBeUndefined();
    expect(loader.get(`k${THUMB_URL_LIMIT + 9}`)?.kind).toBe("ok");
    // everything that was finished still counts for "x of y"
    expect(loader.done).toBe(THUMB_URL_LIMIT + 10);
  });
});

describe("ThumbLoader on remote locations (#43)", () => {
  test("without permission nothing is requested", () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, { remote: true, allowRemote: false, maxMb: 256 });
    loader.update(range(0, 5));
    expect(api.calls).toHaveLength(0);
    expect(loader.get("k0")).toEqual({ kind: "remote_off" });
    expect(loader.done).toBe(0);
  });
  test("with permission: allowRemote is sent, files over 5 MB are skipped, at most 200 files per folder", async () => {
    const api = fakeApi();
    const loader = new ThumbLoader(api, { remote: true, allowRemote: true, maxMb: 256 });
    loader.update([cand(0, 6 * MB), ...range(1, 250)]);
    expect(loader.get("k0")).toEqual({ kind: "too_large", mb: 5 });
    expect(api.calls.every(c => c.allowRemote)).toBe(true);
    for (let round = 0; round < 260; round++) {
      api.calls.filter(c => !(c as Call & { done?: boolean }).done).forEach(c => { (c as Call & { done?: boolean }).done = true; c.resolve(ok()); });
      await settle();
    }
    expect(api.calls).toHaveLength(200);
    expect(loader.get("k249")).toEqual({ kind: "remote_off" });
  });
});

test("TH43-002: unexpected cancellation renews the batch and retries all pending pictures", async () => {
  const api = fakeApi();
  const loader = new ThumbLoader(api, { remote: true, allowRemote: true, maxMb: 256 });
  loader.update(range(0, 4));
  const old = api.calls.slice();
  old[0]!.resolve({ status: "cancelled" });
  await settle();
  expect(api.cancelled).toEqual([old[0]!.batch]);
  expect(api.calls.slice(4).map(c => c.path)).toEqual(range(0, 4).map(c => c.path));
  expect(api.calls[4]!.batch).not.toBe(old[0]!.batch);
  old[1]!.resolve({ status: "cancelled" });
  await settle();
  expect(api.calls).toHaveLength(8);
  loader.dispose();
});

test("THUMB-R201: a local remote_off identifies a network folder and stops prefetch", async () => {
  const api = fakeApi();
  let detected = 0;
  const loader = new ThumbLoader(api, { ...local, onNetworkLocation: () => { detected++; } });
  loader.update(range(0, 30));
  api.calls.forEach(c => c.resolve({ status: "remote_off" }));
  await settle();
  expect(detected).toBe(1);
  expect(api.calls).toHaveLength(THUMB_CONCURRENCY);
  loader.dispose();
});

 test("persistent cancellation is retried once per key and then final unreadable", async () => {
  const api = fakeApi();
  const loader = new ThumbLoader(api, local);
  loader.update([cand(0)]);
  for (let i = 0; i < 2; i++) { api.calls[i]!.resolve({ status: "cancelled" }); await settle(); }
  loader.update([cand(0)]);
  expect(api.calls).toHaveLength(2);
  expect(loader.get("k0")).toEqual({ kind: "unreadable" });
  expect(loader.done).toBe(1);
  loader.dispose();
 });
 test("batch IDs start in the current time epoch", () => {
  const loader = new ThumbLoader(fakeApi(), local);
  expect(loader.batchId).toBeGreaterThan((Date.now() - 60_000) * 1000);
  expect(Number.isSafeInteger(loader.batchId)).toBe(true);
  loader.dispose();
 });
