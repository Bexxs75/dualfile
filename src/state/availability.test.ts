import { expect, test } from "vitest";
import type { PlacesSnapshot } from "../ipc/types";
import { driveOf, readOnlyTarget, unmountedPlace, writeBlock } from "./availability";

test("fstab aliases select the same deepest drive under an immutable root", () => {
  const places: PlacesSnapshot = {
    home: "/home/u", userDirs: [], trash: { path: "/trash", empty: true }, networkMounts: [],
    mountAliases: { "/home": "/var/home", "/home/u/offline": "/var/home/u/offline" },
    drives: [
      { name: "root", path: "/", readOnly: true },
      { name: "home", path: "/var/home", mounted: true },
      { name: "media", path: "/var/home/u/media", readOnly: true },
      { name: "offline", path: "/home/u/offline", mounted: false },
    ],
  };
  const state = { places };
  for (const home of ["/home/u", "/var/home/u"]) {
    expect(driveOf(state, home)?.name).toBe("home");
    expect(writeBlock(state, home)).toBeNull();
    expect(readOnlyTarget(state, home)).toBeNull();
    expect(unmountedPlace(state, home)).toBe(false);
    expect(writeBlock(state, home + "/media/file")).toBe("error.readOnly");
    expect(readOnlyTarget(state, home + "/media")).toBe("error.readOnly");
    expect(unmountedPlace(state, home + "/offline/sub")).toBe(true);
    expect(writeBlock(state, home + "/offline")).toBe("sidebar.dropMount");
    expect(unmountedPlace(state, home + "/offline2")).toBe(false);
  }
  expect(driveOf(state, "/home2")?.name).toBe("root");
  expect(readOnlyTarget(state, "/")).toBe("error.readOnly");
  places.drives.splice(1);
  expect(readOnlyTarget(state, "/home/u")).toBeNull();
});

test("an fstab mount point written with a trailing slash still maps paths below it", () => {
  const places: PlacesSnapshot = {
    home: "/home/u", userDirs: [], trash: { path: "/trash", empty: true }, networkMounts: [],
    mountAliases: { "/mnt/data/": "/mnt/data" },
    drives: [{ name: "root", path: "/" }, { name: "data", path: "/mnt/data", readOnly: true }],
  };
  expect(driveOf({ places }, "/mnt/data/sub/file")?.name).toBe("data");
  expect(writeBlock({ places }, "/mnt/data/sub")).toBe("error.readOnly");
});
