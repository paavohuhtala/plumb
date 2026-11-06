// A tree's control flow laid out with ELK's layered algorithm, top to bottom: blocks of .sasm lines, the exits that
// leave the tree, and the edges between them with rounded corners. Each block has one port in, so edges into it
// merge, and one port out per exit, true to the left of false.
import type { ExitKind } from "../../../api/ExitKind";
import type { ElkExtendedEdge, ElkNode, ElkPoint } from "elkjs/lib/elk-api";
import type { Graph } from "../../../api/Graph";

/** A line of a block: a node's .sasm text, the rest of a long one, or a line of the comment above it. */
export type Row = { node: number; text: string; first: boolean; comment?: boolean };

export type Box = { x: number; y: number; w: number; h: number };

/** Edge kinds: a true exit, a false exit, or a node's only exit. */
export type EdgeKind = "t" | "f" | "x";

export type FlowLayout = {
  w: number;
  h: number;
  blocks: (Box & { nodes: number[]; reachable: boolean; rows: Row[] })[];
  exits: (Box & { label: string })[];
  edges: { d: string; kind: EdgeKind; from: number; to: number | null }[];
};

/** Sizes the layout needs from the page: the code font's character width. */
export type Metrics = { charWidth: number };

export const ROW_HEIGHT = 18;
/** The gutter of node numbers and the padding around a block's rows. */
const GUTTER = 30;
const PAD_X = 14;
const PAD_Y = 12;
const WRAP = 56;

const KIND: Record<ExitKind, EdgeKind> = { true: "t", false: "f", single: "x" };

const OPTIONS = {
  "elk.algorithm": "layered",
  "elk.direction": "DOWN",
  "elk.edgeRouting": "ORTHOGONAL",
  "elk.layered.considerModelOrder.strategy": "NODES_AND_EDGES",
  "elk.layered.cycleBreaking.strategy": "MODEL_ORDER",
  "elk.layered.nodePlacement.strategy": "BRANDES_KOEPF",
  "elk.layered.mergeEdges": "true",
  "elk.layered.spacing.nodeNodeBetweenLayers": "38",
  "elk.layered.spacing.edgeNodeBetweenLayers": "14",
  "elk.layered.spacing.edgeEdgeBetweenLayers": "8",
  "elk.spacing.nodeNode": "30",
  "elk.spacing.edgeEdge": "10",
  "elk.spacing.edgeNode": "16",
  "elk.padding": "[top=28,left=28,bottom=28,right=28]",
};

/** A long line broken after its commas, the rest indented. */
export function wrap(text: string, max = WRAP): string[] {
  if (text.length <= max) return [text];
  const out: string[] = [];
  let line = "";
  for (const part of text.split(/(?<=, )/)) {
    if (line && (line + part).length > max) {
      out.push(line.trimEnd());
      line = `    ${part}`;
    } else line += part;
  }
  if (line) out.push(line.trimEnd());
  return out;
}

/** A path through `points` with its corners rounded. */
export function roundedPath(points: ElkPoint[], r = 7): string {
  let d = `M${points[0].x},${points[0].y}`;
  for (let i = 1; i < points.length - 1; i++) {
    const [p, c, n] = [points[i - 1], points[i], points[i + 1]];
    const d1 = Math.hypot(c.x - p.x, c.y - p.y);
    const d2 = Math.hypot(n.x - c.x, n.y - c.y);
    if (!d1 || !d2) continue;
    const rr = Math.min(r, d1 / 2, d2 / 2);
    d += ` L${c.x + ((p.x - c.x) * rr) / d1},${c.y + ((p.y - c.y) * rr) / d1}`;
    d += ` Q${c.x},${c.y} ${c.x + ((n.x - c.x) * rr) / d2},${c.y + ((n.y - c.y) * rr) / d2}`;
  }
  const last = points.at(-1)!;
  return `${d} L${last.x},${last.y}`;
}

let elk: Promise<{ layout: (graph: ElkNode) => Promise<ElkNode> }> | undefined;

/** ELK, loaded on first use. It lays out in a worker, off the main thread; where there are no workers, as in the
 *  unit tests, the bundled build lays out in place. */
