import { expect, test } from "vitest";
import fixture from "../../tests/fixtures/file-kinds.json";
import { classify, decodeHead } from "./fileKindMock";

test.each(fixture.cases)("$id ($name)", ({ name, head, kind, byContent }) => {
  expect(classify(name, head === null ? undefined : decodeHead(head))).toEqual({ kind, byContent });
});
