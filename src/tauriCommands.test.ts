import buildRs from "../src-tauri/build.rs?raw";
import connectionEditor from "../src-tauri/capabilities/connection-editor.json?raw";
import defaultCapability from "../src-tauri/capabilities/default.json?raw";
import settingsWindow from "../src-tauri/capabilities/settings-window.json?raw";
import libRs from "../src-tauri/src/lib.rs?raw";
import { describe, expect, it } from "vitest";

// A command registered in lib.rs but missing in build.rs or the capability is denied in the packaged app
// (the frontend then sees an error, e.g. multi-rename tags silently stayed empty).
describe("Tauri commands", () => {
  const handler = /generate_handler!\[([\s\S]*?)\]\)/.exec(libRs)?.[1] ?? "";
  const commands = [...handler.matchAll(/commands::(\w+)/g)].map(match => match[1]);
  const declared = new Set([...buildRs.matchAll(/"([a-z0-9_]+)"/g)].map(match => match[1]));
  const allowed = new Set(
    [defaultCapability, settingsWindow, connectionEditor].flatMap(text =>
      [...text.matchAll(/"allow-([a-z0-9-]+)"/g)].map(match => match[1].replaceAll("-", "_"))),
  );

  it("finds the registered commands", () => expect(commands.length).toBeGreaterThan(50));
  it("declares every registered command in build.rs", () => expect(commands.filter(name => !declared.has(name))).toEqual([]));
  it("allows every registered command in a capability", () => expect(commands.filter(name => !allowed.has(name))).toEqual([]));
});
