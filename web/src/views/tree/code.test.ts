import { expect, test } from "vitest";
import type { Token } from "../../api/Token";
import type { TokenKind } from "../../api/TokenKind";
import { codeLines, highlightKey, isTree, lineNodes, nodeOf, opens } from "./code";

const range = (l1: number, c1: number, l2: number, c2: number) => ({
  start: { line: l1, column: c1 },
  end: { line: l2, column: c2 },
});
const token = (r: ReturnType<typeof range>, kind: TokenKind, target: string | null = null): Token => ({
  range: r,
  kind,
  target,
  value: null,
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

test("trees and constant tables open; places in a tree, fields and primitives don't", () => {
  expect(opens("plumb:tree/7FD46CD0/118")).toBe("plumb:tree/7FD46CD0/118");
  expect(opens("plumb:tree/7F61CD20/1004?owner=7F2785FB")).toBe("plumb:tree/7F61CD20/1004?owner=7F2785FB");
  expect(opens("plumb:BCON/7FD46CD0/13C#5")).toBe("plumb:BCON/7FD46CD0/13C");
  expect(opens("plumb:STR#/7F61CD20/12D#3")).toBe("plumb:STR#/7F61CD20/12D");
  expect(opens("plumb:STR#/7F61CD20/12D")).toBe("plumb:STR#/7F61CD20/12D");
  expect(opens("plumb:object/3738A2E9")).toBe("plumb:object/3738A2E9");
  expect(opens("plumb:tree/7F61CD20/2005#local[0]")).toBeNull();
  expect(opens("plumb:tree/7F61CD20/2005#'n13")).toBeNull();
  expect(opens("plumb:field/12/21")).toBeNull();
  expect(opens("plumb:primitive/7C")).toBeNull();
});

test("a label and its anchor name the same node", () => {
  expect(nodeOf("plumb:tree/7F61CD20/2005#'n13")).toBe(13);
  expect(nodeOf("plumb:tree/7F61CD20/2005#n13")).toBe(13);
  expect(nodeOf("plumb:tree/7F61CD20/2005#local[1]")).toBeNull();
  expect(highlightKey("plumb:tree/7F61CD20/2005#'n13")).toBe(highlightKey("plumb:tree/7F61CD20/2005#n13"));
  expect(isTree("plumb:tree/7F61CD20/1004?owner=7F2785FB")).toBe(true);
  expect(isTree("plumb:tree/7F61CD20/2005#n13")).toBe(false);
});
