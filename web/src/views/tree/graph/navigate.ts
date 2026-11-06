// Stepping through a tree's control flow with the keyboard: down to the next node, following the true or only
// exit at a block's end; right along the false exit; up to the node before, or to a block that leads here.
import type { Graph } from "../../../api/Graph";

export type Step = "down" | "false" | "up" | "start";

/** The node a step from `node` goes to, or null where there is none. */
export function step(graph: Graph, node: number, way: Step): number | null {
  if (way === "start") return graph.blocks[0]?.nodes[0] ?? null;
  const bi = graph.blocks.findIndex((b) => b.nodes.includes(node));
  const block = graph.blocks[bi];
  if (!block) return null;
  const at = block.nodes.indexOf(node);
  const last = at === block.nodes.length - 1;
  const first = (b: number | null) => (b === null ? null : (graph.blocks[b]?.nodes[0] ?? null));
  if (way === "down") {
    if (!last) return block.nodes[at + 1];
    const exit = block.exits.find((e) => e.kind !== "false" && e.block !== null);
    return first(exit?.block ?? null);
  }
  if (way === "false") {
    if (!last) return null;
    return first(block.exits.find((e) => e.kind === "false")?.block ?? null);
  }
  if (at > 0) return block.nodes[at - 1];
  const from = graph.blocks.find((b) => b.exits.some((e) => e.block === bi));
  return from?.nodes.at(-1) ?? null;
}