export function loadElk() {
  elk ??=
    typeof Worker === "undefined"
      ? import("elkjs/lib/elk.bundled.js").then(({ default: ELK }) => new ELK())
      : Promise.all([import("elkjs/lib/elk-api.js"), import("elkjs/lib/elk-worker.min.js?url")]).then(
          ([{ default: ELK }, { default: url }]) => new ELK({ workerFactory: () => new Worker(url) }),
        );
  return elk;
}

const port = (id: string, side: string, index: number) => ({
  id,
  width: 1,
  height: 1,
  layoutOptions: { "elk.port.side": side, "elk.port.index": String(index) },
});

/** The blocks in flow order: reverse postorder from the entry, then those it doesn't reach. ELK breaks cycles and
 *  orders nodes by the order it is given, and node order isn't flow order: given node order, it reverses forward
 *  edges and lays a tree out as a few very wide layers. */
export function flowOrder(graph: Graph): number[] {
  const seen = new Set<number>();
  const post: number[] = [];
  const visit = (b: number) => {
    if (seen.has(b) || !graph.blocks[b]) return;
    seen.add(b);
    for (const e of graph.blocks[b].exits) if (e.block !== null) visit(e.block);
    post.push(b);
  };
  visit(0);
  return [...post.toReversed(), ...graph.blocks.map((_, b) => b).filter((b) => !seen.has(b))];
}

/** Lays out `graph`, its nodes showing as `lineOf` them, under their comments. */
export async function layoutFlow(
  graph: Graph,
  lineOf: (node: number) => string,
  m: Metrics,
  commentOf: (node: number) => string | undefined = () => undefined,
): Promise<FlowLayout> {
  const children: ElkNode[] = [];
  const edges: (ElkExtendedEdge & { kind: EdgeKind; from: number; to: number | null })[] = [];
  const exits: Record<string, string> = {};
  const blocks: { nodes: number[]; reachable: boolean; rows: Row[] }[] = [];
  for (const bi of flowOrder(graph)) {
    const b = graph.blocks[bi];
    const rows = b.nodes.flatMap((node): Row[] => [
      ...(commentOf(node)?.split("\n") ?? []).map((line) => ({
        node,
        text: `// ${line}`,
        first: false,
        comment: true,
      })),
      ...wrap(lineOf(node)).map((text, k) => ({ node, text, first: k === 0 })),
    ]);
    const widest = Math.max(...rows.map((r) => r.text.length));
    children.push({
      id: `b${bi}`,
      width: Math.ceil(GUTTER + widest * m.charWidth + PAD_X),
      height: rows.length * ROW_HEIGHT + PAD_Y,
      layoutOptions: { "elk.portConstraints": "FIXED_ORDER" },
      ports: [
        port(`b${bi}.in`, "NORTH", 0),
        ...b.exits.map((_, k) => port(`b${bi}.${k}`, "SOUTH", b.exits.length - k)),
      ],
    });
    b.exits.forEach((e, k) => {
      let target = `b${e.block}.in`;
      if (e.block === null) {
        target = `x${bi}.${k}`;
        exits[target] = e.exit ?? "";
        children.push({ id: target, width: 50, height: 20 });
      }
      edges.push({
        id: `e${bi}.${k}`,
        sources: [`b${bi}.${k}`],
        targets: [target],
        kind: KIND[e.kind],
        from: bi,
        to: e.block,
      });
    });
    blocks[bi] = { nodes: b.nodes, reachable: b.reachable, rows };
  }

  const res = await (await loadElk()).layout({ id: "root", layoutOptions: OPTIONS, children, edges });
  const at = new Map((res.children ?? []).map((c) => [c.id, c]));
  const laid = new Map((res.edges ?? []).map((e) => [e.id, e]));
  const box = (id: string): Box => {
    const c = at.get(id)!;
    return { x: c.x ?? 0, y: c.y ?? 0, w: c.width ?? 0, h: c.height ?? 0 };
  };
  return {
    w: res.width ?? 0,
    h: res.height ?? 0,
    blocks: blocks.map((b, bi) => Object.assign(b, box(`b${bi}`))),
    exits: Object.entries(exits).map(([id, label]) => Object.assign(box(id), { label })),
    edges: edges.map(({ id, kind, from, to }) => {
      const s = laid.get(id)?.sections?.[0];
      const d = s ? roundedPath([s.startPoint, ...(s.bendPoints ?? []), s.endPoint]) : "";
      return { d, kind, from, to };
    }),
  };
}
