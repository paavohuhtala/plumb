import { expect, test } from "vitest";
import type { Token } from "../../api/Token";
import { codeLines, lineNodes, opens } from "./code";

const range = (l1: number, c1: number, l2: number, c2: number) => ({
  start: { line: l1, column: c1 },
  end: { line: l2, column: c2 },
});
const token = (r: ReturnType<typeof range>, kind: string, target: string | null = null): Token => ({
  range: r,
  kind,
  target,
});

test("text without tokens is one plain run a line, and the last newline ends the last line", () => {
  expect(codeLines("fn f() {\n\n}\n", [])).toEqual([
    [{ text: "fn f() {", kind: null, target: null }],
    [{ text: "", kind: null, target: null }],
    [{ text: "}", kind: null, target: null }],
  ]);
});

test("tokens cut a line, with plain text between them", () => {
  const tokens = [token(range(0, 4, 0, 6), "keyword"), token(range(0, 7, 0, 11), "call", "plumb:tree/7FD46CD0/118")];
  expect(codeLines("    if idle() {", tokens)).toEqual([
    [
      { text: "    ", kind: null, target: null },
      { text: "if", kind: "keyword", target: null },
      { text: " ", kind: null, target: null },
      { text: "idle", kind: "call", target: "plumb:tree/7FD46CD0/118" },
      { text: "() {", kind: null, target: null },
    ],
  ]);
});

test("a token across lines is cut at each line's end", () => {
  const lines = codeLines("/* a\nb */ x", [token(range(0, 0, 1, 4), "comment")]);
  expect(lines[0]).toEqual([{ text: "/* a", kind: "comment", target: null }]);
  expect(lines[1]).toEqual([
    { text: "b */", kind: "comment", target: null },
    { text: " x", kind: null, target: null },
  ]);
});

test("each line lists the nodes on it once, and a copied node is on each of its lines", () => {
  const map = [
    { node: 0, ranges: [range(1, 4, 1, 10)] },
    { node: 3, ranges: [range(1, 14, 1, 20), range(4, 4, 5, 0)] },
  ];
  expect([...lineNodes(map)]).toEqual([
    [1, [0, 3]],
    [4, [3]],
  ]);
});

test("key URIs open; addresses in a tree name a place", () => {
  expect(opens("plumb:tree/7FD46CD0/118")).toBe(true);
  expect(opens("plumb:tree/7F92832C/200A#local[0]@n4")).toBe(false);
});
