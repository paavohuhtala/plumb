import { expect, test } from "vitest";
import type { Graph } from "../../../api/Graph";
import { ROW_HEIGHT, flowOrder, layoutFlow, roundedPath, wrap } from "./layout";

/** Node 0 tests and goes to node 1 or leaves the tree false; node 1 returns true. */
const graph: Graph = {
  key: "plumb:BHAV/7F92832C/2010",
  nodes: [],
  blocks: [
    {
      nodes: [0],
      reachable: true,
      exits: [
        { kind: "true", block: 1, exit: null },
        { kind: "false", block: null, exit: "false" },
      ],
    },
    { nodes: [1, 2], reachable: true, exits: [{ kind: "single", block: null, exit: "true" }] },
  ],
};

test("blocks sit top to bottom in flow order, with a pill for each way out of the tree", async () => {
  const L = await layoutFlow(graph, (n) => `node ${n}`, { charWidth: 7 });
  expect(L.blocks.map((b) => b.nodes)).toEqual([[0], [1, 2]]);
  expect(L.blocks[1].y).toBeGreaterThan(L.blocks[0].y + L.blocks[0].h);
  expect(L.blocks[1].h).toBeGreaterThanOrEqual(2 * ROW_HEIGHT);
  expect(L.exits.map((x) => x.label).toSorted()).toEqual(["false", "true"]);
  expect(L.edges.map((e) => [e.kind, e.from, e.to])).toEqual([
    ["t", 0, 1],
    ["f", 0, null],
    ["x", 1, null],
  ]);
  expect(L.edges.every((e) => e.d.startsWith("M"))).toBe(true);
});

test("blocks are laid out in flow order, those the entry doesn't reach last", () => {
  const loop: Graph = {
    key: "plumb:BHAV/7F92832C/2010",
    nodes: [],
    blocks: [
      { nodes: [0], reachable: true, exits: [{ kind: "single", block: 2, exit: null }] },
      { nodes: [1], reachable: false, exits: [{ kind: "single", block: 0, exit: null }] },
      { nodes: [2], reachable: true, exits: [{ kind: "single", block: 3, exit: null }] },
      { nodes: [3], reachable: true, exits: [{ kind: "single", block: null, exit: "true" }] },
    ],
  };
  expect(flowOrder(loop)).toEqual([0, 2, 3, 1]);
});

test("a node's comment sits above its line, a row per line of it", async () => {
  const L = await layoutFlow(
    graph,
    (n) => `node ${n}`,
    { charWidth: 7 },
    (n) => (n === 1 ? "Wait\nthen idle" : undefined),
  );
  expect(L.blocks[1].rows.map((r) => [r.text, r.comment ?? false])).toEqual([
    ["// Wait", true],
    ["// then idle", true],
    ["node 1", false],
    ["node 2", false],
  ]);
});

test("long lines break after a comma", () => {
  const long = `call global "Game - Play Video" (vgs_videos_to_play[6], stack.id, stack.id, stack.id)`;
  const lines = wrap(long, 56);
  expect(lines.length).toBe(2);
  expect(lines[1].startsWith("    ")).toBe(true);
  expect(lines.every((l) => l.length <= 60)).toBe(true);
});

test("corners are rounded", () => {
  const d = roundedPath([
    { x: 0, y: 0 },
    { x: 0, y: 20 },
    { x: 20, y: 20 },
  ]);
  expect(d).toBe("M0,0 L0,13 Q0,20 7,20 L20,20");
});
