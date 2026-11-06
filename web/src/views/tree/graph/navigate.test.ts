import { expect, test } from "vitest";
import type { Graph } from "../../../api/Graph";
import { step } from "./navigate";

/** Node 0 tests: true to nodes 1 and 2, false to node 3; both return true. */
const graph: Graph = {
  key: "plumb:BHAV/7F92832C/2010",
  nodes: [],
  blocks: [
    {
      nodes: [0],
      reachable: true,
      exits: [
        { kind: "true", block: 1, exit: null },
        { kind: "false", block: 2, exit: null },
      ],
    },
    { nodes: [1, 2], reachable: true, exits: [{ kind: "single", block: null, exit: "true" }] },
    { nodes: [3], reachable: true, exits: [{ kind: "single", block: null, exit: "true" }] },
  ],
};

test("down follows the block, then the true exit; right takes the false exit", () => {
  expect(step(graph, 0, "down")).toBe(1);
  expect(step(graph, 1, "down")).toBe(2);
  expect(step(graph, 2, "down")).toBeNull();
  expect(step(graph, 0, "false")).toBe(3);
  expect(step(graph, 1, "false")).toBeNull();
});

test("up goes back in the block, then to a block that leads here", () => {
  expect(step(graph, 2, "up")).toBe(1);
  expect(step(graph, 1, "up")).toBe(0);
  expect(step(graph, 3, "up")).toBe(0);
  expect(step(graph, 0, "up")).toBeNull();
  expect(step(graph, 3, "start")).toBe(0);
});
