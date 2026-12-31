import { expect, test } from "vitest";
import { displayPath } from "../../state/paths";

// The plan dialog shows stored server paths through this; a local path must stay untouched.
test("plan paths are readable", () => {
  expect(displayPath("/home/demo/a.txt", {})).toBe("/home/demo/a.txt");
  expect(displayPath("sftp:c1!/demo/a.txt", { c1: { label: "Home server" } } as never)).not.toContain("sftp:c1");
});
