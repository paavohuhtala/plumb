// A tree's calls as a graph, as in mockup 05: its callers to the left and its callees to the right, to a depth.
// The call trees come flattened, each node after its parent at one depth less; a tree reached twice is one node.
import type { CallTree } from "../../../api/CallTree";
import { loadElk, roundedPath, type Box } from "./layout";

export type CallNode = {
  id: string;
  /** The tree or resource it opens; none for a call that can't be resolved here. */
  key: string | null;
  name: string;
  sub: string;
  side: "caller" | "self" | "callee";
};

/** A call, solid; or a run from an interaction, a hook or by name, dashed. */
export type CallEdge = { from: string; to: string; kind: "c" | "d" };

export type CallGraph = { nodes: CallNode[]; edges: CallEdge[] };

const short = (key: string) => key.replace(/^plumb:/, "");

/** What a node says under its name: how it is reached, or its type and instance. */
function subOf(n: CallTree["nodes"][number]): string {
  if (n.via !== "call") return n.label && n.via.startsWith("hook") ? `${n.label} ${n.via}` : n.via;
  if (!n.key) return "unresolved";
  const [type, , instance] = short(n.key).split("/");
  return `${type} 0x${instance}`;
}

/** The callers and callees of the tree `self` as one graph, deepest callers first in model order. */
export function callGraph(self: { key: string; name: string | null }, callers: CallTree, callees: CallTree): CallGraph {
  const nodes = new Map<string, CallNode>();
  const edges = new Map<string, CallEdge>();
  const me: CallNode = { id: self.key, key: self.key, name: self.name ?? short(self.key), sub: "", side: "self" };
  const add = (tree: CallTree, side: "caller" | "callee") => {
    const stack: string[] = [me.id];
    const found: CallNode[] = [];
    for (const n of tree.nodes) {
      const id = n.key ?? `${side}:${n.label ?? ""}:${n.depth}`;
      stack[n.depth] = id;
      const parent = stack[n.depth - 1] ?? me.id;
      if (!nodes.has(id) && id !== me.id) {
        const node: CallNode = { id, key: n.key, name: n.name ?? n.label ?? short(n.key ?? ""), sub: subOf(n), side };
        nodes.set(id, node);
        found.push(node);
      }
      const [from, to] = side === "callee" ? [parent, id] : [id, parent];
      edges.set(`${from}>${to}`, { from, to, kind: n.via === "call" ? "c" : "d" });
    }
    return found;
  };
  const up = add(callers, "caller");
  const down = add(callees, "callee");
  return { nodes: [...up.toReversed(), me, ...down], edges: [...edges.values()] };
}

export type CallLayout = {
  w: number;
  h: number;
  nodes: (CallNode & Box)[];
  edges: (CallEdge & { d: string })[];
};

/** Measures a node: the widths of its name and its sub line. */
export type Measure = (node: CallNode) => number;

const OPTIONS = {
  "elk.algorithm": "layered",
  "elk.direction": "RIGHT",
  "elk.edgeRouting": "ORTHOGONAL",
  "elk.layered.considerModelOrder.strategy": "NODES_AND_EDGES",
  "elk.layered.nodePlacement.strategy": "BRANDES_KOEPF",
  "elk.layered.spacing.nodeNodeBetweenLayers": "56",
  "elk.spacing.nodeNode": "14",
  "elk.spacing.edgeNode": "16",
  "elk.layered.mergeEdges": "true",
  "elk.padding": "[top=28,left=28,bottom=28,right=28]",
};

/** Lays the graph out left to right, callers before the tree and callees after it. */
export async function layoutCalls(g: CallGraph, measure: Measure): Promise<CallLayout> {
  const children = g.nodes.map((n) => ({ id: n.id, width: Math.ceil(measure(n) + 34), height: 40 }));
  const edges = g.edges.map((e, i) => ({ id: `e${i}`, sources: [e.from], targets: [e.to] }));
  const res = await (await loadElk()).layout({ id: "root", layoutOptions: OPTIONS, children, edges });
  const at = new Map((res.children ?? []).map((c) => [c.id, c]));
  const laid = new Map((res.edges ?? []).map((e) => [e.id, e]));
  return {
    w: res.width ?? 0,
    h: res.height ?? 0,
    nodes: g.nodes.map((n) => {
      const c = at.get(n.id);
      return { ...n, x: c?.x ?? 0, y: c?.y ?? 0, w: c?.width ?? 0, h: c?.height ?? 0 };
    }),
    edges: g.edges.map((e, i) => {
      const s = laid.get(`e${i}`)?.sections?.[0];
      return { ...e, d: s ? roundedPath([s.startPoint, ...(s.bendPoints ?? []), s.endPoint]) : "" };
    }),
  };
}
