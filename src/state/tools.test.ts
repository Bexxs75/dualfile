import { describe, expect, it, test } from "vitest";
import type { ExternalTool, ToolContext } from "../ipc/types";
import { expand, isToolError, joinArgs, releaseKeys, scriptWarning, splitArgs, trimContext, validate } from "./tools";

const tool = (args: string[], extra: Partial<ExternalTool> = {}): ExternalTool => ({ id: "a", name: "A", program: "x", args, shortcut: "", ...extra });
const context = (): ToolContext => ({
  active: "r",
  left: { dir: "/l", files: ["/l/a 1", "/l/%fr"], dirs: ["/l/sub"] },
  right: { dir: "/r", files: ["/r/b"], dirs: ["/r/x", "/r/y"] },
});

test.each([
  ["", []], ["  a  b ", ["a", "b"]], ["'a b' \"c d\"", ["a b", "c d"]], ["--x='a b'", ["--x=a b"]], ["'' a", ["", "a"]],
  ["a\\ b", ["a b"]], ["\"a\\\"b\\c\"", ["a\"b\\c"]], ["$HOME ~ *", ["$HOME", "~", "*"]],
])("splitArgs %j", (text, args) => expect(splitArgs(text)).toEqual({ args }));

test("splitting a joined list returns the same list", () => {
  for (const args of [[], [""], ["a b", "it's", "\"q\"", "back\\slash", "%fl", "--f=%dl/x y"]]) expect(splitArgs(joinArgs(args)).args).toEqual(args);
  expect(splitArgs("'open").error).toBe("quote");
});

test("placeholders are replaced once, per item, like in Rust", () => {
  const run = (...args: string[]) => expand(tool(args), context());
  expect(run("%fl", "in=%dc", "100%%", "%x")).toEqual({ argv: ["x", "/l/a 1", "/l/%fr", "in=/r", "100%", "%x"] });
  expect(run("--f=%sdc")).toEqual({ argv: ["x", "--f=/r/x", "--f=/r/y"] });
  const c = context(); c.right.dir = "sftp:1!/x"; c.left.files = [];
  expect(expand(tool(["%dl"]), c)).toEqual({ argv: ["x", "/l"] });
  expect(expand(tool(["%dc"]), c)).toEqual({ kind: "toolNotLocal", side: "c" });
  expect(expand(tool(["%fl"]), c)).toEqual({ kind: "toolNoFiles", side: "l" });
  expect(expand(tool(["%fl", "%sdl"]), c)).toEqual({ argv: ["x", "/l/sub"] });
  c.left = { dir: "/l", files: ["/l/\uFFFD"], dirs: [] };
  expect(expand(tool(["%sdl"]), c)).toEqual({ kind: "toolNoDirs", side: "l" });
  expect(expand(tool(["%fl"]), c)).toEqual({ kind: "toolNameUnreadable", side: "l" });
  c.left.files = [];
  expect(expand(tool(["%fl", "%sdl"]), c)).toEqual({ kind: "toolNothingSelected", side: "l" });
});

test("%m stands for everything selected, folders first like in the list", () => {
  const run = (...args: string[]) => expand(tool(args), context());
  expect(run("%ml", "%mr")).toEqual({ argv: ["x", "/l/sub", "/l/a 1", "/l/%fr", "/r/x", "/r/y", "/r/b"] });
  expect(run("--in=%mc", "%%ml", "%mx")).toEqual({ argv: ["x", "--in=/r/x", "--in=/r/y", "--in=/r/b", "%ml", "%mx"] });
  const c = context(); c.left = { dir: "/l", files: [], dirs: ["/l/sub"] };
  expect(expand(tool(["%ml"]), c)).toEqual({ argv: ["x", "/l/sub"] });
  c.left.dirs = ["/l/\uFFFD"];
  expect(expand(tool(["%ml"]), c)).toEqual({ kind: "toolNameUnreadable", side: "l" });
  c.left.dirs = [];
  expect(expand(tool(["%ml"]), c)).toEqual({ kind: "toolNothingSelected", side: "l" });
  expect(trimContext(["%mc"], context())).toEqual({ active: "r", left: { dir: "/l", files: [], dirs: [] }, right: context().right });
  expect(trimContext(["%ml"], context())).toEqual({ active: "r", left: context().left, right: { dir: "/r", files: [], dirs: [] } });
  expect(validate("A", "x", "%ml%fl")).toEqual({ args: "tools.err.twoLists" });
  expect(scriptWarning("sh", "-c 'x %mc'")).toBe(true);
});

test("only used lists leave the front end", () => {
  expect(trimContext(["%fc", "%sdl"], context())).toEqual({
    active: "r", left: { dir: "/l", files: [], dirs: ["/l/sub"] }, right: { dir: "/r", files: ["/r/b"], dirs: [] },
  });
});

describe("validate", () => {
  it.each([
    ["", "x", "", { name: "tools.err.name" }], ["A", "", "", { program: "tools.err.program" }],
    ["A", "-x", "", { program: "tools.err.programDash" }], ["A", "bcompare --ro", "", { program: "tools.err.programArgs" }],
    ["A", "bcompare %fl", "", { program: "tools.err.programArgs" }], ["A", "./x", "", { program: "tools.err.programPath" }],
    ["A", "/opt/Foo - Bar/run", "", {}], ["A", "~/bin/x", "%fl %fr", {}], ["A", "x", "'a", { args: "tools.err.quote" }],
    ["A", "x", "%fl%fr", { args: "tools.err.twoLists" }], ["A", "x", "'a\tb'", { args: "tools.err.control" }],
    ["A", "x", "a ".repeat(65), { args: "tools.err.tooLong" }], ["A".repeat(61), "x", "", { name: "tools.err.tooLong" }],
  ])("%s | %s | %s", (name, program, args, errors) => expect(validate(name, program, args)).toEqual(errors));
  it("counts the other tools towards the total size", () => {
    const other = tool(["y".repeat(40_000)]);
    expect(validate("A", "x", "z".repeat(30_000))).toEqual({});
    expect(validate("A", "x", "z".repeat(30_000), [other])).toEqual({ args: "tools.err.tooLong" });
  });
});

test.each([
  ["sh", "-c 'x %fc'", true], ["/bin/bash", "-lc 'x %fc'", true], ["env", "python3 -c 'print(\"%dl\")'", true], ["perl", "-e '%fl'", true],
  ["sh", "-c 'x \"$@\"' sh %fc", false], ["sh", "script.sh %fc", false], ["tar", "-c %fc", false], ["sh", "-c 'echo 100%%'", false],
])("script warning %s %s", (program, args, warn) => expect(scriptWarning(program, args)).toBe(warn));

test("a tool gives up a key that a command owns", () => {
  const tools = [tool([], { shortcut: "F3" }), tool([], { id: "b", shortcut: "F10" })];
  expect(releaseKeys(tools, { view: "" }).map(t => t.shortcut)).toEqual(["F3", "F10"]);
  expect(releaseKeys(tools, {}).map(t => t.shortcut)).toEqual(["", "F10"]);
  expect(releaseKeys(tools, { view: "F10" }).map(t => t.shortcut)).toEqual(["F3", ""]);
});

test("unknown error kinds are not translation keys", () => {
  expect(isToolError("toolNotFound")).toBe(true);
  expect(isToolError("updateBusy")).toBe(false);
});
