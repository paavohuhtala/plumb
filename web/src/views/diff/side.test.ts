import { expect, test } from "vitest";
import { changedSpan, compareRoute, markRange, parseSide, sideParam } from "./side";
import type { Segment } from "../tree/code";

test("a side is its key, or its key and a copy's hash", () => {
  expect(sideParam({ key: "plumb:OBJD/7F2785FB/41A9", copy: null })).toBe("plumb:OBJD/7F2785FB/41A9");
  const side = { key: "plumb:STR#/7F2785FB/12D", copy: "1a68" };
  expect(parseSide(sideParam(side))).toEqual(side);
  expect(parseSide("plumb:BHAV/7FD46CD0/118")).toEqual({ key: "plumb:BHAV/7FD46CD0/118", copy: null });
});

test("two copies compare older on the left, and only when both hashes are known", () => {
  const key = "plumb:BHAV/7FD46CD0/118";
  expect(compareRoute(key, "aa", "bb")).toEqual({ view: "diff", a: `${key}@aa`, b: `${key}@bb` });
  expect(compareRoute(key, null, "bb")).toBeNull();
  expect(compareRoute(key, "aa", undefined)).toBeNull();
});

test("the changed span of two lines is what lies between their common start and end", () => {
  expect(changedSpan("    format 0x8007", "    format 0x8009")).toEqual([16, 17, 17]);
  expect(changedSpan("version = 0x8B", "version = 0x8C")).toEqual([13, 14, 14]);
  expect(changedSpan("same", "same")).toEqual([4, 4, 4]);
});

test("a range cuts across runs, marking what lies inside", () => {
  const segs: Segment[] = [
    { text: "format ", kind: "keyword", target: null },
    { text: "0x8007", kind: "number", target: null },
  ];
  expect(markRange(segs, 11, 13).map((s) => [s.text, s.changed])).toEqual([
    ["format ", false],
    ["0x80", false],
    ["07", true],
  ]);
});
