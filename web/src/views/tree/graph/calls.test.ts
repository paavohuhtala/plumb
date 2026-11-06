import { expect, test } from "vitest";
import type { CallTree } from "../../../api/CallTree";
import { callGraph, layoutCalls } from "./calls";

const self = { key: "plumb:BHAV/7F92832C/2010", name: "Interaction - Watch" };
const node = (depth: number, key: string | null, name: string | null, via = "call", label: string | null = null) => ({
  depth,
  key,
  name,
  via,
  label,
  repeat: false,
  more: 0,
});

const callers: CallTree = {
  key: self.key,
  name: self.name,
  direction: "callers",
  nodes: [node(1, "plumb:TTAB/7F2785FB/80", null, "action", "Watch")],
  more: 0,
  truncated: false,
};

/** Idle twice, once directly and once through Wait; an unresolved private call. */
const callees: CallTree = {
  key: self.key,
  name: self.name,
  direction: "callees",
  nodes: [
    node(1, "plumb:BHAV/7FD46CD0/118", "Idle"),
    node(1, "plumb:BHAV/7F92832C/2020", "Wait"),
    node(2, "plumb:BHAV/7FD46CD0/118", "Idle"),
    node(1, null, null, "call", "private 0x1001 of the running object"),
  ],
  more: 0,
  truncated: false,
};

test("callers lead to the tree and the tree to its callees, each tree once", () => {
  const g = callGraph(self, callers, callees);
  expect(g.nodes.map((n) => [n.name, n.side, n.sub])).toEqual([
    ["Watch", "caller", "action"],
    ["Interaction - Watch", "self", ""],
    ["Idle", "callee", "BHAV 0x118"],
    ["Wait", "callee", "BHAV 0x2020"],
    ["private 0x1001 of the running object", "callee", "unresolved"],
  ]);
  expect(g.edges.map((e) => [e.from.split("/").pop(), e.to.split("/").pop(), e.kind])).toEqual([
    ["80", "2010", "d"],
    ["2010", "118", "c"],
    ["2010", "2020", "c"],
    ["2020", "118", "c"],
    ["2010", "callee:private 0x1001 of the running object:1", "c"],
  ]);
});

test("the graph is laid out left to right: callers, the tree, callees", async () => {
  const L = await layoutCalls(callGraph(self, callers, callees), (n) => n.name.length * 7);
  const x = (name: string) => L.nodes.find((n) => n.name === name)!.x;
  expect(x("Watch")).toBeLessThan(x("Interaction - Watch"));
  expect(x("Interaction - Watch")).toBeLessThan(x("Wait"));
  expect(x("Wait")).toBeLessThan(x("Idle"));
  expect(L.edges.every((e) => e.d.startsWith("M"))).toBe(true);
});
